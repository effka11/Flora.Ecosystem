//! `ClientStateKeyMeta` — the keyring record of one `kind` (`client-state-envelope.md` §3).
//!
//! One meta per state kind: the DEK of that kind, the KEK it is wrapped under, the profile MAC
//! key id, the write budget and the rotation state. The record is not secret, but its integrity is
//! mandatory: the MAC over [`ClientStateKeyMeta::canonical`] is what a tampered `writes`,
//! `write_limit`, `state` or identity field cannot survive.
//!
//! # Canonical form and MAC
//!
//! The canonical bytes are a length-prefixed concatenation of the fields in declaration order,
//! `mac` excluded — the same shape the envelope AAD uses (`client-state-envelope.md` §4):
//!
//! ```text
//! put(meta_version)                     u16 BE, len = 2
//! put(kind)                             len(u32 BE) || bytes
//! put(account_id)                       len || bytes
//! put(profile_id)                       len || bytes
//! put(key_id)                           len || bytes
//! put(kek_id)                           len || bytes
//! put(mac_key_id)                       len || bytes
//! put(wrapped_dek)                      len || bytes
//! put(wrap_nonce)                       len || bytes
//! put(wrap_aead)                        len || bytes
//! put(created_at)                       u64 BE, len = 8
//! put(writes)                           u64 BE, len = 8
//! put(write_limit)                      u64 BE, len = 8
//! put(state)                            len || bytes
//! put_opt(old_key_id)                   presence byte, then len || bytes
//! put_opt(new_key_id)                   presence byte, then len || bytes
//! put_opt(rotation_txn_id)              presence byte, then u64 BE
//! put(committed)                        one byte, 0 or 1
//! ```
//!
//! Optional fields carry an explicit presence byte so `None` and `Some("")` cannot collide.
//! `meta_version`, `account_id`, `profile_id` and `mac_key_id` all enter the MAC
//! (`client-state-envelope.md` §3), which is what makes a cross-account or cross-profile meta swap
//! fail closed even before the envelope is read.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::StateKind;
use crate::envelope::Aead;

/// Meta format this build writes; an older/newer version fails closed.
pub const CURRENT_META_VERSION: u16 = 1;

/// Nonce length of the `AES-GCM` DEK wrap (AES-KW uses no nonce).
pub const WRAP_NONCE_BYTES: usize = 12;

/// Write policy of one envelope AEAD: the hard limit and the operational rotation threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WritePolicy {
    /// No write is allowed once `writes == hard_limit`.
    pub hard_limit: u64,
    /// Rotation should start once `writes >= rotate_threshold`.
    pub rotate_threshold: u64,
}

/// Write policy of `aead` (`client-state-envelope.md` §3).
///
/// `XChaCha20-Poly1305` has a 24-byte nonce, so the theoretical limit is `2^64`; a `u64` counter
/// saturates at `u64::MAX`, which is the value stored as the hard limit.
#[must_use]
pub const fn write_policy(aead: Aead) -> WritePolicy {
    match aead {
        Aead::Aes256Gcm => WritePolicy {
            hard_limit: 1 << 32,
            rotate_threshold: 1 << 31,
        },
        Aead::XChaCha20Poly1305 => WritePolicy {
            hard_limit: u64::MAX,
            rotate_threshold: 1 << 48,
        },
    }
}

/// AEAD that wraps the DEK under the KEK (`client-state-envelope.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WrapAead {
    /// AES key wrap — no nonce; `wrap_nonce` is empty.
    AesKw,
    /// `AES-256-GCM` — a 12-byte CSPRNG nonce, unique per KEK, never reused.
    Aes256Gcm,
}

impl WrapAead {
    /// Wire name encoded in the meta.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AesKw => "aes-kw",
            Self::Aes256Gcm => "aes256-gcm",
        }
    }

    /// Exact wrap-nonce length of this AEAD.
    #[must_use]
    pub const fn nonce_len(self) -> usize {
        match self {
            Self::AesKw => 0,
            Self::Aes256Gcm => WRAP_NONCE_BYTES,
        }
    }
}

