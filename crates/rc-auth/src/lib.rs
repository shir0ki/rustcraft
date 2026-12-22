//! Authentication & Realms discovery contracts.
//!
//! Development runs against a local vanilla server (`OfflineSession`).
//! Production Realms access plugs into the exact same `GameSession` type after:
//! Microsoft OAuth -> Xbox Live -> XSTS -> Minecraft Services JWT -> Realms API.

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
