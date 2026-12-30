#![forbid(unsafe_code)]
//! Host-neutral shell service identity (`aud=flora-api-internal`).
//!
//! The shell presents a short-lived EdDSA compact JWS next to the user session on
//! `flora-api` internal routes. Issuing, refresh and rotation live with the shell
//! (`flora-shell::service_jwt`); this crate owns the verification rules so both the
//! shell (as the issuer's own sanity check) and `flora-api` (as the verifier) use one
//! implementation instead of duplicating the crypto.
//!
//! Rules, matching `flora-shell::service_jwt`:
//!
//! - compact JWS with three base64url-unpadded segments; header `alg=EdDSA`, `typ=JWT`;
//! - `aud` must be [`SERVICE_JWT_AUDIENCE`], `iss` must equal the configured issuer;
//! - `exp > now`, `iat <= exp`, and `exp - iat <=` [`SERVICE_JWT_TTL_SECONDS`];
//! - keys come from a strict [`ServicePublicRing`]: empty ring, empty/duplicate `kid`,
//!   an undecodable key or an unknown `status` is a configuration error (fail closed);
//! - unknown or revoked `kid` is [`ServiceTokenError::UnknownKid`], which is the
//!   probe contract `404` ([`ServiceTokenError::probe_status`]); every other rejection
//!   is `403`.
//!
//! No I/O, no HTTP server, no database: host adapters map the error to their own
//! transport. Tokens and key material are never formatted into `Debug` output.

use std::collections::BTreeMap;
use std::fmt;

use data_encoding::BASE64URL_NOPAD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Audience of the shell → `flora-api` service identity.
pub const SERVICE_JWT_AUDIENCE: &str = "flora-api-internal";

/// Maximum service-token lifetime, seconds.
pub const SERVICE_JWT_TTL_SECONDS: i64 = 5 * 60;

/// Reissue point: 50% of [`SERVICE_JWT_TTL_SECONDS`].
pub const SERVICE_JWT_REFRESH_AFTER_SECONDS: i64 = SERVICE_JWT_TTL_SECONDS / 2;

/// Header carrying the service token on internal shell → `flora-api` calls.
///
/// `flora-client-http` keeps the producer-side literal: the Functional-client
/// category cannot depend on `libs` (tools/architecture.toml `[allowed_edges]`).
pub const SERVICE_TOKEN_HEADER: &str = "x-flora-service-token";

/// Service identity claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceClaims {
    /// Audience; fixed to [`SERVICE_JWT_AUDIENCE`].
    pub aud: String,
    /// Expiry, unix seconds.
    pub exp: i64,
    /// Issued at, unix seconds.
    pub iat: i64,
    /// Issuer: shell deployment.
    pub iss: String,
    /// Subject: shell instance.
    pub sub: String,
}

impl ServiceClaims {
    /// Moment the shell should reissue the token (50% of its lifetime).
    #[must_use]
    pub const fn refresh_at(&self) -> i64 {
        self.iat + SERVICE_JWT_REFRESH_AFTER_SECONDS
    }
}

/// One key of the public ring, in the `PublicKeyEntry` shape served by the shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicePublicKeyEntry {
    /// Key id.
    pub kid: String,
    /// Base64url (no padding) Ed25519 public key.
    pub public_key: String,
    /// `active` or `retiring`; both keep verifying until revoked.
    pub status: String,
}

/// Key status accepted by [`ServicePublicRing`].
const ACTIVE_STATUS: &str = "active";
/// Key status accepted by [`ServicePublicRing`].
const RETIRING_STATUS: &str = "retiring";

/// Public key ring used to verify service tokens.
///
/// Construction is strict: an empty ring, a duplicate or empty `kid`, an
/// undecodable key or an unknown `status` fails with [`ServiceRingError`], so a
/// misconfigured host refuses to start instead of silently verifying nothing.
#[derive(Clone)]
pub struct ServicePublicRing {
    keys: BTreeMap<String, VerifyingKey>,
}

