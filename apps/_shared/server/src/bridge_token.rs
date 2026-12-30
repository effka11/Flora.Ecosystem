//! Short-lived messaging-origin `bridge_token` (`origin_bridge.md` §2).
//!
//! The ticket exchange mints an opaque 256-bit token bound to user, session and
//! messaging origin, with a TTL of [`BRIDGE_TOKEN_TTL_SECONDS`]. The token is a
//! bearer capability for the shell proxy only: the messaging origin never gets
//! a refresh cookie, and `flora-api` stays browser-free. Verification is
//! fail-closed: an unknown, expired, foreign-origin or unreadable record is
//! rejected, and a store failure never admits a token (`budgets.md` — ReplayStore).

use data_encoding::HEXLOWER;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::replay_store::{ReplayKey, ReplayStore, ReplayStoreError};
use crate::shell_contract::{BridgeToken, BridgeTokenAud, BridgeTokenToken};

/// Bridge-token lifetime, seconds (`origin_bridge.md` §2: at most 5 min).
pub const BRIDGE_TOKEN_TTL_SECONDS: i64 = 300;

/// Token entropy, bytes (256-bit).
pub const BRIDGE_TOKEN_BYTES: usize = 32;

/// The only audience a bridge token can carry.
pub const BRIDGE_TOKEN_AUDIENCE: &str = "messaging";

/// Shell path allowed under the bridge token scope.
pub const BRIDGE_EPOCH_CHECK_PATH: &str = "/api/fscp/epoch-check";

/// Shell path that hands the messaging origin the sign-in password once.
pub const BRIDGE_ACCOUNT_PASSWORD_PATH: &str = "/api/fscp/account-password";

/// Shell proxy prefix allowed under the bridge token scope.
pub const BRIDGE_MESSAGING_PREFIX: &str = "/api/messaging/";

/// Legacy auth-prefixed own E2E public key route (messaging-owned handler).
pub const BRIDGE_E2E_MY_PUBLIC_KEY_PATH: &str = "/api/auth/me/e2e-public-key";

/// Prefix of the legacy auth-prefixed peer E2E public key route.
pub const BRIDGE_E2E_USER_PUBLIC_KEY_PREFIX: &str = "/api/auth/users/";

/// Suffix of the legacy auth-prefixed peer E2E public key route.
pub const BRIDGE_E2E_USER_PUBLIC_KEY_SUFFIX: &str = "/e2e-public-key";

/// Whether `path` is one of the two messaging-owned E2E public key routes.
///
/// `bridge_scope_allows` is a path allow-list, so these legacy auth-prefixed
/// routes are matched by exact shape: one canonical UUID segment, no query, no
/// dot segments. Everything else under `/api/auth/` stays outside the scope.
#[must_use]
pub fn bridge_e2e_public_key_path(path: &str) -> bool {
    if path == BRIDGE_E2E_MY_PUBLIC_KEY_PATH {
        return true;
    }
    let Some(rest) = path.strip_prefix(BRIDGE_E2E_USER_PUBLIC_KEY_PREFIX) else {
        return false;
    };
    let Some(user) = rest.strip_suffix(BRIDGE_E2E_USER_PUBLIC_KEY_SUFFIX) else {
        return false;
    };
    is_canonical_uuid(user)
}

/// Canonical UUID shape (`8-4-4-4-12` lowercase hex).
pub(crate) fn is_canonical_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() || byte.is_ascii_uppercase() {
            return false;
        }
    }
    true
}

/// Whether the bridge token scope reaches `path`.
///
/// The scope is an allow-list: the messaging API proxy, the FSCP epoch check,
/// the sign-in password handoff and the two messaging-owned E2E public key
/// routes, nothing else (`origin_bridge.md` §2 item 4).
#[must_use]
pub fn bridge_scope_allows(path: &str) -> bool {
    path == BRIDGE_EPOCH_CHECK_PATH
        || path == BRIDGE_ACCOUNT_PASSWORD_PATH
        || path.starts_with(BRIDGE_MESSAGING_PREFIX)
        || bridge_e2e_public_key_path(path)
}

