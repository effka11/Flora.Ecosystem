//! Host-neutral media signing seam (`documents/media/signed_urls.md` §2, §3).
//!
//! The module owns the policy (which claims may be signed, access, TTL, `kid`
//! namespace); this crate owns only the cryptographic seam: sign an opaque
//! canonical string and verify it against a named key. Key material never leaves
//! the ring implementation and never appears in `Debug` output.
//!
//! v1 ships [`InMemoryMediaSigningKeyRing`] (Ed25519, dev/single-process). The
//! target KMS adapter implements the same [`MediaSigningKeyRing`] trait inside the
//! media-owning module, so call sites do not change when keys move to KMS.

use std::fmt;
use std::sync::Arc;

use data_encoding::BASE64URL_NOPAD;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use thiserror::Error;

/// One signature produced by the active key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSignature {
    /// Namespaced key id (`content:<id>` / `messaging:<id>`).
    pub kid: String,
    /// Base64url-unpadded Ed25519 signature over the canonical string.
    pub signature: String,
}

/// Signing/verification seam for one media-owning module.
pub trait MediaSigningKeyRing: Send + Sync {
    /// `kid` used for new signatures.
    fn active_kid(&self) -> &str;

    /// Signs the canonical string with the active key.
    ///
    /// # Errors
    ///
    /// Returns [`MediaSigningKeyError`] when the active key cannot sign.
    fn sign(&self, canonical: &str) -> Result<MediaSignature, MediaSigningKeyError>;

    /// Whether `signature` is a valid signature of `canonical` under `kid`.
    ///
    /// An unknown/retired `kid`, malformed base64 or a mismatching signature is
    /// `false`; the caller maps that to `403`.
    fn verify(&self, kid: &str, canonical: &str, signature: &str) -> bool;
}

/// Signing-seam failure. Messages never carry key material.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MediaSigningKeyError {
    /// The configured seed is not 32 base64url-unpadded bytes.
    #[error("media signing seed must be 32 base64url-unpadded bytes")]
    InvalidSeed,
    /// The ring has no active key (construction is strict, so this is a bug).
    #[error("media signing ring has no active key")]
    NoActiveKey,
}

/// In-process Ed25519 ring: one active key plus verify-only retiring keys.
pub struct InMemoryMediaSigningKeyRing {
    active: MediaKey,
    retiring: Vec<MediaKey>,
}

struct MediaKey {
    kid: String,
    signing: SigningKey,
}

impl InMemoryMediaSigningKeyRing {
    /// Builds a ring with one active key.
    #[must_use]
    pub fn from_seed(active_kid: impl Into<String>, seed: [u8; 32]) -> Self {
        Self {
            active: MediaKey {
                kid: active_kid.into(),
                signing: SigningKey::from_bytes(&seed),
            },
            retiring: Vec::new(),
        }
    }

    /// Builds a dev/single-process ring with an ephemeral key.
    ///
    /// The key never persists: URLs stop verifying after a restart. Development
    /// only — production mounts the surface only with a configured seed.
    ///
    /// # Errors
    ///
    /// Returns [`MediaSigningKeyError`] when the OS entropy source fails.
    pub fn random(active_kid: impl Into<String>) -> Result<Self, MediaSigningKeyError> {
        let mut seed = [0_u8; 32];
        getrandom::fill(&mut seed).map_err(|_| MediaSigningKeyError::InvalidSeed)?;
        Ok(Self::from_seed(active_kid, seed))
    }

    /// Builds a ring from a base64url-unpadded 32-byte seed.
    ///
    /// # Errors
    ///
    /// Returns [`MediaSigningKeyError::InvalidSeed`] for a wrong length/charset.
    pub fn from_seed_base64(
        active_kid: impl Into<String>,
        seed_base64: &str,
    ) -> Result<Self, MediaSigningKeyError> {
        Ok(Self::from_seed(active_kid, decode_seed(seed_base64)?))
    }

