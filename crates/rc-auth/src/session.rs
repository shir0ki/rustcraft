//! Persistent auth session caching with expiry checks, atomic file writes, and refresh helpers.
//!
//! Never hardcodes real credentials or tokens; files written on Unix use `0o600` permissions.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{AuthError, AuthStep, GameSession};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Mojang player chat signing certificate fetched via `POST /player/certificates`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlayerChatCertificate {
    pub private_key_pem: String,
    pub public_key_pem: String,
    #[serde(default)]
    pub public_key_signature_v2: String,
    #[serde(default)]
    pub expires_at_unix: u64,
}

/// Serializable cached Microsoft + Minecraft Services session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CachedAuthSession {
    pub username: String,
    pub uuid: String,
    #[serde(default)]
    pub skin_url: Option<String>,
    pub mc_access_token: String,
    pub mc_expires_at_unix: u64,
    #[serde(default)]
    pub ms_refresh_token: Option<String>,
    #[serde(default)]
    pub updated_at_unix: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_certificate: Option<PlayerChatCertificate>,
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

    /// Returns `true` if the RSA-2048 player chat certificate is missing, expired, or within `leeway_secs` of expiry.
    pub fn is_chat_cert_expired(&self, now_unix: u64, leeway_secs: u64) -> bool {
        match &self.chat_certificate {
            Some(cert) => {
                cert.private_key_pem.is_empty()
                    || cert.public_key_pem.is_empty()
                    || now_unix.saturating_add(leeway_secs) >= cert.expires_at_unix
            }
            None => true,
        }
    }

    /// Convert to the engine-facing `GameSession` contract.
    pub fn to_game_session(&self) -> GameSession {
        GameSession {
            username: self.username.clone(),
            uuid: self.uuid.clone(),
            access_token: Some(self.mc_access_token.clone()),
            chat_certificate: self.chat_certificate.clone(),
        }
    }

    /// Serialize to compact JSON text.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    fn validate_required(self) -> Result<Self, AuthError> {
        if self.username.is_empty() {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: "missing required cached session field 'username'".to_owned(),
            });
        }
        if self.uuid.is_empty() {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: "missing required cached session field 'uuid'".to_owned(),
            });
        }
        if self.mc_access_token.is_empty() {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: "missing required cached session field 'mc_access_token'".to_owned(),
            });
        }
        Ok(self)
    }

    /// Deserialize from JSON text with strict required-field validation.
    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let parsed: Self = serde_json::from_str(text).map_err(|e| AuthError::InvalidResponse {
            step: AuthStep::FetchProfile,
            detail: format!("invalid cached session JSON: {e}"),
        })?;
        parsed.validate_required()
    }

    /// Atomically persist the session JSON to `path` using a unique `create_new` sibling temp file
    /// created with `0o600` permissions on Unix before any credentials are written.
    pub fn save_to_path(&self, path: &Path) -> Result<(), AuthError> {
        let payload = serde_json::to_string(self)
            .map_err(|e| AuthError::Io(format!("serialize session failed: {e}")))?;
        write_atomic_secure(path, "session.json", &payload)
    }

    /// Load a cached session from `path`; quarantines corrupted files to `.corrupted.bak`.
    pub fn load_from_path(path: &Path) -> Result<Self, AuthError> {
        let bytes =
            fs::read(path).map_err(|e| AuthError::Io(format!("read session file failed: {e}")))?;
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) => {
                let reason = format!("invalid UTF-8 in session file: {e}");
                backup_corrupted_session_file(path, &reason);
                return Err(AuthError::InvalidResponse {
                    step: AuthStep::FetchProfile,
                    detail: reason,
                });
            }
        };
        match Self::from_json(&text) {
            Ok(session) => Ok(session),
            Err(err) => {
                backup_corrupted_session_file(path, &err.to_string());
                Err(err)
            }
        }
    }

    /// N59 (v228): Returns `true` when the JWT has `< 30` minutes remaining or is already expired.
    pub fn needs_silent_refresh(&self, now_unix: u64) -> bool {
        self.is_expired(now_unix, 30 * 60)
    }
}

/// N59 (v228): Multi-account persistent store persisted atomically with `0o600` Unix permissions.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountStore {
    #[serde(default)]
    pub active_uuid: Option<String>,
    #[serde(default)]
    pub accounts: Vec<CachedAuthSession>,
}

impl AccountStore {
    pub fn upsert(&mut self, session: CachedAuthSession) {
        let uuid = session.uuid.clone();
        if let Some(existing) = self.accounts.iter_mut().find(|a| a.uuid == uuid) {
            *existing = session;
        } else {
            self.accounts.push(session);
        }
        self.active_uuid = Some(uuid);
    }

