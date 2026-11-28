//! FCS-2 client core (feature `fcs2`).
//!
//! Additive v2 surface next to the frozen v1 modules: it never imports a v1
//! parser, envelope, RKE or session type. Contents:
//!
//! - [`bundle`] — verified active `UserDeviceKey` v2 material for PQXDH; the
//!   signature check is the single `fscp_core::v2::verify_active_device_bundle_v2`;
//! - [`pqxdh`] — initiator/responder transcript, `sessionId` and root key, with
//!   the D36 `(initiatorDeviceUuid, initiatorKeyEpochId, responderKeyEpochId)`
//!   context;
//! - [`ratchet`] — Double Ratchet core: `KDF_RK`/`KDF_CK`, header, message keys,
//!   skipped keys, DH rekey and duplicate/stale classification;
//! - [`session`] — directed session state, `compromised_local` and the
//!   `key_mismatch_suspect` threshold;
//! - [`envelope`] — DM envelope build/open over the ratchet: §6.3 AAD, recipient
//!   wraps, body AEAD, §6.4 signing port, size/recipient limits;
//! - [`safety_number`] — safety number v2 (§9, SHA-512, both identity epochs);
//! - [`ratchet_backup`] — the §10.1 ratchet-state JSON shape (backup logic is
//!   `FCS2-3b-2`);
//! - [`replay`] — duplicate/freshness classification; the persisted replay
//!   store is `FCS2-3b-1`.
//!
//! Storage, clocks, signing keys and transport are owned by the caller;
//! randomness enters only through [`fscp_crypto::v2::SecureRandom`].

pub mod bundle;
pub mod envelope;
pub mod pqxdh;
pub mod ratchet;
pub mod ratchet_backup;
pub mod replay;
pub mod safety_number;
pub mod session;

mod error;

#[cfg(test)]
mod tests;

pub use bundle::{
    ActiveDeviceBundleV2, DeviceBundleExpectation, OneTimePreKeyPublicMaterial,
    PqxdhRecipientPublicMaterial,
};
pub use envelope::{
    BodyKeyV2, BuiltDmEnvelopeV2, DmEnvelopeInputV2, EnvelopeSignerV2, HandshakeInputV2,
    OpenedDmEnvelopeV2, OwnEnvelopeRecipientV2, RecipientEnvelopeInputV2, VerifiedDmEnvelopeV2,
    build_dm_envelope_v2, open_dm_envelope_v2, open_dm_envelope_with_message_key_v2,
    open_verified_dm_envelope_v2, open_verified_dm_envelope_with_message_key_v2,
    verify_dm_envelope_v2,
};
pub use error::{
    EnvelopeError, PqxdhError, RatchetError, ReplayError, SafetyNumberError, StateBackupError,
};
pub use pqxdh::{
    PQXDH_TRANSCRIPT_DOMAIN, PqxdhInitiatorDerivation, PqxdhInitiatorInput,
    PqxdhResponderDerivation, PqxdhResponderInput, PqxdhSessionContext, ResponderOneTimePreKey,
    derive_pqxdh_initiator, derive_pqxdh_responder,
};
pub use ratchet::{
    FSCP_V2_MAX_RATCHET_JUMP, FSCP_V2_MAX_SKIPPED_KEYS, RatchetHeader, RatchetMessageClass,
    RatchetState,
};
pub use ratchet_backup::{FSCP_V2_MAX_SESSION_STATE_BYTES, restore_session_from_ratchet_state_v2};
pub use replay::{
    DuplicateStatusV2, FSCP_V2_MESSAGE_FRESHNESS_WINDOW_SECONDS, FreshnessCheckV2, FreshnessV2,
    MessageReplayKeyV2, RatchetPositionStatusV2, RatchetPositionV2,
    classify_created_at_freshness_v2, classify_message_replay_v2,
    classify_ratchet_position_in_state_v2, classify_ratchet_position_v2,
};
pub use safety_number::{
    SAFETY_NUMBER_DOMAIN_V2, SAFETY_NUMBER_HEX_CHARS_V2, SafetyNumberIdentityV2, SafetyNumberV2,
    safety_number_v2,
};
pub use session::{
    FSCP_V2_DECRYPT_COMPROMISE_THRESHOLD, FscpV2SessionRole, FscpV2SessionState,
    FscpV2SessionStatus,
};
