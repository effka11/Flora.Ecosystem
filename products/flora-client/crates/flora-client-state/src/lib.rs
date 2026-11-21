//! `flora-client-state` — client state contracts of the functional product Flora.Client.
//!
//! Owner: `Flora.Client`. DTO ownership: `next-architecture.md` §5; state-kind ownership and
//! writers: `next-architecture.md` §10.1 (rev 21.2 note); crate rules: `architecture.md` §2.3.
//! This is the contracts layer — no I/O, no secret storage and no dependency on other workspace
//! crates, so it links into neither the shell nor SSR.
//!
//! Deliberately absent in this slice (`client-state-envelope.md` §3):
//!
//! - the platform key implementations themselves: [`AeadAdapter`], [`MacAdapter`] and
//!   [`KekAdapter`] are ports (`WebCrypto` on web, RustCrypto on native); the crate never sees key
//!   bytes. The WebCrypto KEK/HMAC adapters arrive with their first consumer (`P3-4b`).
//! - `MigrationRegistry`: schema migrations run **after** a successful rotation (§6) and arrive
//!   with the first schema change that needs them.
//! - the persisted keyring adapter (`IndexedDB` meta store) and the dry-run production import —
//!   `P3-4b`, together with the storage-budget row owned by perf/CI + client + security.

use std::fmt;
use std::str::FromStr;

mod aead;
mod envelope;
mod key_meta;
mod keyring;
mod mac;
mod store;
mod wrap;

pub use aead::{AeadAdapter, EnvelopeHeader, StateError, open, seal};
pub use envelope::{
    Aead, CURRENT_ENVELOPE_VERSION, ClientStateEnvelope, EnvelopeError, UnknownAead, accept_write,
};
pub use key_meta::{
    CURRENT_META_VERSION, ClientStateKeyMeta, KeyState, MetaError, UnknownKeyState,
    UnknownWrapAead, WRAP_NONCE_BYTES, WrapAead, WritePolicy, write_policy,
};
pub use keyring::{
    KeyMetaStore, Keyring, KeyringError, RotationContext, RotationError, RotationOutcome,
    RotationPlan, WriteContext, WriteError, rotate_kind, seal_for_meta,
};
pub use mac::{MacAdapter, MetaMacError, sign_meta, verify_meta};
pub use store::StateStore;
pub use wrap::{
    KekAdapter, WRAP_AAD_DOMAIN, WrapContext, WrapError, unwrap_dek, wrap_aad, wrap_dek,
};

/// Kind of persisted client state.
///
/// The string form is the wire name of the kind; it is stored next to the state, so the mapping
/// from variant to string is part of the contract and never changes within a major version.
///
/// External consumers must include a wildcard arm in `match` because the enum is non-exhaustive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum StateKind {
    /// FSCP profile state — owned by `flora-client-fscp-state`.
    FscpProfile,
    /// FSCP session state — owned by `flora-client-fscp-state`.
    FscpSession,
    /// FSCP key backup — owned by `flora-client-fscp-state`.
    FscpKeyBackup,
    /// Chat cache — owned by `flora-client-chat`.
    ChatCache,
    /// Session metadata — owned by `flora-client`.
    SessionMeta,
}

impl StateKind {
    /// Wire name of the kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FscpProfile => "fscp.profile",
            Self::FscpSession => "fscp.session",
            Self::FscpKeyBackup => "fscp.keyBackup",
            Self::ChatCache => "chat.cache",
            Self::SessionMeta => "session.meta",
        }
    }

    /// Crate that owns the state of this kind, i.e. the only writer of it
    /// (`next-architecture.md` §10.1).
    #[must_use]
    pub const fn owner(self) -> &'static str {
        match self {
            Self::FscpProfile | Self::FscpSession | Self::FscpKeyBackup => {
                "flora-client-fscp-state"
            }
            Self::ChatCache => "flora-client-chat",
            Self::SessionMeta => "flora-client",
        }
    }
}

impl FromStr for StateKind {
    type Err = UnknownStateKind;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "fscp.profile" => Ok(Self::FscpProfile),
            "fscp.session" => Ok(Self::FscpSession),
            "fscp.keyBackup" => Ok(Self::FscpKeyBackup),
            "chat.cache" => Ok(Self::ChatCache),
            "session.meta" => Ok(Self::SessionMeta),
            other => Err(UnknownStateKind {
                value: other.to_owned(),
            }),
        }
    }
}

/// Error returned when a string does not name any [`StateKind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownStateKind {
    value: String,
}

impl UnknownStateKind {
    /// The rejected string, unchanged.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for UnknownStateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown client state kind `{}`", self.value)
    }
}

impl std::error::Error for UnknownStateKind {}

impl fmt::Display for StateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant, with the wire name it must produce and its owning crate.
    const ALL: [(StateKind, &str, &str); 5] = [
        (
            StateKind::FscpProfile,
            "fscp.profile",
            "flora-client-fscp-state",
        ),
        (
            StateKind::FscpSession,
            "fscp.session",
            "flora-client-fscp-state",
        ),
        (
            StateKind::FscpKeyBackup,
            "fscp.keyBackup",
            "flora-client-fscp-state",
        ),
        (StateKind::ChatCache, "chat.cache", "flora-client-chat"),
        (StateKind::SessionMeta, "session.meta", "flora-client"),
    ];

    #[test]
    fn as_str_is_the_wire_name() {
        for (kind, name, _) in ALL {
            assert_eq!(kind.as_str(), name, "{kind:?}");
        }
    }

    #[test]
    fn from_str_round_trips_every_kind() {
        for (kind, name, _) in ALL {
            assert_eq!(name.parse::<StateKind>(), Ok(kind), "{name}");
            assert_eq!(kind.as_str().parse::<StateKind>(), Ok(kind), "{kind:?}");
        }
    }

    #[test]
    fn owner_names_the_writing_crate() {
        for (kind, name, owner) in ALL {
            assert_eq!(kind.owner(), owner, "{name}");
        }
    }

    #[test]
    fn unknown_string_is_rejected() {
        let error = "fscp.unknown".parse::<StateKind>().unwrap_err();
        assert_eq!(error.value(), "fscp.unknown");
        assert_eq!(
            error.to_string(),
            "unknown client state kind `fscp.unknown`"
        );
    }

    #[test]
    fn unknown_state_kind_is_a_std_error() {
        let error: &dyn std::error::Error = &"".parse::<StateKind>().unwrap_err();
        assert_eq!(error.to_string(), "unknown client state kind ``");
    }
}
