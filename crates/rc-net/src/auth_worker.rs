//! Background non-blocking worker driving `rc-auth` Microsoft OAuth2 Device Code login,
//! multi-account `AccountStore` persistence (`0600`), silent `< 30 min` refresh-token &
//! RSA-2048 chat certificate renewal (N59 / R43), and optional Realms discovery/join.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[cfg(feature = "realms")]
use rc_auth::RealmEndpoint;
use rc_auth::http::DefaultHttpTransport;
use rc_auth::session::{AccountStore, CachedAuthSession};
use rc_auth::{AuthConfig, AuthFlowClient, DevicePollResult, GameSession};

const CHAT_CERT_REFRESH_LEEWAY_SECS: u64 = 30 * 60;

#[derive(Clone, Debug)]
pub enum AuthEvent {
    Status(String),
    DeviceCode {
        verification_uri: String,
        user_code: String,
    },
    LoggedIn(GameSession),
    AccountsUpdated {
        accounts: Vec<CachedAuthSession>,
        active_uuid: Option<String>,
    },
    ReauthRequired(String),
    #[cfg(feature = "realms")]
    RealmsListed(Vec<RealmEndpoint>),
    #[cfg(feature = "realms")]
    RealmJoinReady(RealmEndpoint),
    Error(String),
}

pub struct AuthWorker {
    tx: Sender<AuthEvent>,
    rx: Receiver<AuthEvent>,
}