    /// Adds a verify-only key (rotation overlap).
    ///
    /// # Errors
    ///
    /// Returns [`MediaSigningKeyError::InvalidSeed`] for a wrong length/charset.
    pub fn with_retiring_base64(
        mut self,
        kid: impl Into<String>,
        seed_base64: &str,
    ) -> Result<Self, MediaSigningKeyError> {
        self.retiring.push(MediaKey {
            kid: kid.into(),
            signing: SigningKey::from_bytes(&decode_seed(seed_base64)?),
        });
        Ok(self)
    }

    fn key(&self, kid: &str) -> Option<&MediaKey> {
        [&self.active]
            .into_iter()
            .chain(self.retiring.iter())
            .find(|key| key.kid == kid)
    }
}

impl MediaSigningKeyRing for InMemoryMediaSigningKeyRing {
    fn active_kid(&self) -> &str {
        &self.active.kid
    }

    fn sign(&self, canonical: &str) -> Result<MediaSignature, MediaSigningKeyError> {
        let signature = self.active.signing.sign(canonical.as_bytes());
        Ok(MediaSignature {
            kid: self.active.kid.clone(),
            signature: BASE64URL_NOPAD.encode(&signature.to_bytes()),
        })
    }

    fn verify(&self, kid: &str, canonical: &str, signature: &str) -> bool {
        let Some(key) = self.key(kid) else {
            return false;
        };
        let Ok(bytes) = BASE64URL_NOPAD.decode(signature.as_bytes()) else {
            return false;
        };
        let Ok(signature) = Signature::from_slice(&bytes) else {
            return false;
        };
        verifying_key(&key.signing)
            .verify(canonical.as_bytes(), &signature)
            .is_ok()
    }
}

impl fmt::Debug for InMemoryMediaSigningKeyRing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kids: Vec<&str> = std::iter::once(self.active.kid.as_str())
            .chain(self.retiring.iter().map(|key| key.kid.as_str()))
            .collect();
        formatter
            .debug_struct("InMemoryMediaSigningKeyRing")
            .field("active_kid", &self.active.kid)
            .field("kids", &kids)
            .finish()
    }
}

/// Per-module signing host handed to a media-owning module by composition.
#[derive(Clone)]
pub struct MediaSigningHost {
    keys: Arc<dyn MediaSigningKeyRing>,
    media_origin: String,
}

impl MediaSigningHost {
    /// Wraps a key ring and the deployment media origin (`https://media.<domain>`).
    #[must_use]
    pub fn new(keys: Arc<dyn MediaSigningKeyRing>, media_origin: impl Into<String>) -> Self {
        Self {
            keys,
            media_origin: media_origin.into(),
        }
    }

    /// Key ring owned by the module.
    #[must_use]
    pub fn keys(&self) -> &Arc<dyn MediaSigningKeyRing> {
        &self.keys
    }

    /// Media origin used to format signed URLs; carries no trailing slash.
    #[must_use]
    pub fn media_origin(&self) -> &str {
        &self.media_origin
    }
}

impl fmt::Debug for MediaSigningHost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MediaSigningHost")
            .field("active_kid", &self.keys.active_kid())
            .field("media_origin", &self.media_origin)
            .finish()
    }
}

/// Bytes returned by a media-owning module for a verified signed URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaByte {
    pub data: Vec<u8>,
    pub content_type: String,
}

/// Uniform sign/byte failure shared by modules and the host router.
///
/// `Forbidden`, `NotFound` and `InvalidRequest` are safe to expose; `Internal`
/// messages stay in logs and never reach the response body.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MediaSignError {
    /// Requester has no access, the scope would expand access, the URL is
    /// tampered/expired, or the item belongs to another module.
    #[error("media access denied")]
    Forbidden,
    /// Unknown or ambiguous `media_id`.
    #[error("media not found")]
    NotFound,
    /// Wire-valid but policy-invalid request (TTL over the scope cap, missing uid).
    #[error("invalid media sign request: {0}")]
    InvalidRequest(&'static str),
    /// No signer is configured for the owner module.
    #[error("media signing unavailable: {0}")]
    Unavailable(String),
    /// Storage/signing failure; never returned verbatim to the client.
    #[error("media signing failed: {0}")]
    Internal(String),
}

impl MediaSignError {
    /// Status the host router maps this failure to.
    #[must_use]
    pub const fn status(&self) -> u16 {
        match self {
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::InvalidRequest(_) => 400,
            Self::Unavailable(_) | Self::Internal(_) => 500,
        }
    }
}

