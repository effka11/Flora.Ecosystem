//! Signed read-only `UpstreamContext` for the Next.js upstream data plane.
//!
//! Tokens are `v1.<kid>.<base64url(payload)>.<base64url(signature)>` over the
//! generated `shell-contract` payload. The ring supports active/retiring keys
//! with overlap for rotation; unknown or revoked `kid` is rejected.

use std::collections::{BTreeMap, BTreeSet};

use data_encoding::BASE64URL_NOPAD;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::Serialize;
use thiserror::Error;

use crate::shell_contract::{
    UpstreamContext, UpstreamContextAud, UpstreamContextIss, UpstreamContextKid,
    UpstreamContextMode, UpstreamContextRouteScope, UpstreamContextSessionId, UpstreamContextSub,
};

/// Maximum context lifetime, seconds.
pub const UPSTREAM_CONTEXT_TTL_SECONDS: i64 = 30;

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

/// One entry of the public key ring served to the upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicKeyEntry {
    /// Key id.
    pub kid: String,
    /// Base64url (no padding) Ed25519 public key.
    pub public_key: String,
    /// `active` or `retiring`.
    pub status: String,
}

/// Context signing/verification error.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ContextError {
    /// Key id is empty.
    #[error("kid must not be empty")]
    EmptyKid,
    /// Key id already exists.
    #[error("kid {0:?} already exists")]
    DuplicateKid(String),
    /// The active key cannot be revoked while it still signs.
    #[error("cannot revoke the active kid {0:?}")]
    CannotRevokeActive(String),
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
    /// Revoked key id.
    #[error("revoked kid {0:?}")]
    RevokedKid(String),
    /// Context has expired.
    #[error("context expired")]
    Expired,
    /// Route scope does not match the request.
    #[error("context route scope mismatch")]
    ScopeMismatch,
    /// Payload is not a valid generated `UpstreamContext`.
    #[error("invalid context payload")]
    InvalidPayload,
    /// Form tokens are not issued until P0-D10/P0-D11 close.
    #[error("form tokens are not configured yet")]
    FormTokenNotConfigured,
}

/// Ed25519 key ring for `UpstreamContext`.
#[derive(Debug)]
pub struct UpstreamKeyRing {
    active_kid: String,
    signing: SigningKey,
    verifying: BTreeMap<String, VerifyingKey>,
    retiring: BTreeSet<String>,
}

impl UpstreamKeyRing {
    /// Creates a ring with one active key.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError::EmptyKid`] for an empty id.
    pub fn new(kid: impl Into<String>, signing: SigningKey) -> Result<Self, ContextError> {
        let kid = kid.into();
        if kid.is_empty() {
            return Err(ContextError::EmptyKid);
        }
        let mut verifying = BTreeMap::new();
        verifying.insert(kid.clone(), signing.verifying_key());
        Ok(Self {
            active_kid: kid,
            signing,
            verifying,
            retiring: BTreeSet::new(),
        })
    }

    /// Active key id.
    #[must_use]
    pub fn active_kid(&self) -> &str {
        &self.active_kid
    }

    /// Signs an arbitrary shell payload with the active key.
    #[must_use]
    pub fn sign_payload(&self, payload: &[u8]) -> (String, Vec<u8>) {
        (
            self.active_kid.clone(),
            self.signing.sign(payload).to_bytes().to_vec(),
        )
    }

    /// Verifies a shell payload signature against any live key.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] for an unknown key or a bad signature.
    pub fn verify_payload(
        &self,
        kid: &str,
        payload: &[u8],
        signature: &[u8],
    ) -> Result<(), ContextError> {
        let verifying = self
            .verifying
            .get(kid)
            .ok_or_else(|| ContextError::UnknownKid(kid.to_string()))?;
        let signature =
            Signature::from_slice(signature).map_err(|_| ContextError::MalformedSignature)?;
        verifying
            .verify(payload, &signature)
            .map_err(|_| ContextError::InvalidSignature)
    }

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
            kid: newtype::<UpstreamContextKid>(&self.active_kid)?,
            mode: newtype::<UpstreamContextMode>("read")?,
            roles: subject.roles.clone(),
            route_scope: newtype::<UpstreamContextRouteScope>(&subject.route_scope)?,
            session_id: newtype::<UpstreamContextSessionId>(&subject.session_id)?,
            sub: newtype::<UpstreamContextSub>(&subject.sub)?,
        };
        let payload = serde_json::to_vec(&context)
            .map_err(|error| ContextError::Payload(error.to_string()))?;
        let signature = self.signing.sign(&payload);
        let token = format!(
            "v1.{}.{}.{}",
            self.active_kid,
            BASE64URL_NOPAD.encode(&payload),
            BASE64URL_NOPAD.encode(&signature.to_bytes())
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
        let verifying = self
            .verifying
            .get(kid)
            .ok_or_else(|| ContextError::UnknownKid(kid.to_string()))?;
        let payload = BASE64URL_NOPAD
            .decode(parts[2].as_bytes())
            .map_err(|_| ContextError::MalformedToken)?;
        let signature_bytes = BASE64URL_NOPAD
            .decode(parts[3].as_bytes())
            .map_err(|_| ContextError::MalformedToken)?;
        let signature = Signature::from_slice(&signature_bytes)
            .map_err(|_| ContextError::MalformedSignature)?;
        verifying
            .verify(&payload, &signature)
            .map_err(|_| ContextError::InvalidSignature)?;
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

    /// Rotates to a new active key; the previous active key stays verifying.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] for an empty or duplicate key id.
    pub fn rotate(
        &mut self,
        kid: impl Into<String>,
        signing: SigningKey,
    ) -> Result<(), ContextError> {
        let kid = kid.into();
        if kid.is_empty() {
            return Err(ContextError::EmptyKid);
        }
        if self.verifying.contains_key(&kid) {
            return Err(ContextError::DuplicateKid(kid));
        }
        let previous = std::mem::replace(&mut self.active_kid, kid.clone());
        self.retiring.insert(previous);
        self.verifying.insert(kid, signing.verifying_key());
        self.signing = signing;
        Ok(())
    }

    /// Revokes a non-active key.
    ///
    /// # Errors
    ///
    /// Returns [`ContextError`] when the key is unknown or still active.
    pub fn revoke(&mut self, kid: &str) -> Result<(), ContextError> {
        if kid == self.active_kid {
            return Err(ContextError::CannotRevokeActive(kid.to_string()));
        }
        if self.verifying.remove(kid).is_none() {
            return Err(ContextError::UnknownKid(kid.to_string()));
        }
        self.retiring.remove(kid);
        Ok(())
    }

    /// Public ring for `/_internal/keys/upstream` (no private material).
    #[must_use]
    pub fn public_ring(&self) -> Vec<PublicKeyEntry> {
        self.verifying
            .iter()
            .map(|(kid, key)| PublicKeyEntry {
                kid: kid.clone(),
                public_key: BASE64URL_NOPAD.encode(key.as_bytes()),
                status: if kid == &self.active_kid {
                    "active".to_string()
                } else {
                    "retiring".to_string()
                },
            })
            .collect()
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
            Err(ContextError::CannotRevokeActive(_))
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
