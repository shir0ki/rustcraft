//! Official Minecraft Java Realms REST API client (`/worlds` and `/worlds/{id}/join`).

use serde::Deserialize;

use crate::http::{AuthHttpTransport, HttpRequest};
use crate::{AuthError, AuthStep, GameSession, RealmEndpoint};

pub const DEFAULT_REALMS_BASE_URL: &str = "https://pc.realms.minecraft.net";
pub const DEFAULT_CLIENT_VERSION: &str = "26.4.1";

/// Summary of a Minecraft Realm returned by `GET /worlds`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RealmWorld {
    pub id: u64,
    pub name: String,
    pub motd: String,
    pub owner: String,
    pub state: String,
    pub expired: bool,
    pub world_type: String,
    pub minigame_name: Option<String>,
}

#[derive(Deserialize)]
struct RealmsErrorPayload {
    #[serde(rename = "errorCode")]
    error_code: Option<u64>,
}

#[derive(Deserialize)]
struct RealmsWorldsResponse {
    servers: Vec<RealmServerWire>,
}

#[derive(Deserialize)]
struct RealmServerWire {
    id: Option<u64>,
    name: Option<String>,
    motd: Option<String>,
    owner: Option<String>,
    state: Option<String>,
    expired: Option<bool>,
    #[serde(rename = "worldType")]
    world_type: Option<String>,
    #[serde(rename = "minigameName")]
    minigame_name: Option<String>,
}

#[derive(Deserialize)]
struct RealmJoinResponse {
    address: Option<String>,
}

/// Build the official Java Realms `Cookie` header (`sid=token:<token>:<uuid_nodashes>;user=<name>;version=<ver>`).
pub fn build_realms_cookie(
    session: &GameSession,
    client_version: &str,
) -> Result<String, AuthError> {
    let token = session
        .access_token
        .as_deref()
        .filter(|t| !t.is_empty())
        .ok_or(AuthError::OfflineSessionUnsupported)?;
    let has_cookie_ctrl = |s: &str| s.bytes().any(|b| b == b';' || b < 0x20 || b == 0x7f);
    if has_cookie_ctrl(token)
        || has_cookie_ctrl(&session.username)
        || has_cookie_ctrl(client_version)
    {
        return Err(AuthError::InvalidResponse {
            step: AuthStep::ResolveRealmAddress,
            detail: "illegal character in Realms cookie field".to_owned(),
        });
    }
    let uuid_compact: String = session.uuid.chars().filter(|c| *c != '-').collect();
    if uuid_compact.len() != 32 || !uuid_compact.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AuthError::InvalidResponse {
            step: AuthStep::ResolveRealmAddress,
            detail: "session UUID must be 32 hex chars".to_owned(),
        });
    }
    Ok(format!(
        "sid=token:{token}:{uuid_compact};user={};version={client_version}",
        session.username
    ))
}

/// Parse `"host:port"`, `"[::1]:25565"`, or `"host"` (default port `25565`) from Realms join response.
pub fn parse_host_port(address: &str) -> Result<(String, u16), AuthError> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(AuthError::InvalidResponse {
            step: AuthStep::ResolveRealmAddress,
            detail: "empty realm address".to_owned(),
        });
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let Some((host, after)) = rest.split_once(']') else {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::ResolveRealmAddress,
                detail: format!("malformed IPv6 realm address '{trimmed}'"),
            });
        };
        if host.is_empty() {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::ResolveRealmAddress,
                detail: "empty IPv6 host".to_owned(),
            });
        }
        let port = if let Some(port_str) = after.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| AuthError::InvalidResponse {
                    step: AuthStep::ResolveRealmAddress,
                    detail: format!("invalid port in '{trimmed}'"),
                })?
        } else if after.is_empty() {
            25565
        } else {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::ResolveRealmAddress,
                detail: format!("unexpected suffix after IPv6 host in '{trimmed}'"),
            });
        };
        if port == 0 {
            return Err(AuthError::InvalidResponse {
                step: AuthStep::ResolveRealmAddress,
                detail: "realm port cannot be 0".to_owned(),
            });
        }
        return Ok((host.to_owned(), port));
    }

    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        if !host.contains(':') {
            let port = port_str
                .parse::<u16>()
                .map_err(|_| AuthError::InvalidResponse {
                    step: AuthStep::ResolveRealmAddress,
                    detail: format!("invalid port in '{trimmed}'"),
                })?;
            if host.is_empty() || port == 0 {
                return Err(AuthError::InvalidResponse {
                    step: AuthStep::ResolveRealmAddress,
                    detail: format!("invalid host/port in '{trimmed}'"),
                });
            }
            return Ok((host.to_owned(), port));
        }
    }
    Ok((trimmed.to_owned(), 25565))
}

