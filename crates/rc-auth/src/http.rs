//! Decoupled HTTP transport abstraction for Microsoft OAuth, Xbox Live, Minecraft Services,
//! and Realms REST APIs.
//!
//! - Trait `AuthHttpTransport` enables 100% deterministic offline unit tests with mock responses.
//! - `DefaultHttpTransport` uses pure-Rust `ureq` + `rustls` (no external `curl` binary,
//!   cross-platform including Android, and zero token exposure in process `argv`), while
//!   respecting `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY` and OS system proxy settings.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::time::Duration;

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

/// N51 (v220): User-configured proxy override from `settings.json`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ProxyOverride {
    /// Auto-detect: env vars > Windows Registry > macOS scutil > Direct.
    #[default]
    Auto,
    /// Explicitly bypass all proxies (direct connection).
    Direct,
    /// Explicitly use a manually configured proxy URL (e.g. `http://127.0.0.1:7890`).
    Manual(String),
}

fn normalize_proxy_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    }
}

/// Parse Windows `Internet Settings\ProxyServer` value (`127.0.0.1:7890` or `http=...;https=...`).
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return Some(normalize_proxy_url(trimmed));
    }
    let mut https_val = None;
    let mut http_val = None;
    let mut socks_val = None;
    for part in trimmed.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            let v = v.trim();
            if v.is_empty() {
                continue;
            }
            match k.trim().to_ascii_lowercase().as_str() {
                "https" => https_val = Some(normalize_proxy_url(v)),
                "http" => http_val = Some(normalize_proxy_url(v)),
                "socks" | "socks5" => {
                    socks_val = Some(if v.contains("://") {
                        v.to_owned()
                    } else {
                        format!("socks5h://{v}")
                    });
                }
                _ => {}
            }
        }
    }
    https_val.or(http_val).or(socks_val)
}

/// Parse macOS `scutil --proxy` output for enabled HTTPS/HTTP proxy host & port.
pub fn parse_macos_scutil_proxy(output: &str) -> Option<String> {
    let mut https_enable = false;
    let mut https_host = String::new();
    let mut https_port = String::new();
    let mut http_enable = false;
    let mut http_host = String::new();
    let mut http_port = String::new();

    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "HTTPSEnable" => https_enable = val == "1",
            "HTTPSProxy" => https_host = val.to_owned(),
            "HTTPSPort" => https_port = val.to_owned(),
            "HTTPEnable" => http_enable = val == "1",
            "HTTPProxy" => http_host = val.to_owned(),
            "HTTPPort" => http_port = val.to_owned(),
            _ => {}
        }
    }
    if https_enable && !https_host.is_empty() {
        let port = if https_port.is_empty() {
            "443"
        } else {
            &https_port
        };
        return Some(format!("http://{https_host}:{port}"));
    }
    if http_enable && !http_host.is_empty() {
        let port = if http_port.is_empty() {
            "80"
        } else {
            &http_port
        };
        return Some(format!("http://{http_host}:{port}"));
    }
    None
}

