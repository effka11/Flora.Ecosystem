//! Shell key ring shared by every shell-signed token.
//!
//! One ring holds the active signing key plus every key that still verifies:
//! `UpstreamContext`, `RenderContext`, `form_token` and the shell service JWT
//! all sign with the active `kid` and verify against any live `kid`. Rotation
//! keeps the previous key verifying (overlap), revocation removes it at once.
//!
//! `TokenSigner` is the seam for KMS-backed keys: the scaffold wires
//! [`Ed25519Signer`] with an in-memory signing key, while a KMS adapter only
//! implements signing over the private-key material that never leaves the KMS.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use data_encoding::BASE64URL_NOPAD;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::Serialize;
use thiserror::Error;

/// Private-material signer used by the ring.
pub trait TokenSigner: Send + Sync {
    /// Key id the signer signs under.
    fn kid(&self) -> &str;
    /// Public key matching the private material.
    fn verifying_key(&self) -> VerifyingKey;
    /// Signs one payload.
    ///
    /// # Errors
    ///
    /// Returns [`RingError::Signer`] when the backend cannot sign.
    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, RingError>;
}

/// In-process Ed25519 signer used by the scaffold and tests.
#[derive(Debug)]
pub struct Ed25519Signer {
    kid: String,
    signing: SigningKey,
}

impl Ed25519Signer {
    /// Builds a signer from a 32-byte Ed25519 seed.
    ///
    /// # Errors
    ///
    /// Returns [`RingError::EmptyKid`] for an empty key id.
    pub fn new(kid: impl Into<String>, signing: SigningKey) -> Result<Self, RingError> {
        let kid = kid.into();
        if kid.is_empty() {
            return Err(RingError::EmptyKid);
        }
        Ok(Self { kid, signing })
    }
}

impl TokenSigner for Ed25519Signer {
    fn kid(&self) -> &str {
        &self.kid
    }

    fn verifying_key(&self) -> VerifyingKey {
        self.signing.verifying_key()
    }

    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, RingError> {
        Ok(self.signing.sign(payload).to_bytes().to_vec())
    }
}

/// One entry of the public key ring served to upstreams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicKeyEntry {
    /// Key id.
    pub kid: String,
    /// Base64url (no padding) Ed25519 public key.
    pub public_key: String,
    /// `active` or `retiring`.
    pub status: String,
}

/// Key-ring failure. Messages never carry private material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RingError {
    /// Key id is empty.
    #[error("kid must not be empty")]
    EmptyKid,
    /// Key id already exists in the ring.
    #[error("kid {0:?} already exists")]
    DuplicateKid(String),
    /// The active key cannot be revoked while it still signs.
    #[error("cannot revoke the active kid {0:?}")]
    CannotRevokeActive(String),
    /// Unknown or revoked key id.
    #[error("unknown kid {0:?}")]
    UnknownKid(String),
    /// Signature bytes are malformed.
    #[error("malformed signature")]
    MalformedSignature,
    /// Signature verification failed.
    #[error("signature rejected")]
    InvalidSignature,
    /// The signer backend could not sign.
    #[error("signer unavailable: {0}")]
    Signer(String),
}

/// Active signing key plus every key that still verifies.
pub struct KeyRing {
    active: Arc<dyn TokenSigner>,
    verifying: BTreeMap<String, VerifyingKey>,
    retiring: BTreeSet<String>,
}

impl KeyRing {
    /// Creates a ring with one active Ed25519 key.
    ///
    /// # Errors
    ///
    /// Returns [`RingError::EmptyKid`] for an empty id.
    pub fn new(kid: impl Into<String>, signing: SigningKey) -> Result<Self, RingError> {
        Self::with_signer(Arc::new(Ed25519Signer::new(kid, signing)?))
    }

    /// Creates a ring around an injected signer (KMS adapter in target).
    ///
    /// # Errors
    ///
    /// Returns [`RingError::EmptyKid`] for an empty key id.
    pub fn with_signer(signer: Arc<dyn TokenSigner>) -> Result<Self, RingError> {
        let kid = signer.kid().to_string();
        if kid.is_empty() {
            return Err(RingError::EmptyKid);
        }
        let mut verifying = BTreeMap::new();
        verifying.insert(kid, signer.verifying_key());
        Ok(Self {
            active: signer,
            verifying,
            retiring: BTreeSet::new(),
        })
    }

    /// Active key id.
    #[must_use]
    pub fn active_kid(&self) -> &str {
        self.active.kid()
    }

    /// Signs a payload with the active key.
    ///
    /// # Errors
    ///
    /// Returns [`RingError::Signer`] when the signer backend cannot sign.
    pub fn sign_payload(&self, payload: &[u8]) -> Result<(String, Vec<u8>), RingError> {
        Ok((self.active.kid().to_string(), self.active.sign(payload)?))
    }

    /// Verifying key for `kid`, if the ring still accepts it.
    ///
    /// `service_jwt::verify_service_jwt` hands this lookup to `service_auth` so the
    /// verification rules have a single implementation and no per-call ring rebuild.
    pub(crate) fn verifying_key(&self, kid: &str) -> Option<&VerifyingKey> {
        self.verifying.get(kid)
    }

