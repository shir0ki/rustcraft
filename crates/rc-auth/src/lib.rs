//! Production-grade Microsoft OAuth2 + Xbox Live + XSTS + Minecraft Services + Realms
//! authentication chain for official Minecraft Java `26.4.1` servers and Realms.
//!
//! Preserves 100% backwards compatibility with `GameSession`, `RealmEndpoint`, and `AuthStep`.

pub mod http;
pub mod json;
pub mod realms;
pub mod session;

use std::collections::BTreeMap;
use std::fmt;

use crate::http::{AuthHttpTransport, HttpRequest, encode_form_pairs};
use crate::json::{JsonValue, parse_json};
pub use crate::realms::{RealmWorld, join_realm, join_realm_with_retry, list_realms};
pub use crate::session::CachedAuthSession;

pub const DEFAULT_MS_DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
pub const DEFAULT_MS_TOKEN_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
pub const DEFAULT_XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
pub const DEFAULT_XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
pub const DEFAULT_MC_LOGIN_URL: &str =
    "https://api.minecraftservices.com/authentication/login_with_xbox";
pub const DEFAULT_MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
pub const DEFAULT_OAUTH_SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameSession {
    pub username: String,
    pub uuid: String,
    pub access_token: Option<String>,
}

impl GameSession {
    /// Local development session for offline vanilla test servers.
    pub fn offline_dev(username: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            uuid: "00000000-0000-0000-0000-000000000000".to_owned(),
            access_token: None,
        }
    }

    pub fn is_online(&self) -> bool {
        self.access_token.is_some()
    }
}

/// Resolved Realms server endpoint returned by the official Realms REST API.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RealmEndpoint {
    pub realm_id: u64,
    pub name: String,
    pub host: String,
    pub port: u16,
}

/// Explicit stages of the official Microsoft -> Realms authentication chain.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum AuthStep {
    DeviceCodeOAuth,
    XboxLiveAuth,
    XstsAuthorize,
    MinecraftServicesLogin,
    FetchProfile,
    ResolveRealmAddress,
}

/// Official Xbox Live / XSTS `XErr` codes with user-facing bilingual diagnostics.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum XstsErrorKind {
    NoXboxAccount,
    XboxUnavailableInRegion,
    AdultVerificationRequired,
    ChildAccountNeedsFamily,
    Unknown(u64),
}

impl XstsErrorKind {
    pub fn from_xerr(code: u64) -> Self {
        match code {
            2148916233 => Self::NoXboxAccount,
            2148916235 => Self::XboxUnavailableInRegion,
            2148916236 | 2148916237 => Self::AdultVerificationRequired,
            2148916238 => Self::ChildAccountNeedsFamily,
            other => Self::Unknown(other),
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::NoXboxAccount => {
                "该 Microsoft 账号尚未创建 Xbox 档案 (No Xbox Live account; sign in at xbox.com first)."
            }
            Self::XboxUnavailableInRegion => {
                "所在国家/地区暂不支持 Xbox Live 服务 (Xbox Live unavailable in this region)."
            }
            Self::AdultVerificationRequired => {
                "该账号需要完成成年人年龄验证 (Adult verification required on Xbox Live)."
            }
            Self::ChildAccountNeedsFamily => {
                "未成年账号需先加入 Microsoft 家庭组并由家长授权 (Child account must be added to a Microsoft Family group)."
            }
            Self::Unknown(_) => "Xbox XSTS 授权被拒绝 (XSTS authorization rejected).",
        }
    }
}

/// Structured error enum for all 6 stages of authentication & Realms discovery.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthError {
    Transport(String),
    Io(String),
    HttpStatus {
        step: AuthStep,
        status: u16,
        body: String,
    },
    InvalidResponse {
        step: AuthStep,
        detail: String,
    },
    Unauthorized {
        step: AuthStep,
        detail: String,
    },
    DeviceCodeExpired,
    AuthorizationDeclined,
    XstsRejected {
        code: u64,
        kind: XstsErrorKind,
        message: String,
    },
    NoMinecraftLicense,
    RealmsTosNotAccepted,
    RealmRetryable {
        retry_after_secs: u64,
        message: String,
    },
    OfflineSessionUnsupported,
    MissingRefreshToken,
}

impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(msg) => write!(f, "transport error: {msg}"),
            Self::Io(msg) => write!(f, "session I/O error: {msg}"),
            Self::HttpStatus { step, status, body } => {
                write!(f, "{step:?} failed with HTTP {status}: {body}")
            }
            Self::InvalidResponse { step, detail } => {
                write!(f, "{step:?} returned invalid payload: {detail}")
            }
            Self::Unauthorized { step, detail } => {
                write!(f, "{step:?} unauthorized: {detail}")
            }
            Self::DeviceCodeExpired => {
                write!(f, "设备登录码已过期，请重新发起登录 (Microsoft device code expired)")
            }
            Self::AuthorizationDeclined => {
                write!(f, "用户取消了 Microsoft 登录授权 (Authorization declined by user)")
            }
            Self::XstsRejected { code, message, .. } => {
                write!(f, "XSTS error {code}: {message}")
            }
            Self::NoMinecraftLicense => {
                write!(f, "该账号未购买 Minecraft Java 版 (No Minecraft Java Edition profile found)")
            }
            Self::RealmsTosNotAccepted => {
                write!(f, "尚未同意 Minecraft Realms 服务条款 (Realms Terms of Service not accepted)")
            }
            Self::RealmRetryable { retry_after_secs, message } => {
                write!(f, "Realm 正在启动，请在 {retry_after_secs}s 后重试 ({message})")
            }
            Self::OfflineSessionUnsupported => {
                write!(f, "离线会话无法访问正版 Realms 服务 (Online access token required)")
            }
            Self::MissingRefreshToken => {
                write!(f, "缓存会话缺少 refresh_token，需重新执行设备码登录")
            }
        }
    }
}

impl std::error::Error for AuthError {}

/// Endpoint & client configuration for `AuthFlowClient`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthConfig {
    pub client_id: String,
    pub client_version: String,
    pub device_code_url: String,
    pub token_url: String,
    pub xbl_auth_url: String,
    pub xsts_auth_url: String,
    pub mc_login_url: String,
    pub mc_profile_url: String,
    pub realms_base_url: String,
}

impl AuthConfig {
    pub fn new(client_id: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            client_version: realms::DEFAULT_CLIENT_VERSION.to_owned(),
            device_code_url: DEFAULT_MS_DEVICE_CODE_URL.to_owned(),
            token_url: DEFAULT_MS_TOKEN_URL.to_owned(),
            xbl_auth_url: DEFAULT_XBL_AUTH_URL.to_owned(),
            xsts_auth_url: DEFAULT_XSTS_AUTH_URL.to_owned(),
            mc_login_url: DEFAULT_MC_LOGIN_URL.to_owned(),
            mc_profile_url: DEFAULT_MC_PROFILE_URL.to_owned(),
            realms_base_url: realms::DEFAULT_REALMS_BASE_URL.to_owned(),
        }
    }
}

/// Step 1a output: user-facing code & verification URL to complete OAuth in a browser.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceCodeChallenge {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: Option<String>,
}

/// Step 1b output: Microsoft OAuth2 access & refresh tokens.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MicrosoftToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: u64,
}

/// Result of a single Device Code token poll attempt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DevicePollResult {
    Pending,
    SlowDown,
    Authorized(MicrosoftToken),
}

/// Step 2 output: Xbox Live User token + User Hash (`uhs`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XboxLiveToken {
    pub token: String,
    pub user_hash: String,
}

/// Step 3 output: XSTS token + User Hash (`uhs`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XstsToken {
    pub token: String,
    pub user_hash: String,
}

/// Step 4 output: Minecraft Services JWT access token + expiry Unix timestamp.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MinecraftToken {
    pub access_token: String,
    pub expires_in: u64,
    pub expires_at_unix: u64,
}

/// Step 5 output: Official Mojang Java player profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MinecraftProfile {
    pub username: String,
    pub uuid: String,
    pub skin_url: Option<String>,
}

/// Format a 32-hex Mojang UUID into canonical dashed `8-4-4-4-12` form.
pub fn normalize_uuid(raw: &str) -> Result<String, AuthError> {
    let hex: String = raw.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AuthError::InvalidResponse {
            step: AuthStep::FetchProfile,
            detail: format!("invalid Mojang UUID '{raw}'"),
        });
    }
    let lower = hex.to_ascii_lowercase();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &lower[0..8],
        &lower[8..12],
        &lower[12..16],
        &lower[16..20],
        &lower[20..32]
    ))
}