#[cfg(target_os = "windows")]
fn read_windows_registry_proxy() -> Option<String> {
    use std::process::Command;
    const REG_PATH: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enable_out = Command::new("reg")
        .args(["query", REG_PATH, "/v", "ProxyEnable"])
        .output()
        .ok()?;
    let enable_str = String::from_utf8_lossy(&enable_out.stdout);
    if !enable_str
        .lines()
        .any(|l| l.contains("ProxyEnable") && l.contains("0x1"))
    {
        return None;
    }
    let srv_out = Command::new("reg")
        .args(["query", REG_PATH, "/v", "ProxyServer"])
        .output()
        .ok()?;
    let srv_str = String::from_utf8_lossy(&srv_out.stdout);
    for line in srv_str.lines() {
        if let Some(pos) = line.find("REG_SZ") {
            let val = line[pos + "REG_SZ".len()..].trim();
            if let Some(parsed) = parse_windows_proxy_server(val) {
                return Some(parsed);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn read_macos_system_proxy() -> Option<String> {
    use std::process::Command;
    let out = Command::new("scutil").arg("--proxy").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    parse_macos_scutil_proxy(&txt)
}

/// N51 (v220): Cross-platform HTTP proxy auto-detection.
/// Priority: `settings.json` manual override (or Direct) > `HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY` env >
/// Windows Registry `Internet Settings` > macOS `scutil --proxy`.
pub fn detect_system_http_proxy(override_cfg: &ProxyOverride) -> Option<String> {
    match override_cfg {
        ProxyOverride::Direct => return None,
        ProxyOverride::Manual(url) => {
            let t = url.trim();
            return if t.is_empty() {
                None
            } else {
                Some(normalize_proxy_url(t))
            };
        }
        ProxyOverride::Auto => {}
    }

    for var in [
        "RUSTCRAFT_PROXY",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(var) {
            let t = val.trim();
            if !t.is_empty() {
                return Some(normalize_proxy_url(t));
            }
        }
    }

    #[cfg(target_os = "windows")]
    if let Some(p) = read_windows_registry_proxy() {
        return Some(p);
    }

    #[cfg(target_os = "macos")]
    if let Some(p) = read_macos_system_proxy() {
        return Some(p);
    }

    None
}

fn parse_proxy_host_port(proxy_url: &str) -> Option<(String, u16)> {
    let stripped = proxy_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(proxy_url);
    let authority = stripped.split(&['/', '?', '#'][..]).next()?;
    let host_port = authority.rsplit('@').next()?;
    if let Some(rest) = host_port.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(8080);
        Some((host.to_owned(), port))
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        let port = p.parse::<u16>().ok()?;
        Some((h.to_owned(), port))
    } else {
        Some((host_port.to_owned(), 8080))
    }
}

/// N51 (v220): Open an HTTP `CONNECT <target_host>:<target_port> HTTP/1.1` TLS tunnel through a local HTTP proxy.
pub fn open_http_connect_tunnel(
    proxy_url: &str,
    target_host: &str,
    target_port: u16,
    timeout: Duration,
) -> Result<std::net::TcpStream, String> {
    use std::io::Read;
    use std::net::{TcpStream, ToSocketAddrs};

    let (proxy_host, proxy_port) = parse_proxy_host_port(proxy_url)
        .ok_or_else(|| format!("invalid proxy URL: {proxy_url}"))?;
    let addr = (proxy_host.as_str(), proxy_port)
        .to_socket_addrs()
        .map_err(|e| format!("proxy DNS resolve failed: {e}"))?
        .next()
        .ok_or_else(|| format!("no socket address for proxy {proxy_host}:{proxy_port}"))?;

    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("proxy connect failed ({addr}): {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("proxy CONNECT write failed: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("proxy CONNECT flush failed: {e}"))?;

    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while buf.len() < 8192 {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                buf.push(byte[0]);
                if buf.ends_with(b"\r\n\r\n") || buf.ends_with(b"\n\n") {
                    break;
                }
            }
            Err(e) => return Err(format!("proxy CONNECT read failed: {e}")),
        }
    }
    let resp = String::from_utf8_lossy(&buf);
    let status_line = resp.lines().next().unwrap_or("");
    let code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if code == 200 {
        Ok(stream)
    } else {
        Err(format!("proxy CONNECT rejected: {status_line}"))
    }
}

/// Probe whether a local HTTP proxy is reachable via TCP; returns `false` if proxy is down.
pub fn is_http_proxy_reachable(proxy_url: &str, timeout: Duration) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Some((host, port)) = parse_proxy_host_port(proxy_url) else {
        return false;
    };
    let Ok(mut addrs) = (host.as_str(), port).to_socket_addrs() else {
        return false;
    };
    let Some(addr) = addrs.next() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, timeout).is_ok()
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
        Self::from_override(&ProxyOverride::Auto)
    }

    /// N51 (v220): Resolve proxy using full priority chain (`settings.json` > env > Windows/macOS system proxy).
    pub fn from_override(override_cfg: &ProxyOverride) -> Self {
        let env_non_empty = |upper: &str, lower: &str| {
            std::env::var(upper)
                .or_else(|_| std::env::var(lower))
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let detected = detect_system_http_proxy(override_cfg);
        Self {
            https_proxy: detected.clone(),
            http_proxy: detected,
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
                            && host
                                .to_ascii_lowercase()
                                .ends_with(&format!(".{}", clean.to_ascii_lowercase())))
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

fn validate_header_text(val: &str) -> Result<(), AuthError> {
    if val.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(AuthError::Transport(
            "invalid control character in HTTP header/value".to_owned(),
        ));
    }
    Ok(())
}

/// Pure-Rust HTTP transport backed by `ureq` + `rustls` (cross-platform, zero external `curl`).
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
        Self::from_override(&ProxyOverride::Auto)
    }

    pub fn from_override(override_cfg: &ProxyOverride) -> Self {
        Self {
            proxy: ProxyConfig::from_override(override_cfg),
            timeout_secs: 20,
            user_agent: "RustCraft/26.4.1".to_owned(),
        }
    }

    fn build_agent(&self, proxy_url: Option<&str>) -> Result<ureq::Agent, AuthError> {
        let timeout = Duration::from_secs(self.timeout_secs.max(1));
        let mut builder = ureq::AgentBuilder::new()
            .timeout(timeout)
            .timeout_connect(Duration::from_secs(15.min(self.timeout_secs.max(1))))
            .user_agent(&self.user_agent);
        if let Some(p) = proxy_url {
            let proxy = ureq::Proxy::new(p)
                .map_err(|e| AuthError::Transport(format!("invalid proxy '{p}': {e}")))?;
            builder = builder.proxy(proxy);
        }
        Ok(builder.build())
    }

    fn execute_with_agent(
        &self,
        agent: &ureq::Agent,
        req: &HttpRequest,
    ) -> Result<HttpResponse, AuthError> {
        validate_header_text(&req.url)?;
        let mut ureq_req = agent.request(req.method.as_str(), &req.url);
        for (k, v) in &req.headers {
            validate_header_text(k)?;
            validate_header_text(v)?;
            ureq_req = ureq_req.set(k, v);
        }
        let outcome = if let Some(body) = &req.body {
            ureq_req.send_string(body)
        } else {
            ureq_req.call()
        };
        match outcome {
            Ok(resp) => Self::convert_response(resp),
            Err(ureq::Error::Status(_, resp)) => Self::convert_response(resp),
            Err(ureq::Error::Transport(err)) => Err(AuthError::Transport(format!(
                "HTTP transport failed: {err}"
            ))),
        }
    }

    fn convert_response(resp: ureq::Response) -> Result<HttpResponse, AuthError> {
        let status = resp.status();
        let retry_after_secs = resp
            .header("Retry-After")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body = resp
            .into_string()
            .map_err(|e| AuthError::Transport(format!("failed to read HTTP body: {e}")))?;
        Ok(HttpResponse {
            status,
            body,
            retry_after_secs,
        })
    }
}

