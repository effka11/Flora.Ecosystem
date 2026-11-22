//! Shell service identity guard for `flora-api` internal routes (§9 partition).
//!
//! Only the shell calls `/_internal/*`: a missing, malformed, expired or
//! wrong-audience/issuer credential is `403`; an unknown or revoked `kid` is `404`
//! so the host does not confirm which keys exist. Public paths are untouched — the
//! guard passes every non-internal request through.
//!
//! Verification rules live in `service_auth` (shared with `flora-shell`); this module
//! only reads the config, maps the probe status and mounts the middleware. Tokens and
//! key material are never logged.
//!
//! Config (flat ASP.NET keys, see [`crate::host_config`]):
//!
//! - `Api:Internal:Enabled` — mount the guard; a non-boolean value is a start error;
//! - `Api:ServiceToken:Issuers` — non-empty `iss` allowlist when the guard is enabled;
//! - `Api:ServiceToken:Keys` — JSON array of `{ kid, public_key, status }` entries.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use flora_shared::config::FloraConfig;
use serde_json::json;
use service_auth::{
    SERVICE_TOKEN_HEADER, ServiceClaims, ServicePublicKeyEntry, ServicePublicRing,
    ServiceTokenError, verify_service_token,
};

/// Switch that mounts the guard on `/_internal/*`.
pub const INTERNAL_ENABLED_KEY: &str = "Api:Internal:Enabled";
/// `iss` allowlist for the shell service identity.
pub const SERVICE_ISSUERS_KEY: &str = "Api:ServiceToken:Issuers";
/// JSON array of `{ kid, public_key, status }` verifying keys.
pub const SERVICE_KEYS_KEY: &str = "Api:ServiceToken:Keys";

/// Prefix of the shell-only control plane (§9, §2 `web-upstream-trust`).
pub const INTERNAL_PREFIX: &str = "/_internal/";

/// Whether a path belongs to the shell-only internal surface.
///
/// The bare `/_internal` counts too: it has no route, and treating it as public
/// would let it reach the gateway fallback instead of the local `403`/`404`.
#[must_use]
pub fn is_internal_path(path: &str) -> bool {
    path == "/_internal" || path.starts_with(INTERNAL_PREFIX)
}

/// Guard state for `/_internal/*`.
#[derive(Clone)]
pub struct ServiceGuard {
    ring: ServicePublicRing,
    issuers: Vec<String>,
}

impl ServiceGuard {
    /// Builds the guard from the host config.
    ///
    /// `Ok(None)` means the guard is disabled ([`INTERNAL_ENABLED_KEY`] absent/false)
    /// and internal paths keep their pre-partition behavior. An enabled guard with an
    /// empty issuer list, missing/invalid keys or an invalid key ring is a start error.
    ///
    /// # Errors
    ///
    /// Returns an error for a non-boolean switch, an empty `iss` allowlist, missing or
    /// malformed key JSON, or a ring that fails closed (empty/duplicate/unknown status).
    pub fn from_config(cfg: &FloraConfig) -> anyhow::Result<Option<Self>> {
        let enabled = match cfg.get(INTERNAL_ENABLED_KEY).map(str::trim) {
            None | Some("") => false,
            Some(raw) if raw.eq_ignore_ascii_case("true") => true,
            Some(raw) if raw.eq_ignore_ascii_case("false") => false,
            Some(raw) => {
                anyhow::bail!("{INTERNAL_ENABLED_KEY} = {raw:?} не boolean — нужен true/false")
            }
        };
        if !enabled {
            return Ok(None);
        }

        let issuers: Vec<String> = cfg
            .get_string_array(SERVICE_ISSUERS_KEY)
            .into_iter()
            .map(|issuer| issuer.trim().to_string())
            .filter(|issuer| !issuer.is_empty())
            .collect();
        if issuers.is_empty() {
            anyhow::bail!(
                "{INTERNAL_ENABLED_KEY}=true, но {SERVICE_ISSUERS_KEY} пуст — internal routes без iss allowlist не монтируются"
            );
        }

        let raw = cfg.get_non_empty(SERVICE_KEYS_KEY).ok_or_else(|| {
            anyhow::anyhow!(
                "{INTERNAL_ENABLED_KEY}=true, но {SERVICE_KEYS_KEY} не задан — ключи shell service identity обязательны"
            )
        })?;
        let entries: Vec<ServicePublicKeyEntry> = serde_json::from_str(raw).map_err(|error| {
            anyhow::anyhow!("{SERVICE_KEYS_KEY}: некорректный JSON публичного ring: {error}")
        })?;
        let ring = ServicePublicRing::from_entries(entries)
            .map_err(|error| anyhow::anyhow!("{SERVICE_KEYS_KEY}: {error}"))?;

        Ok(Some(Self { ring, issuers }))
    }

