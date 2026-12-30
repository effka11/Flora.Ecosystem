#![forbid(unsafe_code)]
//! Shell-origin chat opener (P6-2, `origin_bridge.md` §1–§3), residual after
//! wave 178.
//!
//! The shell `/messages` route renders the read-only conversation list; this
//! module keeps the framed chat entry and its script for the residual chat
//! cut. The opener is the product entry on the shell origin and not a second auth
//! edge: the page is SSR-only (no hydration payload, no chat artifact), needs a
//! live shell session and hands the framed messaging origin a one-time ticket
//! minted through the existing `/api/bridge/ticket` endpoint. Chat state, keys
//! and the FSCP unlock stay on the messaging origin.
//!
//! The script is shell-owned static code served with an `ETag`, `no-cache` and
//! an SRI hash computed from the same bytes; CSP names exactly the messaging
//! origin in `frame-src`, everything else stays at the shell baseline.

use std::sync::LazyLock;

use axum::body::Body;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use data_encoding::{BASE64, HEXLOWER};
use flora_shell::bridge_gate::BRIDGE_TICKET_PATH;
use flora_shell::epoch_check::ShellState;
use flora_shell::render::{
    COOKIE_VARY, FramePolicy, OpenerPolicy, PRIVATE_CACHE_CONTROL,
    render_response_with_body_cache_and_frames,
};

use render_contracts::{HeadTag, Page, RenderError};
use sha2::{Digest, Sha256, Sha384};
use social_web_view::opener::{self as view, OpenerContent};

/// Same-origin path of the opener script.
pub const OPENER_SCRIPT_PATH: &str = "/flora-shell/messages_opener.js";

/// Opener script source, pinned by SRI from these exact bytes.
pub const OPENER_SCRIPT: &str = include_str!("messages_opener.js");

/// Opener script content type.
pub const OPENER_SCRIPT_CONTENT_TYPE: &str = "text/javascript; charset=utf-8";

/// `Cache-Control` on the opener script: revalidate, never reuse stale bytes
/// under a new integrity attribute.
pub const OPENER_SCRIPT_CACHE_CONTROL: &str = "no-cache";

struct ScriptAsset {
    etag: String,
    integrity: String,
    head_tag: HeadTag,
}

static SCRIPT_ASSET: LazyLock<ScriptAsset> = LazyLock::new(|| {
    let bytes = OPENER_SCRIPT.as_bytes();
    let etag = format!("\"{}\"", &HEXLOWER.encode(&Sha256::digest(bytes))[..16]);
    let integrity = format!("sha384-{}", BASE64.encode(&Sha384::digest(bytes)));
    let head_tag = HeadTag::script(OPENER_SCRIPT_PATH, integrity.clone())
        .expect("the opener script URL and integrity are static");
    ScriptAsset {
        etag,
        integrity,
        head_tag,
    }
});

