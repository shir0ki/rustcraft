//! Decoupled HTTP transport abstraction for Microsoft OAuth, Xbox Live, Minecraft Services,
//! and Realms REST APIs.
//!
//! - Trait `AuthHttpTransport` enables 100% deterministic offline unit tests with mock responses.
//! - `DefaultHttpTransport` uses the system `curl` binary with `--config -` (stdin config) so
//!   sensitive OAuth tokens and Realms cookies never appear in process `argv`, and respects
//!   `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY` environment variables.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::AuthError;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HttpMethod {
    Get,
    Post,
}

impl HttpMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Get,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn post(url: impl Into<String>, content_type: &str, body: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Post,
            url: url.into(),
            headers: vec![("Content-Type".to_owned(), content_type.to_owned())],
            body: Some(body.into()),
        }
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub retry_after_secs: Option<u64>,
}

/// Pluggable HTTP transport for all `rc-auth` network operations.
pub trait AuthHttpTransport: Send + Sync {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, AuthError>;
}

/// Proxy settings resolved from standard `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY` env vars.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProxyConfig {
    pub https_proxy: Option<String>,
    pub http_proxy: Option<String>,
    pub no_proxy: Option<String>,
}

impl ProxyConfig {
    /// Read proxy variables from process environment (`HTTPS_PROXY` / `https_proxy`, etc.).
    pub fn from_env() -> Self {
        let env_non_empty = |upper: &str, lower: &str| {
            std::env::var(upper)
                .or_else(|_| std::env::var(lower))
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        Self {
            https_proxy: env_non_empty("HTTPS_PROXY", "https_proxy"),
            http_proxy: env_non_empty("HTTP_PROXY", "http_proxy"),
            no_proxy: env_non_empty("NO_PROXY", "no_proxy"),
        }
    }

    /// Select the appropriate proxy URL for `target_url`, honoring `NO_PROXY` host suffixes.
    pub fn proxy_for_url(&self, target_url: &str) -> Option<&str> {
        if let Some(host) = extract_url_host(target_url) {
            if let Some(no_proxy) = &self.no_proxy {
                for entry in no_proxy.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let host_part = entry.split(':').next().unwrap_or(entry);
                    let clean = host_part.trim_start_matches('.');
                    if entry == "*"
                        || host.eq_ignore_ascii_case(clean)
                        || (host.len() > clean.len()
                            && host.to_ascii_lowercase().ends_with(&format!(".{}", clean.to_ascii_lowercase())))
                    {
                        return None;
                    }
                }
            }
        }
        if target_url
            .get(..8)
            .map(|p| p.eq_ignore_ascii_case("https://"))
            .unwrap_or(false)
        {
            self.https_proxy.as_deref().or(self.http_proxy.as_deref())
        } else {
            self.http_proxy.as_deref()
        }
    }
}

fn extract_url_host(url: &str) -> Option<&str> {
    let after_scheme = url.split_once("://")?.1;
    let authority = after_scheme.split(&['/', '?', '#'][..]).next()?;
    let host_port = authority.rsplit('@').next()?;
    if let Some(rest) = host_port.strip_prefix('[') {
        rest.split_once(']').map(|(h, _)| h)
    } else {
        Some(host_port.split(':').next().unwrap_or(host_port))
    }
}

/// Default zero-dependency HTTP transport backed by system `curl` (no native OpenSSL build dep).
#[derive(Clone, Debug)]
pub struct DefaultHttpTransport {
    pub proxy: ProxyConfig,
    pub timeout_secs: u64,
    pub user_agent: String,
}

impl Default for DefaultHttpTransport {
    fn default() -> Self {
        Self::from_env()
    }
}

impl DefaultHttpTransport {
    pub fn from_env() -> Self {
        Self {
            proxy: ProxyConfig::from_env(),
            timeout_secs: 20,
            user_agent: "RustCraft/26.4.1".to_owned(),
        }
    }

