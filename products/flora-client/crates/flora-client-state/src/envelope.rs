//! `ClientStateEnvelope` — the local encrypted-state format (`client-state-envelope.md` §2/§4).
//!
//! This is the **minimal writer** of `W2c1a`: format, AAD and the revision rule. The keyring
//! (`ClientStateKeyMeta`, MAC, wrapping, rotation) is `W2c2` and lives in a later slice; nothing
//! here wraps a DEK or signs metadata.
//!
//! The crate stays I/O-free and holds no key bytes: the AEAD operation itself is performed by the
//! adapter behind the `Aead` trait (`client-state-envelope.md` §4), so the format cannot leak a key.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::StateKind;

/// Envelope format version this build writes.
///
/// A stored envelope with a higher version is fail-closed: a newer build wrote it and this one
/// cannot promise to understand the ciphertext or the AAD (`client-state-envelope.md` §2).
pub const CURRENT_ENVELOPE_VERSION: u16 = 1;

/// AEAD of the envelope, which fixes the nonce length and the write limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Aead {
    /// `AES-256-GCM` — the web at-rest AEAD (WebCrypto, non-extractable key), 12-byte nonce.
    Aes256Gcm,
    /// `XChaCha20-Poly1305` — the native at-rest AEAD, 24-byte nonce.
    XChaCha20Poly1305,
}

impl Aead {
    /// Wire name encoded in the envelope and the AAD.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Aes256Gcm => "aes256-gcm",
            Self::XChaCha20Poly1305 => "xchacha20-poly1305",
        }
    }

    /// Exact nonce length of this AEAD, in bytes.
    #[must_use]
    pub const fn nonce_len(self) -> usize {
        match self {
            Self::Aes256Gcm => 12,
            Self::XChaCha20Poly1305 => 24,
        }
    }
}