impl AuthHttpTransport for DefaultHttpTransport {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, AuthError> {
        if let Some(proxy_url) = self.proxy.proxy_for_url(&req.url) {
            if is_http_proxy_reachable(proxy_url, Duration::from_millis(600)) {
                if let Ok(agent) = self.build_agent(Some(proxy_url)) {
                    if let Ok(resp) = self.execute_with_agent(&agent, req) {
                        return Ok(resp);
                    }
                }
            }
            // Proxy unreachable or failed mid-flight -> transparent direct fallback
            let direct = self.build_agent(None)?;
            return self.execute_with_agent(&direct, req);
        }
        let agent = self.build_agent(None)?;
        self.execute_with_agent(&agent, req)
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

/// N52 (v221): Parse `Content-Range: bytes <start>-<end>/<total>` total byte length.
pub fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let slash = header_val.rfind('/')?;
    let total_str = header_val[slash + 1..].trim();
    if total_str == "*" {
        return None;
    }
    total_str.parse::<u64>().ok()
}

/// Pure-Rust streaming download to a `.part` file using `ureq` + `rustls` with HTTP `Range`
/// resume and automatic direct fallback if the configured proxy fails.
pub fn http_download_part_with_resume(
    url: &str,
    part_path: &std::path::Path,
    proxy: Option<&str>,
    timeout_secs: u64,
) -> Result<u64, AuthError> {
    let attempt = |use_proxy: Option<&str>, resume: bool| -> Result<u64, (bool, AuthError)> {
        let timeout = Duration::from_secs(timeout_secs.max(1));
        let mut builder = ureq::AgentBuilder::new()
            .timeout(timeout)
            .timeout_connect(Duration::from_secs(15.min(timeout_secs.max(1))))
            .user_agent("RustCraft/26.4.1");
        if let Some(p) = use_proxy {
            let prx = ureq::Proxy::new(p).map_err(|e| {
                (
                    false,
                    AuthError::Transport(format!("invalid proxy '{p}': {e}")),
                )
            })?;
            builder = builder.proxy(prx);
        }
        let agent = builder.build();

        let existing_len = if resume {
            std::fs::metadata(part_path).map(|m| m.len()).unwrap_or(0)
        } else {
            0
        };
        let mut req = agent.get(url);
        if existing_len > 0 {
            req = req.set("Range", &format!("bytes={existing_len}-"));
        }
        match req.call() {
            Ok(resp) => {
                let status = resp.status();
                let mut reader = resp.into_reader();
                let mut file = if status == 206 && existing_len > 0 {
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(part_path)
                        .map_err(|e| {
                            (false, AuthError::Io(format!("open part file failed: {e}")))
                        })?
                } else {
                    OpenOptions::new()
                        .create(true)
                        .write(true)
                        .truncate(true)
                        .open(part_path)
                        .map_err(|e| {
                            (
                                false,
                                AuthError::Io(format!("create part file failed: {e}")),
                            )
                        })?
                };
                io::copy(&mut reader, &mut file).map_err(|e| {
                    (
                        false,
                        AuthError::Transport(format!("download stream failed: {e}")),
                    )
                })?;
                file.flush()
                    .map_err(|e| (false, AuthError::Io(format!("flush part file failed: {e}"))))?;
                let len = std::fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);
                Ok(len)
            }
            Err(ureq::Error::Status(416, _)) => Err((
                true,
                AuthError::Transport(format!("download range not satisfiable (416) for {url}")),
            )),
            Err(ureq::Error::Status(code, _)) => Err((
                false,
                AuthError::Transport(format!("download failed ({url}): HTTP {code}")),
            )),
            Err(ureq::Error::Transport(e)) => Err((
                false,
                AuthError::Transport(format!("download failed ({url}): {e}")),
            )),
        }
    };

