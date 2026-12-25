//! Pure-Rust Mojang online-mode session helper & PlayerInfo `textures` skin extractor.
//!
//! Zero C dependencies:
//! - Loads optional user-supplied Minecraft Java Access Token + Profile UUID from
//!   `RUSTCRAFT_MC_TOKEN` / `RUSTCRAFT_MC_UUID` or `account.json` (never handles passwords).
//! - Formats the exact JSON body required by `https://sessionserver.mojang.com/session/minecraft/join`.
//! - Decodes Base64 `textures` properties from Java `PlayerInfoUpdate (0x40)` to extract
//!   the remote player's Mojang skin PNG URL cleanly without external crates.

use std::path::Path;

/// Mojang player chat signing certificate attached to an online session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MojangChatCert {
    pub private_key_pem: String,
    pub public_key_pem: String,
    pub public_key_signature_v2: String,
    pub expires_at_unix: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MojangSessionConfig {
    pub username: String,
    pub profile_uuid: String,
    pub access_token: String,
    pub chat_cert: Option<MojangChatCert>,
}

impl MojangSessionConfig {
    /// Load optional online-mode session credentials from environment variables
    /// (`RUSTCRAFT_MC_TOKEN`, `RUSTCRAFT_MC_UUID`, optional `RUSTCRAFT_MC_USER`)
    /// or a local `account.json` file next to the client config.
    pub fn load(account_json_path: Option<&Path>) -> Option<Self> {
        if let (Ok(token), Ok(uuid)) = (
            std::env::var("RUSTCRAFT_MC_TOKEN"),
            std::env::var("RUSTCRAFT_MC_UUID"),
        ) {
            let token = token.trim().to_owned();
            let uuid = uuid.trim().replace('-', "");
            if !token.is_empty() && uuid.len() == 32 {
                let username = std::env::var("RUSTCRAFT_MC_USER")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Player".to_owned());
                return Some(Self {
                    username,
                    profile_uuid: uuid,
                    access_token: token,
                    chat_cert: None,
                });
            }
        }
        let path = account_json_path?;
        let raw = std::fs::read_to_string(path).ok()?;
        let token = extract_json_string_field(&raw, "accessToken")?;
        let uuid = extract_json_string_field(&raw, "selectedProfile")
            .or_else(|| extract_json_string_field(&raw, "uuid"))?
            .replace('-', "");
        if token.is_empty() || uuid.len() != 32 {
            return None;
        }
        let username =
            extract_json_string_field(&raw, "username").unwrap_or_else(|| "Player".to_owned());
        Some(Self {
            username,
            profile_uuid: uuid,
            access_token: token,
            chat_cert: None,
        })
    }

    /// Build the exact JSON body for `POST https://sessionserver.mojang.com/session/minecraft/join`.
    pub fn join_request_json(&self, server_hash: &str) -> String {
        format!(
            "{{\"accessToken\":\"{}\",\"selectedProfile\":\"{}\",\"serverId\":\"{}\"}}",
            json_escape(&self.access_token),
            json_escape(&self.profile_uuid),
            json_escape(server_hash)
        )
    }

    /// Submit the Mojang sessionserver join request using system `curl` if available
    /// (keeps `rc-proto` 100% zero-C-dependency without pulling openssl/aws-lc-sys).
    pub fn join_sessionserver(&self, server_hash: &str) -> Result<(), String> {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let body = self.join_request_json(server_hash);
        let mut child = Command::new("curl")
            .args([
                "-sS",
                "-f",
                "--max-time",
                "6",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
                "https://sessionserver.mojang.com/session/minecraft/join",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("sessionserver curl launch failed: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(body.as_bytes())
                .map_err(|e| format!("sessionserver curl stdin write failed: {e}"))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|e| format!("sessionserver curl wait failed: {e}"))?;
        if output.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            Err(format!("sessionserver join rejected: {}", err.trim()))
        }
    }
}

/// Zero-dependency RFC 4648 Base64 decoder (ignores whitespace).
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut vals = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            vals[count] = 0;
            count += 1;
            pad += 1;
        } else {
            let v = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            vals[count] = v;
            count += 1;
        }
        if count == 4 {
            out.push((vals[0] << 2) | (vals[1] >> 4));
            if pad < 2 {
                out.push((vals[1] << 4) | (vals[2] >> 2));
            }
            if pad == 0 {
                out.push((vals[2] << 6) | vals[3]);
            }
            count = 0;
            pad = 0;
        }
    }
    Some(out)
}

