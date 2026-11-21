//! Short-lived shell service JWT for `flora-api` internal routes.
//!
//! The shell presents its own identity next to the user session: an EdDSA
//! compact JWS with `aud=flora-api-internal`, `iss` = shell deployment,
//! `sub` = shell instance and a TTL of at most [`SERVICE_JWT_TTL_SECONDS`].
//! The token is re-issued at 50% of its lifetime
//! ([`SERVICE_JWT_REFRESH_AFTER_SECONDS`]); a retired key keeps verifying for
//! [`SERVICE_JWT_OVERLAP_SECONDS`] before it can be revoked.
//!
//! `flora-api` rejects anything that is not the shell: a missing or invalid
//! credential gets `403`, an unknown/revoked `kid` gets `404`
//! ([`probe_status`]). Tokens and key material are never formatted into logs:
//! the provider's `Debug` prints only the service identity.

use std::fmt;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use data_encoding::BASE64URL_NOPAD;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::token_ring::{KeyRing, RingError};

/// Audience of the shell → `flora-api` service identity.
pub const SERVICE_JWT_AUDIENCE: &str = "flora-api-internal";

/// Maximum service-token lifetime, seconds.
pub const SERVICE_JWT_TTL_SECONDS: i64 = 5 * 60;

/// Reissue point: 50% of [`SERVICE_JWT_TTL_SECONDS`].
pub const SERVICE_JWT_REFRESH_AFTER_SECONDS: i64 = SERVICE_JWT_TTL_SECONDS / 2;

/// Minimum time a rotated key keeps verifying (`TTL + 60 s`).
pub const SERVICE_JWT_OVERLAP_SECONDS: i64 = SERVICE_JWT_TTL_SECONDS + 60;

/// Earliest moment a key rotated at `rotated_at` may be revoked: every token
/// it signed has expired by then, plus the 60-second margin.
#[must_use]
pub const fn overlap_deadline(rotated_at: i64) -> i64 {
    rotated_at + SERVICE_JWT_OVERLAP_SECONDS
}

/// Header carrying the service token on internal shell → `flora-api` calls.
pub use flora_client_http::SERVICE_TOKEN_HEADER;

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

/// Identity the shell signs for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceSubject {
    /// Shell deployment, e.g. `shell-social`.
    pub iss: String,
    /// Shell instance.
    pub sub: String,
}

impl ServiceSubject {
    /// Validates the identity fields.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceJwtError::EmptySubject`] when a field is empty.
    pub fn new(iss: impl Into<String>, sub: impl Into<String>) -> Result<Self, ServiceJwtError> {
        let subject = Self {
            iss: iss.into(),
            sub: sub.into(),
        };
        if subject.iss.is_empty() || subject.sub.is_empty() {
            return Err(ServiceJwtError::EmptySubject);
        }
        Ok(subject)
    }
}

/// Service-token failure. Messages never carry token or key material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceJwtError {
    /// `iss`/`sub` are empty.
    #[error("service identity fields must not be empty")]
    EmptySubject,
    /// TTL is not positive or exceeds [`SERVICE_JWT_TTL_SECONDS`].
    #[error("service jwt ttl outside the allowed range, got {0}")]
    InvalidTtl(i64),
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
    /// The ring cannot sign.
    #[error("service token signing failed: {0}")]
    Signer(String),
}

impl From<RingError> for ServiceJwtError {
    fn from(error: RingError) -> Self {
        match error {
            RingError::UnknownKid(kid) => Self::UnknownKid(kid),
            RingError::InvalidSignature | RingError::MalformedSignature => Self::InvalidSignature,
            RingError::Signer(message) => Self::Signer(message),
            other => Self::Signer(other.to_string()),
        }
    }
}

/// HTTP status for a rejected non-shell caller.
///
/// Absent, malformed, expired or wrong-audience credentials are `403`; an
/// unknown or revoked `kid` is `404` so the deployment does not confirm which
/// keys exist.
#[must_use]
pub const fn probe_status(error: &ServiceJwtError) -> StatusCode {
    match error {
        ServiceJwtError::UnknownKid(_) => StatusCode::NOT_FOUND,
        _ => StatusCode::FORBIDDEN,
    }
}

/// Current unix time for host adapters.
#[must_use]
pub fn unix_now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