impl AuthWorker {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }

    pub fn try_recv(&self) -> Option<AuthEvent> {
        self.rx.try_recv().ok()
    }

    const MISSING_CLIENT_ID_MSG: &'static str =
        "未配置 Microsoft OAuth Client ID，请设置环境变量 RUSTCRAFT_MS_CLIENT_ID";
    #[cfg(not(all(feature = "dev-offline", not(feature = "release-strict"))))]
    const OFFLINE_DISABLED_MSG: &'static str = "当前构建已禁用 dev-offline 离线登录（请使用 Microsoft 正版登录或以 --features dev-offline 重新编译）";

    /// Create a local offline development session (`GameSession::offline_dev`) when allowed
    /// by compile-time feature gates (`dev-offline && !release-strict`).
    pub fn offline_dev_session(username: impl Into<String>) -> Result<GameSession, String> {
        #[cfg(all(feature = "dev-offline", not(feature = "release-strict")))]
        {
            Ok(GameSession::offline_dev(username))
        }
        #[cfg(not(all(feature = "dev-offline", not(feature = "release-strict"))))]
        {
            let _ = username;
            Err(Self::OFFLINE_DISABLED_MSG.to_owned())
        }
    }

    fn client_id() -> Result<String, String> {
        std::env::var("RUSTCRAFT_MS_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                option_env!("RUSTCRAFT_MS_CLIENT_ID")
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            })
            .ok_or_else(|| Self::MISSING_CLIENT_ID_MSG.to_owned())
    }

    /// Surface any chat-certificate fetch/refresh warning to the UI status channel
    /// (distinguishing online cert failure from offline mode).
    fn emit_chat_cert_status(
        tx: &Sender<AuthEvent>,
        session: &GameSession,
        cert_warning: Option<&str>,
    ) {
        if !session.is_online() {
            let _ = tx.send(AuthEvent::Status(
                "当前为离线模式（无正版聊天签名证书）".to_owned(),
            ));
        } else if let Some(warn) = cert_warning {
            let _ = tx.send(AuthEvent::Status(warn.to_owned()));
        }
    }

    /// Refresh an expiring or missing RSA-2048 chat certificate for an already-valid online account.
    fn refresh_chat_cert_if_needed(
        store: &mut AccountStore,
        store_path: &std::path::Path,
        active: CachedAuthSession,
        now: u64,
        tx: &Sender<AuthEvent>,
    ) -> GameSession {
        if !active.is_chat_cert_expired(now, CHAT_CERT_REFRESH_LEEWAY_SECS) {
            return active.to_game_session();
        }
        let transport = DefaultHttpTransport::from_env();
        let config = AuthConfig::new(Self::client_id().unwrap_or_default());
        let mut client = AuthFlowClient::new(config, &transport);
        match client.fetch_player_certificates(&active.mc_access_token, now) {
            Ok(cert) => {
                let mut updated = active;
                updated.chat_certificate = Some(cert);
                updated.updated_at_unix = now;
                let session = updated.to_game_session();
                store.upsert(updated);
                let _ = store.save_to_path(store_path);
                let _ = tx.send(AuthEvent::AccountsUpdated {
                    accounts: store.accounts.clone(),
                    active_uuid: store.active_uuid.clone(),
                });
                session
            }
            Err(err) => {
                let msg = format!(
                    "正版聊天证书自动刷新失败（在线发言可能被 enforce-secure-profile 服务器拒绝）: {err}"
                );
                log::warn!("[rc-app/auth_worker] {msg}");
                let _ = tx.send(AuthEvent::Status(msg));
                active.to_game_session()
            }
        }
    }

    /// N59 (v228) / R43: Silent startup session restore & background renewal.
    /// Renews JWT when `< 30` min remain, and also refreshes expiring RSA-2048 chat certificates.
    pub fn start_silent_refresh_on_boot(&self, store_path: PathBuf) {
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("rc-auth-silent-refresh".to_owned())
            .spawn(move || {
                let Ok(mut store) = AccountStore::load_from_path(&store_path) else {
                    return;
                };
                let _ = tx.send(AuthEvent::AccountsUpdated {
                    accounts: store.accounts.clone(),
                    active_uuid: store.active_uuid.clone(),
                });
                let Some(active) = store.active_account().cloned() else {
                    return;
                };
                let now = CachedAuthSession::now_unix_secs();
                if !active.needs_silent_refresh(now) {
                    let session = Self::refresh_chat_cert_if_needed(
                        &mut store,
                        &store_path,
                        active,
                        now,
                        &tx,
                    );
                    let _ = tx.send(AuthEvent::LoggedIn(session));
                    return;
                }
                if let Some(ref refresh_tok) = active.ms_refresh_token {
                    let client_id = match Self::client_id() {
                        Ok(id) => id,
                        Err(msg) => {
                            let _ = tx.send(AuthEvent::ReauthRequired(msg));
                            return;
                        }
                    };
                    let transport = DefaultHttpTransport::from_env();
                    let config = AuthConfig::new(client_id);
                    let mut client = AuthFlowClient::new(config, &transport);
                    if let Ok(ms_tok) = client.refresh_microsoft_token(refresh_tok) {
                        if let Ok((refreshed, session)) = client.complete_from_microsoft_token(
                            &ms_tok,
                            CachedAuthSession::now_unix_secs(),
                        ) {
                            store.upsert(refreshed);
                            let _ = store.save_to_path(&store_path);
                            let _ = tx.send(AuthEvent::AccountsUpdated {
                                accounts: store.accounts.clone(),
                                active_uuid: store.active_uuid.clone(),
                            });
                            Self::emit_chat_cert_status(
                                &tx,
                                &session,
                                client.last_chat_cert_warning.as_deref(),
                            );
                            let _ = tx.send(AuthEvent::LoggedIn(session));
                            return;
                        }
                    }
                    let _ = tx.send(AuthEvent::ReauthRequired(format!(
                        "正版账号 {} 令牌已失效，请重新登录 Microsoft 账号",
                        active.username
                    )));
                } else if !active.is_expired(now, 60) {
                    let session = Self::refresh_chat_cert_if_needed(
                        &mut store,
                        &store_path,
                        active,
                        now,
                        &tx,
                    );
                    let _ = tx.send(AuthEvent::LoggedIn(session));
                } else {
                    let _ = tx.send(AuthEvent::ReauthRequired(format!(
                        "正版账号 {} 令牌已过期，请重新登录",
                        active.username
                    )));
                }
            })
            .ok();
    }

    /// N59 (v228) / R43: Switch active account in `AccountStore`, silently refreshing JWT or chat cert.
    pub fn switch_account(&self, store_path: PathBuf, target_uuid: String) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let Ok(mut store) = AccountStore::load_from_path(&store_path) else {
                return;
            };
            let Some(acc) = store.switch_account(&target_uuid).cloned() else {
                return;
            };
            let _ = store.save_to_path(&store_path);
            let _ = tx.send(AuthEvent::AccountsUpdated {
                accounts: store.accounts.clone(),
                active_uuid: store.active_uuid.clone(),
            });

            let now = CachedAuthSession::now_unix_secs();
            if !acc.needs_silent_refresh(now) {
                let session =
                    Self::refresh_chat_cert_if_needed(&mut store, &store_path, acc, now, &tx);
                let _ = tx.send(AuthEvent::LoggedIn(session));
                return;
            }
            if let Some(ref refresh_tok) = acc.ms_refresh_token {
                let client_id = match Self::client_id() {
                    Ok(id) => id,
                    Err(msg) => {
                        let _ = tx.send(AuthEvent::Error(msg));
                        return;
                    }
                };
                let _ = tx.send(AuthEvent::Status(format!(
                    "正在静默续期账号 {}...",
                    acc.username
                )));
                let transport = DefaultHttpTransport::from_env();
                let config = AuthConfig::new(client_id);
                let mut client = AuthFlowClient::new(config, &transport);
                if let Ok(ms_tok) = client.refresh_microsoft_token(refresh_tok) {
                    if let Ok((refreshed, session)) = client
                        .complete_from_microsoft_token(&ms_tok, CachedAuthSession::now_unix_secs())
                    {
                        store.upsert(refreshed);
                        let _ = store.save_to_path(&store_path);
                        let _ = tx.send(AuthEvent::AccountsUpdated {
                            accounts: store.accounts.clone(),
                            active_uuid: store.active_uuid.clone(),
                        });
                        Self::emit_chat_cert_status(
                            &tx,
                            &session,
                            client.last_chat_cert_warning.as_deref(),
                        );
                        let _ = tx.send(AuthEvent::LoggedIn(session));
                        return;
                    }
                }
            }
            let _ = tx.send(AuthEvent::ReauthRequired(format!(
                "账号 {} 续期失败，请重新登录",
                acc.username
            )));
        });
    }

    /// N59 (v228): Wipe all locally stored Microsoft/Minecraft tokens (`0600` store file).
    pub fn clear_all_tokens(&self, store_path: PathBuf) {
        let _ = AccountStore::delete_file(&store_path);
        let _ = self.tx.send(AuthEvent::AccountsUpdated {
            accounts: Vec::new(),
            active_uuid: None,
        });
        let _ = self
            .tx
            .send(AuthEvent::Status("已清除全部本地正版令牌".to_owned()));
    }

    /// Launch non-blocking Microsoft OAuth2 login (reuses/refreshes cached session when available,
    /// or adds a new account into `AccountStore`).
    pub fn start_microsoft_login(&self, cache_path: PathBuf) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let client_id = match Self::client_id() {
                Ok(id) => id,
                Err(msg) => {
                    let _ = tx.send(AuthEvent::Error(msg));
                    return;
                }
            };
            let transport = DefaultHttpTransport::from_env();
            let config = AuthConfig::new(client_id);
            let mut client = AuthFlowClient::new(config, &transport);
            let mut store = AccountStore::load_from_path(&cache_path).unwrap_or_default();

            // 1. Try active cached account first if present
            let now = CachedAuthSession::now_unix_secs();
            if let Some(cached) = store.active_account().cloned() {
                if !cached.needs_silent_refresh(now) {
                    let session = Self::refresh_chat_cert_if_needed(
                        &mut store,
                        &cache_path,
                        cached,
                        now,
                        &tx,
                    );
                    let _ = tx.send(AuthEvent::Status(format!(
                        "已恢复本地正版会话: {}",
                        session.username
                    )));
                    let _ = tx.send(AuthEvent::AccountsUpdated {
                        accounts: store.accounts.clone(),
                        active_uuid: store.active_uuid.clone(),
                    });
                    let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
                    #[cfg(feature = "realms")]
                    Self::fetch_realms_into(&mut client, &session, &tx);
                    return;
                }
                if let Some(ref refresh_tok) = cached.ms_refresh_token {
                    let _ = tx.send(AuthEvent::Status(
                        "正在自动刷新 Microsoft 正版令牌...".to_owned(),
                    ));
                    if let Ok(ms_tok) = client.refresh_microsoft_token(refresh_tok) {
                        if let Ok((new_cached, session)) = client.complete_from_microsoft_token(
                            &ms_tok,
                            CachedAuthSession::now_unix_secs(),
                        ) {
                            store.upsert(new_cached);
                            let _ = store.save_to_path(&cache_path);
                            let _ = tx.send(AuthEvent::AccountsUpdated {
                                accounts: store.accounts.clone(),
                                active_uuid: store.active_uuid.clone(),
                            });
                            Self::emit_chat_cert_status(
                                &tx,
                                &session,
                                client.last_chat_cert_warning.as_deref(),
                            );
                            let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
                            #[cfg(feature = "realms")]
                            Self::fetch_realms_into(&mut client, &session, &tx);
                            return;
                        }
                    }
                }
            }

            // 2. Start Microsoft OAuth2 Device Code Flow
            let _ = tx.send(AuthEvent::Status(
                "正在向 Microsoft 请求设备登录码...".to_owned(),
            ));
            let challenge = match client.start_device_code_flow() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(AuthEvent::Error(format!("请求设备码失败: {e}")));
                    return;
                }
            };
            let _ = tx.send(AuthEvent::DeviceCode {
                verification_uri: challenge.verification_uri.clone(),
                user_code: challenge.user_code.clone(),
            });
            let _ = tx.send(AuthEvent::Status(
                "请在浏览器完成 Microsoft 授权，等待自动确认...".to_owned(),
            ));

            let deadline = Instant::now() + Duration::from_secs(challenge.expires_in.min(600));
            let mut poll_secs = challenge.interval.max(3);
            let ms_token = loop {
                if Instant::now() >= deadline {
                    let _ = tx.send(AuthEvent::Error("设备登录码已超时，请重试".to_owned()));
                    return;
                }
                std::thread::sleep(Duration::from_secs(poll_secs));
                match client.poll_device_code(&challenge.device_code) {
                    Ok(DevicePollResult::Pending) => continue,
                    Ok(DevicePollResult::SlowDown) => {
                        poll_secs = (poll_secs + 5).min(30);
                        continue;
                    }
                    Ok(DevicePollResult::Authorized(tok)) => break tok,
                    Err(e) => {
                        let _ = tx.send(AuthEvent::Error(format!("登录轮询失败: {e}")));
                        return;
                    }
                }
            };

            let _ = tx.send(AuthEvent::Status(
                "已获 Microsoft 授权，正在完成 Xbox Live / XSTS / Minecraft 认证...".to_owned(),
            ));
            match client
                .complete_from_microsoft_token(&ms_token, CachedAuthSession::now_unix_secs())
            {
                Ok((cached, session)) => {
                    store.upsert(cached);
                    let _ = store.save_to_path(&cache_path);
                    let _ = tx.send(AuthEvent::AccountsUpdated {
                        accounts: store.accounts.clone(),
                        active_uuid: store.active_uuid.clone(),
                    });
                    Self::emit_chat_cert_status(
                        &tx,
                        &session,
                        client.last_chat_cert_warning.as_deref(),
                    );
                    let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
                    #[cfg(feature = "realms")]
                    Self::fetch_realms_into(&mut client, &session, &tx);
                }
                Err(e) => {
                    let _ = tx.send(AuthEvent::Error(format!("正版链认证失败: {e}")));
                }
            }
        });
    }

    /// Fetch official Realms list on a background thread.
    pub fn refresh_realms(&self, session: GameSession) {
        #[cfg(feature = "realms")]
        {
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let client_id = match Self::client_id() {
                    Ok(id) => id,
                    Err(msg) => {
                        let _ = tx.send(AuthEvent::Error(msg));
                        return;
                    }
                };
                let transport = DefaultHttpTransport::from_env();
                let config = AuthConfig::new(client_id);
                let mut client = AuthFlowClient::new(config, &transport);
                Self::fetch_realms_into(&mut client, &session, &tx);
            });
        }
        #[cfg(not(feature = "realms"))]
        {
            let _ = session;
            let _ = self.tx.send(AuthEvent::Status(
                "Realms 接口未启用（需使用 --features realms 编译）；Microsoft 正版登录可正常使用。"
                    .to_owned(),
            ));
        }
    }

    /// Resolve a Realm's live server `host:port` via `/worlds/{id}/join` and return it for direct connect.
    pub fn resolve_realm_join(&self, session: GameSession, realm_id: u64, realm_name: String) {
        #[cfg(feature = "realms")]
        {
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let client_id = match Self::client_id() {
                    Ok(id) => id,
                    Err(msg) => {
                        let _ = tx.send(AuthEvent::Error(msg));
                        return;
                    }
                };
                let _ = tx.send(AuthEvent::Status(format!(
                    "正在向官方 Realms 解析入服地址: {realm_name}..."
                )));
                let transport = DefaultHttpTransport::from_env();
                let config = AuthConfig::new(client_id);
                let mut client = AuthFlowClient::new(config, &transport);
                match client.resolve_realm_address(&session, realm_id, &realm_name) {
                    Ok(endpoint) => {
                        let _ = tx.send(AuthEvent::RealmJoinReady(endpoint));
                    }
                    Err(e) => {
                        let _ = tx.send(AuthEvent::Error(format!("解析 Realm 地址失败: {e}")));
                    }
                }
            });
        }
        #[cfg(not(feature = "realms"))]
        {
            let _ = (session, realm_id, realm_name);
            let _ = self.tx.send(AuthEvent::Error(
                "Realms 接口未启用（需使用 --features realms 编译）。".to_owned(),
            ));
        }
    }

    #[cfg(feature = "realms")]
    fn fetch_realms_into(
        client: &mut AuthFlowClient<'_>,
        session: &GameSession,
        tx: &Sender<AuthEvent>,
    ) {
        let _ = tx.send(AuthEvent::Status("正在拉取官方 Realms 列表...".to_owned()));
        match client.list_realms(session) {
            Ok(worlds) => {
                let endpoints: Vec<RealmEndpoint> = worlds
                    .into_iter()
                    .filter(|w| !w.expired)
                    .map(|w| RealmEndpoint {
                        realm_id: w.id,
                        name: w.name,
                        host: format!("realm#{}", w.id),
                        port: 25565,
                    })
                    .collect();
                let count = endpoints.len();
                let _ = tx.send(AuthEvent::RealmsListed(endpoints));
                let _ = tx.send(AuthEvent::Status(format!(
                    "已同步 {count} 个可用官方 Realm（点击即可解析地址并直连）"
                )));
            }
            Err(e) => {
                let _ = tx.send(AuthEvent::Error(format!("拉取 Realms 列表失败: {e}")));
            }
        }
    }
}

impl Default for AuthWorker {
    fn default() -> Self {
        Self::new()
    }
}