/// Binding requested at issuance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTokenRequest {
    /// User the token is minted for.
    pub user_id: String,
    /// Session the token is bound to; the shell resolves its access token.
    pub session_id: String,
    /// Messaging origin allowed to present the token.
    pub origin: String,
}

/// Verified token binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeTokenBinding {
    /// User the token was minted for.
    pub user_id: String,
    /// Session the token is bound to.
    pub session_id: String,
    /// Origin the exchange was performed for.
    pub origin: String,
    /// Expiry, unix seconds.
    pub exp: i64,
}

/// Bridge-token failure. Every variant is `401`: the messaging origin has to
/// re-authenticate through a fresh ticket.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BridgeTokenError {
    /// A binding field is empty or the origin is not absolute.
    #[error("bridge token field {0} is invalid")]
    InvalidField(&'static str),
    /// Value is not a 256-bit lowercase hex token.
    #[error("malformed bridge token")]
    InvalidToken,
    /// The random value already exists (caller must regenerate).
    #[error("bridge token collision")]
    Collision,
    /// The token expired.
    #[error("bridge token expired")]
    Expired,
    /// Unknown or removed token.
    #[error("bridge token is missing")]
    Missing,
    /// The record does not match the expected origin or audience.
    #[error("bridge token {0} mismatch")]
    Binding(&'static str),
    /// The stored record is unreadable.
    #[error("bridge token record is corrupt")]
    Corrupt,
    /// The replay store is unavailable.
    #[error(transparent)]
    Store(#[from] ReplayStoreError),
}

impl BridgeTokenError {
    /// Fail-closed status: the token is never accepted.
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        StatusCode::UNAUTHORIZED
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredBridgeToken {
    aud: String,
    exp: i64,
    origin: String,
    session_id: String,
    user_id: String,
}

fn normalize_origin(value: &str) -> String {
    value.trim_end_matches('/').to_ascii_lowercase()
}

/// Registers a fresh bridge token.
///
/// # Errors
///
/// Returns [`BridgeTokenError`] for an empty binding, a collision or a store
/// failure.
pub async fn issue_bridge_token<S: ReplayStore + ?Sized>(
    store: &S,
    request: &BridgeTokenRequest,
    now: i64,
    random: [u8; BRIDGE_TOKEN_BYTES],
) -> Result<BridgeToken, BridgeTokenError> {
    for (name, value) in [
        ("user_id", request.user_id.as_str()),
        ("session_id", request.session_id.as_str()),
        ("origin", request.origin.as_str()),
    ] {
        if value.is_empty() {
            return Err(BridgeTokenError::InvalidField(name));
        }
    }
    let origin = normalize_origin(&request.origin);
    if !(origin.starts_with("http://") || origin.starts_with("https://")) {
        return Err(BridgeTokenError::InvalidField("origin"));
    }
    let token = HEXLOWER.encode(&random);
    let record = StoredBridgeToken {
        aud: BRIDGE_TOKEN_AUDIENCE.to_string(),
        exp: now + BRIDGE_TOKEN_TTL_SECONDS,
        origin,
        session_id: request.session_id.clone(),
        user_id: request.user_id.clone(),
    };
    let encoded = serde_json::to_vec(&record).map_err(|_| BridgeTokenError::Corrupt)?;
    let inserted = store
        .insert_if_absent(
            &ReplayKey::bridge_token(&token),
            &encoded,
            std::time::Duration::from_secs(u64::try_from(BRIDGE_TOKEN_TTL_SECONDS).unwrap_or(300)),
        )
        .await?;
    if !inserted {
        return Err(BridgeTokenError::Collision);
    }
    Ok(BridgeToken {
        aud: BridgeTokenAud::try_from(BRIDGE_TOKEN_AUDIENCE.to_string())
            .map_err(|_| BridgeTokenError::Corrupt)?,
        exp: record.exp,
        token: BridgeTokenToken::try_from(token.as_str()).map_err(|_| BridgeTokenError::Corrupt)?,
    })
}

/// Verifies a token presented by the messaging origin.
///
/// # Errors
///
/// Returns [`BridgeTokenError`] for a malformed/unknown/expired token, a
/// foreign origin, a foreign audience or a store failure.
pub async fn verify_bridge_token<S: ReplayStore + ?Sized>(
    store: &S,
    token: &str,
    now: i64,
    expected_origin: &str,
) -> Result<BridgeTokenBinding, BridgeTokenError> {
    if token.len() != BRIDGE_TOKEN_BYTES * 2
        || !token
            .chars()
            .all(|ch| ch.is_ascii_digit() || ('a'..='f').contains(&ch))
    {
        return Err(BridgeTokenError::InvalidToken);
    }
    let Some(stored) = store.get(&ReplayKey::bridge_token(token)).await? else {
        return Err(BridgeTokenError::Missing);
    };
    let record: StoredBridgeToken =
        serde_json::from_slice(&stored).map_err(|_| BridgeTokenError::Corrupt)?;
    if record.aud != BRIDGE_TOKEN_AUDIENCE {
        return Err(BridgeTokenError::Binding("audience"));
    }
    if now >= record.exp {
        return Err(BridgeTokenError::Expired);
    }
    if record.origin != normalize_origin(expected_origin) {
        return Err(BridgeTokenError::Binding("origin"));
    }
    if record.session_id.is_empty() || record.user_id.is_empty() {
        return Err(BridgeTokenError::Corrupt);
    }
    Ok(BridgeTokenBinding {
        user_id: record.user_id,
        session_id: record.session_id,
        origin: record.origin,
        exp: record.exp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay_store::{InMemoryReplayStore, ManualClock, ReplayKeyRole};

    type Store = InMemoryReplayStore<ManualClock>;

    const RANDOM: [u8; BRIDGE_TOKEN_BYTES] = [0xcd; BRIDGE_TOKEN_BYTES];

    fn request() -> BridgeTokenRequest {
        BridgeTokenRequest {
            user_id: "user-1".to_string(),
            session_id: "sess-1".to_string(),
            origin: "https://messaging.flora-s.net".to_string(),
        }
    }

    async fn issued(store: &Store, now: i64) -> BridgeToken {
        issue_bridge_token(store, &request(), now, RANDOM)
            .await
            .expect("issue")
    }

    #[tokio::test]
    async fn issues_and_verifies_an_audience_bound_token() {
        let store = Store::with_clock(ManualClock::new(1_000));
        let token = issued(&store, 1_000).await;
        assert_eq!(token.token.as_str(), "cd".repeat(32));
        assert_eq!(token.aud.as_str(), "messaging");
        assert_eq!(token.exp, 1_000 + BRIDGE_TOKEN_TTL_SECONDS);
        assert_eq!(
            ReplayKey::bridge_token(token.token.as_str()).role(),
            ReplayKeyRole::BridgeToken
        );

        let binding = verify_bridge_token(
            &store,
            token.token.as_str(),
            1_010,
            "https://messaging.flora-s.net/",
        )
        .await
        .expect("verify");
        assert_eq!(binding.user_id, "user-1");
        assert_eq!(binding.session_id, "sess-1");
        // A bearer token is not single-use: renewal re-verifies within the TTL.
        verify_bridge_token(
            &store,
            token.token.as_str(),
            1_011,
            "https://messaging.flora-s.net",
        )
        .await
        .expect("second verify");
    }

    #[tokio::test]
    async fn expiry_origin_audience_and_shape_fail_closed() {
        let store = Store::with_clock(ManualClock::new(0));
        let token = issued(&store, 0).await;
        assert_eq!(
            verify_bridge_token(&store, token.token.as_str(), 1, "https://evil.example")
                .await
                .expect_err("origin"),
            BridgeTokenError::Binding("origin")
        );
        assert_eq!(
            verify_bridge_token(
                &store,
                token.token.as_str(),
                BRIDGE_TOKEN_TTL_SECONDS,
                "https://messaging.flora-s.net",
            )
            .await
            .expect_err("expired"),
            BridgeTokenError::Expired
        );
        for malformed in ["short", &"G".repeat(64), &"a".repeat(65)] {
            assert_eq!(
                verify_bridge_token(&store, malformed, 1, "https://messaging.flora-s.net")
                    .await
                    .expect_err("malformed"),
                BridgeTokenError::InvalidToken
            );
        }
        assert_eq!(
            verify_bridge_token(&store, &"0".repeat(64), 1, "https://messaging.flora-s.net")
                .await
                .expect_err("missing"),
            BridgeTokenError::Missing
        );

        let tampered_token = "ab".repeat(32);
        let tampered = serde_json::to_vec(&StoredBridgeToken {
            aud: "social".to_string(),
            exp: 100,
            origin: "https://messaging.flora-s.net".to_string(),
            session_id: "sess-1".to_string(),
            user_id: "user-1".to_string(),
        })
        .expect("record");
        store
            .replace(
                &ReplayKey::bridge_token(&tampered_token),
                &tampered,
                std::time::Duration::from_secs(60),
            )
            .await
            .expect("replace");
        assert_eq!(
            verify_bridge_token(&store, &tampered_token, 1, "https://messaging.flora-s.net",)
                .await
                .expect_err("audience"),
            BridgeTokenError::Binding("audience")
        );
        assert_eq!(
            BridgeTokenError::Store(ReplayStoreError::Unavailable("down".to_string())).status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn collisions_and_empty_bindings_are_reported() {
        let store = Store::with_clock(ManualClock::new(0));
        issued(&store, 0).await;
        assert_eq!(
            issue_bridge_token(&store, &request(), 0, RANDOM)
                .await
                .expect_err("collision"),
            BridgeTokenError::Collision
        );
        let mut empty = request();
        empty.session_id.clear();
        assert_eq!(
            issue_bridge_token(&store, &empty, 0, [0; BRIDGE_TOKEN_BYTES])
                .await
                .expect_err("session"),
            BridgeTokenError::InvalidField("session_id")
        );
        let mut bad_origin = request();
        bad_origin.origin = "messaging.flora-s.net".to_string();
        assert_eq!(
            issue_bridge_token(&store, &bad_origin, 0, [1; BRIDGE_TOKEN_BYTES])
                .await
                .expect_err("origin"),
            BridgeTokenError::InvalidField("origin")
        );
    }

    #[test]
    fn scope_is_an_allow_list() {
        assert!(bridge_scope_allows("/api/fscp/epoch-check"));
        assert!(bridge_scope_allows("/api/fscp/account-password"));
        assert!(bridge_scope_allows("/api/messaging/threads"));
        assert!(bridge_scope_allows("/api/auth/me/e2e-public-key"));
        assert!(bridge_scope_allows(
            "/api/auth/users/7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d/e2e-public-key"
        ));
        assert!(!bridge_scope_allows("/api/auth/me"));
        assert!(!bridge_scope_allows(
            "/api/auth/users/7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d"
        ));
        assert!(!bridge_scope_allows(
            "/api/auth/users/7B0C1A2D-3E4F-4A5B-8C9D-0E1F2A3B4C5D/e2e-public-key"
        ));
        assert!(!bridge_scope_allows(
            "/api/auth/users/../../me/e2e-public-key"
        ));
        assert!(!bridge_scope_allows("/api/fscp/epoch-check/extra"));
        assert!(!bridge_scope_allows("/api/messaging"));
        assert!(!bridge_scope_allows("//api/messaging/threads"));
    }
}