    match attempt(proxy, true) {
        Ok(len) => Ok(len),
        Err((is_416, first_err)) => {
            if is_416 {
                let _ = std::fs::remove_file(part_path);
                if let Ok(len) = attempt(proxy, false) {
                    return Ok(len);
                }
            }
            if proxy.is_some() {
                let _ = std::fs::remove_file(part_path);
                return attempt(None, false).map_err(|(_, e)| e);
            }
            Err(first_err)
        }
    }
}

#[cfg(test)]
mod n51_proxy_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn proxy_override_precedence_and_os_parsers() {
        assert_eq!(detect_system_http_proxy(&ProxyOverride::Direct), None);
        assert_eq!(
            detect_system_http_proxy(&ProxyOverride::Manual("127.0.0.1:7890".to_owned())),
            Some("http://127.0.0.1:7890".to_owned())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:10809;https=127.0.0.1:10810"),
            Some("http://127.0.0.1:10810".to_owned())
        );
        let scutil = "HTTPEnable : 1\nHTTPProxy : 127.0.0.1\nHTTPPort : 7890\nHTTPSEnable : 1\nHTTPSProxy : 127.0.0.1\nHTTPSPort : 7891\n";
        assert_eq!(
            parse_macos_scutil_proxy(scutil),
            Some("http://127.0.0.1:7891".to_owned())
        );
    }

    #[test]
    fn http_connect_tunnel_handshake_succeeds_against_local_stub() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub proxy");
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 512];
            let n = sock.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("CONNECT sessionserver.mojang.com:443 HTTP/1.1"));
            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
        });

        let proxy_url = format!("http://{addr}");
        let stream = open_http_connect_tunnel(
            &proxy_url,
            "sessionserver.mojang.com",
            443,
            Duration::from_secs(2),
        )
        .expect("CONNECT tunnel should succeed");
        drop(stream);
        handle.join().unwrap();
    }

    #[test]
    fn parses_content_range_total_header() {
        assert_eq!(
            parse_content_range_total("bytes 1024-2047/4096"),
            Some(4096)
        );
        assert_eq!(parse_content_range_total("bytes 0-99/*"), None);
    }

    #[test]
    fn ureq_default_transport_handles_ok_and_error_status_with_retry_after() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub http server");
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            // Request 1: POST JSON -> 200 OK
            let (mut s1, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let n = s1.read(&mut buf).unwrap();
            let req_txt = String::from_utf8_lossy(&buf[..n]);
            assert!(req_txt.starts_with("POST /token HTTP/1.1"));
            assert!(req_txt.contains("X-Test-Header: rustcraft"));
            let body1 = r#"{"ok":true}"#;
            let resp1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body1.len(),
                body1
            );
            s1.write_all(resp1.as_bytes()).unwrap();

            // Request 2: GET -> 503 with Retry-After
            let (mut s2, _) = listener.accept().unwrap();
            let mut buf2 = [0u8; 1024];
            let _ = s2.read(&mut buf2).unwrap();
            let body2 = "starting";
            let resp2 = format!(
                "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 7\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body2.len(),
                body2
            );
            s2.write_all(resp2.as_bytes()).unwrap();
        });

        let transport = DefaultHttpTransport {
            proxy: ProxyConfig::default(),
            timeout_secs: 5,
            user_agent: "RustCraft/26.4.1".to_owned(),
        };

        let r1 = transport
            .send(
                &HttpRequest::post(
                    format!("http://{addr}/token"),
                    "application/json",
                    r#"{"hello":"world"}"#,
                )
                .with_header("X-Test-Header", "rustcraft"),
            )
            .expect("POST should succeed");
        assert_eq!(r1.status, 200);
        assert_eq!(r1.body, r#"{"ok":true}"#);
        assert_eq!(r1.retry_after_secs, None);

        let r2 = transport
            .send(&HttpRequest::get(format!("http://{addr}/join")))
            .expect("503 should return HttpResponse without transport error");
        assert_eq!(r2.status, 503);
        assert_eq!(r2.retry_after_secs, Some(7));
        assert_eq!(r2.body, "starting");

        handle.join().unwrap();
    }
}