/// The framed chat entry for a signed-in browser; retained for the residual
/// chat cut and no longer mounted on `/messages`.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(origin) = state
        .policy
        .messaging_origin
        .as_deref()
        .map(|value| value.trim_end_matches('/').to_string())
    else {
        return not_found();
    };
    // Ticket issuance would fail closed without the replay store; an opener that
    // cannot mint a ticket is not a usable entry, so it is not served either.
    if state.replay.is_none() {
        return not_found();
    }
    let Ok(session) = crate::routes::page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return crate::routes::redirect_to_login();
    }
    let Some(account) = session.account.as_ref() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if account.account_blocked {
        let locale = crate::routes::locale(&headers);
        let Ok(mut wall_page) = Page::new("Аккаунт заблокирован", locale.lang(), locale.dir())
        else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if let Ok(tag) = HeadTag::meta_name("robots", "noindex,nofollow") {
            wall_page.push_head(tag);
        }
        let wall_body = view::blocked_wall_html(locale, account);
        let rendered = render_response_with_body_cache_and_frames(
            &wall_page,
            &wall_body,
            &state.policy,
            StatusCode::OK,
            PRIVATE_CACHE_CONTROL,
            COOKIE_VARY,
            FramePolicy {
                frame_src: &[],
                opener: OpenerPolicy::SameOrigin,
                permissions_policy: None,
            },
        );
        return match rendered {
            Ok(mut response) => {
                if let Some(cookie) = &session.csrf_cookie
                    && let Ok(value) = HeaderValue::from_str(cookie)
                {
                    response.headers_mut().append(header::SET_COOKIE, value);
                }
                response
            }
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    let user_uuid = (!account.user_uuid.is_empty()).then_some(account.user_uuid.as_str());
    let mut content = match OpenerContent::resolve(
        crate::routes::locale(&headers),
        &origin,
        &account.csrf_token,
        BRIDGE_TICKET_PATH,
        &state.policy.csrf_header,
        user_uuid,
    ) {
        Ok(content) => content.with_account(account),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if let Some(deep_link) = deep_link_query(query.as_deref()) {
        content.frame_src = format!("{}/messages?{deep_link}", content.messaging_origin);
    }
    let page = match page(&content) {
        Ok(page) => page,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let body = view::body_html(content);
    // The chat records voice messages in the framed messaging origin. The
    // top-level page must delegate `microphone` to exactly that origin; every
    // other feature stays at the baseline deny.
    let permissions_policy =
        format!("camera=(), microphone=(self \"{origin}\"), geolocation=(), payment=(), usb=()");
    // Firefox checks the sandboxed chat's anchor download against this top-level
    // `frame-src`; `blob:` keeps the share export (P6-4) downloadable.
    let frame_src = [origin.as_str(), "blob:"];
    let rendered = render_response_with_body_cache_and_frames(
        &page,
        &body,
        &state.policy,
        StatusCode::OK,
        PRIVATE_CACHE_CONTROL,
        COOKIE_VARY,
        FramePolicy {
            frame_src: &frame_src,
            opener: OpenerPolicy::SameOriginAllowPopups,
            permissions_policy: Some(&permissions_policy),
        },
    );
    match rendered {
        Ok(mut response) => {
            if let Some(cookie) = &session.csrf_cookie
                && let Ok(value) = HeaderValue::from_str(cookie)
            {
                response.headers_mut().append(header::SET_COOKIE, value);
            }
            response
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// GET `/flora-shell/messages_opener.js`: the shell-owned opener script.
pub async fn script(headers: HeaderMap) -> Response {
    let asset = &*SCRIPT_ASSET;
    let mut response = if if_none_match(&headers, &asset.etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut response = Response::new(Body::from(OPENER_SCRIPT));
        insert(
            &mut response,
            header::CONTENT_TYPE,
            OPENER_SCRIPT_CONTENT_TYPE,
        );
        response
    };
    insert(
        &mut response,
        header::CACHE_CONTROL,
        OPENER_SCRIPT_CACHE_CONTROL,
    );
    insert(&mut response, header::ETAG, &asset.etag);
    insert(&mut response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    insert(
        &mut response,
        header::HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    );
    response
}

fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|candidate| candidate.trim() == etag))
}

fn page(content: &OpenerContent) -> Result<Page, RenderError> {
    let mut page = Page::new(&content.title, content.locale.lang(), content.locale.dir())?;
    page.push_head(HeadTag::meta_name("description", &content.description)?);
    page.push_head(HeadTag::meta_name("robots", "noindex,nofollow")?);
    page.push_head(HeadTag::meta_property("og:title", &content.title)?);
    page.push_head(HeadTag::meta_property("og:type", "website")?);
    page.push_head(HeadTag::meta_property(
        "og:description",
        &content.description,
    )?);
    page.push_head(HeadTag::meta_property(
        "og:locale",
        content.locale.og_locale(),
    )?);
    page.push_head(SCRIPT_ASSET.head_tag.clone());
    Ok(page)
}

/// Longest opener query accepted for the `/messages?with=` deep link.
const OPENER_QUERY_MAX_CHARS: usize = 2_048;

/// Forwards `/messages?with=<uuid>&u=<username>&n=<name>` into the framed
/// messaging origin: the peer id is validated and the labels are re-encoded so
/// a query value can never add parameters or markup of its own.
fn deep_link_query(query: Option<&str>) -> Option<String> {
    let query = query?;
    if query.len() > OPENER_QUERY_MAX_CHARS {
        return None;
    }
    let mut peer = None;
    let mut username = String::new();
    let mut display_name = String::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "with" => peer = Some(crate::feed_page::percent_decode(value)),
            "u" => username = crate::feed_page::percent_decode(value),
            "n" => display_name = crate::feed_page::percent_decode(value),
            _ => {}
        }
    }
    let peer = peer?.trim().to_ascii_lowercase();
    if !is_uuid(&peer) {
        return None;
    }
    let username = sanitize_query_label(&username, 64);
    let username = username.trim_start_matches('@');
    let display_name = sanitize_query_label(&display_name, 80);
    Some(format!(
        "with={peer}&u={}&n={}",
        encode_query_value(username),
        encode_query_value(&display_name)
    ))
}

fn sanitize_query_label(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

fn encode_query_value(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

/// Canonical UUID shape (`8-4-4-4-12` hex).
fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    insert(&mut response, header::CACHE_CONTROL, "no-store");
    response
}

fn insert(response: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

/// Opener script integrity, as pinned in the document.
#[must_use]
pub fn script_integrity() -> &'static str {
    &SCRIPT_ASSET.integrity
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use flora_shell::{
        InMemoryReplayStore, MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy,
        UpstreamKeyRing, service_jwt::unix_now,
    };
    use social_web_view::opener as view;

    use super::*;

    fn state() -> ShellState {
        ShellState::new(
            ShellPolicy::social(),
            Arc::new(MemorySessions::new()),
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
        .with_replay(Arc::new(InMemoryReplayStore::new()))
    }

    fn state_with_session() -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
        .with_replay(Arc::new(InMemoryReplayStore::new()))
    }

    async fn body(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .expect("body");
        (
            status,
            headers,
            String::from_utf8(bytes.to_vec()).expect("utf8"),
        )
    }

    async fn show_with_query(
        state: ShellState,
        cookie: Option<&str>,
        query: Option<&str>,
    ) -> Response {
        let mut headers = HeaderMap::new();
        if let Some(cookie) = cookie {
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(cookie).expect("cookie header"),
            );
        }
        show(State(state), headers, RawQuery(query.map(str::to_string))).await
    }

    /// Runs the opener handler directly: the shell `/messages` route now
    /// renders the conversation list, while the framed chat entry stays in
    /// this module for the residual chat cut.
    async fn show_with(state: ShellState, cookie: Option<&str>) -> Response {
        show_with_query(state, cookie, None).await
    }

    #[test]
    fn deep_link_query_validates_and_reencodes_labels() {
        assert_eq!(deep_link_query(None), None);
        assert_eq!(deep_link_query(Some("with=nope")), None);
        assert_eq!(
            deep_link_query(Some(
                "with=AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA&u=a%26b&n=%3Cscript%3E"
            )),
            Some("with=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa&u=a%26b&n=%3Cscript%3E".to_string())
        );
    }

    #[tokio::test]
    async fn the_opener_forwards_a_valid_chat_deep_link_to_the_frame() {
        let response = show_with_query(
            state_with_session(),
            Some("__Host-flora_refresh=session-1"),
            Some("with=AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA&u=%40anna_moroz&n=Anna+Moroz&extra=1"),
        )
        .await;
        let (status, _headers, html) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains(
            "src=\"https://messaging.flora-s.net/messages?with=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa&amp;u=anna_moroz&amp;n=Anna%20Moroz\""
        ));
    }

    #[tokio::test]
    async fn the_opener_drops_a_malformed_chat_deep_link() {
        let response = show_with_query(
            state_with_session(),
            Some("__Host-flora_refresh=session-1"),
            Some("with=not-a-uuid&u=anna"),
        )
        .await;
        let (status, _headers, html) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("src=\"https://messaging.flora-s.net/messages\""));
    }

    #[tokio::test]
    async fn anonymous_browsers_are_sent_to_the_form() {
        let response = show_with(state(), None).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok()),
            Some("/login")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
    }

    #[tokio::test]
    async fn the_opener_frames_only_the_messaging_origin_and_pins_the_script() {
        let response =
            show_with(state_with_session(), Some("__Host-flora_refresh=session-1")).await;
        let (status, headers, html) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        let csp = headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp");
        assert!(csp.contains("frame-src https://messaging.flora-s.net blob:"));
        assert!(!csp.contains("frame-src 'none'"));
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(!csp.contains("unsafe-inline"));
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(
            headers
                .get(header::VARY)
                .and_then(|value| value.to_str().ok()),
            Some(COOKIE_VARY)
        );
        assert_eq!(
            headers
                .get(header::HeaderName::from_static(
                    "cross-origin-opener-policy"
                ))
                .and_then(|value| value.to_str().ok()),
            Some("same-origin-allow-popups"),
            "a separate-window popup keeps its opener reference (origin_bridge.md §2)"
        );
        assert!(
            headers.get(header::SET_COOKIE).is_some(),
            "a missing CSRF cookie is minted for the opener"
        );
        assert_eq!(
            headers
                .get(header::HeaderName::from_static("permissions-policy"))
                .and_then(|value| value.to_str().ok()),
            Some(
                "camera=(), microphone=(self \"https://messaging.flora-s.net\"), geolocation=(), payment=(), usb=()"
            ),
            "the chat origin is delegated the microphone (P6-2n)"
        );
        assert!(html.contains("src=\"https://messaging.flora-s.net/messages\""));
        assert!(html.contains("id=\"flora-messaging-frame\""));
        assert!(html.contains("allow=\"microphone\""));
        assert!(html.contains("<nav aria-label="));
        assert!(html.contains("href=\"/feed\""));
        assert!(!html.contains("<footer class=\"flora-site-footer\">"));
        assert!(html.contains("data-flora-ticket-path=\"/api/bridge/ticket\""));
        assert!(html.contains("data-flora-csrf-header=\"x-flora-csrf\""));
        assert!(html.contains("data-flora-csrf=\""));
        assert!(html.contains(&format!(
            "<script src=\"{OPENER_SCRIPT_PATH}\" integrity=\"{}\" defer></script>",
            script_integrity()
        )));
        assert!(!html.contains("data-flora-payload"));
        assert!(!html.contains("flora_entry.js"));
    }

    #[tokio::test]
    async fn the_opener_frames_the_configured_origin_subdomain() {
        let mut policy = ShellPolicy::social();
        policy.messaging_origin = Some("https://origin.flora-s.net/".to_string());
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let state = ShellState::new(
            policy,
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
        .with_replay(Arc::new(InMemoryReplayStore::new()));
        let response = show_with(state, Some("__Host-flora_refresh=session-1")).await;
        let (status, headers, html) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        let csp = headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp");
        assert!(csp.contains("frame-src https://origin.flora-s.net blob:"));
        assert_eq!(
            headers
                .get(header::HeaderName::from_static("permissions-policy"))
                .and_then(|value| value.to_str().ok()),
            Some(
                "camera=(), microphone=(self \"https://origin.flora-s.net\"), geolocation=(), payment=(), usb=()"
            )
        );
        assert!(html.contains("data-flora-messaging-origin=\"https://origin.flora-s.net\""));
        assert!(html.contains("src=\"https://origin.flora-s.net/messages\""));
    }

    #[tokio::test]
    async fn the_opener_is_not_served_without_the_bridge_configuration() {
        let mut no_origin = ShellPolicy::social();
        no_origin.messaging_origin = None;
        let no_origin_state = ShellState::new(
            no_origin,
            Arc::new(MemorySessions::new()),
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
        .with_replay(Arc::new(InMemoryReplayStore::new()));
        let response = show_with(no_origin_state, Some("__Host-flora_refresh=session-1")).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );

        // A messaging origin without the replay store cannot mint a ticket, so
        // the opener is not served either.
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let without_replay = ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        );
        let response = show_with(without_replay, Some("__Host-flora_refresh=session-1")).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_script_revalidates_by_etag_and_never_caches_stale_bytes() {
        let response = script(HeaderMap::new()).await;
        let (status, headers, text) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, OPENER_SCRIPT);
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some(OPENER_SCRIPT_CONTENT_TYPE)
        );
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some(OPENER_SCRIPT_CACHE_CONTROL)
        );
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        let etag = headers
            .get(header::ETAG)
            .and_then(|value| value.to_str().ok())
            .expect("etag")
            .to_string();
        assert!(etag.starts_with('"') && etag.ends_with('"'));
        assert!(script_integrity().starts_with("sha384-"));

        let mut revalidate = HeaderMap::new();
        revalidate.insert(
            header::IF_NONE_MATCH,
            HeaderValue::from_str(&etag).expect("etag header"),
        );
        let response = script(revalidate).await;
        assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            response
                .headers()
                .get(header::ETAG)
                .and_then(|value| value.to_str().ok()),
            Some(etag.as_str())
        );
    }

    #[test]
    fn the_opener_script_speaks_the_closed_bridge_message_set() {
        for message in [
            social_web_wasm_entry::bridge::MESSAGE_READY,
            social_web_wasm_entry::bridge::MESSAGE_TICKET,
            social_web_wasm_entry::bridge::MESSAGE_RENEW,
            social_web_wasm_entry::bridge::MESSAGE_LOCK,
            social_web_wasm_entry::bridge::MESSAGE_CONNECTED,
            social_web_wasm_entry::bridge::MESSAGE_ERROR,
            social_web_wasm_entry::bridge::MESSAGE_LOCKED,
            social_web_wasm_entry::bridge::MESSAGE_LOGGED_OUT,
        ] {
            assert!(OPENER_SCRIPT.contains(message), "{message}");
        }
        assert!(!OPENER_SCRIPT.contains(".innerHTML"));
        assert!(!OPENER_SCRIPT.contains(".outerHTML"));
        assert!(!OPENER_SCRIPT.contains("document.write("));
        assert!(!OPENER_SCRIPT.contains("eval("));
        assert!(!OPENER_SCRIPT.contains("new Function"));
        assert!(!OPENER_SCRIPT.contains("localStorage"));
        assert!(!OPENER_SCRIPT.contains("sessionStorage"));
        for attribute in [
            view::MESSAGING_ORIGIN_ATTR,
            view::TICKET_PATH_ATTR,
            view::CSRF_HEADER_ATTR,
            view::CSRF_ATTR,
            view::OPENER_STATE_ATTR,
            view::OPENER_STATUS_ID,
            view::MESSAGING_FRAME_ID,
            view::POPUP_CONTROL_ID,
            view::POPUP_NOTE_ID,
        ] {
            assert!(OPENER_SCRIPT.contains(attribute), "{attribute}");
        }
        assert!(
            OPENER_SCRIPT.contains("window.open"),
            "the separate-window topology opens the messaging origin itself"
        );
        assert!(
            OPENER_SCRIPT.contains("event.source"),
            "tickets go only to the window that asked from the messaging origin"
        );
        assert!(
            OPENER_SCRIPT.contains("frame.removeAttribute(\"src\")"),
            "one chat surface at a time"
        );
        assert!(
            OPENER_SCRIPT.contains("LOCK_ATTEMPTS"),
            "the shell repeats lock until the chat acknowledges it"
        );
    }
}