/// Decoded Mojang `textures` profile property payload (SSRF-hardened).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PlayerTexturesPayload {
    pub skin_url: Option<String>,
    pub is_slim: bool,
    pub cape_url: Option<String>,
}

/// Strictly validate that a Mojang texture URL only points to `textures.minecraft.net`
/// over `http://` or `https://` without userinfo (`@`) to prevent SSRF attacks.
pub fn is_allowed_mojang_texture_url(url: &str) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    host.eq_ignore_ascii_case("textures.minecraft.net")
}

/// Extract a balanced JSON object slice `{ ... }` starting from the first `{` in `s`.
fn extract_json_object_slice(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (idx, ch) in s[start..].char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else {
            match ch {
                '"' => in_str = true,
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(&s[start..=start + idx]);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Extract `SKIN.url`, `SKIN.metadata.model == "slim"`, and `CAPE.url` from a Base64-encoded
/// Mojang `textures` property value, enforcing the `textures.minecraft.net` host allowlist.
pub fn extract_textures_from_b64(b64_value: &str) -> Option<PlayerTexturesPayload> {
    let bytes = base64_decode(b64_value)?;
    let json = std::str::from_utf8(&bytes).ok()?;
    let mut payload = PlayerTexturesPayload::default();

    if let Some(skin_idx) = json.find("\"SKIN\"") {
        let skin_obj =
            extract_json_object_slice(&json[skin_idx + 6..]).unwrap_or(&json[skin_idx..]);
        if let Some(url) = extract_json_string_field(skin_obj, "url") {
            if is_allowed_mojang_texture_url(&url) {
                payload.skin_url = Some(url);
            }
        }
        if let Some(meta_idx) = skin_obj.find("\"metadata\"") {
            let meta_obj = extract_json_object_slice(&skin_obj[meta_idx + 10..])
                .unwrap_or(&skin_obj[meta_idx..]);
            if let Some(model) = extract_json_string_field(meta_obj, "model") {
                payload.is_slim = model.eq_ignore_ascii_case("slim");
            }
        }
    }

    if let Some(cape_idx) = json.find("\"CAPE\"") {
        let cape_obj =
            extract_json_object_slice(&json[cape_idx + 6..]).unwrap_or(&json[cape_idx..]);
        if let Some(url) = extract_json_string_field(cape_obj, "url") {
            if is_allowed_mojang_texture_url(&url) {
                payload.cape_url = Some(url);
            }
        }
    }

    if payload.skin_url.is_some() || payload.cape_url.is_some() {
        Some(payload)
    } else {
        None
    }
}

/// Extract the `SKIN.url` field from a Base64-encoded Mojang `textures` property value.
pub fn extract_skin_url_from_textures_b64(b64_value: &str) -> Option<String> {
    extract_textures_from_b64(b64_value).and_then(|p| p.skin_url)
}

fn extract_json_string_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in after_colon[1..].chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

/// Interactive Microsoft OAuth2 Device Code prompt shown to the user for official login.
#[derive(Clone, Debug)]
pub struct DeviceCodePrompt {
    pub user_code: String,
    pub verification_uri: String,
    pub device_code: String,
    pub interval_secs: u64,
}

impl MojangSessionConfig {
    /// Persist the acquired Minecraft session token + profile UUID to `account.json`.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let body = format!(
            "{{\n  \"username\": \"{}\",\n  \"selectedProfile\": \"{}\",\n  \"accessToken\": \"{}\"\n}}\n",
            json_escape(&self.username),
            json_escape(&self.profile_uuid),
            json_escape(&self.access_token)
        );
        std::fs::write(path, body).map_err(|e| format!("write account.json failed: {e}"))
    }

    /// Resolve the Microsoft OAuth2 Client ID from runtime `RUSTCRAFT_MS_CLIENT_ID`
    /// or compile-time `option_env!("RUSTCRAFT_MS_CLIENT_ID")`.
    pub fn configured_ms_client_id() -> Result<String, String> {
        std::env::var("RUSTCRAFT_MS_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                option_env!("RUSTCRAFT_MS_CLIENT_ID")
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            })
            .ok_or_else(|| {
                "未配置 Microsoft OAuth Client ID，请设置环境变量 RUSTCRAFT_MS_CLIENT_ID".to_owned()
            })
    }

    /// Start the standard Microsoft OAuth2 Device Code flow (no password ever enters the client).
    /// Requires a configured `client_id` (via `RUSTCRAFT_MS_CLIENT_ID` or passed explicitly).
    pub fn start_device_code_flow(client_id: &str) -> Result<DeviceCodePrompt, String> {
        let client_id = client_id.trim();
        if client_id.is_empty() {
            return Err(
                "未配置 Microsoft OAuth Client ID，请设置环境变量 RUSTCRAFT_MS_CLIENT_ID"
                    .to_owned(),
            );
        }
        let form = format!(
            "client_id={}&scope=XboxLive.signin%20offline_access",
            client_id
        );
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut child = Command::new("curl")
            .args([
                "-sSf",
                "--max-time",
                "10",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/x-www-form-urlencoded",
                "--data-binary",
                "@-",
                "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("devicecode curl failed: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(form.as_bytes())
                .map_err(|e| format!("devicecode curl stdin write failed: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("devicecode curl wait failed: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "devicecode rejected: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let json = String::from_utf8_lossy(&out.stdout);
        let user_code = extract_json_string_field(&json, "user_code")
            .ok_or_else(|| "missing user_code in MS response".to_owned())?;
        let verification_uri = extract_json_string_field(&json, "verification_uri")
            .unwrap_or_else(|| "https://www.microsoft.com/link".to_owned());
        let device_code = extract_json_string_field(&json, "device_code")
            .ok_or_else(|| "missing device_code in MS response".to_owned())?;
        Ok(DeviceCodePrompt {
            user_code,
            verification_uri,
            device_code,
            interval_secs: 5,
        })
    }

    /// Exchange an authorized Microsoft OAuth2 access token through Xbox Live -> XSTS -> Minecraft Services.
    pub fn exchange_ms_token_to_minecraft(ms_access_token: &str) -> Result<Self, String> {
        // 1. Xbox Live User Authenticate
        let xbl_body = format!(
            "{{\"Properties\":{{\"AuthMethod\":\"RPS\",\"SiteName\":\"user.auth.xboxlive.com\",\"RpsTicket\":\"d={}\"}},\"RelyingParty\":\"http://auth.xboxlive.com\",\"TokenType\":\"JWT\"}}",
            json_escape(ms_access_token)
        );
        let xbl_resp = curl_post_json(
            "https://user.auth.xboxlive.com/user/authenticate",
            &xbl_body,
            None,
        )?;
        let xbl_token = extract_json_string_field(&xbl_resp, "Token")
            .ok_or_else(|| "missing Xbox Live Token".to_owned())?;
        let uhs = extract_json_string_field(&xbl_resp, "uhs")
            .ok_or_else(|| "missing Xbox Live uhs".to_owned())?;

        // 2. XSTS Authorize for Minecraft Services
        let xsts_body = format!(
            "{{\"Properties\":{{\"SandboxId\":\"RETAIL\",\"UserTokens\":[\"{}\"]}},\"RelyingParty\":\"rp://api.minecraftservices.com/\",\"TokenType\":\"JWT\"}}",
            json_escape(&xbl_token)
        );
        let xsts_resp = curl_post_json(
            "https://xsts.auth.xboxlive.com/xsts/authorize",
            &xsts_body,
            None,
        )?;
        let xsts_token = extract_json_string_field(&xsts_resp, "Token")
            .ok_or_else(|| "missing XSTS Token".to_owned())?;

        // 3. Minecraft Services login_with_xbox
        let mc_body = format!(
            "{{\"identityToken\":\"XBL3.0 x={};{}\"}}",
            json_escape(&uhs),
            json_escape(&xsts_token)
        );
        let mc_resp = curl_post_json(
            "https://api.minecraftservices.com/authentication/login_with_xbox",
            &mc_body,
            None,
        )?;
        let access_token = extract_json_string_field(&mc_resp, "access_token")
            .ok_or_else(|| "missing Minecraft access_token".to_owned())?;

        // 4. Fetch Java Profile (username + UUID)
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut child = Command::new("curl")
            .args([
                "-sSf",
                "--max-time",
                "10",
                "-H",
                "@-",
                "https://api.minecraftservices.com/minecraft/profile",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("profile curl failed: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let hdr = format!("Authorization: Bearer {access_token}\n");
            stdin
                .write_all(hdr.as_bytes())
                .map_err(|e| format!("profile curl stdin write failed: {e}"))?;
        }
        let prof_out = child
            .wait_with_output()
            .map_err(|e| format!("profile curl wait failed: {e}"))?;
        if !prof_out.status.success() {
            return Err(
                "Minecraft profile fetch failed (account may not own Java Edition)".to_owned(),
            );
        }
        let prof_json = String::from_utf8_lossy(&prof_out.stdout);
        let profile_uuid = extract_json_string_field(&prof_json, "id")
            .ok_or_else(|| "missing profile id".to_owned())?;
        let username =
            extract_json_string_field(&prof_json, "name").unwrap_or_else(|| "Player".to_owned());
        Ok(Self {
            username,
            profile_uuid,
            access_token,
            chat_cert: None,
        })
    }
}

fn curl_config_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn curl_post_json(url: &str, body: &str, bearer: Option<&str>) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut cfg = String::new();
    if let Some(tok) = bearer {
        if tok.contains(['\r', '\n']) {
            return Err("invalid bearer token containing CR/LF".to_owned());
        }
        cfg.push_str(&format!(
            "header = \"Authorization: Bearer {}\"\n",
            curl_config_escape(tok)
        ));
    }
    cfg.push_str(&format!("data-raw = \"{}\"\n", curl_config_escape(body)));

    let mut child = Command::new("curl")
        .args([
            "-sSf",
            "--max-time",
            "10",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json",
            "--config",
            "-",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl {url} failed: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .map_err(|e| format!("curl {url} stdin write failed: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("curl {url} wait failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "HTTP error from {url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_skin_url_extract_correctly() {
        // {"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc123"}}}
        let b64 = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvYWJjMTIzIn19fQ==";
        let url = extract_skin_url_from_textures_b64(b64).expect("skin url");
        assert_eq!(url, "http://textures.minecraft.net/texture/abc123");
    }

    #[test]
    fn join_request_json_formats_cleanly() {
        let cfg = MojangSessionConfig {
            username: "Steve".to_owned(),
            profile_uuid: "0123456789abcdef0123456789abcdef".to_owned(),
            access_token: "tok_xyz".to_owned(),
            chat_cert: None,
        };
        let body = cfg.join_request_json("-7c9d5b0044c1308c9a4d0745c2c5ed0859c62c0");
        assert!(body.contains("\"accessToken\":\"tok_xyz\""));
        assert!(body.contains("\"selectedProfile\":\"0123456789abcdef0123456789abcdef\""));
        assert!(body.contains("\"serverId\":\"-7c9d5b0044c1308c9a4d0745c2c5ed0859c62c0\""));
    }

    #[test]
    fn textures_b64_extracts_slim_cape_and_blocks_ssrf() {
        assert!(is_allowed_mojang_texture_url(
            "https://textures.minecraft.net/texture/abc"
        ));
        assert!(is_allowed_mojang_texture_url(
            "http://textures.minecraft.net/texture/abc"
        ));
        assert!(!is_allowed_mojang_texture_url(
            "https://evil.example.com/texture/abc"
        ));
        assert!(!is_allowed_mojang_texture_url(
            "http://textures.minecraft.net@127.0.0.1/x"
        ));
        assert!(!is_allowed_mojang_texture_url("file:///etc/passwd"));

        use base64::Engine;
        let good_json = r#"{"textures":{"SKIN":{"url":"https://textures.minecraft.net/texture/skin1","metadata":{"model":"slim"}},"CAPE":{"url":"https://textures.minecraft.net/texture/cape1"}}}"#;
        let b64 = base64::engine::general_purpose::STANDARD.encode(good_json);
        let parsed = extract_textures_from_b64(&b64).expect("parsed textures");
        assert_eq!(
            parsed.skin_url.as_deref(),
            Some("https://textures.minecraft.net/texture/skin1")
        );
        assert!(parsed.is_slim);
        assert_eq!(
            parsed.cape_url.as_deref(),
            Some("https://textures.minecraft.net/texture/cape1")
        );

        let evil_json = r#"{"textures":{"SKIN":{"url":"http://127.0.0.1:8080/internal"}}}"#;
        let evil_b64 = base64::engine::general_purpose::STANDARD.encode(evil_json);
        assert!(extract_textures_from_b64(&evil_b64).is_none());
    }
}