/// Stateful 6-step official authentication & Realms discovery client.
pub struct AuthFlowClient<'a> {
    pub config: AuthConfig,
    pub current_step: AuthStep,
    transport: &'a dyn AuthHttpTransport,
}

impl<'a> AuthFlowClient<'a> {
    pub fn new(config: AuthConfig, transport: &'a dyn AuthHttpTransport) -> Self {
        Self {
            config,
            current_step: AuthStep::DeviceCodeOAuth,
            transport,
        }
    }

    /// Step 1a: Initiate Microsoft OAuth2 Device Code Flow.
    pub fn start_device_code_flow(&mut self) -> Result<DeviceCodeChallenge, AuthError> {
        self.current_step = AuthStep::DeviceCodeOAuth;
        let form = encode_form_pairs(&[
            ("client_id", &self.config.client_id),
            ("scope", DEFAULT_OAUTH_SCOPE),
        ]);
        let req = HttpRequest::post(
            &self.config.device_code_url,
            "application/x-www-form-urlencoded",
            form,
        );
        let resp = self.transport.send(&req)?;
        if resp.status != 200 {
            return Err(AuthError::HttpStatus {
                step: AuthStep::DeviceCodeOAuth,
                status: resp.status,
                body: resp.body.chars().take(256).collect(),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::DeviceCodeOAuth,
            detail,
        })?;
        let req_str = |k: &str| {
            json.get_str(k)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| AuthError::InvalidResponse {
                    step: AuthStep::DeviceCodeOAuth,
                    detail: format!("missing '{k}' in device code response"),
                })
        };
        Ok(DeviceCodeChallenge {
            device_code: req_str("device_code")?,
            user_code: req_str("user_code")?,
            verification_uri: req_str("verification_uri")?,
            expires_in: json.get_u64("expires_in").unwrap_or(900),
            interval: json.get_u64("interval").unwrap_or(5).max(1),
            message: json.get_str("message").map(str::to_owned),
        })
    }

