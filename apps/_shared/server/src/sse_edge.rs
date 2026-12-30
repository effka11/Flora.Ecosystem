//! Browser-facing SSE edge (`next_architecture.md` §9.2, W7a3 SSE row).
//!
//! The shell is the only browser-facing SSE edge. One `GET /api/events` request
//! authenticates either by the `__Host-` session cookie (same-origin shell pages)
//! or by a bridge token presented by the messaging origin (CORS, no credentials),
//! then streams the session's events from [`crate::sse::SseHub`]:
//!
//! - `Last-Event-ID` is the cursor; a cursor inside the replay window receives
//!   the missed frames, anything else receives one `resync` frame and the client
//!   refetches through the ordinary data plane;
//! - live frames are fanned out per session; one shell session has one upstream
//!   subscription to `flora-api`, so two tabs do not duplicate signals;
//! - a stream recycles after at most [`SSE_STREAM_LIFETIME_SECONDS`] (and never
//!   past the access-token expiry), which re-verifies the session and lets the
//!   profile refresh a token that would otherwise expire under a live stream;
//! - per-user and per-IP connection caps come from the hub
//!   (`budgets.md`: ≤ 4 / ≤ 32); the connect rate has its own fixed window.
//!
//! Fail closed: a foreign origin is `403`, a missing/expired/foreign bridge token
//! or a dead session is `401`, a capped connection or connect rate is `429`, and
//! a malformed `Last-Event-ID` is `400`.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::Duration;

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;

use crate::bridge_gate::{bearer_token, messaging_origin_of};
use crate::bridge_token::verify_bridge_token;
use crate::cookies::read_cookie;
use crate::epoch_check::ShellState;
use crate::service_jwt::unix_now;
use crate::shell_contract::SseEnvelope;
use crate::sse::{SSE_RESYNC_EVENT, SseSubscription};

/// Browser-facing SSE route.
pub const SSE_EVENTS_PATH: &str = "/api/events";

/// Longest one browser stream lives before the client reconnects, seconds.
///
/// The bridge-token TTL is 300 s (`origin_bridge.md` §2); recycling here keeps
/// every stream inside one token lifetime and re-runs the session check.
pub const SSE_STREAM_LIFETIME_SECONDS: u64 = 300;

/// Shortest recycled stream / heartbeat window, seconds.
pub const SSE_STREAM_MIN_LIFETIME_SECONDS: u64 = 10;

/// Keep-alive comment interval, seconds (`architecture.md` §4.6).
pub const SSE_KEEPALIVE_SECONDS: u64 = 25;

/// Request headers the messaging origin may send on the SSE route.
pub const SSE_ALLOW_HEADERS: &str = "accept, authorization, last-event-id";

/// Methods the SSE route accepts.
pub const SSE_ALLOW_METHODS: &str = "GET";

/// `OPTIONS /api/events`: messaging-origin preflight; same-origin pages need none.
pub async fn preflight(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Some(origin) = messaging_origin_of(&state, &headers) else {
        return error_response(StatusCode::FORBIDDEN, "sse origin is not allowed", None);
    };
    if headers
        .get(header::ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|method| !method.eq_ignore_ascii_case(Method::GET.as_str()))
    {
        return error_response(
            StatusCode::FORBIDDEN,
            "sse preflight method is not allowed",
            Some(&origin),
        );
    }
    if let Some(requested) = headers
        .get(header::ACCESS_CONTROL_REQUEST_HEADERS)
        .and_then(|value| value.to_str().ok())
    {
        for name in requested
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if !SSE_ALLOW_HEADERS
                .split(',')
                .any(|allowed| allowed.trim().eq_ignore_ascii_case(name))
            {
                return error_response(
                    StatusCode::FORBIDDEN,
                    "sse preflight header is not allowed",
                    Some(&origin),
                );
            }
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    apply_cors(&mut response, &origin);
    response.headers_mut().insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static(crate::bridge_gate::BRIDGE_PREFLIGHT_MAX_AGE_SECONDS),
    );
    response
}