fn decode_seed(seed_base64: &str) -> Result<[u8; 32], MediaSigningKeyError> {
    let bytes = BASE64URL_NOPAD
        .decode(seed_base64.trim().as_bytes())
        .map_err(|_| MediaSigningKeyError::InvalidSeed)?;
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| MediaSigningKeyError::InvalidSeed)
}

fn verifying_key(key: &SigningKey) -> VerifyingKey {
    key.verifying_key()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KID: &str = "content:test-1";
    const SEED_A: [u8; 32] = [7_u8; 32];
    const SEED_B: [u8; 32] = [9_u8; 32];

    fn seed_base64(seed: [u8; 32]) -> String {
        BASE64URL_NOPAD.encode(&seed)
    }

    #[test]
    fn sign_verify_roundtrip_and_namespaced_kid() {
        let ring = InMemoryMediaSigningKeyRing::from_seed(KID, SEED_A);
        let signature = ring.sign("cnt_a\npublic\n100\n").expect("sign");
        assert_eq!(signature.kid, KID);
        assert!(ring.verify(KID, "cnt_a\npublic\n100\n", &signature.signature));
        assert!(!ring.verify(KID, "cnt_a\npublic\n101\n", &signature.signature));
    }

    #[test]
    fn unknown_kid_and_tampered_signature_are_rejected() {
        let ring = InMemoryMediaSigningKeyRing::from_seed(KID, SEED_A);
        let signature = ring.sign("canonical").expect("sign");
        assert!(!ring.verify("content:other", "canonical", &signature.signature));
        assert!(!ring.verify(KID, "canonical", "not-base64url!"));
        assert!(!ring.verify(KID, "canonical", "AAAA"));
    }

    #[test]
    fn retiring_key_verifies_without_signing() {
        let ring = InMemoryMediaSigningKeyRing::from_seed(KID, SEED_B)
            .with_retiring_base64("content:old", &seed_base64(SEED_A))
            .expect("retiring");
        let old = InMemoryMediaSigningKeyRing::from_seed("content:old", SEED_A);
        let signature = old.sign("canonical").expect("sign");
        assert!(ring.verify("content:old", "canonical", &signature.signature));
        assert_eq!(ring.active_kid(), KID);
        assert_eq!(ring.sign("canonical").expect("sign").kid, KID);
    }

    #[test]
    fn base64_seed_parsing_fails_closed() {
        assert_eq!(
            InMemoryMediaSigningKeyRing::from_seed_base64(KID, "not base64!").expect_err("charset"),
            MediaSigningKeyError::InvalidSeed
        );
        assert_eq!(
            InMemoryMediaSigningKeyRing::from_seed_base64(
                KID,
                &BASE64URL_NOPAD.encode(&[1_u8; 31])
            )
            .expect_err("length"),
            MediaSigningKeyError::InvalidSeed
        );
        assert!(InMemoryMediaSigningKeyRing::from_seed_base64(KID, &seed_base64(SEED_A)).is_ok());
    }

    #[test]
    fn debug_prints_kids_but_not_key_material() {
        let ring = InMemoryMediaSigningKeyRing::from_seed(KID, SEED_A);
        let debug = format!("{ring:?}");
        assert!(debug.contains(KID));
        assert!(!debug.contains(&seed_base64(SEED_A)));
        assert!(!debug.contains(&BASE64URL_NOPAD.encode(ring.active.signing.as_bytes())));

        let host = MediaSigningHost::new(Arc::new(ring), "https://media.flora-s.net");
        let debug = format!("{host:?}");
        assert!(debug.contains("content:test-1"));
        assert!(debug.contains("https://media.flora-s.net"));
    }

    #[test]
    fn error_statuses_match_the_route_contract() {
        assert_eq!(MediaSignError::Forbidden.status(), 403);
        assert_eq!(MediaSignError::NotFound.status(), 404);
        assert_eq!(MediaSignError::InvalidRequest("ttl").status(), 400);
        assert_eq!(MediaSignError::Unavailable("kms".into()).status(), 500);
        assert_eq!(MediaSignError::Internal("db".into()).status(), 500);
    }
}