    pub fn active_account(&self) -> Option<&CachedAuthSession> {
        if let Some(ref active) = self.active_uuid {
            if let Some(found) = self.accounts.iter().find(|a| &a.uuid == active) {
                return Some(found);
            }
        }
        self.accounts.first()
    }

    pub fn switch_account(&mut self, uuid: &str) -> Option<&CachedAuthSession> {
        if self.accounts.iter().any(|a| a.uuid == uuid) {
            self.active_uuid = Some(uuid.to_owned());
            self.active_account()
        } else {
            None
        }
    }

    pub fn clear_all(&mut self) {
        self.active_uuid = None;
        self.accounts.clear();
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn from_json(text: &str) -> Result<Self, AuthError> {
        let raw: serde_json::Value =
            serde_json::from_str(text).map_err(|e| AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: format!("invalid account store JSON: {e}"),
            })?;
        // Multi-account format
        if let Some(arr) = raw.get("accounts").and_then(|v| v.as_array()) {
            let mut accounts = Vec::with_capacity(arr.len());
            for item in arr {
                if let Ok(acc) = serde_json::from_value::<CachedAuthSession>(item.clone())
                    .map_err(|_| ())
                    .and_then(|a| a.validate_required().map_err(|_| ()))
                {
                    accounts.push(acc);
                }
            }
            let active_uuid = raw
                .get("active_uuid")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            return Ok(Self {
                active_uuid,
                accounts,
            });
        }
        // Backwards compatibility with legacy single-account session file
        let single = serde_json::from_value::<CachedAuthSession>(raw)
            .map_err(|e| AuthError::InvalidResponse {
                step: AuthStep::FetchProfile,
                detail: format!("invalid legacy cached session JSON: {e}"),
            })?
            .validate_required()?;
        let active_uuid = Some(single.uuid.clone());
        Ok(Self {
            active_uuid,
            accounts: vec![single],
        })
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), AuthError> {
        let payload = serde_json::to_string(self)
            .map_err(|e| AuthError::Io(format!("serialize account store failed: {e}")))?;
        write_atomic_secure(path, "accounts.json", &payload)
    }

    /// Load multi-account store from `path`.
    /// F36 (v116): If an existing store file is corrupted (invalid UTF-8 or malformed JSON),
    /// back it up to `<filename>.corrupted.bak` and recover cleanly to `AccountStore::default()`.
    pub fn load_from_path(path: &Path) -> Result<Self, AuthError> {
        let bytes =
            fs::read(path).map_err(|e| AuthError::Io(format!("read account store failed: {e}")))?;
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) => {
                backup_corrupted_session_file(path, &format!("invalid UTF-8: {e}"));
                return Ok(Self::default());
            }
        };
        match Self::from_json(&text) {
            Ok(store) => Ok(store),
            Err(err) => {
                backup_corrupted_session_file(path, &err.to_string());
                Ok(Self::default())
            }
        }
    }

    /// Load existing store or recover to empty default when missing or corrupted.
    pub fn load_or_default(path: &Path) -> Self {
        match Self::load_from_path(path) {
            Ok(store) => store,
            Err(err) => {
                if path.exists() {
                    log::warn!(
                        "[rc-auth] failed to load account store '{}': {err}; starting with empty store",
                        path.display()
                    );
                }
                Self::default()
            }
        }
    }

    pub fn delete_file(path: &Path) -> Result<(), AuthError> {
        if path.exists() {
            fs::remove_file(path)
                .map_err(|e| AuthError::Io(format!("remove account store failed: {e}")))?;
        }
        Ok(())
    }
}

/// F36 (v116): Compute `<filename>.corrupted.bak` sibling backup path for a corrupted session file.
pub fn corrupted_backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("session.json");
    path.with_file_name(format!("{name}.corrupted.bak"))
}

fn backup_corrupted_session_file(path: &Path, reason: &str) -> Option<PathBuf> {
    let backup = corrupted_backup_path(path);
    let moved = match fs::rename(path, &backup) {
        Ok(()) => Ok(()),
        Err(rename_err) => fs::copy(path, &backup)
            .and_then(|_| fs::remove_file(path))
            .map_err(|copy_err| format!("rename={rename_err}; copy_remove={copy_err}")),
    };
    match moved {
        Ok(()) => {
            log::warn!(
                "[rc-auth] corrupted session store '{}' ({reason}); backed up to '{}' and restored default",
                path.display(),
                backup.display()
            );
            Some(backup)
        }
        Err(err) => {
            log::warn!(
                "[rc-auth] corrupted session store '{}' ({reason}); failed to back up to '{}': {err}",
                path.display(),
                backup.display()
            );
            None
        }
    }
}