/// Normalizes the caller-supplied TTL.
///
/// # Errors
///
/// Returns [`ServiceJwtError::InvalidTtl`] outside `1..=SERVICE_JWT_TTL_SECONDS`.
pub fn validate_service_ttl(ttl_seconds: i64) -> Result<i64, ServiceJwtError> {
    if !(1..=SERVICE_JWT_TTL_SECONDS).contains(&ttl_seconds) {
        return Err(ServiceJwtError::InvalidTtl(ttl_seconds));
    }
    Ok(ttl_seconds)
}

#[derive(Serialize, Deserialize)]
struct ServiceJwtHeader {
    alg: String,
    kid: String,
    typ: String,
}

impl KeyRing {
    /// Signs a service JWT valid for `ttl_seconds`.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceJwtError`] for an invalid TTL, empty identity or a
    /// signing failure.
    pub fn issue_service_jwt(
        &self,
        subject: &ServiceSubject,
        now: i64,
        ttl_seconds: i64,
    ) -> Result<(String, ServiceClaims), ServiceJwtError> {
        let ttl_seconds = validate_service_ttl(ttl_seconds)?;
        if subject.iss.is_empty() || subject.sub.is_empty() {
            return Err(ServiceJwtError::EmptySubject);
        }
        let claims = ServiceClaims {
            aud: SERVICE_JWT_AUDIENCE.to_string(),
            exp: now + ttl_seconds,
            iat: now,
            iss: subject.iss.clone(),
            sub: subject.sub.clone(),
        };
        let header = ServiceJwtHeader {
            alg: "EdDSA".to_string(),
            kid: self.active_kid().to_string(),
            typ: "JWT".to_string(),
        };
        let header = serde_json::to_vec(&header).map_err(|_| ServiceJwtError::InvalidHeader)?;
        let payload = serde_json::to_vec(&claims).map_err(|_| ServiceJwtError::InvalidClaims)?;
        let signed = format!(
            "{}.{}",
            BASE64URL_NOPAD.encode(&header),
            BASE64URL_NOPAD.encode(&payload)
        );
        let (_, signature) = self
            .sign_payload(signed.as_bytes())
            .map_err(ServiceJwtError::from)?;
        let token = format!("{signed}.{}", BASE64URL_NOPAD.encode(&signature));
        Ok((token, claims))
    }
}

/// Verifies a service JWT issued by `expected_issuer`.
///
/// # Errors
///
/// Returns [`ServiceJwtError`] for malformed tokens, unknown/revoked keys, a
/// bad signature, a wrong audience/issuer, an over-long lifetime or expiry.
pub fn verify_service_jwt(
    ring: &KeyRing,
    token: &str,
    now: i64,
    expected_issuer: &str,
) -> Result<ServiceClaims, ServiceJwtError> {
    let mut parts = token.split('.');
    let (Some(header_segment), Some(payload_segment), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ServiceJwtError::MalformedToken);
    };
    let header_bytes = BASE64URL_NOPAD
        .decode(header_segment.as_bytes())
        .map_err(|_| ServiceJwtError::MalformedToken)?;
    let header: ServiceJwtHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| ServiceJwtError::InvalidHeader)?;
    if header.alg != "EdDSA" || header.typ != "JWT" {
        return Err(ServiceJwtError::UnsupportedAlgorithm);
    }
    let payload_bytes = BASE64URL_NOPAD
        .decode(payload_segment.as_bytes())
        .map_err(|_| ServiceJwtError::MalformedToken)?;
    let signature_bytes = BASE64URL_NOPAD
        .decode(signature.as_bytes())
        .map_err(|_| ServiceJwtError::MalformedToken)?;
    ring.verify_payload(
        &header.kid,
        format!("{header_segment}.{payload_segment}").as_bytes(),
        &signature_bytes,
    )
    .map_err(ServiceJwtError::from)?;
    let claims: ServiceClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| ServiceJwtError::InvalidClaims)?;
    if claims.aud != SERVICE_JWT_AUDIENCE {
        return Err(ServiceJwtError::WrongAudience);
    }
    if claims.iss != expected_issuer {
        return Err(ServiceJwtError::WrongIssuer);
    }
    if claims.sub.is_empty() || claims.iat > claims.exp {
        return Err(ServiceJwtError::InvalidClaims);
    }
    if claims.exp - claims.iat > SERVICE_JWT_TTL_SECONDS {
        return Err(ServiceJwtError::LifetimeTooLong);
    }
    if claims.exp <= now {
        return Err(ServiceJwtError::Expired);
    }
    Ok(claims)
}