    /// Step 1b: Poll Microsoft OAuth2 token endpoint once for device code completion.
    pub fn poll_device_code(&mut self, device_code: &str) -> Result<DevicePollResult, AuthError> {
        self.current_step = AuthStep::DeviceCodeOAuth;
        let form = encode_form_pairs(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", &self.config.client_id),
            ("device_code", device_code),
        ]);
        let req = HttpRequest::post(
            &self.config.token_url,
            "application/x-www-form-urlencoded",
            form,
        );
        let resp = self.transport.send(&req)?;
        if resp.status == 200 {
            let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
                step: AuthStep::DeviceCodeOAuth,
                detail,
            })?;
            let access_token = json
                .get_str("access_token")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AuthError::InvalidResponse {
                    step: AuthStep::DeviceCodeOAuth,
                    detail: "missing 'access_token'".to_owned(),
                })?
                .to_owned();
            return Ok(DevicePollResult::Authorized(MicrosoftToken {
                access_token,
                refresh_token: json.get_str("refresh_token").map(str::to_owned),
                expires_in: json.get_u64("expires_in").unwrap_or(3600),
            }));
        }
        if let Ok(json) = parse_json(&resp.body) {
            match json.get_str("error") {
                Some("authorization_pending") => return Ok(DevicePollResult::Pending),
                Some("slow_down") => return Ok(DevicePollResult::SlowDown),
                Some("expired_token") => return Err(AuthError::DeviceCodeExpired),
                Some("authorization_declined" | "access_denied") => {
                    return Err(AuthError::AuthorizationDeclined);
                }
                _ => {}
            }
        }
        Err(AuthError::HttpStatus {
            step: AuthStep::DeviceCodeOAuth,
            status: resp.status,
            body: resp.body.chars().take(256).collect(),
        })
    }

    /// Exchange a stored `refresh_token` for a fresh Microsoft OAuth2 token.
    pub fn refresh_microsoft_token(&mut self, refresh_token: &str) -> Result<MicrosoftToken, AuthError> {
        self.current_step = AuthStep::DeviceCodeOAuth;
        let form = encode_form_pairs(&[
            ("grant_type", "refresh_token"),
            ("client_id", &self.config.client_id),
            ("refresh_token", refresh_token),
            ("scope", DEFAULT_OAUTH_SCOPE),
        ]);
        let req = HttpRequest::post(
            &self.config.token_url,
            "application/x-www-form-urlencoded",
            form,
        );
        let resp = self.transport.send(&req)?;
        if resp.status != 200 {
            return Err(AuthError::Unauthorized {
                step: AuthStep::DeviceCodeOAuth,
                detail: format!("refresh_token rejected (HTTP {})", resp.status),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::DeviceCodeOAuth,
            detail,
        })?;
        let access_token = json
            .get_str("access_token")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::InvalidResponse {
                step: AuthStep::DeviceCodeOAuth,
                detail: "missing 'access_token' in refresh response".to_owned(),
            })?
            .to_owned();
        Ok(MicrosoftToken {
            access_token,
            refresh_token: json
                .get_str("refresh_token")
                .map(str::to_owned)
                .or_else(|| Some(refresh_token.to_owned())),
            expires_in: json.get_u64("expires_in").unwrap_or(3600),
        })
    }

    /// Step 2: Authenticate with Xbox Live using the Microsoft OAuth2 access token.
    pub fn authenticate_xbox_live(&mut self, ms_access_token: &str) -> Result<XboxLiveToken, AuthError> {
        self.current_step = AuthStep::XboxLiveAuth;
        let mut props = BTreeMap::new();
        props.insert("AuthMethod".to_owned(), JsonValue::String("RPS".to_owned()));
        props.insert(
            "SiteName".to_owned(),
            JsonValue::String("user.auth.xboxlive.com".to_owned()),
        );
        props.insert(
            "RpsTicket".to_owned(),
            JsonValue::String(format!("d={ms_access_token}")),
        );
        let mut body = BTreeMap::new();
        body.insert("Properties".to_owned(), JsonValue::Object(props));
        body.insert(
            "RelyingParty".to_owned(),
            JsonValue::String("http://auth.xboxlive.com".to_owned()),
        );
        body.insert("TokenType".to_owned(), JsonValue::String("JWT".to_owned()));

        let req = HttpRequest::post(
            &self.config.xbl_auth_url,
            "application/json",
            JsonValue::Object(body).to_json_string(),
        )
        .with_header("Accept", "application/json");
        let resp = self.transport.send(&req)?;
        if resp.status != 200 {
            return Err(AuthError::HttpStatus {
                step: AuthStep::XboxLiveAuth,
                status: resp.status,
                body: resp.body.chars().take(256).collect(),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::XboxLiveAuth,
            detail,
        })?;
        let (token, user_hash) = extract_xbl_token_and_uhs(&json, AuthStep::XboxLiveAuth)?;
        Ok(XboxLiveToken { token, user_hash })
    }

    /// Step 3: Authorize an XSTS token for `rp://api.minecraftservices.com/`.
    pub fn authorize_xsts(&mut self, xbl_token: &str) -> Result<XstsToken, AuthError> {
        self.current_step = AuthStep::XstsAuthorize;
        let mut props = BTreeMap::new();
        props.insert("SandboxId".to_owned(), JsonValue::String("RETAIL".to_owned()));
        props.insert(
            "UserTokens".to_owned(),
            JsonValue::Array(vec![JsonValue::String(xbl_token.to_owned())]),
        );
        let mut body = BTreeMap::new();
        body.insert("Properties".to_owned(), JsonValue::Object(props));
        body.insert(
            "RelyingParty".to_owned(),
            JsonValue::String("rp://api.minecraftservices.com/".to_owned()),
        );
        body.insert("TokenType".to_owned(), JsonValue::String("JWT".to_owned()));

        let req = HttpRequest::post(
            &self.config.xsts_auth_url,
            "application/json",
            JsonValue::Object(body).to_json_string(),
        )
        .with_header("Accept", "application/json");
        let resp = self.transport.send(&req)?;
        if resp.status == 401 {
            if let Ok(err_json) = parse_json(&resp.body) {
                if let Some(code) = err_json.get_u64("XErr") {
                    let kind = XstsErrorKind::from_xerr(code);
                    return Err(AuthError::XstsRejected {
                        code,
                        kind,
                        message: kind.message().to_owned(),
                    });
                }
            }
            return Err(AuthError::Unauthorized {
                step: AuthStep::XstsAuthorize,
                detail: resp.body.chars().take(256).collect(),
            });
        }
        if resp.status != 200 {
            return Err(AuthError::HttpStatus {
                step: AuthStep::XstsAuthorize,
                status: resp.status,
                body: resp.body.chars().take(256).collect(),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::XstsAuthorize,
            detail,
        })?;
        let (token, user_hash) = extract_xbl_token_and_uhs(&json, AuthStep::XstsAuthorize)?;
        Ok(XstsToken { token, user_hash })
    }

    /// Step 4: Exchange XSTS `(uhs, token)` for a Minecraft Services JWT `access_token`.
    pub fn login_minecraft_services(
        &mut self,
        xsts: &XstsToken,
        now_unix: u64,
    ) -> Result<MinecraftToken, AuthError> {
        self.current_step = AuthStep::MinecraftServicesLogin;
        let mut body = BTreeMap::new();
        body.insert(
            "identityToken".to_owned(),
            JsonValue::String(format!("XBL3.0 x={};{}", xsts.user_hash, xsts.token)),
        );
        let req = HttpRequest::post(
            &self.config.mc_login_url,
            "application/json",
            JsonValue::Object(body).to_json_string(),
        )
        .with_header("Accept", "application/json");
        let resp = self.transport.send(&req)?;
        if resp.status != 200 {
            return Err(AuthError::HttpStatus {
                step: AuthStep::MinecraftServicesLogin,
                status: resp.status,
                body: resp.body.chars().take(256).collect(),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::MinecraftServicesLogin,
            detail,
        })?;
        let access_token = json
            .get_str("access_token")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::InvalidResponse {
                step: AuthStep::MinecraftServicesLogin,
                detail: "missing 'access_token'".to_owned(),
            })?
            .to_owned();
        let expires_in = json.get_u64("expires_in").unwrap_or(86_400);
        Ok(MinecraftToken {
            access_token,
            expires_in,
            expires_at_unix: now_unix.saturating_add(expires_in),
        })
    }

    /// Step 5: Fetch the player's official Mojang Java profile (`username`, `uuid`, `skin_url`).
    pub fn fetch_minecraft_profile(
        &mut self,
        mc_access_token: &str,
    ) -> Result<MinecraftProfile, AuthError> {
        self.current_step = AuthStep::FetchProfile;
        let req = HttpRequest::get(&self.config.mc_profile_url)
            .with_header("Authorization", format!("Bearer {mc_access_token}"))
            .with_header("Accept", "application/json");
        let resp = self.transport.send(&req)?;
        if resp.status == 404 {
            return Err(AuthError::NoMinecraftLicense);
        }
        if resp.status == 401 {
            return Err(AuthError::Unauthorized {
                step: AuthStep::FetchProfile,
                detail: "Minecraft Services token rejected".to_owned(),
            });
        }
        if resp.status != 200 {
            return Err(AuthError::HttpStatus {
                step: AuthStep::FetchProfile,
                status: resp.status,
                body: resp.body.chars().take(256).collect(),
            });
        }
        let json = parse_json(&resp.body).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::FetchProfile,
            detail,
        })?;
        let raw_id = json.get_str("id").ok_or_else(|| AuthError::InvalidResponse {
            step: AuthStep::FetchProfile,
            detail: "missing 'id'".to_owned(),
        })?;
        let username = json
            .get_str("name")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: "missing 'name'".to_owned(),
            })?
            .to_owned();
        let uuid = normalize_uuid(raw_id)?;
        let skin_url = json.get("skins").and_then(|v| v.as_array()).and_then(|skins| {
            skins
                .iter()
                .find(|s| s.get_str("state") == Some("ACTIVE"))
                .or_else(|| skins.first())
                .and_then(|s| s.get_str("url"))
                .map(str::to_owned)
        });
        Ok(MinecraftProfile {
            username,
            uuid,
            skin_url,
        })
    }

    /// Run Steps 2 -> 5 from a Microsoft OAuth2 token to build a `CachedAuthSession` + `GameSession`.
    pub fn complete_from_microsoft_token(
        &mut self,
        ms_token: &MicrosoftToken,
        now_unix: u64,
    ) -> Result<(CachedAuthSession, GameSession), AuthError> {
        let xbl = self.authenticate_xbox_live(&ms_token.access_token)?;
        let xsts = self.authorize_xsts(&xbl.token)?;
        let mc = self.login_minecraft_services(&xsts, now_unix)?;
        let profile = self.fetch_minecraft_profile(&mc.access_token)?;
        let cached = CachedAuthSession {
            username: profile.username,
            uuid: profile.uuid,
            skin_url: profile.skin_url,
            mc_access_token: mc.access_token,
            mc_expires_at_unix: mc.expires_at_unix,
            ms_refresh_token: ms_token.refresh_token.clone(),
            updated_at_unix: now_unix,
        };
        let session = cached.to_game_session();
        Ok((cached, session))
    }

    /// Refresh an expired `CachedAuthSession` automatically using its `ms_refresh_token`.
    /// Returns the existing session untouched when still valid beyond `leeway_secs`.
    pub fn ensure_fresh_session(
        &mut self,
        cached: &CachedAuthSession,
        now_unix: u64,
        leeway_secs: u64,
    ) -> Result<(CachedAuthSession, GameSession), AuthError> {
        if !cached.is_expired(now_unix, leeway_secs) {
            return Ok((cached.clone(), cached.to_game_session()));
        }
        let refresh = cached
            .ms_refresh_token
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or(AuthError::MissingRefreshToken)?;
        let ms_token = self.refresh_microsoft_token(refresh)?;
        self.complete_from_microsoft_token(&ms_token, now_unix)
    }

    /// Step 6a: List accessible Minecraft Realms.
    pub fn list_realms(&mut self, session: &GameSession) -> Result<Vec<RealmWorld>, AuthError> {
        self.current_step = AuthStep::ResolveRealmAddress;
        realms::list_realms(
            self.transport,
            &self.config.realms_base_url,
            session,
            &self.config.client_version,
        )
    }

    /// Step 6b: Resolve a Realm's `host:port` endpoint (`GET /worlds/{id}/join`).
    pub fn resolve_realm_address(
        &mut self,
        session: &GameSession,
        realm_id: u64,
        realm_name: impl Into<String>,
    ) -> Result<RealmEndpoint, AuthError> {
        self.current_step = AuthStep::ResolveRealmAddress;
        realms::join_realm(
            self.transport,
            &self.config.realms_base_url,
            session,
            realm_id,
            realm_name,
            &self.config.client_version,
        )
    }
}

