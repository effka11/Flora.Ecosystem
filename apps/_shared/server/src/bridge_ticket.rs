//! One-time `bridge_ticket` issuance and exchange for the messaging origin.
//!
//! The ticket is a 128-bit random value, lowercase hex, bound to user, session
//! and messaging origin, with a TTL of at most [`BRIDGE_TICKET_TTL_SECONDS`].
//! The shell registers the binding in the replay store and the exchange removes
//! it atomically: a replay, an unknown value or an expired ticket is `401`, and
//! an unavailable store is `401` as well — the ticket is never accepted on a
//! store failure (`origin_bridge.md` §2, `budgets.md`).

use data_encoding::HEXLOWER;
use http::{HeaderMap, HeaderValue, StatusCode};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::replay_store::{ReplayKey, ReplayStore, ReplayStoreError};
use crate::shell_contract::{
    BridgeTicket, BridgeTicketOrigin, BridgeTicketSessionId, BridgeTicketTicket, BridgeTicketUserId,
};

/// Maximum ticket lifetime, seconds.
pub const BRIDGE_TICKET_TTL_SECONDS: i64 = 60;

/// Ticket entropy, bytes (128-bit).
pub const BRIDGE_TICKET_BYTES: usize = 16;

/// `Cache-Control` on the exchange endpoint.
pub const BRIDGE_EXCHANGE_CACHE_CONTROL: &str = "no-store";

/// `Referrer-Policy` on the exchange endpoint.
pub const BRIDGE_EXCHANGE_REFERRER_POLICY: &str = "no-referrer";

/// Binding requested at issuance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTicketRequest {
    /// User the ticket is minted for.
    pub user_id: String,
    /// Session the ticket is bound to.
    pub session_id: String,
    /// Messaging origin allowed to exchange the ticket.
    pub origin: String,
}