impl FromStr for Aead {
    type Err = UnknownAead;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "aes256-gcm" => Ok(Self::Aes256Gcm),
            "xchacha20-poly1305" => Ok(Self::XChaCha20Poly1305),
            other => Err(UnknownAead {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not name any [`Aead`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownAead {
    value: String,
}

impl UnknownAead {
    /// The rejected string, unchanged.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for UnknownAead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown envelope AEAD `{}`", self.value)
    }
}

impl std::error::Error for UnknownAead {}

/// One sealed piece of client state.
///
/// The header (`version`, `kind`, `revision`, `key_id`, `aead`, `nonce`) is not secret, but its
/// integrity is covered by the AAD ([`Self::aad`]); `account_id` and `profile_id` are not stored in
/// the envelope and are supplied by the storage namespace on every decrypt, so a cross-account or
/// cross-origin swap cannot authenticate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStateEnvelope {
    /// Format version, [`CURRENT_ENVELOPE_VERSION`] for a fresh write.
    pub version: u16,
    /// State kind this envelope carries.
    pub kind: StateKind,
    /// Monotonic revision per kind; a write with an equal or lower revision is rejected.
    pub revision: u64,
    /// DEK identifier (not an FSCP epoch and not a backup id).
    pub key_id: String,
    /// AEAD of `ciphertext`.
    pub aead: Aead,
    /// CSPRNG nonce, [`Aead::nonce_len`] bytes.
    pub nonce: Vec<u8>,
    /// AEAD ciphertext.
    pub ciphertext: Vec<u8>,
}

impl ClientStateEnvelope {
    /// Build an envelope whose header matches its AEAD.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::NonceLength`] when `nonce` is not exactly [`Aead::nonce_len`] bytes.
    pub fn sealed(
        version: u16,
        kind: StateKind,
        revision: u64,
        key_id: String,
        aead: Aead,
        nonce: Vec<u8>,
        ciphertext: Vec<u8>,
    ) -> Result<Self, EnvelopeError> {
        if nonce.len() != aead.nonce_len() {
            return Err(EnvelopeError::NonceLength {
                aead: aead.as_str(),
                expected: aead.nonce_len(),
                found: nonce.len(),
            });
        }
        Ok(Self {
            version,
            kind,
            revision,
            key_id,
            aead,
            nonce,
            ciphertext,
        })
    }

    /// Fail closed when this build cannot read the stored format version.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::UnsupportedVersion`] for version `0` or anything above
    /// [`CURRENT_ENVELOPE_VERSION`].
    pub fn check_version(&self) -> Result<(), EnvelopeError> {
        if self.version == 0 || self.version > CURRENT_ENVELOPE_VERSION {
            return Err(EnvelopeError::UnsupportedVersion {
                found: self.version,
            });
        }
        Ok(())
    }

    /// AAD of this envelope (`client-state-envelope.md` §4).
    ///
    /// Length-prefixed concatenation; the prefix is a `u32` big-endian byte count (the
    /// implementation note in §4), `revision` is a bare `u64` big-endian because its width is
    /// fixed. `account_id`/`profile_id` come from the storage namespace, never from the envelope.
    #[must_use]
    pub fn aad(&self, account_id: &str, profile_id: &str) -> Vec<u8> {
        let mut out = Vec::new();
        push_len_prefixed(&mut out, &self.version.to_be_bytes());
        push_len_prefixed(&mut out, self.kind.as_str().as_bytes());
        push_len_prefixed(&mut out, self.aead.as_str().as_bytes());
        out.extend_from_slice(&self.revision.to_be_bytes());
        push_len_prefixed(&mut out, self.key_id.as_bytes());
        push_len_prefixed(&mut out, account_id.as_bytes());
        push_len_prefixed(&mut out, profile_id.as_bytes());
        out
    }
}

/// Append `len(bytes) as u32 BE` followed by `bytes`.
///
/// A piece longer than `u32::MAX` saturates instead of truncating: no real field comes close, and
/// a saturating prefix can only make two distinct AADs collide on a length that cannot occur.
fn push_len_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Whether a write may replace the stored envelope of the same kind.
///
/// The rule is the storage half of `client-state-envelope.md` §2: a lower or equal revision is
/// rejected, so a stale writer (second tab, resumed task) cannot overwrite fresher state.
///
/// # Errors
///
/// - [`EnvelopeError::UnsupportedVersion`] when either side is outside this build's format;
/// - [`EnvelopeError::KindMismatch`] when `next` carries another kind than `stored`;
/// - [`EnvelopeError::StaleRevision`] when `next.revision <= stored.revision`.
pub fn accept_write(
    stored: Option<&ClientStateEnvelope>,
    next: &ClientStateEnvelope,
) -> Result<(), EnvelopeError> {
    next.check_version()?;
    let Some(stored) = stored else {
        return Ok(());
    };
    stored.check_version()?;
    if stored.kind != next.kind {
        return Err(EnvelopeError::KindMismatch {
            slot: stored.kind.as_str(),
            envelope: next.kind.as_str(),
        });
    }
    if next.revision <= stored.revision {
        return Err(EnvelopeError::StaleRevision {
            stored: stored.revision,
            found: next.revision,
        });
    }
    Ok(())
}

/// Why an envelope was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The stored format version is outside what this build reads or writes.
    #[error(
        "envelope version {found} is not supported (this build writes {CURRENT_ENVELOPE_VERSION})"
    )]
    UnsupportedVersion {
        /// Version found in the envelope.
        found: u16,
    },
    /// The nonce length does not match the declared AEAD.
    #[error("nonce is {found} bytes; {aead} needs {expected}")]
    NonceLength {
        /// Wire name of the AEAD.
        aead: &'static str,
        /// Exact nonce length of that AEAD.
        expected: usize,
        /// Length that was supplied.
        found: usize,
    },
    /// The envelope names another kind than the slot it is stored in.
    #[error("envelope kind `{envelope}` cannot be stored in slot `{slot}`")]
    KindMismatch {
        /// Kind of the stored slot.
        slot: &'static str,
        /// Kind of the incoming envelope.
        envelope: &'static str,
    },
    /// The incoming revision is not newer than the stored one.
    #[error("revision {found} is not newer than the stored {stored}")]
    StaleRevision {
        /// Revision already stored.
        stored: u64,
        /// Revision of the incoming envelope.
        found: u64,
    },
}

impl Serialize for StateKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for StateKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

impl Serialize for Aead {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Aead {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn envelope(revision: u64) -> ClientStateEnvelope {
        ClientStateEnvelope::sealed(
            CURRENT_ENVELOPE_VERSION,
            StateKind::FscpSession,
            revision,
            "dek-1".to_owned(),
            Aead::Aes256Gcm,
            vec![0x11; 12],
            vec![0x22, 0x33],
        )
        .expect("12-byte nonce matches AES-256-GCM")
    }

    #[test]
    fn the_aead_fixes_the_nonce_length() {
        assert_eq!(Aead::Aes256Gcm.nonce_len(), 12);
        assert_eq!(Aead::XChaCha20Poly1305.nonce_len(), 24);
        assert_eq!(Aead::Aes256Gcm.as_str(), "aes256-gcm");
        assert_eq!(Aead::XChaCha20Poly1305.as_str(), "xchacha20-poly1305");

        assert_eq!(
            ClientStateEnvelope::sealed(
                CURRENT_ENVELOPE_VERSION,
                StateKind::FscpSession,
                1,
                "dek".to_owned(),
                Aead::XChaCha20Poly1305,
                vec![0; 12],
                Vec::new(),
            ),
            Err(EnvelopeError::NonceLength {
                aead: "xchacha20-poly1305",
                expected: 24,
                found: 12,
            })
        );
        assert!(
            ClientStateEnvelope::sealed(
                CURRENT_ENVELOPE_VERSION,
                StateKind::FscpSession,
                1,
                "dek".to_owned(),
                Aead::XChaCha20Poly1305,
                vec![0; 24],
                Vec::new(),
            )
            .is_ok()
        );
    }