/// Cached service token with reissue at 50% of its lifetime.
pub struct ServiceTokenProvider {
    ring: Arc<KeyRing>,
    subject: ServiceSubject,
    ttl_seconds: i64,
    cached: Mutex<Option<CachedServiceToken>>,
}

struct CachedServiceToken {
    claims: ServiceClaims,
    token: String,
}

impl ServiceTokenProvider {
    /// Builds a provider.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceJwtError`] for an empty identity or an invalid TTL.
    pub fn new(
        ring: Arc<KeyRing>,
        subject: ServiceSubject,
        ttl_seconds: i64,
    ) -> Result<Self, ServiceJwtError> {
        Ok(Self {
            ring,
            subject,
            ttl_seconds: validate_service_ttl(ttl_seconds)?,
            cached: Mutex::new(None),
        })
    }

    /// Returns the token for `now`, reissuing when the 50% mark is reached.
    ///
    /// # Errors
    ///
    /// Returns [`ServiceJwtError`] when signing fails.
    pub fn token(&self, now: i64) -> Result<String, ServiceJwtError> {
        let mut cached = self
            .cached
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(current) = cached.as_ref()
            && now < current.claims.refresh_at()
        {
            return Ok(current.token.clone());
        }
        let (token, claims) = self
            .ring
            .issue_service_jwt(&self.subject, now, self.ttl_seconds)?;
        *cached = Some(CachedServiceToken {
            claims,
            token: token.clone(),
        });
        Ok(token)
    }
}

impl fmt::Debug for ServiceTokenProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceTokenProvider")
            .field("kid", &self.ring.active_kid())
            .field("iss", &self.subject.iss)
            .field("sub", &self.subject.sub)
            .field("ttl_seconds", &self.ttl_seconds)
            .finish_non_exhaustive()
    }
}

/// Guard state for internal routes that only the shell may call.
#[derive(Clone)]
pub struct ServiceAuth {
    ring: Arc<KeyRing>,
    expected_issuer: String,
}

impl ServiceAuth {
    /// Builds the guard for one shell deployment.
    #[must_use]
    pub fn new(ring: Arc<KeyRing>, expected_issuer: impl Into<String>) -> Self {
        Self {
            ring,
            expected_issuer: expected_issuer.into(),
        }
    }
}

impl fmt::Debug for ServiceAuth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServiceAuth")
            .field("kid", &self.ring.active_kid())
            .field("expected_issuer", &self.expected_issuer)
            .finish()
    }
}