/// `GET /api/events`: replay + live session events as an SSE stream.
pub async fn events(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    // Resolve the cheap origin/CORS verdict and the per-IP connect budget before
    // touching the bridge-token replay store or any session state.
    let ip = crate::headers::client_ip(&headers, addr.ip());
    let early_cors_origin = match headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        None => None,
        Some(origin) => {
            if let Some(allowed) = messaging_origin_of(&state, &headers) {
                Some(allowed)
            } else if state.policy.is_same_origin(origin) {
                None
            } else {
                return error_response(StatusCode::FORBIDDEN, "sse origin is not allowed", None);
            }
        }
    };
    if !state.sse_rate.allow(ip) {
        return with_retry_after(error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "sse connect rate limit",
            early_cors_origin.as_deref(),
        ));
    }
    let (session_id, cors_origin) = match subject_of(&state, &headers).await {
        Ok(subject) => subject,
        Err(response) => return *response,
    };
    let Some(tokens) = state.sessions.tokens(&session_id) else {
        return error_response(
            StatusCode::UNAUTHORIZED,
            "session is not active",
            cors_origin.as_deref(),
        );
    };
    let last_event_id = match parse_last_event_id(&headers) {
        Ok(value) => value,
        Err(()) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "last event id is not a cursor",
                cors_origin.as_deref(),
            );
        }
    };
    let Some(supervisor) = &state.sse else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "sse edge is not configured",
            cors_origin.as_deref(),
        );
    };
    let hub = supervisor.hub();
    let guard = match hub.try_open_connection(&session_id, &ip.to_string()) {
        Ok(guard) => guard,
        Err(crate::sse::SseError::ConnectionLimit { .. }) => {
            return with_retry_after(error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "sse connection limit",
                cors_origin.as_deref(),
            ));
        }
        Err(_) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "sse connection could not be opened",
                cors_origin.as_deref(),
            );
        }
    };
    let attachment = supervisor.attach(&session_id);
    let (subscription, receiver) = hub.open(&session_id, last_event_id).await;
    let (initial, cursor) = initial_frames(&subscription);
    let lifetime = stream_lifetime(tokens.expires_at, unix_now());

    let dedupe = std::cell::Cell::new(cursor);
    let lagged = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hub_for_lag = std::sync::Arc::clone(hub);
    let subject_for_lag = session_id.clone();
    let live = BroadcastStream::new(receiver).filter_map(move |item| {
        let hub = std::sync::Arc::clone(&hub_for_lag);
        let subject = subject_for_lag.clone();
        let lagged = std::sync::Arc::clone(&lagged);
        async move {
            match item {
                Ok(envelope) => Some(envelope),
                Err(_) => {
                    // This connection fell behind the live buffer. One resync
                    // makes every client refetch; the cursor continues above.
                    if !lagged.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        let _ = hub
                            .publish(&subject, SSE_RESYNC_EVENT, serde_json::Map::new())
                            .await;
                    }
                    None
                }
            }
        }
    });
    let live = live.filter(move |envelope| {
        let fresh = envelope.event_id > dedupe.get();
        if fresh {
            dedupe.set(envelope.event_id);
        }
        std::future::ready(fresh)
    });
    let frames = futures_util::stream::iter(initial)
        .chain(live)
        .map(|envelope| Ok::<Event, Infallible>(sse_event(&envelope)))
        .take_until(tokio::time::sleep(lifetime));
    // The guard and the upstream refcount live in the unfold state: they are
    // dropped with the response, after the frame stream (and its broadcast
    // receiver) is gone.
    let body = futures_util::stream::unfold(
        (Box::pin(frames), (guard, attachment)),
        |(mut frames, lease)| async move {
            let next = frames.next().await?;
            Some((next, (frames, lease)))
        },
    );
    let body = Sse::new(body).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(SSE_KEEPALIVE_SECONDS))
            .text("ping"),
    );
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(origin) = &cors_origin {
        apply_cors(&mut response, origin);
    }
    response
}

/// Resolves the session behind the request and whether CORS is required.
async fn subject_of(
    state: &ShellState,
    headers: &HeaderMap,
) -> Result<(String, Option<String>), Box<Response>> {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if let Some(origin) = origin {
        let Some(allowed) = messaging_origin_of(state, headers) else {
            if state.policy.is_same_origin(origin) {
                return cookie_subject(state, headers).map(|id| (id, None));
            }
            return Err(Box::new(error_response(
                StatusCode::FORBIDDEN,
                "sse origin is not allowed",
                None,
            )));
        };
        let Some(token) = bearer_token(headers) else {
            return Err(Box::new(error_response(
                StatusCode::UNAUTHORIZED,
                "bridge token required",
                Some(&allowed),
            )));
        };
        let Some(store) = &state.replay else {
            return Err(Box::new(error_response(
                StatusCode::UNAUTHORIZED,
                "bridge store unavailable",
                Some(&allowed),
            )));
        };
        let verified = verify_bridge_token(store.as_ref(), token, unix_now(), &allowed).await;
        let Ok(binding) = verified else {
            return Err(Box::new(error_response(
                StatusCode::UNAUTHORIZED,
                "bridge token is not accepted",
                Some(&allowed),
            )));
        };
        return Ok((binding.session_id, Some(allowed)));
    }
    cookie_subject(state, headers).map(|id| (id, None))
}

