//! Background non-blocking worker driving `rc-auth` (v78) Microsoft OAuth2 Device Code login,
//! cached session refresh, and official Minecraft Realms REST API discovery/join.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use rc_auth::http::DefaultHttpTransport;
use rc_auth::session::CachedAuthSession;
use rc_auth::{AuthConfig, AuthFlowClient, DevicePollResult, GameSession, RealmEndpoint};

/// Public OAuth2 client ID override via `RUSTCRAFT_MS_CLIENT_ID` (defaults to standard Xbox/MC public client).
const DEFAULT_PUBLIC_CLIENT_ID: &str = "00000000402b5328";

#[derive(Clone, Debug)]
pub enum AuthEvent {
    Status(String),
    DeviceCode {
        verification_uri: String,
        user_code: String,
    },
    LoggedIn(GameSession),
    RealmsListed(Vec<RealmEndpoint>),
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

    fn client_id() -> String {
        std::env::var("RUSTCRAFT_MS_CLIENT_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_PUBLIC_CLIENT_ID.to_owned())
    }

    /// Launch non-blocking Microsoft OAuth2 login (reuses/refreshes cached session when available).
    pub fn start_microsoft_login(&self, cache_path: PathBuf) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let transport = DefaultHttpTransport::from_env();
            let config = AuthConfig::new(Self::client_id());
            let mut client = AuthFlowClient::new(config, &transport);

            // 1. Try cached session first
            let now = CachedAuthSession::now_unix_secs();
            if let Ok(cached) = CachedAuthSession::load_from_path(&cache_path) {
                if !cached.is_expired(now, 120) {
                    let session = cached.to_game_session();
                    let _ = tx.send(AuthEvent::Status(format!(
                        "已恢复本地正版会话: {}",
                        session.username
                    )));
                    let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
                    Self::fetch_realms_into(&mut client, &session, &tx);
                    return;
                }
                if let Some(ref refresh_tok) = cached.ms_refresh_token {
                    let _ = tx.send(AuthEvent::Status("正在自动刷新 Microsoft 正版令牌...".to_owned()));
                    if let Ok(ms_tok) = client.refresh_microsoft_token(refresh_tok) {
                        if let Ok((new_cached, session)) =
                            client.complete_from_microsoft_token(&ms_tok, CachedAuthSession::now_unix_secs())
                        {
                            let _ = new_cached.save_to_path(&cache_path);
                            let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
                            Self::fetch_realms_into(&mut client, &session, &tx);
                            return;
                        }
                    }
                }
            }

            // 2. Start Microsoft OAuth2 Device Code Flow
            let _ = tx.send(AuthEvent::Status("正在向 Microsoft 请求设备登录码...".to_owned()));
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
            match client.complete_from_microsoft_token(&ms_token, CachedAuthSession::now_unix_secs()) {
                Ok((cached, session)) => {
                    let _ = cached.save_to_path(&cache_path);
                    let _ = tx.send(AuthEvent::LoggedIn(session.clone()));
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
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let transport = DefaultHttpTransport::from_env();
            let config = AuthConfig::new(Self::client_id());
            let mut client = AuthFlowClient::new(config, &transport);
            Self::fetch_realms_into(&mut client, &session, &tx);
        });
    }

    /// Resolve a Realm's live server `host:port` via `/worlds/{id}/join` and return it for direct connect.
    pub fn resolve_realm_join(&self, session: GameSession, realm_id: u64, realm_name: String) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(AuthEvent::Status(format!("正在向官方 Realms 解析入服地址: {realm_name}...")));
            let transport = DefaultHttpTransport::from_env();
            let config = AuthConfig::new(Self::client_id());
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