    #[test]
    fn the_aad_is_the_length_prefixed_golden_bytes() {
        let aad = envelope(7).aad("account-1", "social.web.v1");

        let mut expected = Vec::new();
        // len(version) || version
        expected.extend_from_slice(&2_u32.to_be_bytes());
        expected.extend_from_slice(&1_u16.to_be_bytes());
        // len(kind) || kind
        expected.extend_from_slice(&12_u32.to_be_bytes());
        expected.extend_from_slice(b"fscp.session");
        // len(aead) || aead
        expected.extend_from_slice(&10_u32.to_be_bytes());
        expected.extend_from_slice(b"aes256-gcm");
        // revision, bare u64 BE
        expected.extend_from_slice(&7_u64.to_be_bytes());
        // len(key_id) || key_id
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"dek-1");
        // len(account_id) || account_id
        expected.extend_from_slice(&9_u32.to_be_bytes());
        expected.extend_from_slice(b"account-1");
        // len(profile_id) || profile_id
        expected.extend_from_slice(&13_u32.to_be_bytes());
        expected.extend_from_slice(b"social.web.v1");

        assert_eq!(aad, expected);
    }

    #[test]
    fn the_aad_binds_the_identity_and_the_namespace() {
        let base = envelope(7);
        assert_ne!(
            base.aad("account-1", "social.web.v1"),
            base.aad("account-2", "social.web.v1"),
            "another account must not authenticate"
        );
        assert_ne!(
            base.aad("account-1", "social.web.v1"),
            base.aad("account-1", "social.shell.v1"),
            "another origin namespace must not authenticate"
        );
        let mut other_revision = envelope(8);
        other_revision.ciphertext = base.ciphertext.clone();
        assert_ne!(
            base.aad("account-1", "social.web.v1"),
            other_revision.aad("account-1", "social.web.v1"),
            "the revision is part of the AAD"
        );
    }

    #[test]
    fn a_newer_format_version_fails_closed() {
        let mut future = envelope(1);
        future.version = CURRENT_ENVELOPE_VERSION + 1;
        assert_eq!(
            future.check_version(),
            Err(EnvelopeError::UnsupportedVersion {
                found: CURRENT_ENVELOPE_VERSION + 1,
            })
        );

        let mut zero = envelope(1);
        zero.version = 0;
        assert_eq!(
            zero.check_version(),
            Err(EnvelopeError::UnsupportedVersion { found: 0 })
        );

        assert_eq!(
            accept_write(None, &future),
            Err(EnvelopeError::UnsupportedVersion {
                found: CURRENT_ENVELOPE_VERSION + 1,
            }),
            "a future envelope is never written over the stored one"
        );
    }

    #[test]
    fn the_revision_rule_is_strictly_monotonic() {
        let stored = envelope(5);

        assert_eq!(
            accept_write(Some(&stored), &envelope(6)),
            Ok(()),
            "a newer revision wins"
        );
        assert_eq!(
            accept_write(Some(&stored), &envelope(5)),
            Err(EnvelopeError::StaleRevision {
                stored: 5,
                found: 5,
            }),
            "an equal revision is rejected"
        );
        assert_eq!(
            accept_write(Some(&stored), &envelope(4)),
            Err(EnvelopeError::StaleRevision {
                stored: 5,
                found: 4,
            }),
            "a stale writer is rejected"
        );
        assert_eq!(
            accept_write(None, &stored),
            Ok(()),
            "the first write is free"
        );
    }

    #[test]
    fn a_kind_cannot_be_written_into_another_slot() {
        let stored = envelope(5);
        let mut other = envelope(6);
        other.kind = StateKind::FscpProfile;

        assert_eq!(
            accept_write(Some(&stored), &other),
            Err(EnvelopeError::KindMismatch {
                slot: "fscp.session",
                envelope: "fscp.profile",
            })
        );
    }

    #[test]
    fn the_envelope_serializes_with_camel_case_header_and_wire_kinds() {
        let value = serde_json::to_value(envelope(3)).expect("envelope serializes");

        assert_eq!(
            value,
            json!({
                "version": 1,
                "kind": "fscp.session",
                "revision": 3,
                "keyId": "dek-1",
                "aead": "aes256-gcm",
                "nonce": vec![0x11; 12],
                "ciphertext": vec![0x22, 0x33],
            })
        );

        let parsed: ClientStateEnvelope =
            serde_json::from_value(value.clone()).expect("envelope parses");
        assert_eq!(parsed, envelope(3));
        assert_eq!(serde_json::to_value(parsed).expect("re-serializes"), value);
    }

    #[test]
    fn an_unknown_kind_or_aead_is_rejected_on_read() {
        let mut value = serde_json::to_value(envelope(1)).expect("serializes");
        value["kind"] = json!("fscp.unknown");
        assert!(serde_json::from_value::<ClientStateEnvelope>(value).is_err());

        let mut value = serde_json::to_value(envelope(1)).expect("serializes");
        value["aead"] = json!("chacha20-poly1305");
        assert!(serde_json::from_value::<ClientStateEnvelope>(value).is_err());
    }
}