#[cfg(windows)]
fn move_file_ex_replace(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    unsafe extern "system" {
        fn MoveFileExW(lp_existing: *const u16, lp_new: *const u16, dw_flags: u32) -> i32;
    }
    let src_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: both pointers are valid NUL-terminated UTF-16 buffers for the duration of the call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn atomic_replace_file(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last_err = std::io::Error::other("atomic replace failed");
        for attempt in 0..5u64 {
            match move_file_ex_replace(tmp, dst) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = e;
                    std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
                }
            }
        }
        let _ = fs::remove_file(tmp);
        Err(last_err)
    }
    #[cfg(not(windows))]
    {
        match fs::rename(tmp, dst) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                let _ = fs::remove_file(tmp);
                Err(first_err)
            }
        }
    }
}

fn write_atomic_secure(path: &Path, fallback_name: &str, payload: &str) -> Result<(), AuthError> {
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
        .unwrap_or(fallback_name);
    let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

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
    if let Err(e) = atomic_replace_file(&tmp, path) {
        return Err(AuthError::Io(format!("rename session file failed: {e}")));
    }
    Ok(())
}

#[cfg(test)]
mod n59_account_store_tests {
    use super::*;

    #[test]
    fn multi_account_store_roundtrip_switch_and_silent_refresh_window() {
        let mut store = AccountStore::default();
        let a1 = CachedAuthSession {
            username: "Alice".to_owned(),
            uuid: "00000000-0000-0000-0000-000000000001".to_owned(),
            skin_url: Some("https://textures.minecraft.net/texture/a1".to_owned()),
            mc_access_token: "tok_a1".to_owned(),
            mc_expires_at_unix: 10_000,
            ms_refresh_token: Some("ref_a1".to_owned()),
            updated_at_unix: 9_000,
            chat_certificate: Some(PlayerChatCertificate {
                private_key_pem:
                    "-----BEGIN RSA PRIVATE KEY-----\nA\n-----END RSA PRIVATE KEY-----".to_owned(),
                public_key_pem: "-----BEGIN RSA PUBLIC KEY-----\nB\n-----END RSA PUBLIC KEY-----"
                    .to_owned(),
                public_key_signature_v2: "c2ln".to_owned(),
                expires_at_unix: 10_500,
            }),
        };
        let a2 = CachedAuthSession {
            username: "Bob".to_owned(),
            uuid: "00000000-0000-0000-0000-000000000002".to_owned(),
            skin_url: None,
            mc_access_token: "tok_a2".to_owned(),
            mc_expires_at_unix: 20_000,
            ms_refresh_token: Some("ref_a2".to_owned()),
            updated_at_unix: 9_500,
            chat_certificate: None,
        };
        assert!(a1.needs_silent_refresh(8_500)); // 1500s < 1800s -> triggers silent refresh
        assert!(!a2.needs_silent_refresh(10_000)); // 10000s > 1800s -> still fresh
        assert!(!a1.is_chat_cert_expired(10_000, 300)); // 10300 < 10500
        assert!(a1.is_chat_cert_expired(10_300, 300)); // 10600 >= 10500
        assert!(a2.is_chat_cert_expired(10_000, 0)); // missing cert -> expired

        store.upsert(a1);
        store.upsert(a2);
        assert_eq!(store.accounts.len(), 2);
        assert_eq!(store.active_account().unwrap().username, "Bob");

        store.switch_account("00000000-0000-0000-0000-000000000001");
        assert_eq!(store.active_account().unwrap().username, "Alice");

        let tmp = std::env::temp_dir().join(format!("rc_n59_store_{}.json", std::process::id()));
        store.save_to_path(&tmp).unwrap();
        let loaded = AccountStore::load_from_path(&tmp).unwrap();
        assert_eq!(loaded, store);
        AccountStore::delete_file(&tmp).unwrap();
        assert!(!tmp.exists());
    }
}

#[cfg(test)]
mod f36_session_corrupted_backup_tests {
    use super::*;

    #[test]
    fn corrupted_account_store_backs_up_to_corrupted_bak_and_recovers_default() {
        let dir = std::env::temp_dir().join(format!("rc_f36_auth_store_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store_path = dir.join("accounts.json");

        fs::write(&store_path, "{truncated-json").unwrap();
        let recovered = AccountStore::load_from_path(&store_path).unwrap();
        assert_eq!(recovered, AccountStore::default());
        assert!(!store_path.exists());
        let bak = corrupted_backup_path(&store_path);
        assert!(bak.exists());
        assert_eq!(fs::read_to_string(&bak).unwrap(), "{truncated-json");

        // Single-session file also quarantines invalid UTF-8 to .corrupted.bak
        let sess_path = dir.join("session.json");
        fs::write(&sess_path, [0xFFu8, 0xFE, 0x00]).unwrap();
        assert!(CachedAuthSession::load_from_path(&sess_path).is_err());
        assert!(corrupted_backup_path(&sess_path).exists());
        assert!(!sess_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