/// Rejects callers that do not present a valid shell service JWT.
///
/// Mount with `axum::middleware::from_fn_with_state(ServiceAuth::new(..),
/// require_service_identity)` on the internal listener only.
pub async fn require_service_identity(
    State(auth): State<ServiceAuth>,
    request: Request,
    next: Next,
) -> Response {
    let token = request
        .headers()
        .get(SERVICE_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    let Some(token) = token else {
        return rejection(StatusCode::FORBIDDEN);
    };
    match verify_service_jwt(&auth.ring, token, unix_now(), &auth.expected_issuer) {
        Ok(_) => next.run(request).await,
        Err(error) => rejection(probe_status(&error)),
    }
}

fn rejection(status: StatusCode) -> Response {
    let mut response = (
        status,
        Json(json!({ "error": "shell service identity required" })),
    )
        .into_response();
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::routing::post;
    use ed25519_dalek::SigningKey;
    use http::{Request as HttpRequest, StatusCode};
    use tower::util::ServiceExt;

    fn ring(seed: u8) -> Arc<KeyRing> {
        Arc::new(KeyRing::new("kid-a", SigningKey::from_bytes(&[seed; 32])).expect("ring"))
    }

    fn subject() -> ServiceSubject {
        ServiceSubject::new("shell-social", "shell-social-1").expect("subject")
    }

    fn token_at(ring: &KeyRing, now: i64) -> String {
        ring.issue_service_jwt(&subject(), now, SERVICE_JWT_TTL_SECONDS)
            .expect("issue")
            .0
    }

    #[test]
    fn issues_and_verifies_the_service_identity() {
        let ring = ring(7);
        let (token, claims) = ring
            .issue_service_jwt(&subject(), 1_000, SERVICE_JWT_TTL_SECONDS)
            .expect("issue");
        assert_eq!(claims.aud, SERVICE_JWT_AUDIENCE);
        assert_eq!(claims.exp, 1_000 + SERVICE_JWT_TTL_SECONDS);
        let verified = verify_service_jwt(&ring, &token, 1_010, "shell-social").expect("verify");
        assert_eq!(verified.sub, "shell-social-1");
        assert_eq!(verified.refresh_at(), 1_150);
        assert_eq!(SERVICE_JWT_OVERLAP_SECONDS, SERVICE_JWT_TTL_SECONDS + 60);
        assert_eq!(overlap_deadline(1_000), 1_360);
    }

    #[test]
    fn rejects_ttl_above_the_cap() {
        let ring = ring(7);
        assert_eq!(
            ring.issue_service_jwt(&subject(), 1_000, SERVICE_JWT_TTL_SECONDS + 1)
                .expect_err("ttl"),
            ServiceJwtError::InvalidTtl(SERVICE_JWT_TTL_SECONDS + 1)
        );
        assert!(matches!(
            ServiceSubject::new("", "instance"),
            Err(ServiceJwtError::EmptySubject)
        ));
    }

    #[test]
    fn rejects_audience_issuer_expiry_and_tampering() {
        let ring = ring(7);
        let token = token_at(&ring, 1_000);
        assert_eq!(
            verify_service_jwt(&ring, &token, 1_010, "shell-gov").expect_err("issuer"),
            ServiceJwtError::WrongIssuer
        );
        assert_eq!(
            verify_service_jwt(&ring, &token, 1_300, "shell-social").expect_err("expired"),
            ServiceJwtError::Expired
        );
        assert!(matches!(
            verify_service_jwt(&ring, "not-a-jwt", 1_010, "shell-social"),
            Err(ServiceJwtError::MalformedToken)
        ));

        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut payload = BASE64URL_NOPAD
            .decode(parts[1].as_bytes())
            .expect("payload");
        payload[0] ^= 1;
        parts[1] = BASE64URL_NOPAD.encode(&payload);
        assert!(matches!(
            verify_service_jwt(&ring, &parts.join("."), 1_010, "shell-social"),
            Err(ServiceJwtError::InvalidSignature)
        ));
    }

    #[test]
    fn rejects_foreign_audience_and_overlong_lifetime() {
        let ring = ring(7);
        let sign = |claims: ServiceClaims, header: ServiceJwtHeader| {
            let header = serde_json::to_vec(&header).expect("header");
            let payload = serde_json::to_vec(&claims).expect("payload");
            let signed = format!(
                "{}.{}",
                BASE64URL_NOPAD.encode(&header),
                BASE64URL_NOPAD.encode(&payload)
            );
            let (_, signature) = ring.sign_payload(signed.as_bytes()).expect("sign");
            format!("{signed}.{}", BASE64URL_NOPAD.encode(&signature))
        };
        let header = || ServiceJwtHeader {
            alg: "EdDSA".to_string(),
            kid: "kid-a".to_string(),
            typ: "JWT".to_string(),
        };
        let mut claims = ServiceClaims {
            aud: "web-form".to_string(),
            exp: 1_300,
            iat: 1_000,
            iss: "shell-social".to_string(),
            sub: "instance".to_string(),
        };
        assert_eq!(
            verify_service_jwt(
                &ring,
                &sign(claims.clone(), header()),
                1_010,
                "shell-social"
            )
            .expect_err("aud"),
            ServiceJwtError::WrongAudience
        );
        claims.aud = SERVICE_JWT_AUDIENCE.to_string();
        claims.exp = 1_000 + SERVICE_JWT_TTL_SECONDS + 1;
        assert_eq!(
            verify_service_jwt(
                &ring,
                &sign(claims.clone(), header()),
                1_010,
                "shell-social"
            )
            .expect_err("lifetime"),
            ServiceJwtError::LifetimeTooLong
        );
        let mut header = header();
        header.alg = "HS256".to_string();
        claims.exp = 1_300;
        assert_eq!(
            verify_service_jwt(&ring, &sign(claims, header), 1_010, "shell-social")
                .expect_err("alg"),
            ServiceJwtError::UnsupportedAlgorithm
        );
    }

    #[test]
    fn provider_reissues_at_half_life_and_rotates_overlap() {
        let ring = ring(7);
        let provider =
            ServiceTokenProvider::new(Arc::clone(&ring), subject(), SERVICE_JWT_TTL_SECONDS)
                .expect("provider");
        let first = provider.token(1_000).expect("first");
        assert_eq!(provider.token(1_149).expect("cached"), first);
        let refreshed = provider.token(1_150).expect("refreshed");
        assert_ne!(refreshed, first);
        assert!(verify_service_jwt(&ring, &first, 1_160, "shell-social").is_ok());

        let mut rotated = KeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring");
        rotated
            .rotate("kid-b", SigningKey::from_bytes(&[9_u8; 32]))
            .expect("rotate");
        assert!(verify_service_jwt(&rotated, &first, 1_160, "shell-social").is_ok());
        rotated.revoke("kid-a").expect("revoke");
        assert_eq!(
            verify_service_jwt(&rotated, &first, 1_160, "shell-social").expect_err("revoked"),
            ServiceJwtError::UnknownKid("kid-a".to_string())
        );
    }

    #[test]
    fn provider_debug_has_no_token_material() {
        let provider = ServiceTokenProvider::new(ring(7), subject(), SERVICE_JWT_TTL_SECONDS)
            .expect("provider");
        let token = provider.token(1_000).expect("token");
        let debug = format!("{provider:?}");
        assert!(debug.contains("shell-social"));
        assert!(!debug.contains(&token));
    }

    async fn probe(app: Router, headers: &[(&str, String)]) -> StatusCode {
        let mut builder = HttpRequest::builder()
            .method("POST")
            .uri("/_internal/probe");
        for (name, value) in headers {
            builder = builder.header(*name, value);
        }
        app.oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("response")
            .status()
    }

    fn guarded_app(ring: Arc<KeyRing>) -> Router {
        Router::new()
            .route(
                "/_internal/probe",
                post(|| async { StatusCode::NO_CONTENT }),
            )
            .route_layer(axum::middleware::from_fn_with_state(
                ServiceAuth::new(ring, "shell-social"),
                require_service_identity,
            ))
    }

    #[tokio::test]
    async fn non_shell_probe_is_forbidden_or_not_found() {
        let ring = ring(7);
        let app = guarded_app(Arc::clone(&ring));
        assert_eq!(probe(app.clone(), &[]).await, StatusCode::FORBIDDEN);

        let now = unix_now();
        let valid = token_at(&ring, now);
        assert_eq!(
            probe(app.clone(), &[(SERVICE_TOKEN_HEADER, valid)]).await,
            StatusCode::NO_CONTENT
        );

        let foreign = KeyRing::new("kid-a", SigningKey::from_bytes(&[3_u8; 32])).expect("ring");
        let foreign_token = token_at(&foreign, now);
        assert_eq!(
            probe(app.clone(), &[(SERVICE_TOKEN_HEADER, foreign_token)]).await,
            StatusCode::FORBIDDEN
        );

        let mut parts: Vec<String> = token_at(&ring, now)
            .split('.')
            .map(str::to_string)
            .collect();
        let mut header = BASE64URL_NOPAD.decode(parts[0].as_bytes()).expect("header");
        let mut parsed: ServiceJwtHeader = serde_json::from_slice(&header).expect("json");
        parsed.kid = "kid-unknown".to_string();
        header = serde_json::to_vec(&parsed).expect("header");
        parts[0] = BASE64URL_NOPAD.encode(&header);
        assert_eq!(
            probe(app, &[(SERVICE_TOKEN_HEADER, parts.join("."))]).await,
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn probe_status_hides_key_presence_only() {
        assert_eq!(
            probe_status(&ServiceJwtError::UnknownKid("kid".to_string())),
            StatusCode::NOT_FOUND
        );
        for error in [
            ServiceJwtError::MalformedToken,
            ServiceJwtError::InvalidSignature,
            ServiceJwtError::WrongAudience,
            ServiceJwtError::WrongIssuer,
            ServiceJwtError::Expired,
        ] {
            assert_eq!(probe_status(&error), StatusCode::FORBIDDEN);
        }
    }
}