    /// Verifies a token against the ring and the `iss` allowlist.
    ///
    /// Signature/audience/expiry failures are returned as is; a valid token whose
    /// `iss` is outside the allowlist is [`ServiceTokenError::WrongIssuer`].
    fn validate(&self, token: &str, now: i64) -> Result<ServiceClaims, ServiceTokenError> {
        let mut issuer_mismatch = None;
        for issuer in &self.issuers {
            match verify_service_token(&self.ring, token, now, issuer) {
                Ok(claims) => return Ok(claims),
                Err(error @ ServiceTokenError::WrongIssuer) => {
                    issuer_mismatch.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(issuer_mismatch.unwrap_or(ServiceTokenError::WrongIssuer))
    }
}

impl fmt::Debug for ServiceGuard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceGuard")
            .field("kids", &self.ring.kids())
            .field("issuers", &self.issuers)
            .finish()
    }
}

/// Rejects non-shell callers on `/_internal/*`; other paths pass through.
///
/// Mount with `axum::middleware::from_fn_with_state` on the shell-facing listener,
/// outside the gateway fallback so an unknown internal path never reaches upstream.
pub async fn require_service_identity(
    State(guard): State<ServiceGuard>,
    request: Request,
    next: Next,
) -> Response {
    if !is_internal_path(request.uri().path()) {
        return next.run(request).await;
    }
    let token = request
        .headers()
        .get(SERVICE_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    let Some(token) = token else {
        return rejection(StatusCode::FORBIDDEN);
    };
    match guard.validate(token, unix_now()) {
        Ok(_) => next.run(request).await,
        Err(error) => {
            rejection(StatusCode::from_u16(error.probe_status()).unwrap_or(StatusCode::FORBIDDEN))
        }
    }
}

fn rejection(status: StatusCode) -> Response {
    let mut response = (
        status,
        Json(json!({ "error": "shell service identity required" })),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use flora_shared::config::FloraConfig;

    fn key_entry(kid: &str, status: &str, seed: u8) -> serde_json::Value {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        json!({
            "kid": kid,
            "public_key": data_encoding::BASE64URL_NOPAD.encode(
                signing.verifying_key().as_bytes()
            ),
            "status": status,
        })
    }

    fn config(root: serde_json::Value) -> FloraConfig {
        FloraConfig::from_layers("Production", &[root], &[])
    }

    fn enabled_config(keys: serde_json::Value) -> FloraConfig {
        config(json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": {
                    "Issuers": ["shell-social"],
                    "Keys": keys.to_string(),
                },
            },
        }))
    }

    #[test]
    fn internal_prefix_matches_bare_and_nested_paths() {
        for path in ["/_internal", "/_internal/", "/_internal/media/sign"] {
            assert!(is_internal_path(path), "{path}");
        }
        for path in ["/_internals", "/api/feed", "/"] {
            assert!(!is_internal_path(path), "{path}");
        }
    }

    #[test]
    fn disabled_switch_keeps_the_previous_behavior() {
        assert!(
            ServiceGuard::from_config(&FloraConfig::default())
                .expect("disabled")
                .is_none()
        );
        let cfg = config(json!({ "Api": { "Internal": { "Enabled": false } } }));
        assert!(ServiceGuard::from_config(&cfg).expect("false").is_none());
    }

    #[test]
    fn non_boolean_switch_is_a_start_error() {
        let cfg = config(json!({ "Api": { "Internal": { "Enabled": "yes" } } }));
        assert!(ServiceGuard::from_config(&cfg).is_err());
    }

    #[test]
    fn enabled_guard_requires_issuers_and_keys() {
        let no_issuers = config(json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": { "Keys": json!([key_entry("kid-a", "active", 7)]).to_string() },
            },
        }));
        assert!(ServiceGuard::from_config(&no_issuers).is_err());

        let blank_issuer = config(json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": {
                    "Issuers": [" "],
                    "Keys": json!([key_entry("kid-a", "active", 7)]).to_string(),
                },
            },
        }));
        assert!(ServiceGuard::from_config(&blank_issuer).is_err());

        let no_keys = config(json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": { "Issuers": ["shell-social"] },
            },
        }));
        assert!(ServiceGuard::from_config(&no_keys).is_err());
    }

    #[test]
    fn enabled_guard_fails_closed_on_a_bad_ring() {
        for keys in [
            json!([]),
            json!([
                key_entry("kid-a", "active", 7),
                key_entry("kid-a", "retiring", 9)
            ]),
            json!([key_entry("kid-a", "revoked", 7)]),
            json!([{ "kid": "kid-a", "public_key": "not-base64url!", "status": "active" }]),
            json!([{ "kid": "kid-a", "public_key": "", "status": "active" }]),
        ] {
            assert!(
                ServiceGuard::from_config(&enabled_config(keys.clone())).is_err(),
                "{keys}"
            );
        }

        let not_json = config(json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": {
                    "Issuers": ["shell-social"],
                    "Keys": "not-json",
                },
            },
        }));
        assert!(ServiceGuard::from_config(&not_json).is_err());
    }

    #[test]
    fn valid_config_builds_a_ring_without_printing_keys() {
        let cfg = enabled_config(json!([
            key_entry("kid-a", "active", 7),
            key_entry("kid-b", "retiring", 9),
        ]));
        let guard = ServiceGuard::from_config(&cfg)
            .expect("config")
            .expect("enabled");
        let debug = format!("{guard:?}");
        assert!(debug.contains("kid-a"));
        assert!(debug.contains("shell-social"));
        assert!(
            !debug.contains(
                &data_encoding::BASE64URL_NOPAD.encode(
                    SigningKey::from_bytes(&[7_u8; 32])
                        .verifying_key()
                        .as_bytes()
                )
            )
        );
    }
}