    /// Build a `curl --config -` script that keeps URL, headers, cookies, and body off argv.
    pub fn build_curl_config(&self, req: &HttpRequest) -> Result<String, AuthError> {
        let mut cfg = String::new();
        cfg.push_str("silent\nshow-error\n");
        cfg.push_str(&format!("max-time = {}\n", self.timeout_secs.max(1)));
        cfg.push_str(&format!("request = {}\n", quote_curl_value(req.method.as_str())?));
        cfg.push_str(&format!("url = {}\n", quote_curl_value(&req.url)?));
        cfg.push_str(&format!(
            "header = {}\n",
            quote_curl_value(&format!("User-Agent: {}", self.user_agent))?
        ));
        if let Some(proxy) = self.proxy.proxy_for_url(&req.url) {
            cfg.push_str(&format!("proxy = {}\n", quote_curl_value(proxy)?));
        }
        for (k, v) in &req.headers {
            cfg.push_str(&format!("header = {}\n", quote_curl_value(&format!("{k}: {v}"))?));
        }
        if let Some(body) = &req.body {
            cfg.push_str(&format!("data-raw = {}\n", quote_curl_value(body)?));
        }
        cfg.push_str("include\n");
        Ok(cfg)
    }
}

fn quote_curl_value(val: &str) -> Result<String, AuthError> {
    if val.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(AuthError::Transport(
            "invalid control character in HTTP header/value".to_owned(),
        ));
    }
    let mut out = String::with_capacity(val.len() + 2);
    out.push('"');
    for ch in val.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// Parse raw HTTP response (`HTTP/1.1 200 OK\r\n...\r\n\r\n<body>`), skipping proxy `200 Connection established` blocks.
pub fn parse_raw_http_response(raw: &str) -> Result<HttpResponse, AuthError> {
    let mut rest = raw;
    loop {
        let Some((header_block, body)) = split_headers_body(rest) else {
            return Err(AuthError::Transport("malformed HTTP response (missing header separator)".to_owned()));
        };
        let status_line = header_block.lines().next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse::<u16>().ok())
            .ok_or_else(|| AuthError::Transport(format!("invalid HTTP status line: {status_line}")))?;

        // Proxy CONNECT tunnel or 100 Continue precedes the real response block.
        if (status == 100 || (status == 200 && status_line.to_ascii_lowercase().contains("connection established")))
            && body.starts_with("HTTP/")
        {
            rest = body;
            continue;
        }

        let mut retry_after_secs = None;
        for line in header_block.lines().skip(1) {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("retry-after") {
                    if let Ok(secs) = value.trim().parse::<u64>() {
                        retry_after_secs = Some(secs);
                    }
                }
            }
        }
        return Ok(HttpResponse {
            status,
            body: body.to_owned(),
            retry_after_secs,
        });
    }
}

fn split_headers_body(raw: &str) -> Option<(&str, &str)> {
    match (raw.find("\r\n\r\n"), raw.find("\n\n")) {
        (Some(a), Some(b)) if a <= b => Some((&raw[..a], &raw[a + 4..])),
        (Some(_), Some(b)) => Some((&raw[..b], &raw[b + 2..])),
        (Some(a), None) => Some((&raw[..a], &raw[a + 4..])),
        (None, Some(b)) => Some((&raw[..b], &raw[b + 2..])),
        (None, None) => None,
    }
}

impl AuthHttpTransport for DefaultHttpTransport {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, AuthError> {
        let cfg = self.build_curl_config(req)?;
        let mut child = Command::new("curl")
            .args(["--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AuthError::Transport(format!("failed to spawn curl: {e}")))?;
        let writer = child.stdin.take().map(|mut stdin| {
            std::thread::spawn(move || stdin.write_all(cfg.as_bytes()))
        });
        let output = child
            .wait_with_output()
            .map_err(|e| AuthError::Transport(format!("curl wait failed: {e}")))?;
        if let Some(handle) = writer {
            let write_res = handle
                .join()
                .map_err(|_| AuthError::Transport("curl stdin writer thread panicked".to_owned()))?;
            if let Err(e) = write_res {
                if output.status.success() {
                    return Err(AuthError::Transport(format!("failed to write curl config: {e}")));
                }
            }
        }
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(AuthError::Transport(format!("HTTP transport failed: {err}")));
        }
        let raw = String::from_utf8(output.stdout)
            .map_err(|_| AuthError::Transport("non-UTF-8 HTTP response".to_owned()))?;
        parse_raw_http_response(&raw)
    }
}

/// Percent-encode a string for `application/x-www-form-urlencoded` bodies.
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Encode key-value pairs as `application/x-www-form-urlencoded`.
pub fn encode_form_pairs(pairs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        out.push_str(&url_encode(k));
        out.push('=');
        out.push_str(&url_encode(v));
    }
    out
}
