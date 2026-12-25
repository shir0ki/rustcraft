//! Log and crash report path/secret redaction helpers.

/// N49/N50 (v218/v219): Redact user home directories (`C:\Users\<name>`, `/Users/<name>`,
/// `/home/<name>`, and active `HOME`/`USERPROFILE` env vars) to `<USER_HOME>` in logs & crash reports.
pub fn sanitize_log_path_with_homes(input: &str, extra_homes: &[&str]) -> String {
    let mut out = input.to_owned();
    for home in extra_homes {
        let h = home.trim_end_matches(&['/', '\\'][..]);
        if h.len() >= 3 {
            out = out.replace(h, "<USER_HOME>");
            let swapped = h.replace('\\', "/");
            if swapped != h {
                out = out.replace(&swapped, "<USER_HOME>");
            }
        }
    }

    // Generic pattern redaction for Windows `X:\Users\<name>` and `X:/Users/<name>`
    out = redact_user_segment(&out, ":\\Users\\", '\\');
    out = redact_user_segment(&out, ":/Users/", '/');
    // Generic pattern redaction for macOS `/Users/<name>` and Linux `/home/<name>`
    out = redact_posix_user_segment(&out, "/Users/");
    out = redact_posix_user_segment(&out, "/home/");
    out
}

fn redact_user_segment(input: &str, marker: &str, sep: char) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(marker) {
        if pos >= 1 && rest.as_bytes()[pos - 1].is_ascii_alphabetic() {
            result.push_str(&rest[..pos - 1]);
            result.push_str("<USER_HOME>");
            let after_marker = &rest[pos + marker.len()..];
            let user_end = after_marker
                .find(|c: char| {
                    c == sep
                        || c == '/'
                        || c == '\\'
                        || c.is_whitespace()
                        || matches!(c, '"' | '\'' | ')' | ']' | ',' | ';')
                })
                .unwrap_or(after_marker.len());
            rest = &after_marker[user_end..];
        } else {
            result.push_str(&rest[..pos + marker.len()]);
            rest = &rest[pos + marker.len()..];
        }
    }
    result.push_str(rest);
    result
}

fn redact_posix_user_segment(input: &str, marker: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(marker) {
        let valid_boundary = pos == 0 || !rest.as_bytes()[pos - 1].is_ascii_alphanumeric();
        if valid_boundary {
            result.push_str(&rest[..pos]);
            result.push_str("<USER_HOME>");
            let after_marker = &rest[pos + marker.len()..];
            let user_end = after_marker
                .find(|c: char| {
                    c == '/' || c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | ',' | ';')
                })
                .unwrap_or(after_marker.len());
            rest = &after_marker[user_end..];
        } else {
            result.push_str(&rest[..pos + marker.len()]);
            rest = &rest[pos + marker.len()..];
        }
    }
    result.push_str(rest);
    result
}

pub fn sanitize_log_path(input: &str) -> String {
    let mut owned = Vec::new();
    for var in ["HOME", "USERPROFILE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                owned.push(v);
            }
        }
    }
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    sanitize_log_path_with_homes(input, &refs)
}

/// F45 (v125): Redact home paths, PEM private keys, Bearer/XBL3.0 tokens, JWTs, and secret key-value fields.
pub fn sanitize_sensitive_text(input: &str) -> String {
    let mut out = sanitize_log_path(input);
    out = redact_pem_private_keys(&out);
    out = redact_auth_headers(&out);
    out = redact_jwt_tokens(&out);
    out = redact_named_secret_fields(&out);
    out
}

fn redact_pem_private_keys(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("-----BEGIN ") {
        let after_begin = &rest[start..];
        let header_end = after_begin
            .find("-----")
            .and_then(|_| after_begin[11..].find("-----").map(|i| 11 + i + 5));
        let is_private_key = header_end
            .map(|he| after_begin[..he].contains("PRIVATE KEY"))
            .unwrap_or(false);
        if !is_private_key {
            result.push_str(&rest[..start + 11]);
            rest = &rest[start + 11..];
            continue;
        }
        result.push_str(&rest[..start]);
        result.push_str("[REDACTED_PRIVATE_KEY]");
        if let Some(end_marker) = after_begin.find("-----END ") {
            let tail = &after_begin[end_marker + 9..];
            if let Some(close) = tail.find("-----") {
                rest = &tail[close + 5..];
            } else {
                rest = "";
            }
        } else {
            // Truncated PEM block: redact through the end of the buffer.
            rest = "";
        }
    }
    result.push_str(rest);
    result
}