impl ServicePublicRing {
    /// Builds a ring from `PublicKeyEntry`-shaped entries.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceRingError`] for an empty ring, an empty or duplicate `kid`,
    /// an unknown `status` or a key that is not 32 base64url-unpadded bytes.
    pub fn from_entries(
        entries: impl IntoIterator<Item = ServicePublicKeyEntry>,
    ) -> Result<Self, ServiceRingError> {
        let mut keys = BTreeMap::new();
        for entry in entries {
            if entry.kid.trim().is_empty() {
                return Err(ServiceRingError::EmptyKid);
            }
            if entry.status != ACTIVE_STATUS && entry.status != RETIRING_STATUS {
                return Err(ServiceRingError::UnknownStatus {
                    kid: entry.kid,
                    status: entry.status,
                });
            }
            let bytes = BASE64URL_NOPAD
                .decode(entry.public_key.as_bytes())
                .map_err(|_| ServiceRingError::InvalidKey(entry.kid.clone()))?;
            let key = VerifyingKey::from_bytes(
                bytes
                    .as_slice()
                    .try_into()
                    .map_err(|_| ServiceRingError::InvalidKey(entry.kid.clone()))?,
            )
            .map_err(|_| ServiceRingError::InvalidKey(entry.kid.clone()))?;
            if keys.insert(entry.kid.clone(), key).is_some() {
                return Err(ServiceRingError::DuplicateKid(entry.kid));
            }
        }
        if keys.is_empty() {
            return Err(ServiceRingError::EmptyRing);
        }
        Ok(Self { keys })
    }

    /// Verifying key for `kid`, if the ring holds a live key for it.
    #[must_use]
    pub fn verifying_key(&self, kid: &str) -> Option<&VerifyingKey> {
        self.keys.get(kid)
    }

    /// Key ids in the ring, for diagnostics without key material.
    #[must_use]
    pub fn kids(&self) -> Vec<&str> {
        self.keys.keys().map(String::as_str).collect()
    }

