//! FCS-2 v2 surface (feature `fcs2`).
//!
//! Portable, I/O-free building blocks owned by `fscp-core`: v2 canonical JSON,
//! FCS-2 identifiers, the single hybrid signature verifier, and active
//! `UserDeviceKey` v2 bundle verification. This module is additive; the v1
//! wire validator above remains frozen and unchanged.

pub mod bundle;
pub mod canonical;
pub mod hybrid_signature;
pub mod ids;

pub use bundle::{VerifiedDeviceBundleV2, verify_active_device_bundle_v2};
pub use canonical::{canonical_json_v2, canonical_json_v2_bytes};
pub use hybrid_signature::verify_hybrid_signature_v2;
pub use ids::{
    conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
    session_id_v2,
};

#[cfg(test)]
mod tests;