fn extract_xbl_token_and_uhs(
    json: &JsonValue,
    step: AuthStep,
) -> Result<(String, String), AuthError> {
    let token = json
        .get_str("Token")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AuthError::InvalidResponse {
            step,
            detail: "missing 'Token'".to_owned(),
        })?
        .to_owned();
    let uhs = json
        .get("DisplayClaims")
        .and_then(|v| v.get("xui"))
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get_str("uhs"))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AuthError::InvalidResponse {
            step,
            detail: "missing 'DisplayClaims.xui[0].uhs'".to_owned(),
        })?
        .to_owned();
    Ok((token, uhs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{DefaultHttpTransport, HttpMethod, HttpResponse, ProxyConfig, parse_raw_http_response};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct MockTransport {
        responses: Mutex<VecDeque<HttpResponse>>,
        recorded: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn new(responses: Vec<HttpResponse>) -> Self {
            Self {
                responses: Mutex::new(VecDeque::from(responses)),
                recorded: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<HttpRequest> {
            self.recorded.lock().unwrap().clone()
        }
    }

    impl AuthHttpTransport for MockTransport {
        fn send(&self, req: &HttpRequest) -> Result<HttpResponse, AuthError> {
            self.recorded.lock().unwrap().push(req.clone());
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| AuthError::Transport("no mock response queued".to_owned()))
        }
    }

    fn ok_json(body: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            body: body.to_owned(),
            retry_after_secs: None,
        }
    }

    #[test]
    fn full_six_step_oauth_xbl_xsts_mc_profile_and_realms_chain() {
        let mock = MockTransport::new(vec![
            // 1a. Device code challenge
            ok_json(r#"{"device_code":"dev_123","user_code":"ABCD-EFGH","verification_uri":"https://www.microsoft.com/link","expires_in":900,"interval":5}"#),
            // 1b. Pending poll
            HttpResponse { status: 400, body: r#"{"error":"authorization_pending"}"#.to_owned(), retry_after_secs: None },
            // 1c. Slow down poll
            HttpResponse { status: 400, body: r#"{"error":"slow_down"}"#.to_owned(), retry_after_secs: None },
            // 1d. Authorized token
            ok_json(r#"{"access_token":"ms_tok_1","refresh_token":"ms_ref_1","expires_in":3600}"#),
            // 2. Xbox Live
            ok_json(r#"{"Token":"xbl_tok_1","DisplayClaims":{"xui":[{"uhs":"uhs_999"}]}}"#),
            // 3. XSTS
            ok_json(r#"{"Token":"xsts_tok_1","DisplayClaims":{"xui":[{"uhs":"uhs_999"}]}}"#),
            // 4. Minecraft Services Login
            ok_json(r#"{"access_token":"mc_jwt_1","expires_in":86400}"#),
            // 5. Fetch Profile
            ok_json(r#"{"id":"0123456789abcdef0123456789abcdef","name":"Steve26","skins":[{"state":"INACTIVE","url":"https://textures.example/old.png"},{"state":"ACTIVE","url":"https://textures.example/steve.png"}]}"#),
            // 6a. List Realms
            ok_json(r#"{"servers":[{"id":4242,"name":"Survival Realm","motd":"26.4.1","owner":"Steve26","state":"OPEN","expired":false,"worldType":"NORMAL"}]}"#),
            // 6b. Join Realm (503 cold start then 200 address)
            HttpResponse { status: 503, body: "starting".to_owned(), retry_after_secs: Some(3) },
            ok_json(r#"{"address":"realm-eu-1.minecraft.net:25588"}"#),
        ]);

        let mut client = AuthFlowClient::new(AuthConfig::new("test-client-id"), &mock);
        let challenge = client.start_device_code_flow().unwrap();
        assert_eq!(challenge.user_code, "ABCD-EFGH");
        assert_eq!(client.poll_device_code(&challenge.device_code).unwrap(), DevicePollResult::Pending);
        assert_eq!(client.poll_device_code(&challenge.device_code).unwrap(), DevicePollResult::SlowDown);
        let ms_tok = match client.poll_device_code(&challenge.device_code).unwrap() {
            DevicePollResult::Authorized(t) => t,
            other => panic!("expected authorized, got {other:?}"),
        };

        let (cached, session) = client.complete_from_microsoft_token(&ms_tok, 1_700_000_000).unwrap();
        assert!(session.is_online());
        assert_eq!(session.username, "Steve26");
        assert_eq!(session.uuid, "01234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(cached.skin_url.as_deref(), Some("https://textures.example/steve.png"));
        assert_eq!(cached.mc_expires_at_unix, 1_700_086_400);

        let worlds = client.list_realms(&session).unwrap();
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].id, 4242);

        let mut slept = Vec::new();
        let endpoint = join_realm_with_retry(
            &mock,
            &client.config.realms_base_url,
            &session,
            4242,
            "Survival Realm",
            &client.config.client_version,
            3,
            |s| slept.push(s),
        )
        .unwrap();
        assert_eq!(slept, vec![3]);
        assert_eq!(
            endpoint,
            RealmEndpoint {
                realm_id: 4242,
                name: "Survival Realm".to_owned(),
                host: "realm-eu-1.minecraft.net".to_owned(),
                port: 25588,
            }
        );

        // Verify Realms cookie omits dashes in UUID
        let reqs = mock.requests();
        let realms_req = reqs.iter().find(|r| r.url.ends_with("/worlds")).unwrap();
        assert_eq!(realms_req.method, HttpMethod::Get);
        let cookie = realms_req
            .headers
            .iter()
            .find(|(k, _)| k == "Cookie")
            .map(|(_, v)| v.as_str())
            .unwrap();
        assert_eq!(
            cookie,
            "sid=token:mc_jwt_1:0123456789abcdef0123456789abcdef;user=Steve26;version=26.4.1"
        );
    }

    #[test]
    fn xsts_error_codes_and_realms_tos_and_expired_device_code_are_classified() {
        let mock = MockTransport::new(vec![
            HttpResponse { status: 400, body: r#"{"error":"expired_token"}"#.to_owned(), retry_after_secs: None },
            HttpResponse { status: 401, body: r#"{"XErr":2148916233}"#.to_owned(), retry_after_secs: None },
            HttpResponse { status: 401, body: r#"{"XErr":2148916238}"#.to_owned(), retry_after_secs: None },
            HttpResponse { status: 403, body: r#"{"errorCode":6002,"errorMsg":"User has not accepted TOS"}"#.to_owned(), retry_after_secs: None },
        ]);
        let mut client = AuthFlowClient::new(AuthConfig::new("cid"), &mock);
        assert_eq!(client.poll_device_code("d"), Err(AuthError::DeviceCodeExpired));
        assert!(matches!(
            client.authorize_xsts("xbl"),
            Err(AuthError::XstsRejected { code: 2148916233, kind: XstsErrorKind::NoXboxAccount, .. })
        ));
        assert!(matches!(
            client.authorize_xsts("xbl"),
            Err(AuthError::XstsRejected { code: 2148916238, kind: XstsErrorKind::ChildAccountNeedsFamily, .. })
        ));
        let sess = GameSession {
            username: "Alex".to_owned(),
            uuid: "01234567-89ab-cdef-0123-456789abcdef".to_owned(),
            access_token: Some("tok".to_owned()),
        };
        assert_eq!(
            client.resolve_realm_address(&sess, 1, "My Realm"),
            Err(AuthError::RealmsTosNotAccepted)
        );
    }

    #[test]
    fn cached_session_persists_atomically_and_auto_refreshes_when_expired() {
        let cached = CachedAuthSession {
            username: "Alex".to_owned(),
            uuid: "01234567-89ab-cdef-0123-456789abcdef".to_owned(),
            skin_url: Some("https://textures.example/alex.png".to_owned()),
            mc_access_token: "old_mc_jwt".to_owned(),
            mc_expires_at_unix: 1000,
            ms_refresh_token: Some("ref_1".to_owned()),
            updated_at_unix: 100,
        };
        let path = std::env::temp_dir().join(format!(
            "rc_auth_session_test_{}.json",
            std::process::id()
        ));
        cached.save_to_path(&path).unwrap();
        let loaded = CachedAuthSession::load_from_path(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded, cached);
        assert!(!loaded.is_expired(900, 60));
        assert!(loaded.is_expired(950, 60));

        // Expired session triggers refresh_token -> XBL -> XSTS -> MC -> Profile
        let mock = MockTransport::new(vec![
            ok_json(r#"{"access_token":"ms_new","refresh_token":"ref_2","expires_in":3600}"#),
            ok_json(r#"{"Token":"xbl_new","DisplayClaims":{"xui":[{"uhs":"uhs2"}]}}"#),
            ok_json(r#"{"Token":"xsts_new","DisplayClaims":{"xui":[{"uhs":"uhs2"}]}}"#),
            ok_json(r#"{"access_token":"new_mc_jwt","expires_in":86400}"#),
            ok_json(r#"{"id":"0123456789abcdef0123456789abcdef","name":"Alex","skins":[]}"#),
        ]);
        let mut client = AuthFlowClient::new(AuthConfig::new("cid"), &mock);
        let (refreshed, sess) = client.ensure_fresh_session(&loaded, 1005, 60).unwrap();
        assert_eq!(refreshed.mc_access_token, "new_mc_jwt");
        assert_eq!(refreshed.ms_refresh_token.as_deref(), Some("ref_2"));
        assert_eq!(sess.access_token.as_deref(), Some("new_mc_jwt"));
    }

    #[test]
    fn proxy_config_and_http_parser_handle_connect_tunnel_and_retry_after() {
        let proxy = ProxyConfig {
            https_proxy: Some("http://127.0.0.1:7890".to_owned()),
            http_proxy: Some("http://127.0.0.1:7891".to_owned()),
            no_proxy: Some("localhost,.internal.local".to_owned()),
        };
        assert_eq!(
            proxy.proxy_for_url("https://pc.realms.minecraft.net/worlds"),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(proxy.proxy_for_url("https://api.internal.local/v1"), None);

        let transport = DefaultHttpTransport {
            proxy,
            timeout_secs: 15,
            user_agent: "RustCraft/26.4.1".to_owned(),
        };
        let cfg = transport
            .build_curl_config(&HttpRequest::get("https://pc.realms.minecraft.net/worlds"))
            .unwrap();
        assert!(cfg.contains("proxy = \"http://127.0.0.1:7890\""));

        let raw = "HTTP/1.1 200 Connection established\r\n\r\nHTTP/2 503\r\nRetry-After: 7\r\n\r\nstarting";
        let resp = parse_raw_http_response(raw).unwrap();
        assert_eq!(resp.status, 503);
        assert_eq!(resp.retry_after_secs, Some(7));
        assert_eq!(resp.body, "starting");
    }
}