fn cookie_subject(state: &ShellState, headers: &HeaderMap) -> Result<String, Box<Response>> {
    let session_id = read_cookie(
        headers
            .get(header::COOKIE)
            .and_then(|value| value.to_str().ok()),
        &state.policy.session_cookie,
    );
    match session_id {
        Some(value) => Ok(value.to_string()),
        None => Err(Box::new(error_response(
            StatusCode::UNAUTHORIZED,
            "session cookie is missing",
            None,
        ))),
    }
}

fn parse_last_event_id(headers: &HeaderMap) -> Result<Option<u64>, ()> {
    let Some(value) = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
    else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    value.parse::<u64>().map(Some).map_err(|_| ())
}

/// Replay frames to send before the live channel and the cursor they end at.
fn initial_frames(subscription: &SseSubscription) -> (Vec<SseEnvelope>, u64) {
    match subscription {
        SseSubscription::Live { cursor } => (Vec::new(), *cursor),
        SseSubscription::Replay { frames, cursor } => (frames.clone(), *cursor),
        SseSubscription::Resync { frame, cursor, .. } => (vec![frame.clone()], *cursor),
    }
}

fn stream_lifetime(expires_at: i64, now: i64) -> Duration {
    if expires_at <= 0 {
        return Duration::from_secs(SSE_STREAM_LIFETIME_SECONDS);
    }
    let remaining = expires_at.saturating_sub(now);
    let seconds = remaining.clamp(
        i64::try_from(SSE_STREAM_MIN_LIFETIME_SECONDS).unwrap_or(10),
        i64::try_from(SSE_STREAM_LIFETIME_SECONDS).unwrap_or(300),
    );
    Duration::from_secs(u64::try_from(seconds).unwrap_or(SSE_STREAM_LIFETIME_SECONDS))
}

fn sse_event(envelope: &SseEnvelope) -> Event {
    let data = serde_json::to_string(&envelope.data).unwrap_or_else(|_| "{}".to_string());
    let mut event = Event::default()
        .id(envelope.event_id.to_string())
        .event(envelope.event.as_str())
        .data(data);
    if let Some(retry_ms) = envelope.retry_ms {
        event = event.retry(Duration::from_millis(retry_ms));
    }
    event
}

fn apply_cors(response: &mut Response, origin: &str) {
    if let Ok(value) = HeaderValue::from_str(origin) {
        response
            .headers_mut()
            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Origin"));
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static(SSE_ALLOW_METHODS),
    );
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(SSE_ALLOW_HEADERS),
    );
}

fn error_response(status: StatusCode, message: &str, origin: Option<&str>) -> Response {
    let mut response = (status, axum::Json(json!({ "error": message }))).into_response();
    if let Some(origin) = origin {
        apply_cors(&mut response, origin);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn with_retry_after(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_are_strict_u64_values() {
        let mut headers = HeaderMap::new();
        assert_eq!(parse_last_event_id(&headers), Ok(None));
        headers.insert("last-event-id", HeaderValue::from_static(""));
        assert_eq!(parse_last_event_id(&headers), Ok(None));
        headers.insert("last-event-id", HeaderValue::from_static(" 42 "));
        assert_eq!(parse_last_event_id(&headers), Ok(Some(42)));
        headers.insert("last-event-id", HeaderValue::from_static("-1"));
        assert!(parse_last_event_id(&headers).is_err());
        headers.insert("last-event-id", HeaderValue::from_static("abc"));
        assert!(parse_last_event_id(&headers).is_err());
    }

    #[test]
    fn stream_lifetime_stays_inside_the_token_and_the_cap() {
        assert_eq!(stream_lifetime(0, 1_000), Duration::from_secs(300));
        assert_eq!(stream_lifetime(1_005, 1_000), Duration::from_secs(10));
        assert_eq!(stream_lifetime(1_150, 1_000), Duration::from_secs(150));
        assert_eq!(
            stream_lifetime(1_000 + 86_400, 1_000),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn replay_and_resync_frames_start_the_stream() {
        let frame = SseEnvelope {
            data: serde_json::Map::new(),
            event: crate::sse::SSE_RESYNC_EVENT
                .to_string()
                .try_into()
                .expect("event"),
            event_id: 7,
            retry_ms: None,
        };
        let (initial, cursor) = initial_frames(&SseSubscription::Resync {
            frame: frame.clone(),
            cursor: 7,
            reason: crate::sse::ResyncReason::NoHistory,
        });
        assert_eq!(cursor, 7);
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].event.as_str(), SSE_RESYNC_EVENT);

        let (initial, cursor) = initial_frames(&SseSubscription::Live { cursor: 3 });
        assert!(initial.is_empty());
        assert_eq!(cursor, 3);
    }
}