impl FromStr for WrapAead {
    type Err = UnknownWrapAead;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "aes-kw" => Ok(Self::AesKw),
            "aes256-gcm" => Ok(Self::Aes256Gcm),
            other => Err(UnknownWrapAead {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not name any [`WrapAead`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownWrapAead {
    value: String,
}

impl UnknownWrapAead {
    /// The rejected string, unchanged.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for UnknownWrapAead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown DEK wrap AEAD `{}`", self.value)
    }
}

impl std::error::Error for UnknownWrapAead {}

/// Lifecycle of the DEK of one kind (`client-state-envelope.md` §3/§5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    /// The DEK encrypts new writes.
    Active,
    /// A rotation transaction started but has not committed.
    Rotating,
    /// Kept for N−1 reads until the TTL expires.
    Retiring,
    /// Kept for N−1 reads only in the historical record.
    Retired,
}

impl KeyState {
    /// Wire name encoded in the meta.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Rotating => "rotating",
            Self::Retiring => "retiring",
            Self::Retired => "retired",
        }
    }
}

impl FromStr for KeyState {
    type Err = UnknownKeyState;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "active" => Ok(Self::Active),
            "rotating" => Ok(Self::Rotating),
            "retiring" => Ok(Self::Retiring),
            "retired" => Ok(Self::Retired),
            other => Err(UnknownKeyState {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not name any [`KeyState`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKeyState {
    value: String,
}

impl UnknownKeyState {
    /// The rejected string, unchanged.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for UnknownKeyState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown client state key state `{}`", self.value)
    }
}

impl std::error::Error for UnknownKeyState {}

/// Keyring record of one state kind (`client-state-envelope.md` §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStateKeyMeta {
    /// Format version, [`CURRENT_META_VERSION`] for a fresh record.
    pub meta_version: u16,
    /// State kind this record owns; the keyring has exactly one record per kind.
    pub kind: StateKind,
    /// Account the DEK belongs to (also part of the envelope AAD).
    pub account_id: String,
    /// Origin namespace (also part of the envelope AAD).
    pub profile_id: String,
    /// DEK identifier currently encrypting this kind.
    pub key_id: String,
    /// KEK identifier the DEK is wrapped under.
    pub kek_id: String,
    /// Profile MAC key identifier.
    pub mac_key_id: String,
    /// DEK ciphertext (AES-KW or AES-GCM), never a raw key.
    pub wrapped_dek: Vec<u8>,
    /// Nonce of the DEK wrap; empty for AES-KW.
    pub wrap_nonce: Vec<u8>,
    /// AEAD of `wrapped_dek`.
    pub wrap_aead: WrapAead,
    /// Creation time of the record (Unix seconds).
    pub created_at: u64,
    /// Writes performed with this DEK; incremented before the envelope write.
    pub writes: u64,
    /// Hard write limit of this DEK; at or above it no write is allowed.
    pub write_limit: u64,
    /// Lifecycle state of this DEK.
    pub state: KeyState,
    /// Previous DEK id (`Some` during and after a rotation).
    pub old_key_id: Option<String>,
    /// New DEK id (`Some` from the moment rotation starts).
    pub new_key_id: Option<String>,
    /// Monotonic rotation transaction id.
    pub rotation_txn_id: Option<u64>,
    /// Whether the rotation transaction committed.
    pub committed: bool,
    /// `HMAC-SHA256(profile_mac_key, canonical)`; empty until signed.
    pub mac: Vec<u8>,
}

impl ClientStateKeyMeta {
    /// Canonical bytes covered by the MAC (see the module docs for the exact layout).
    #[must_use]
    pub fn canonical(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, &self.meta_version.to_be_bytes());
        put(&mut out, self.kind.as_str().as_bytes());
        put(&mut out, self.account_id.as_bytes());
        put(&mut out, self.profile_id.as_bytes());
        put(&mut out, self.key_id.as_bytes());
        put(&mut out, self.kek_id.as_bytes());
        put(&mut out, self.mac_key_id.as_bytes());
        put(&mut out, &self.wrapped_dek);
        put(&mut out, &self.wrap_nonce);
        put(&mut out, self.wrap_aead.as_str().as_bytes());
        put(&mut out, &self.created_at.to_be_bytes());
        put(&mut out, &self.writes.to_be_bytes());
        put(&mut out, &self.write_limit.to_be_bytes());
        put(&mut out, self.state.as_str().as_bytes());
        put_opt(&mut out, self.old_key_id.as_deref());
        put_opt(&mut out, self.new_key_id.as_deref());
        match self.rotation_txn_id {
            None => out.push(0),
            Some(txn) => {
                out.push(1);
                put(&mut out, &txn.to_be_bytes());
            }
        }
        out.push(u8::from(self.committed));
        out
    }

    /// Structural validation of the record (`client-state-envelope.md` §3).
    ///
    /// # Errors
    ///
    /// [`MetaError`] for an unsupported version, an empty identity field, aliased key ids, a wrap
    /// nonce that does not match [`ClientStateKeyMeta::wrap_aead`], an empty wrapped DEK, a write
    /// counter above its own limit, or a rotation state that contradicts `committed`/ids.
    pub fn check(&self) -> Result<(), MetaError> {
        if self.meta_version != CURRENT_META_VERSION {
            return Err(MetaError::UnsupportedVersion {
                found: self.meta_version,
            });
        }
        for (field, value) in [
            ("account_id", self.account_id.as_str()),
            ("profile_id", self.profile_id.as_str()),
            ("key_id", self.key_id.as_str()),
            ("kek_id", self.kek_id.as_str()),
            ("mac_key_id", self.mac_key_id.as_str()),
        ] {
            if value.is_empty() {
                return Err(MetaError::EmptyField { field });
            }
        }
        if self.key_id == self.kek_id
            || self.key_id == self.mac_key_id
            || self.kek_id == self.mac_key_id
        {
            return Err(MetaError::KeyIdAlias);
        }
        if self.wrapped_dek.is_empty() {
            return Err(MetaError::EmptyWrappedDek);
        }
        if self.wrap_nonce.len() != self.wrap_aead.nonce_len() {
            return Err(MetaError::WrapNonceLength {
                aead: self.wrap_aead.as_str(),
                expected: self.wrap_aead.nonce_len(),
                found: self.wrap_nonce.len(),
            });
        }
        if self.writes > self.write_limit {
            return Err(MetaError::WriteLimit {
                writes: self.writes,
                limit: self.write_limit,
            });
        }
        self.check_state()
    }

    /// Whether this record describes a rotation that has not committed yet.
    #[must_use]
    pub fn is_rotating(&self) -> bool {
        self.state == KeyState::Rotating
    }

    /// Whether `aead`'s policy allows the current `write_limit`.
    ///
    /// # Errors
    ///
    /// [`MetaError::WriteLimitPolicy`] when the limit is zero or above what `aead` allows.
    pub fn check_write_limit(&self, aead: Aead) -> Result<WritePolicy, MetaError> {
        let policy = write_policy(aead);
        if self.write_limit == 0 || self.write_limit > policy.hard_limit {
            return Err(MetaError::WriteLimitPolicy {
                limit: self.write_limit,
                hard_limit: policy.hard_limit,
                aead: aead.as_str(),
            });
        }
        Ok(policy)
    }

    /// Whether the operational rotation threshold is reached for `aead`.
    ///
    /// # Errors
    ///
    /// [`MetaError::WriteLimitPolicy`] as in [`Self::check_write_limit`].
    pub fn rotation_due(&self, aead: Aead) -> Result<bool, MetaError> {
        let policy = self.check_write_limit(aead)?;
        Ok(self.state == KeyState::Active && self.writes >= policy.rotate_threshold)
    }

    /// The same record with `writes` incremented by one, as the writer must persist it **before**
    /// the envelope write (`client-state-envelope.md` §3).
    ///
    /// # Errors
    ///
    /// - [`MetaError::WritesDisabled`] when the kill switch is off;
    /// - [`MetaError::WriteLimitReached`] when the budget is exhausted (a write needs
    ///   `writes < write_limit`);
    /// - any structural error of [`Self::check`] or [`Self::check_write_limit`].
    pub fn next_write(&self, envelope_aead: Aead, writes_enabled: bool) -> Result<Self, MetaError> {
        if !writes_enabled {
            return Err(MetaError::WritesDisabled);
        }
        self.check()?;
        self.check_write_limit(envelope_aead)?;
        if self.state != KeyState::Active {
            return Err(MetaError::StateInvariant {
                state: self.state.as_str(),
            });
        }
        if self.writes >= self.write_limit {
            return Err(MetaError::WriteLimitReached {
                writes: self.writes,
                limit: self.write_limit,
            });
        }
        let mut next = self.clone();
        next.writes += 1;
        Ok(next)
    }

    fn check_state(&self) -> Result<(), MetaError> {
        match self.state {
            KeyState::Rotating => {
                if self.committed {
                    return Err(MetaError::StateInvariant { state: "rotating" });
                }
                if self.new_key_id.is_none() || self.rotation_txn_id.is_none() {
                    return Err(MetaError::StateInvariant { state: "rotating" });
                }
            }
            KeyState::Active | KeyState::Retiring | KeyState::Retired => {
                if !self.committed {
                    return Err(MetaError::StateInvariant {
                        state: self.state.as_str(),
                    });
                }
                if matches!(self.state, KeyState::Retiring | KeyState::Retired) {
                    let Some(old) = self.old_key_id.as_deref() else {
                        return Err(MetaError::StateInvariant {
                            state: self.state.as_str(),
                        });
                    };
                    if old == self.key_id {
                        return Err(MetaError::StateInvariant {
                            state: self.state.as_str(),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

/// Append `len(bytes) as u32 BE` followed by `bytes` (the envelope AAD width, §4).
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Append an explicit presence byte, then the value when present.
fn put_opt(out: &mut Vec<u8>, value: Option<&str>) {
    match value {
        None => out.push(0),
        Some(value) => {
            out.push(1);
            put(out, value.as_bytes());
        }
    }
}

/// Why a key-meta record or a write against it was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetaError {
    /// The meta format version is not this build's.
    #[error("key meta version {found} is not supported (this build writes {CURRENT_META_VERSION})")]
    UnsupportedVersion {
        /// Version found in the record.
        found: u16,
    },
    /// An identity field is empty.
    #[error("key meta field `{field}` is empty")]
    EmptyField {
        /// Offending field.
        field: &'static str,
    },
    /// Two key identifiers are the same; the DEK, KEK and MAC key must be distinct.
    #[error("key meta reuses one identifier for the DEK, KEK or MAC key")]
    KeyIdAlias,
    /// The record carries no wrapped DEK.
    #[error("key meta carries an empty wrapped DEK")]
    EmptyWrappedDek,
    /// The wrap nonce does not match the wrap AEAD.
    #[error("wrap nonce is {found} bytes; {aead} needs {expected}")]
    WrapNonceLength {
        /// Wire name of the wrap AEAD.
        aead: &'static str,
        /// Exact nonce length of that AEAD.
        expected: usize,
        /// Length that was supplied.
        found: usize,
    },
    /// The write counter is above its own limit.
    #[error("key meta writes {writes} exceed the limit {limit}")]
    WriteLimit {
        /// Stored counter.
        writes: u64,
        /// Stored limit.
        limit: u64,
    },
    /// The stored limit is zero or above the AEAD's hard limit.
    #[error("{aead} allows at most {hard_limit} writes, the meta says {limit}")]
    WriteLimitPolicy {
        /// Stored limit.
        limit: u64,
        /// Hard limit of the envelope AEAD.
        hard_limit: u64,
        /// Wire name of the envelope AEAD.
        aead: &'static str,
    },
    /// The envelope AEAD's budget is exhausted; rotation is required.
    #[error("write budget is exhausted ({writes} of {limit}); rotate the DEK")]
    WriteLimitReached {
        /// Writes already performed.
        writes: u64,
        /// Stored limit.
        limit: u64,
    },
    /// The kill switch disables envelope writes.
    #[error("client state writes are disabled")]
    WritesDisabled,
    /// The `state`/`committed`/id combination is not a legal lifecycle point.
    #[error("key meta state `{state}` contradicts its rotation fields")]
    StateInvariant {
        /// Wire name of the state.
        state: &'static str,
    },
}

impl Serialize for WrapAead {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WrapAead {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

impl Serialize for KeyState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for KeyState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ClientStateKeyMeta {
        ClientStateKeyMeta {
            meta_version: CURRENT_META_VERSION,
            kind: StateKind::FscpSession,
            account_id: "account-1".to_owned(),
            profile_id: "social.web.v1".to_owned(),
            key_id: "dek-2".to_owned(),
            kek_id: "kek-1".to_owned(),
            mac_key_id: "mac-1".to_owned(),
            wrapped_dek: vec![0xaa, 0xbb],
            wrap_nonce: vec![0x11; WRAP_NONCE_BYTES],
            wrap_aead: WrapAead::Aes256Gcm,
            created_at: 1_700_000_000,
            writes: 5,
            write_limit: 100,
            state: KeyState::Active,
            old_key_id: None,
            new_key_id: None,
            rotation_txn_id: None,
            committed: true,
            mac: Vec::new(),
        }
    }

    #[test]
    fn the_canonical_bytes_are_length_prefixed_in_declaration_order() {
        let canonical = meta().canonical();

        let mut expected = Vec::new();
        expected.extend_from_slice(&2_u32.to_be_bytes());
        expected.extend_from_slice(&1_u16.to_be_bytes());
        expected.extend_from_slice(&12_u32.to_be_bytes());
        expected.extend_from_slice(b"fscp.session");
        expected.extend_from_slice(&9_u32.to_be_bytes());
        expected.extend_from_slice(b"account-1");
        expected.extend_from_slice(&13_u32.to_be_bytes());
        expected.extend_from_slice(b"social.web.v1");
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"dek-2");
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"kek-1");
        expected.extend_from_slice(&5_u32.to_be_bytes());
        expected.extend_from_slice(b"mac-1");
        expected.extend_from_slice(&2_u32.to_be_bytes());
        expected.extend_from_slice(&[0xaa, 0xbb]);
        expected.extend_from_slice(&12_u32.to_be_bytes());
        expected.extend_from_slice(&[0x11; WRAP_NONCE_BYTES]);
        expected.extend_from_slice(&10_u32.to_be_bytes());
        expected.extend_from_slice(b"aes256-gcm");
        expected.extend_from_slice(&8_u32.to_be_bytes());
        expected.extend_from_slice(&1_700_000_000_u64.to_be_bytes());
        expected.extend_from_slice(&8_u32.to_be_bytes());
        expected.extend_from_slice(&5_u64.to_be_bytes());
        expected.extend_from_slice(&8_u32.to_be_bytes());
        expected.extend_from_slice(&100_u64.to_be_bytes());
        expected.extend_from_slice(&6_u32.to_be_bytes());
        expected.extend_from_slice(b"active");
        expected.push(0); // old_key_id
        expected.push(0); // new_key_id
        expected.push(0); // rotation_txn_id
        expected.push(1); // committed

        assert_eq!(canonical, expected);
    }

    #[test]
    fn optional_fields_do_not_collide_with_empty_strings() {
        let mut absent = meta();
        absent.old_key_id = None;
        let mut empty = meta();
        empty.old_key_id = Some(String::new());
        assert_ne!(absent.canonical(), empty.canonical());
    }

    #[test]
    fn every_identity_field_is_inside_the_canonical_bytes() {
        let base = meta().canonical();
        let mutations: [fn(&mut ClientStateKeyMeta); 9] = [
            |m| m.account_id.push('x'),
            |m| m.profile_id.push('x'),
            |m| m.kind = StateKind::FscpProfile,
            |m| m.key_id.push('x'),
            |m| m.kek_id.push('x'),
            |m| m.mac_key_id.push('x'),
            |m| m.wrapped_dek.push(0x01),
            |m| m.writes += 1,
            |m| m.committed = !m.committed,
        ];
        for mutate in mutations {
            let mut other = meta();
            mutate(&mut other);
            assert_ne!(base, other.canonical(), "a field escaped the MAC input");
        }
    }

    #[test]
    fn a_valid_record_passes_the_structural_check() {
        meta().check().expect("active record");
    }

    #[test]
    fn a_future_meta_version_fails_closed() {
        let mut future = meta();
        future.meta_version = CURRENT_META_VERSION + 1;
        assert_eq!(
            future.check(),
            Err(MetaError::UnsupportedVersion {
                found: CURRENT_META_VERSION + 1
            })
        );
    }

    #[test]
    fn the_identity_fields_and_key_ids_are_mandatory() {
        let mut empty_account = meta();
        empty_account.account_id.clear();
        assert_eq!(
            empty_account.check(),
            Err(MetaError::EmptyField {
                field: "account_id"
            })
        );

        let mut alias = meta();
        alias.kek_id = alias.key_id.clone();
        assert_eq!(alias.check(), Err(MetaError::KeyIdAlias));
    }

    #[test]
    fn the_wrap_nonce_follows_the_wrap_aead() {
        let mut aws_kw = meta();
        aws_kw.wrap_aead = WrapAead::AesKw;
        assert_eq!(
            aws_kw.check(),
            Err(MetaError::WrapNonceLength {
                aead: "aes-kw",
                expected: 0,
                found: WRAP_NONCE_BYTES
            })
        );

        aws_kw.wrap_nonce.clear();
        aws_kw.check().expect("AES-KW carries no nonce");
    }

    #[test]
    fn the_write_boundaries_are_strictly_monotonic() {
        let mut record = meta();
        record.write_limit = 10;
        record.writes = 9;
        let next = record.next_write(Aead::Aes256Gcm, true).expect("limit-1");
        assert_eq!(next.writes, 10);

        assert_eq!(
            next.next_write(Aead::Aes256Gcm, true),
            Err(MetaError::WriteLimitReached {
                writes: 10,
                limit: 10
            })
        );

        let mut tampered = meta();
        tampered.writes = tampered.write_limit + 1;
        assert_eq!(
            tampered.check(),
            Err(MetaError::WriteLimit {
                writes: 101,
                limit: 100
            })
        );
    }

    #[test]
    fn the_write_limit_is_bounded_by_the_envelope_aead() {
        let mut aes = meta();
        aes.write_limit = write_policy(Aead::Aes256Gcm).hard_limit + 1;
        assert!(
            matches!(
                aes.check_write_limit(Aead::Aes256Gcm),
                Err(MetaError::WriteLimitPolicy { .. })
            ),
            "a record may not claim more writes than AES-GCM allows"
        );
        aes.write_limit = write_policy(Aead::XChaCha20Poly1305).rotate_threshold;
        assert!(
            aes.check_write_limit(Aead::Aes256Gcm).is_err(),
            "the same limit is only valid under XChaCha20"
        );
        aes.check_write_limit(Aead::XChaCha20Poly1305)
            .expect("XChaCha20 allows it");
    }

    #[test]
    fn rotation_becomes_due_at_the_threshold_and_not_before() {
        let mut record = meta();
        record.write_limit = write_policy(Aead::Aes256Gcm).hard_limit;
        record.writes = write_policy(Aead::Aes256Gcm).rotate_threshold - 1;
        assert_eq!(record.rotation_due(Aead::Aes256Gcm), Ok(false));
        record.writes = write_policy(Aead::Aes256Gcm).rotate_threshold;
        assert_eq!(record.rotation_due(Aead::Aes256Gcm), Ok(true));

        record.state = KeyState::Rotating;
        record.new_key_id = Some("dek-3".to_owned());
        record.rotation_txn_id = Some(1);
        record.committed = false;
        assert_eq!(
            record.rotation_due(Aead::Aes256Gcm),
            Ok(false),
            "a rotation in flight is not due again"
        );
    }

    #[test]
    fn the_kill_switch_blocks_writes_without_touching_the_record() {
        let record = meta();
        assert_eq!(
            record.next_write(Aead::Aes256Gcm, false),
            Err(MetaError::WritesDisabled)
        );
        record.check().expect("the record itself stays readable");
    }

    #[test]
    fn the_rotation_states_must_be_consistent() {
        let mut rotating = meta();
        rotating.state = KeyState::Rotating;
        assert_eq!(
            rotating.check(),
            Err(MetaError::StateInvariant { state: "rotating" }),
            "rotating requires new_key_id, txn and committed=false"
        );

        rotating.committed = false;
        rotating.new_key_id = Some("dek-3".to_owned());
        rotating.rotation_txn_id = Some(7);
        rotating.old_key_id = Some("dek-1".to_owned());
        rotating.check().expect("a legal rotating record");

        rotating.committed = true;
        rotating.state = KeyState::Retiring;
        rotating.check().expect("a legal retiring record");

        rotating.old_key_id = Some(rotating.key_id.clone());
        assert_eq!(
            rotating.check(),
            Err(MetaError::StateInvariant { state: "retiring" })
        );
    }

    #[test]
    fn the_record_round_trips_through_camel_case_json() {
        let record = meta();
        let json = serde_json::to_string(&record).expect("serialize");
        assert!(json.contains("\"metaVersion\":1"), "{json}");
        assert!(json.contains("\"kind\":\"fscp.session\""), "{json}");
        assert!(json.contains("\"wrapAead\":\"aes256-gcm\""), "{json}");
        assert!(json.contains("\"state\":\"active\""), "{json}");
        let back: ClientStateKeyMeta = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, record);
    }

    #[test]
    fn an_unknown_state_or_wrap_aead_is_rejected_on_read() {
        let mut json = serde_json::to_value(meta()).expect("serialize");
        json["state"] = serde_json::Value::from("frozen");
        assert!(serde_json::from_value::<ClientStateKeyMeta>(json).is_err());

        let mut json = serde_json::to_value(meta()).expect("serialize");
        json["wrapAead"] = serde_json::Value::from("rsa-oaep");
        assert!(serde_json::from_value::<ClientStateKeyMeta>(json).is_err());
    }
}
