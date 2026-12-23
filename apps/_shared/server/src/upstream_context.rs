//! Signed read-only `UpstreamContext` for the Next.js upstream data plane.
//!
//! Tokens are `v1.<kid>.<base64url(payload)>.<base64url(signature)>` over the
//! generated `shell-contract` payload. Signing and verification go through the
//! shared [`crate::token_ring::KeyRing`], so rotation/revocation semantics are
//! identical for every shell-signed token.

use data_encoding::BASE64URL_NOPAD;
use thiserror::Error;

use crate::shell_contract::{
    UpstreamContext, UpstreamContextAud, UpstreamContextIss, UpstreamContextKid,
    UpstreamContextMode, UpstreamContextRouteScope, UpstreamContextSessionId, UpstreamContextSub,
};
pub use crate::token_ring::PublicKeyEntry;
use crate::token_ring::{KeyRing, RingError};

/// Maximum context lifetime, seconds.
pub const UPSTREAM_CONTEXT_TTL_SECONDS: i64 = 30;

/// Shell key ring used for `UpstreamContext`, `RenderContext` and form tokens.
pub type UpstreamKeyRing = KeyRing;

/// Subject fields copied from the shell session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamSubject {
    /// Issuer (shell deployment).
    pub iss: String,
    /// Authenticated user id.
    pub sub: String,
    /// Session binding.
    pub session_id: String,
    /// Roles copied from the session.
    pub roles: Vec<String>,
    /// Route scope the context is valid for.
    pub route_scope: String,
}

/// Context signing/verification error.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ContextError {
    /// Payload encoding failed.
    #[error("context payload: {0}")]
    Payload(String),
    /// Token is not `v1.<kid>.<payload>.<signature>`.
    #[error("malformed context token")]
    MalformedToken,
    /// Signature bytes are malformed.
    #[error("malformed context signature")]
    MalformedSignature,
    /// Signature verification failed.
    #[error("context signature rejected")]
    InvalidSignature,
    /// Unknown key id.
    #[error("unknown kid {0:?}")]
    UnknownKid(String),
    /// Context has expired.
    #[error("context expired")]
    Expired,
    /// Route scope does not match the request.
    #[error("context route scope mismatch")]
    ScopeMismatch,
    /// Payload is not a valid generated `UpstreamContext`.
    #[error("invalid context payload")]
    InvalidPayload,
    /// The payload carries a form token this build cannot validate.
    #[error("form token rejected: {0}")]
    FormToken(String),
}

impl From<RingError> for ContextError {
    fn from(error: RingError) -> Self {
        match error {
            RingError::EmptyKid | RingError::Signer(_) => Self::Payload(error.to_string()),
            RingError::DuplicateKid(kid)
            | RingError::CannotRevokeActive(kid)
            | RingError::UnknownKid(kid) => Self::UnknownKid(kid),
            RingError::MalformedSignature => Self::MalformedSignature,
            RingError::InvalidSignature => Self::InvalidSignature,
        }
    }
}

impl UpstreamKeyRing {
    /// Issues a context valid for [`UPSTREAM_CONTEXT_TTL_SECONDS`].
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] when the subject fields or serialization fail.
    pub fn issue(
        &self,
        subject: &UpstreamSubject,
        now: i64,
    ) -> Result<(String, UpstreamContext), ContextError> {
        let context = UpstreamContext {
            aud: newtype::<UpstreamContextAud>("web-upstream")?,
            exp: now + UPSTREAM_CONTEXT_TTL_SECONDS,
            iss: newtype::<UpstreamContextIss>(&subject.iss)?,
            kid: newtype::<UpstreamContextKid>(self.active_kid())?,
            mode: newtype::<UpstreamContextMode>("read")?,
            roles: subject.roles.clone(),
            route_scope: newtype::<UpstreamContextRouteScope>(&subject.route_scope)?,
            session_id: newtype::<UpstreamContextSessionId>(&subject.session_id)?,
            sub: newtype::<UpstreamContextSub>(&subject.sub)?,
        };
        let payload = serde_json::to_vec(&context)
            .map_err(|error| ContextError::Payload(error.to_string()))?;
        let (kid, signature) = self.sign_payload(&payload)?;
        let token = format!(
            "v1.{kid}.{}.{}",
            BASE64URL_NOPAD.encode(&payload),
            BASE64URL_NOPAD.encode(&signature)
        );
        Ok((token, context))
    }

    /// Verifies a token and returns the payload.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] for malformed/unknown/revoked/expired tokens or
    /// a route-scope mismatch.
    pub fn verify(
        &self,
        token: &str,
        now: i64,
        expected_scope: &str,
    ) -> Result<UpstreamContext, ContextError> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 4 || parts[0] != "v1" {
            return Err(ContextError::MalformedToken);
        }
        let kid = parts[1];
        let payload = BASE64URL_NOPAD
            .decode(parts[2].as_bytes())
            .map_err(|_| ContextError::MalformedToken)?;
        let signature_bytes = BASE64URL_NOPAD
            .decode(parts[3].as_bytes())
            .map_err(|_| ContextError::MalformedToken)?;
        self.verify_payload(kid, &payload, &signature_bytes)?;
        let context: UpstreamContext =
            serde_json::from_slice(&payload).map_err(|_| ContextError::InvalidPayload)?;
        if context.exp <= now {
            return Err(ContextError::Expired);
        }
        if context.route_scope.as_str() != expected_scope {
            return Err(ContextError::ScopeMismatch);
        }
        if context.kid.as_str() != kid {
            return Err(ContextError::InvalidPayload);
        }
        Ok(context)
    }
}