    /// Verifies a payload signature against any live key.
    ///
    /// # Errors
    ///
    /// Returns [`RingError`] for an unknown key or a bad signature.
    pub fn verify_payload(
        &self,
        kid: &str,
        payload: &[u8],
        signature: &[u8],
    ) -> Result<(), RingError> {
        let verifying = self
            .verifying
            .get(kid)
            .ok_or_else(|| RingError::UnknownKid(kid.to_string()))?;
        let signature =
            Signature::from_slice(signature).map_err(|_| RingError::MalformedSignature)?;
        verifying
            .verify(payload, &signature)
            .map_err(|_| RingError::InvalidSignature)
    }

    /// Rotates to a new active Ed25519 key; the previous key stays verifying.
    ///
    /// # Errors
    ///
    /// Returns [`RingError`] for an empty or duplicate key id.
    pub fn rotate(&mut self, kid: impl Into<String>, signing: SigningKey) -> Result<(), RingError> {
        self.rotate_signer(Arc::new(Ed25519Signer::new(kid, signing)?))
    }

    /// Rotates to an injected signer; the previous key stays verifying.
    ///
    /// # Errors
    ///
    /// Returns [`RingError`] for an empty or duplicate key id.
    pub fn rotate_signer(&mut self, signer: Arc<dyn TokenSigner>) -> Result<(), RingError> {
        let kid = signer.kid().to_string();
        if kid.is_empty() {
            return Err(RingError::EmptyKid);
        }
        if self.verifying.contains_key(&kid) {
            return Err(RingError::DuplicateKid(kid));
        }
        let verifying = signer.verifying_key();
        let previous = std::mem::replace(&mut self.active, signer)
            .kid()
            .to_string();
        self.retiring.insert(previous);
        self.verifying.insert(kid, verifying);
        Ok(())
    }

    /// Revokes a non-active key.
    ///
    /// # Errors
    ///
    /// Returns [`RingError`] when the key is unknown or still active.
    pub fn revoke(&mut self, kid: &str) -> Result<(), RingError> {
        if kid == self.active.kid() {
            return Err(RingError::CannotRevokeActive(kid.to_string()));
        }
        if self.verifying.remove(kid).is_none() {
            return Err(RingError::UnknownKid(kid.to_string()));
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
                status: if kid == self.active.kid() {
                    "active".to_string()
                } else {
                    "retiring".to_string()
                },
            })
            .collect()
    }
}

impl fmt::Debug for KeyRing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("KeyRing")
            .field("active_kid", &self.active.kid())
            .field("verifying", &self.verifying.keys().collect::<Vec<_>>())
            .field("retiring", &self.retiring)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring() -> KeyRing {
        KeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring")
    }

    #[test]
    fn signs_and_verifies_with_the_active_key() {
        let ring = ring();
        let (kid, signature) = ring.sign_payload(b"payload").expect("sign");
        assert_eq!(kid, "kid-a");
        ring.verify_payload("kid-a", b"payload", &signature)
            .expect("verify");
        assert!(matches!(
            ring.verify_payload("kid-a", b"other", &signature),
            Err(RingError::InvalidSignature)
        ));
        assert!(matches!(
            ring.verify_payload("kid-missing", b"payload", &signature),
            Err(RingError::UnknownKid(_))
        ));
        assert!(matches!(
            ring.verify_payload("kid-a", b"payload", &[0_u8; 3]),
            Err(RingError::MalformedSignature)
        ));
    }

    #[test]
    fn rotation_keeps_overlap_and_revocation_is_explicit() {
        let mut ring = ring();
        let (_, old_signature) = ring.sign_payload(b"payload").expect("old");
        ring.rotate("kid-b", SigningKey::from_bytes(&[9_u8; 32]))
            .expect("rotate");
        assert_eq!(ring.active_kid(), "kid-b");
        let (_, new_signature) = ring.sign_payload(b"payload").expect("new");
        ring.verify_payload("kid-a", b"payload", &old_signature)
            .expect("overlap");
        ring.verify_payload("kid-b", b"payload", &new_signature)
            .expect("active");
        assert!(matches!(
            ring.rotate("kid-a", SigningKey::from_bytes(&[1_u8; 32])),
            Err(RingError::DuplicateKid(_))
        ));
        assert!(matches!(
            ring.revoke("kid-b"),
            Err(RingError::CannotRevokeActive(_))
        ));
        ring.revoke("kid-a").expect("revoke old");
        assert!(matches!(
            ring.verify_payload("kid-a", b"payload", &old_signature),
            Err(RingError::UnknownKid(_))
        ));
    }

    #[test]
    fn debug_prints_ids_only() {
        let ring = ring();
        let debug = format!("{ring:?}");
        assert!(debug.contains("kid-a"));
        assert!(
            !debug
                .contains(&BASE64URL_NOPAD.encode(SigningKey::from_bytes(&[7_u8; 32]).as_bytes()))
        );
    }
}