fn map_realms_http_error(status: u16, body: &str, retry_after_secs: Option<u64>) -> AuthError {
    if status == 503 {
        return AuthError::RealmRetryable {
            retry_after_secs: retry_after_secs.unwrap_or(5).max(1),
            message: if body.trim().is_empty() {
                "Realm server is starting up; retry shortly".to_owned()
            } else {
                body.trim().chars().take(256).collect()
            },
        };
    }
    if status == 401 {
        return AuthError::Unauthorized {
            step: AuthStep::ResolveRealmAddress,
            detail: "Realms rejected session token (expired or invalid)".to_owned(),
        };
    }
    if status == 403 {
        let lower = body.to_ascii_lowercase();
        let code_6002 = serde_json::from_str::<RealmsErrorPayload>(body)
            .ok()
            .and_then(|v| v.error_code)
            == Some(6002);
        if code_6002 || lower.contains("tos") || lower.contains("terms of service") {
            return AuthError::RealmsTosNotAccepted;
        }
    }
    AuthError::HttpStatus {
        step: AuthStep::ResolveRealmAddress,
        status,
        body: body.chars().take(256).collect(),
    }
}

/// Fetch the player's accessible Realms via `GET /worlds`.
pub fn list_realms(
    transport: &dyn AuthHttpTransport,
    base_url: &str,
    session: &GameSession,
    client_version: &str,
) -> Result<Vec<RealmWorld>, AuthError> {
    let cookie = build_realms_cookie(session, client_version)?;
    let url = format!("{}/worlds", base_url.trim_end_matches('/'));
    let req = HttpRequest::get(url)
        .with_header("Cookie", cookie)
        .with_header("Accept", "application/json");
    let resp = transport.send(&req)?;
    if resp.status != 200 {
        return Err(map_realms_http_error(
            resp.status,
            &resp.body,
            resp.retry_after_secs,
        ));
    }
    let parsed: RealmsWorldsResponse =
        serde_json::from_str(&resp.body).map_err(|e| AuthError::InvalidResponse {
            step: AuthStep::ResolveRealmAddress,
            detail: format!("invalid Realms /worlds payload: {e}"),
        })?;
    let mut out = Vec::with_capacity(parsed.servers.len());
    for item in parsed.servers {
        let Some(id) = item.id else {
            continue;
        };
        out.push(RealmWorld {
            id,
            name: item.name.unwrap_or_else(|| "Unnamed Realm".to_owned()),
            motd: item.motd.unwrap_or_default(),
            owner: item.owner.unwrap_or_default(),
            state: item.state.unwrap_or_else(|| "CLOSED".to_owned()),
            expired: item.expired.unwrap_or(false),
            world_type: item.world_type.unwrap_or_else(|| "NORMAL".to_owned()),
            minigame_name: item.minigame_name,
        });
    }
    Ok(out)
}

/// Resolve a Realm's live server address via `GET /worlds/{id}/join`.
pub fn join_realm(
    transport: &dyn AuthHttpTransport,
    base_url: &str,
    session: &GameSession,
    realm_id: u64,
    realm_name: impl Into<String>,
    client_version: &str,
) -> Result<RealmEndpoint, AuthError> {
    let cookie = build_realms_cookie(session, client_version)?;
    let url = format!("{}/worlds/{realm_id}/join", base_url.trim_end_matches('/'));
    let req = HttpRequest::get(url)
        .with_header("Cookie", cookie)
        .with_header("Accept", "application/json");
    let resp = transport.send(&req)?;
    if resp.status != 200 {
        return Err(map_realms_http_error(
            resp.status,
            &resp.body,
            resp.retry_after_secs,
        ));
    }
    let parsed: RealmJoinResponse =
        serde_json::from_str(&resp.body).map_err(|e| AuthError::InvalidResponse {
            step: AuthStep::ResolveRealmAddress,
            detail: format!("invalid Realms /join payload: {e}"),
        })?;
    let addr = parsed.address.ok_or_else(|| AuthError::InvalidResponse {
        step: AuthStep::ResolveRealmAddress,
        detail: "missing 'address' in Realms /join response".to_owned(),
    })?;
    let (host, port) = parse_host_port(&addr)?;
    Ok(RealmEndpoint {
        realm_id,
        name: realm_name.into(),
        host,
        port,
    })
}

/// Join a Realm with automatic retry on `503 Service Unavailable` (cold-starting Realm).
/// `sleep_fn` is injected so tests run instantaneously without real sleeps.
#[allow(clippy::too_many_arguments)]
pub fn join_realm_with_retry<S>(
    transport: &dyn AuthHttpTransport,
    base_url: &str,
    session: &GameSession,
    realm_id: u64,
    realm_name: impl Into<String>,
    client_version: &str,
    max_attempts: usize,
    mut sleep_fn: S,
) -> Result<RealmEndpoint, AuthError>
where
    S: FnMut(u64),
{
    let name = realm_name.into();
    let attempts = max_attempts.max(1);
    let mut last_err = None;
    for attempt in 0..attempts {
        match join_realm(
            transport,
            base_url,
            session,
            realm_id,
            name.clone(),
            client_version,
        ) {
            Ok(ep) => return Ok(ep),
            Err(AuthError::RealmRetryable {
                retry_after_secs,
                message,
            }) => {
                if attempt + 1 < attempts {
                    sleep_fn(retry_after_secs);
                    last_err = Some(AuthError::RealmRetryable {
                        retry_after_secs,
                        message,
                    });
                } else {
                    return Err(AuthError::RealmRetryable {
                        retry_after_secs,
                        message,
                    });
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(last_err.unwrap_or(AuthError::RealmRetryable {
        retry_after_secs: 5,
        message: "Realm join retries exhausted".to_owned(),
    }))
}