fn redact_auth_headers(input: &str) -> String {
    let mut out = redact_prefixed_token(input, "Bearer ", "Bearer [REDACTED_TOKEN]");
    out = redact_prefixed_token(&out, "bearer ", "Bearer [REDACTED_TOKEN]");
    out = redact_prefixed_token(&out, "XBL3.0 ", "XBL3.0 [REDACTED_TOKEN]");
    out
}

fn redact_prefixed_token(input: &str, prefix: &str, replacement: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(prefix) {
        result.push_str(&rest[..pos]);
        result.push_str(replacement);
        let after = &rest[pos + prefix.len()..];
        let tok_end = after
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']' | '}'))
            .unwrap_or(after.len());
        rest = &after[tok_end..];
    }
    result.push_str(rest);
    result
}

fn is_b64url_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=')
}

fn redact_jwt_tokens(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("eyJ") {
        let valid_boundary = pos == 0
            || !(rest.as_bytes()[pos - 1].is_ascii_alphanumeric()
                || matches!(rest.as_bytes()[pos - 1], b'-' | b'_'));
        if !valid_boundary {
            result.push_str(&rest[..pos + 3]);
            rest = &rest[pos + 3..];
            continue;
        }
        let cand = &rest[pos..];
        let mut seg_lens = [0usize; 3];
        let mut seg_idx = 0usize;
        let mut end = 0usize;
        for (i, b) in cand.bytes().enumerate() {
            if b == b'.' && seg_idx < 2 {
                seg_idx += 1;
                end = i + 1;
            } else if is_b64url_byte(b) {
                seg_lens[seg_idx] += 1;
                end = i + 1;
            } else {
                break;
            }
        }
        if seg_idx == 2 && seg_lens[0] >= 8 && seg_lens[1] >= 8 && seg_lens[2] >= 8 {
            result.push_str(&rest[..pos]);
            result.push_str("[REDACTED_JWT]");
            rest = &cand[end..];
        } else {
            result.push_str(&rest[..pos + 3]);
            rest = &rest[pos + 3..];
        }
    }
    result.push_str(rest);
    result
}

fn redact_named_secret_fields(input: &str) -> String {
    const SECRET_KEYS: &[&str] = &[
        "minecraft_access_token",
        "access_token",
        "refresh_token",
        "xbl_token",
        "xsts_token",
        "session_token",
        "private_key_pem",
        "private_key",
        "client_secret",
        "shared_secret",
        "password",
    ];
    let mut current = input.to_owned();
    for key in SECRET_KEYS {
        current = redact_single_secret_key(&current, key);
    }
    current
}

fn redact_single_secret_key(input: &str, key: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(key) {
        let start = cursor + rel;
        let before_ok = start == 0 || {
            let b = input.as_bytes()[start - 1];
            !b.is_ascii_alphanumeric() && b != b'_'
        };
        let key_end = start + key.len();
        if !before_ok {
            result.push_str(&input[cursor..key_end]);
            cursor = key_end;
            continue;
        }
        let mut p = key_end;
        let bytes = input.as_bytes();
        // Optional closing quote around JSON key
        if p < bytes.len() && (bytes[p] == b'"' || bytes[p] == b'\'') {
            p += 1;
        }
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        if p >= bytes.len() || (bytes[p] != b':' && bytes[p] != b'=') {
            result.push_str(&input[cursor..key_end]);
            cursor = key_end;
            continue;
        }
        p += 1; // consume ':' or '='
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        if p >= bytes.len() {
            result.push_str(&input[cursor..p]);
            cursor = p;
            break;
        }
        if bytes[p] == b'"' || bytes[p] == b'\'' {
            let quote = bytes[p];
            result.push_str(&input[cursor..=p]);
            result.push_str("[REDACTED]");
            p += 1;
            while p < bytes.len() {
                if bytes[p] == b'\\' && p + 1 < bytes.len() {
                    p += 2;
                    continue;
                }
                if bytes[p] == quote {
                    result.push(quote as char);
                    p += 1;
                    break;
                }
                p += 1;
            }
            cursor = p;
        } else {
            result.push_str(&input[cursor..p]);
            result.push_str("[REDACTED]");
            while p < bytes.len()
                && !bytes[p].is_ascii_whitespace()
                && !matches!(bytes[p], b',' | b';' | b')' | b']' | b'}' | b'&')
            {
                p += 1;
            }
            cursor = p;
        }
    }
    result.push_str(&input[cursor..]);
    result
}