    /// Number of live keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether the ring holds no key. A constructed ring is never empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

impl fmt::Debug for ServicePublicRing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServicePublicRing")
            .field("kids", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Public-ring configuration error. Messages never carry key material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceRingError {
    /// The ring has no key at all.
    #[error("service key ring must not be empty")]
    EmptyRing,
    /// A `kid` is empty.
    #[error("service key id must not be empty")]
    EmptyKid,
    /// Two entries share a `kid`.
    #[error("duplicate service key id {0:?}")]
    DuplicateKid(String),
    /// The public key is not a 32-byte base64url-unpadded Ed25519 key.
    #[error("invalid service public key for kid {0:?}")]
    InvalidKey(String),
    /// The entry carries an unknown `status`.
    #[error("unknown status {status:?} for service kid {kid:?}")]
    UnknownStatus {
        /// Key id.
        kid: String,
        /// Rejected status value.
        status: String,
    },
}

/// Service-token failure. Messages never carry token or key material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceTokenError {
    /// Token is not a three-segment compact JWS.
    #[error("malformed service token")]
    MalformedToken,
    /// JWS header is not a valid shell header.
    #[error("invalid service token header")]
    InvalidHeader,
    /// The JWS is not signed with EdDSA.
    #[error("unsupported service token algorithm")]
    UnsupportedAlgorithm,
    /// Key id is unknown or revoked.
    #[error("unknown service kid {0:?}")]
    UnknownKid(String),
    /// Signature verification failed.
    #[error("service token signature rejected")]
    InvalidSignature,
    /// Claims are not a valid payload.
    #[error("invalid service token claims")]
    InvalidClaims,
    /// `aud` is not [`SERVICE_JWT_AUDIENCE`].
    #[error("service token audience mismatch")]
    WrongAudience,
    /// `iss` is not the configured shell deployment.
    #[error("service token issuer mismatch")]
    WrongIssuer,
    /// Token has expired.
    #[error("service token expired")]
    Expired,
    /// Token lifetime exceeds [`SERVICE_JWT_TTL_SECONDS`].
    #[error("service token lifetime exceeds the maximum")]
    LifetimeTooLong,
}

impl ServiceTokenError {
    /// HTTP status of the probe contract.
    ///
    /// An unknown or revoked `kid` is `404` so the deployment does not confirm which
    /// keys exist; absent, malformed, expired or foreign credentials are `403`.
    #[must_use]
    pub const fn probe_status(&self) -> u16 {
        match self {
            Self::UnknownKid(_) => 404,
            Self::MalformedToken
            | Self::InvalidHeader
            | Self::UnsupportedAlgorithm
            | Self::InvalidSignature
            | Self::InvalidClaims
            | Self::WrongAudience
            | Self::WrongIssuer
            | Self::Expired
            | Self::LifetimeTooLong => 403,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct ServiceTokenHeader {
    alg: String,
    kid: String,
    typ: String,
}

/// Verifies a service token against `ring` and `expected_issuer`.
///
/// # Errors
///
/// Returns [`ServiceTokenError`] for malformed tokens, unknown/revoked keys, a bad
/// signature, a wrong audience/issuer, an over-long lifetime or expiry.
pub fn verify_service_token(
    ring: &ServicePublicRing,
    token: &str,
    now: i64,
    expected_issuer: &str,
) -> Result<ServiceClaims, ServiceTokenError> {
    verify_service_token_with(|kid| ring.verifying_key(kid), token, now, expected_issuer)
}

/// Verifies a service token against a caller-supplied key lookup.
///
/// Host adapters that already own a key map (the shell's `KeyRing`) use this to
/// share the verification rules without rebuilding a [`ServicePublicRing`] per call.
///
/// # Errors
///
/// Same as [`verify_service_token`].
pub fn verify_service_token_with<'key, F>(
    lookup: F,
    token: &str,
    now: i64,
    expected_issuer: &str,
) -> Result<ServiceClaims, ServiceTokenError>
where
    F: Fn(&str) -> Option<&'key VerifyingKey>,
{
    let mut parts = token.split('.');
    let (Some(header_segment), Some(payload_segment), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ServiceTokenError::MalformedToken);
    };
    let header_bytes = BASE64URL_NOPAD
        .decode(header_segment.as_bytes())
        .map_err(|_| ServiceTokenError::MalformedToken)?;
    let header: ServiceTokenHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| ServiceTokenError::InvalidHeader)?;
    if header.alg != "EdDSA" || header.typ != "JWT" {
        return Err(ServiceTokenError::UnsupportedAlgorithm);
    }
    let payload_bytes = BASE64URL_NOPAD
        .decode(payload_segment.as_bytes())
        .map_err(|_| ServiceTokenError::MalformedToken)?;
    let signature_bytes = BASE64URL_NOPAD
        .decode(signature.as_bytes())
        .map_err(|_| ServiceTokenError::MalformedToken)?;
    let verifying =
        lookup(&header.kid).ok_or_else(|| ServiceTokenError::UnknownKid(header.kid.clone()))?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| ServiceTokenError::InvalidSignature)?;
    verifying
        .verify(
            format!("{header_segment}.{payload_segment}").as_bytes(),
            &signature,
        )
        .map_err(|_| ServiceTokenError::InvalidSignature)?;
    let claims: ServiceClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| ServiceTokenError::InvalidClaims)?;
    if claims.aud != SERVICE_JWT_AUDIENCE {
        return Err(ServiceTokenError::WrongAudience);
    }
    if claims.iss != expected_issuer {
        return Err(ServiceTokenError::WrongIssuer);
    }
    if claims.sub.is_empty() || claims.iat > claims.exp {
        return Err(ServiceTokenError::InvalidClaims);
    }
    if claims.exp - claims.iat > SERVICE_JWT_TTL_SECONDS {
        return Err(ServiceTokenError::LifetimeTooLong);
    }
    if claims.exp <= now {
        return Err(ServiceTokenError::Expired);
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const KID: &str = "kid-a";
    const ISSUER: &str = "shell-social";

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn entry(kid: &str, status: &str, key: &SigningKey) -> ServicePublicKeyEntry {
        ServicePublicKeyEntry {
            kid: kid.to_string(),
            public_key: BASE64URL_NOPAD.encode(key.verifying_key().as_bytes()),
            status: status.to_string(),
        }
    }

    fn ring(seed: u8) -> ServicePublicRing {
        ServicePublicRing::from_entries([entry(KID, "active", &signing_key(seed))]).expect("ring")
    }

    fn claims(now: i64) -> ServiceClaims {
        ServiceClaims {
            aud: SERVICE_JWT_AUDIENCE.to_string(),
            exp: now + SERVICE_JWT_TTL_SECONDS,
            iat: now,
            iss: ISSUER.to_string(),
            sub: "shell-social-1".to_string(),
        }
    }

    fn sign(claims: &ServiceClaims, kid: &str, alg: &str, key: &SigningKey) -> String {
        let header = serde_json::to_vec(&serde_json::json!({
            "alg": alg,
            "kid": kid,
            "typ": "JWT",
        }))
        .expect("header");
        let payload = serde_json::to_vec(claims).expect("payload");
        let signed = format!(
            "{}.{}",
            BASE64URL_NOPAD.encode(&header),
            BASE64URL_NOPAD.encode(&payload)
        );
        let signature = key.sign(signed.as_bytes());
        format!("{signed}.{}", BASE64URL_NOPAD.encode(&signature.to_bytes()))
    }

    #[test]
    fn verifies_a_valid_service_token() {
        let key = signing_key(7);
        let token = sign(&claims(1_000), KID, "EdDSA", &key);
        let verified = verify_service_token(&ring(7), &token, 1_010, ISSUER).expect("verify");
        assert_eq!(verified.sub, "shell-social-1");
        assert_eq!(verified.refresh_at(), 1_150);
        assert_eq!(verified.exp, 1_000 + SERVICE_JWT_TTL_SECONDS);
    }

    #[test]
    fn ring_construction_fails_closed() {
        let key = signing_key(7);
        assert_eq!(
            ServicePublicRing::from_entries(Vec::new()).expect_err("empty ring"),
            ServiceRingError::EmptyRing
        );
        assert_eq!(
            ServicePublicRing::from_entries([entry(" ", "active", &key)]).expect_err("empty kid"),
            ServiceRingError::EmptyKid
        );
        assert_eq!(
            ServicePublicRing::from_entries([
                entry(KID, "active", &key),
                entry(KID, "retiring", &key),
            ])
            .expect_err("duplicate kid"),
            ServiceRingError::DuplicateKid(KID.to_string())
        );
        assert_eq!(
            ServicePublicRing::from_entries([entry(KID, "revoked", &key)]).expect_err("status"),
            ServiceRingError::UnknownStatus {
                kid: KID.to_string(),
                status: "revoked".to_string(),
            }
        );
        assert_eq!(
            ServicePublicRing::from_entries([ServicePublicKeyEntry {
                kid: KID.to_string(),
                public_key: "not-base64url!".to_string(),
                status: "active".to_string(),
            }])
            .expect_err("base64"),
            ServiceRingError::InvalidKey(KID.to_string())
        );
        assert_eq!(
            ServicePublicRing::from_entries([ServicePublicKeyEntry {
                kid: KID.to_string(),
                public_key: BASE64URL_NOPAD.encode(&[1_u8; 31]),
                status: "active".to_string(),
            }])
            .expect_err("key length"),
            ServiceRingError::InvalidKey(KID.to_string())
        );
    }

    #[test]
    fn retired_status_still_verifies_and_debug_hides_keys() {
        let key = signing_key(7);
        let ring = ServicePublicRing::from_entries([
            entry(KID, "retiring", &key),
            entry("kid-b", "active", &signing_key(9)),
        ])
        .expect("ring");
        let token = sign(&claims(1_000), KID, "EdDSA", &key);
        verify_service_token(&ring, &token, 1_010, ISSUER).expect("retiring key");
        let debug = format!("{ring:?}");
        assert!(debug.contains(KID));
        assert!(
            !debug.contains(&BASE64URL_NOPAD.encode(key.verifying_key().as_bytes())),
            "public ring Debug must not print key bytes"
        );
        assert_eq!(ring.len(), 2);
        assert!(!ring.is_empty());
        assert!(ring.verifying_key("kid-missing").is_none());
    }

    #[test]
    fn rejects_audience_issuer_expiry_lifetime_and_algorithm() {
        let key = signing_key(7);
        let ring = ring(7);
        let token = sign(&claims(1_000), KID, "EdDSA", &key);
        assert_eq!(
            verify_service_token(&ring, &token, 1_010, "shell-gov").expect_err("issuer"),
            ServiceTokenError::WrongIssuer
        );
        assert_eq!(
            verify_service_token(&ring, &token, 1_300, ISSUER).expect_err("expired"),
            ServiceTokenError::Expired
        );

        let mut foreign = claims(1_000);
        foreign.aud = "web-form".to_string();
        assert_eq!(
            verify_service_token(&ring, &sign(&foreign, KID, "EdDSA", &key), 1_010, ISSUER)
                .expect_err("aud"),
            ServiceTokenError::WrongAudience
        );

        let mut long = claims(1_000);
        long.exp = 1_000 + SERVICE_JWT_TTL_SECONDS + 1;
        assert_eq!(
            verify_service_token(&ring, &sign(&long, KID, "EdDSA", &key), 1_010, ISSUER)
                .expect_err("lifetime"),
            ServiceTokenError::LifetimeTooLong
        );

        assert_eq!(
            verify_service_token(
                &ring,
                &sign(&claims(1_000), KID, "HS256", &key),
                1_010,
                ISSUER
            )
            .expect_err("alg"),
            ServiceTokenError::UnsupportedAlgorithm
        );
    }

    #[test]
    fn rejects_malformed_tampered_and_unknown_kid() {
        let key = signing_key(7);
        let ring = ring(7);
        assert_eq!(
            verify_service_token(&ring, "not-a-jwt", 1_010, ISSUER).expect_err("malformed"),
            ServiceTokenError::MalformedToken
        );
        let token = sign(&claims(1_000), KID, "EdDSA", &key);
        let foreign = sign(&claims(1_000), KID, "EdDSA", &signing_key(3));
        assert_eq!(
            verify_service_token(&ring, &foreign, 1_010, ISSUER).expect_err("signature"),
            ServiceTokenError::InvalidSignature
        );
        assert_eq!(
            verify_service_token(
                &ring,
                &sign(&claims(1_000), "kid-unknown", "EdDSA", &key),
                1_010,
                ISSUER
            )
            .expect_err("kid"),
            ServiceTokenError::UnknownKid("kid-unknown".to_string())
        );

        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut payload = BASE64URL_NOPAD
            .decode(parts[1].as_bytes())
            .expect("payload");
        payload[0] ^= 1;
        parts[1] = BASE64URL_NOPAD.encode(&payload);
        assert_eq!(
            verify_service_token(&ring, &parts.join("."), 1_010, ISSUER).expect_err("tampered"),
            ServiceTokenError::InvalidSignature
        );
    }

    #[test]
    fn probe_status_maps_unknown_kid_to_404() {
        assert_eq!(
            ServiceTokenError::UnknownKid("kid".to_string()).probe_status(),
            404
        );
        for error in [
            ServiceTokenError::MalformedToken,
            ServiceTokenError::InvalidHeader,
            ServiceTokenError::UnsupportedAlgorithm,
            ServiceTokenError::InvalidSignature,
            ServiceTokenError::InvalidClaims,
            ServiceTokenError::WrongAudience,
            ServiceTokenError::WrongIssuer,
            ServiceTokenError::Expired,
            ServiceTokenError::LifetimeTooLong,
        ] {
            assert_eq!(error.probe_status(), 403, "{error}");
        }
    }

    #[test]
    fn lookup_variant_shares_the_verification_rules() {
        let key = signing_key(7);
        let token = sign(&claims(1_000), KID, "EdDSA", &key);
        let expected = key.verifying_key();
        let verified = verify_service_token_with(
            |kid| (kid == KID).then_some(&expected),
            &token,
            1_010,
            ISSUER,
        )
        .expect("verify");
        assert_eq!(verified.iss, ISSUER);
        assert_eq!(
            verify_service_token_with(|_| None, &token, 1_010, ISSUER).expect_err("lookup"),
            ServiceTokenError::UnknownKid(KID.to_string())
        );
    }
}