/// Ticket failure. Every variant is `401`: the messaging origin has to re-auth.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BridgeTicketError {
    /// A binding field is empty or the origin is not absolute.
    #[error("bridge ticket field {0} is invalid")]
    InvalidField(&'static str),
    /// Value is not a 128-bit lowercase hex ticket.
    #[error("malformed bridge ticket")]
    InvalidTicket,
    /// The random value already exists (caller must regenerate).
    #[error("bridge ticket collision")]
    Collision,
    /// The ticket expired.
    #[error("bridge ticket expired")]
    Expired,
    /// Unknown, already consumed or removed ticket.
    #[error("bridge ticket is missing or already used")]
    Missing,
    /// The request does not match the ticket binding.
    #[error("bridge ticket {0} binding mismatch")]
    Binding(&'static str),
    /// The stored record is unreadable.
    #[error("bridge ticket record is corrupt")]
    Corrupt,
    /// The replay store is unavailable.
    #[error(transparent)]
    Store(#[from] ReplayStoreError),
}

impl BridgeTicketError {
    /// Fail-closed status: the ticket is never accepted.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::UNAUTHORIZED
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredBridgeTicket {
    exp: i64,
    origin: String,
    session_id: String,
    user_id: String,
}

fn newtype<T>(value: &str) -> Result<T, BridgeTicketError>
where
    T: TryFrom<String>,
    T::Error: std::fmt::Display,
{
    T::try_from(value.to_string()).map_err(|_| BridgeTicketError::InvalidField("contract"))
}

fn normalize_origin(value: &str) -> String {
    value.trim_end_matches('/').to_ascii_lowercase()
}

/// Registers a fresh one-time ticket.
///
/// # Errors
///
/// Returns [`BridgeTicketError`] for an empty binding, a collision or a store
/// failure.
pub async fn issue_bridge_ticket<S: ReplayStore + ?Sized>(
    store: &S,
    request: &BridgeTicketRequest,
    now: i64,
    random: [u8; BRIDGE_TICKET_BYTES],
) -> Result<BridgeTicket, BridgeTicketError> {
    for (name, value) in [
        ("user_id", request.user_id.as_str()),
        ("session_id", request.session_id.as_str()),
        ("origin", request.origin.as_str()),
    ] {
        if value.is_empty() {
            return Err(BridgeTicketError::InvalidField(name));
        }
    }
    let origin = normalize_origin(&request.origin);
    if !(origin.starts_with("http://") || origin.starts_with("https://")) {
        return Err(BridgeTicketError::InvalidField("origin"));
    }
    let ticket = HEXLOWER.encode(&random);
    let record = StoredBridgeTicket {
        exp: now + BRIDGE_TICKET_TTL_SECONDS,
        origin: origin.clone(),
        session_id: request.session_id.clone(),
        user_id: request.user_id.clone(),
    };
    let encoded = serde_json::to_vec(&record).map_err(|_| BridgeTicketError::Corrupt)?;
    let inserted = store
        .insert_if_absent(
            &ReplayKey::bridge_ticket(&ticket),
            &encoded,
            std::time::Duration::from_secs(u64::try_from(BRIDGE_TICKET_TTL_SECONDS).unwrap_or(60)),
        )
        .await?;
    if !inserted {
        return Err(BridgeTicketError::Collision);
    }
    Ok(BridgeTicket {
        exp: record.exp,
        origin: newtype::<BridgeTicketOrigin>(&origin)?,
        session_id: newtype::<BridgeTicketSessionId>(&request.session_id)?,
        ticket: newtype::<BridgeTicketTicket>(&ticket)?,
        user_id: newtype::<BridgeTicketUserId>(&request.user_id)?,
    })
}

/// Atomically consumes a ticket presented by the messaging origin.
///
/// # Errors
///
/// Returns [`BridgeTicketError`] for a malformed/unknown/expired/consumed
/// ticket, a binding mismatch or a store failure.
pub async fn consume_bridge_ticket<S: ReplayStore>(
    store: &S,
    ticket: &str,
    now: i64,
    expected_origin: &str,
    expected_session_id: &str,
    expected_user_id: &str,
) -> Result<BridgeTicket, BridgeTicketError> {
    if ticket.len() != BRIDGE_TICKET_BYTES * 2
        || !ticket
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
    {
        return Err(BridgeTicketError::InvalidTicket);
    }
    let key = ReplayKey::bridge_ticket(ticket);
    let Some(stored) = store.get(&key).await? else {
        return Err(BridgeTicketError::Missing);
    };
    let record: StoredBridgeTicket =
        serde_json::from_slice(&stored).map_err(|_| BridgeTicketError::Corrupt)?;
    if now >= record.exp {
        return Err(BridgeTicketError::Expired);
    }
    if record.origin != normalize_origin(expected_origin) {
        return Err(BridgeTicketError::Binding("origin"));
    }
    if record.session_id != expected_session_id {
        return Err(BridgeTicketError::Binding("session_id"));
    }
    if record.user_id != expected_user_id {
        return Err(BridgeTicketError::Binding("user_id"));
    }
    if !store.remove(&key).await? {
        return Err(BridgeTicketError::Missing);
    }
    Ok(BridgeTicket {
        exp: record.exp,
        origin: newtype::<BridgeTicketOrigin>(&record.origin)?,
        session_id: newtype::<BridgeTicketSessionId>(&record.session_id)?,
        ticket: newtype::<BridgeTicketTicket>(ticket)?,
        user_id: newtype::<BridgeTicketUserId>(&record.user_id)?,
    })
}

/// Atomically consumes a ticket presented by the messaging origin itself.
///
/// The exchange carries no session or user id: both come from the stored
/// binding, so the caller proves possession of the ticket and the exact
/// `Origin`; the session id never leaves the shell.
///
/// # Errors
///
/// Returns [`BridgeTicketError`] for a malformed/unknown/expired/consumed
/// ticket, a foreign origin or a store failure.
pub async fn consume_bridge_ticket_for_origin<S: ReplayStore + ?Sized>(
    store: &S,
    ticket: &str,
    now: i64,
    expected_origin: &str,
) -> Result<BridgeTicket, BridgeTicketError> {
    if ticket.len() != BRIDGE_TICKET_BYTES * 2
        || !ticket
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
    {
        return Err(BridgeTicketError::InvalidTicket);
    }
    let key = ReplayKey::bridge_ticket(ticket);
    let Some(stored) = store.get(&key).await? else {
        return Err(BridgeTicketError::Missing);
    };
    let record: StoredBridgeTicket =
        serde_json::from_slice(&stored).map_err(|_| BridgeTicketError::Corrupt)?;
    if now >= record.exp {
        return Err(BridgeTicketError::Expired);
    }
    if record.origin != normalize_origin(expected_origin) {
        return Err(BridgeTicketError::Binding("origin"));
    }
    if !store.remove(&key).await? {
        return Err(BridgeTicketError::Missing);
    }
    Ok(BridgeTicket {
        exp: record.exp,
        origin: newtype::<BridgeTicketOrigin>(&record.origin)?,
        session_id: newtype::<BridgeTicketSessionId>(&record.session_id)?,
        ticket: newtype::<BridgeTicketTicket>(ticket)?,
        user_id: newtype::<BridgeTicketUserId>(&record.user_id)?,
    })
}

/// Applies the exchange endpoint headers: no store, no referrer.
pub fn apply_bridge_exchange_headers(headers: &mut HeaderMap) {
    headers.insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static(BRIDGE_EXCHANGE_CACHE_CONTROL),
    );
    headers.insert(
        http::header::REFERRER_POLICY,
        HeaderValue::from_static(BRIDGE_EXCHANGE_REFERRER_POLICY),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay_store::{InMemoryReplayStore, ManualClock};

    type Store = InMemoryReplayStore<ManualClock>;

    const TICKET: [u8; BRIDGE_TICKET_BYTES] = [0xab; BRIDGE_TICKET_BYTES];

    fn request() -> BridgeTicketRequest {
        BridgeTicketRequest {
            user_id: "user-1".to_string(),
            session_id: "sess-1".to_string(),
            origin: "https://messaging.flora-s.net".to_string(),
        }
    }

    async fn issued(store: &Store, now: i64) -> BridgeTicket {
        issue_bridge_ticket(store, &request(), now, TICKET)
            .await
            .expect("issue")
    }

    #[tokio::test]
    async fn issues_and_consumes_exactly_once() {
        let store = Store::with_clock(ManualClock::new(1_000));
        let ticket = issued(&store, 1_000).await;
        assert_eq!(ticket.ticket.as_str(), "ab".repeat(16));
        assert_eq!(ticket.exp, 1_000 + BRIDGE_TICKET_TTL_SECONDS);
        assert_eq!(ticket.origin.as_str(), "https://messaging.flora-s.net");

        let consumed = consume_bridge_ticket(
            &store,
            ticket.ticket.as_str(),
            1_010,
            "https://messaging.flora-s.net/",
            "sess-1",
            "user-1",
        )
        .await
        .expect("consume");
        assert_eq!(consumed.user_id.as_str(), "user-1");
        assert_eq!(
            consume_bridge_ticket(
                &store,
                ticket.ticket.as_str(),
                1_011,
                "https://messaging.flora-s.net",
                "sess-1",
                "user-1",
            )
            .await
            .expect_err("replay"),
            BridgeTicketError::Missing
        );
    }

    #[tokio::test]
    async fn wrong_binding_and_expiry_leave_the_ticket_unconsumed() {
        let store = Store::with_clock(ManualClock::new(0));
        let ticket = issued(&store, 0).await;
        assert_eq!(
            consume_bridge_ticket(
                &store,
                ticket.ticket.as_str(),
                1,
                "https://evil.example",
                "sess-1",
                "user-1",
            )
            .await
            .expect_err("origin"),
            BridgeTicketError::Binding("origin")
        );
        assert_eq!(
            consume_bridge_ticket(
                &store,
                ticket.ticket.as_str(),
                1,
                "https://messaging.flora-s.net",
                "sess-other",
                "user-1",
            )
            .await
            .expect_err("session"),
            BridgeTicketError::Binding("session_id")
        );
        consume_bridge_ticket(
            &store,
            ticket.ticket.as_str(),
            59,
            "https://messaging.flora-s.net",
            "sess-1",
            "user-1",
        )
        .await
        .expect("still valid");

        let expired = issued(&store, 100).await;
        assert_eq!(
            consume_bridge_ticket(
                &store,
                expired.ticket.as_str(),
                160,
                "https://messaging.flora-s.net",
                "sess-1",
                "user-1",
            )
            .await
            .expect_err("expired"),
            BridgeTicketError::Expired
        );
    }

    #[tokio::test]
    async fn the_exchange_consumes_by_ticket_and_origin_only() {
        let store = Store::with_clock(ManualClock::new(0));
        let ticket = issued(&store, 0).await;
        assert_eq!(
            consume_bridge_ticket_for_origin(
                &store,
                ticket.ticket.as_str(),
                1,
                "https://evil.example",
            )
            .await
            .expect_err("origin"),
            BridgeTicketError::Binding("origin")
        );
        let consumed = consume_bridge_ticket_for_origin(
            &store,
            ticket.ticket.as_str(),
            1,
            "https://messaging.flora-s.net/",
        )
        .await
        .expect("consume");
        assert_eq!(consumed.session_id.as_str(), "sess-1");
        assert_eq!(consumed.user_id.as_str(), "user-1");
        assert_eq!(
            consume_bridge_ticket_for_origin(
                &store,
                ticket.ticket.as_str(),
                2,
                "https://messaging.flora-s.net",
            )
            .await
            .expect_err("replay"),
            BridgeTicketError::Missing
        );
    }

    #[tokio::test]
    async fn missing_and_malformed_tickets_fail_closed() {
        let store = Store::with_clock(ManualClock::new(0));
        assert_eq!(
            consume_bridge_ticket(
                &store,
                &"0".repeat(32),
                1,
                "https://messaging.flora-s.net",
                "sess-1",
                "user-1",
            )
            .await
            .expect_err("missing"),
            BridgeTicketError::Missing
        );
        for ticket in ["short", &"G".repeat(32), &"a".repeat(33)] {
            assert_eq!(
                consume_bridge_ticket(
                    &store,
                    ticket,
                    1,
                    "https://messaging.flora-s.net",
                    "sess-1",
                    "user-1",
                )
                .await
                .expect_err("malformed"),
                BridgeTicketError::InvalidTicket
            );
        }
        assert_eq!(
            BridgeTicketError::Store(ReplayStoreError::Unavailable("down".to_string())).status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn exchange_headers_forbid_caching_and_referrers() {
        let mut headers = HeaderMap::new();
        apply_bridge_exchange_headers(&mut headers);
        assert_eq!(
            headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers
                .get(http::header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
    }

    #[tokio::test]
    async fn collision_is_reported() {
        let store = Store::with_clock(ManualClock::new(0));
        issued(&store, 0).await;
        assert_eq!(
            issue_bridge_ticket(&store, &request(), 0, TICKET)
                .await
                .expect_err("collision"),
            BridgeTicketError::Collision
        );
    }
}
