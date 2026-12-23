//! Persistent auth session caching with expiry checks, atomic file writes, and refresh helpers.
//!
//! Never hardcodes real credentials or tokens; files written on Unix use `0o600` permissions.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

use crate::json::{JsonValue, parse_json};
use crate::{AuthError, AuthStep, GameSession};

/// Serializable cached Microsoft + Minecraft Services session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CachedAuthSession {
    pub username: String,
    pub uuid: String,
    pub skin_url: Option<String>,
    pub mc_access_token: String,
    pub mc_expires_at_unix: u64,
    pub ms_refresh_token: Option<String>,
    pub updated_at_unix: u64,
}

impl CachedAuthSession {
    /// Current Unix timestamp in seconds.
    pub fn now_unix_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Returns `true` if the Minecraft Services JWT is expired or within `leeway_secs` of expiry.
    pub fn is_expired(&self, now_unix: u64, leeway_secs: u64) -> bool {
        now_unix.saturating_add(leeway_secs) >= self.mc_expires_at_unix
    }

    /// Convert to the engine-facing `GameSession` contract.
    pub fn to_game_session(&self) -> GameSession {
        GameSession {
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            access_token: Some(self.mc_access_token.clone()),
        }
    }

    /// Serialize to compact JSON text.
    pub fn to_json(&self) -> String {
        let mut map = BTreeMap::new();
        map.insert("username".to_owned(), JsonValue::String(self.username.clone()));
        map.insert("uuid".to_owned(), JsonValue::String(self.uuid.clone()));
        map.insert(
            "skin_url".to_owned(),
            match &self.skin_url {
                Some(u) => JsonValue::String(u.clone()),
                None => JsonValue::Null,
            },
        );
        map.insert(
            "mc_access_token".to_owned(),
            JsonValue::String(self.mc_access_token.clone()),
        );
        map.insert(
            "mc_expires_at_unix".to_owned(),
            JsonValue::U64(self.mc_expires_at_unix),
        );
        map.insert(
            "ms_refresh_token".to_owned(),
            match &self.ms_refresh_token {
                Some(r) => JsonValue::String(r.clone()),
                None => JsonValue::Null,
            },
        );
        map.insert(
            "updated_at_unix".to_owned(),
            JsonValue::U64(self.updated_at_unix),
        );
        JsonValue::Object(map).to_json_string()
    }

    /// Deserialize from JSON text with strict required-field validation.
    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let val = parse_json(text).map_err(|detail| AuthError::InvalidResponse {
            step: AuthStep::FetchProfile,
            detail: format!("invalid cached session JSON: {detail}"),
        })?;
        let req_str = |k: &str| {
            val.get_str(k)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| AuthError::InvalidResponse {
                    step: AuthStep::FetchProfile,
                    detail: format!("missing required cached session field '{k}'"),
                })
        };
        let mc_expires_at_unix =
            val.get_u64("mc_expires_at_unix")
                .ok_or_else(|| AuthError::InvalidResponse {
                    step: AuthStep::FetchProfile,
                    detail: "missing 'mc_expires_at_unix'".to_owned(),
                })?;
        Ok(Self {
            username: req_str("username")?,
            uuid: req_str("uuid")?,
            skin_url: val.get_str("skin_url").map(str::to_owned),
            mc_access_token: req_str("mc_access_token")?,
            mc_expires_at_unix,
            ms_refresh_token: val.get_str("ms_refresh_token").map(str::to_owned),
            updated_at_unix: val.get_u64("updated_at_unix").unwrap_or(0),
        })
    }

    /// Atomically persist the session JSON to `path` using a unique `create_new` sibling temp file
    /// created with `0o600` permissions on Unix before any credentials are written.
    pub fn save_to_path(&self, path: &Path) -> Result<(), AuthError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| AuthError::Io(format!("create_dir_all failed: {e}")))?;
            }
        }
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("session.json");
        let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
        let payload = self.to_json();

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let write_res = (|| -> std::io::Result<()> {
            let mut file = opts.open(&tmp)?;
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp);
            return Err(AuthError::Io(format!("write temp session failed: {e}")));
        }
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(AuthError::Io(format!("rename session file failed: {e}")));
        }
        Ok(())
    }

    /// Load a cached session from `path`.
    pub fn load_from_path(path: &Path) -> Result<Self, AuthError> {
        let text = fs::read_to_string(path)
            .map_err(|e| AuthError::Io(format!("read session file failed: {e}")))?;
        Self::from_json(&text)
    }
}
