//! Portable FSCP crypto used by native consumers.
//!
//! Message/session SoT remains `products/fscp/ts` (`@flora/fscp`); this crate
//! implements the libsodium-compatible primitive set those sources call — X25519,
//! Ed25519, XChaCha20-Poly1305 IETF and Argon2id13 — plus the byte-exact AAD
//! builders, the recipient key envelope (RKE) and the message-franking client
//! crypto (disclosure seal, report-key wraps, jury verdict), so a Rust consumer
//! derives the same bytes as the client SoT. The bounded notification-preview
//! decrypt surface for Android/iOS stays here too.
//!
//! Boundaries (`architecture.md` §2.3, INV-25, `tools/check_fscp_purity.mjs`):
//!
//! - no I/O and no entropy crate: randomness enters through [`random::SecureRandom`],
//!   which the host adapter binds to the platform CSPRNG;
//! - canonical JSON and agreement key ids belong to `fscp-core` and are re-exported
//!   from here rather than reimplemented;
//! - secrets live in zeroizing wrappers, are redacted in `Debug`, and every
//!   attacker-controlled input is rejected with a typed [`CryptoError`].

pub use fscp_contracts::{BOOTSTRAP_KEY_EPOCH_ID, WIRE_PREFIX};
pub use fscp_core::{agreement_public_key_id, canonical_json};

pub mod aad;
pub mod aead;
pub mod base64url;
pub mod ed25519;
pub mod franking;
pub mod pwhash;
pub mod random;
pub mod rke;
pub mod x25519;

#[cfg(feature = "fcs2")]
pub mod v2;

mod error;
mod notification_preview;

#[cfg(test)]
mod parity_tests;

pub use error::CryptoError;
pub use franking::FrankingError;
pub use notification_preview::{
    NotificationPreviewError, NotificationPreviewPlaintext, open_notification_preview,
};
pub use rke::RkeError;