fn newtype<T>(value: &str) -> Result<T, ContextError>
where
    T: TryFrom<String>,
    T::Error: std::fmt::Display,
{
    T::try_from(value.to_string()).map_err(|error| ContextError::Payload(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn ring() -> UpstreamKeyRing {
        UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring")
    }

    fn subject(scope: &str) -> UpstreamSubject {
        UpstreamSubject {
            iss: "shell-social".to_string(),
            sub: "user-1".to_string(),
            session_id: "session-1".to_string(),
            roles: vec!["user".to_string()],
            route_scope: scope.to_string(),
        }
    }

    #[test]
    fn issues_and_verifies_read_only_context() {
        let ring = ring();
        let (token, context) = ring.issue(&subject("feed"), 1_000).expect("issue");
        assert_eq!(context.exp, 1_000 + UPSTREAM_CONTEXT_TTL_SECONDS);
        let verified = ring.verify(&token, 1_010, "feed").expect("verify");
        assert_eq!(verified.sub.as_str(), "user-1");
        assert_eq!(verified.mode.as_str(), "read");
        assert_eq!(verified.session_id.as_str(), "session-1");
    }

    #[test]
    fn rejects_scope_escape_expiry_and_tampering() {
        let ring = ring();
        let (token, _) = ring.issue(&subject("feed"), 1_000).expect("issue");
        assert!(matches!(
            ring.verify(&token, 1_010, "profile"),
            Err(ContextError::ScopeMismatch)
        ));
        assert!(matches!(
            ring.verify(&token, 2_000, "feed"),
            Err(ContextError::Expired)
        ));

        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        parts[1] = "kid-unknown".to_string();
        assert!(matches!(
            ring.verify(&parts.join("."), 1_010, "feed"),
            Err(ContextError::UnknownKid(_))
        ));
        parts[1] = "kid-a".to_string();

        let mut payload = BASE64URL_NOPAD
            .decode(parts[2].as_bytes())
            .expect("payload");
        payload[0] ^= 1;
        parts[2] = BASE64URL_NOPAD.encode(&payload);
        assert!(matches!(
            ring.verify(&parts.join("."), 1_010, "feed"),
            Err(ContextError::InvalidSignature)
        ));
    }

    #[test]
    fn rotation_keeps_overlap_and_revocation_is_explicit() {
        let mut ring = ring();
        let (old_token, _) = ring.issue(&subject("feed"), 1_000).expect("old");
        ring.rotate("kid-b", SigningKey::from_bytes(&[9_u8; 32]))
            .expect("rotate");
        assert_eq!(ring.active_kid(), "kid-b");
        let (new_token, _) = ring.issue(&subject("feed"), 1_000).expect("new");
        assert!(ring.verify(&old_token, 1_010, "feed").is_ok());
        assert!(ring.verify(&new_token, 1_010, "feed").is_ok());
        assert!(matches!(
            ring.revoke("kid-b"),
            Err(RingError::CannotRevokeActive(_))
        ));
        ring.revoke("kid-a").expect("revoke old");
        assert!(matches!(
            ring.verify(&old_token, 1_010, "feed"),
            Err(ContextError::UnknownKid(_))
        ));
    }

    #[test]
    fn public_ring_has_no_private_material() {
        let mut ring = ring();
        ring.rotate("kid-b", SigningKey::from_bytes(&[9_u8; 32]))
            .expect("rotate");
        let public = ring.public_ring();
        assert_eq!(public.len(), 2);
        assert!(
            public
                .iter()
                .any(|entry| entry.kid == "kid-a" && entry.status == "retiring")
        );
        assert!(
            public
                .iter()
                .any(|entry| entry.kid == "kid-b" && entry.status == "active")
        );
        let json = serde_json::to_string(&public).expect("json");
        assert!(
            !json.contains(&BASE64URL_NOPAD.encode(SigningKey::from_bytes(&[7_u8; 32]).as_bytes()))
        );
    }
}
