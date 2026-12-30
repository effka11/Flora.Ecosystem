//! Safety number v1 — byte parity with `products/fscp/ts/src/safety_number.ts`.
//!
//! Two clients must derive the same lowercase hex fingerprint from the same
//! inputs so the number can be compared out-of-band. The preimage sorts the two
//! Ed25519 identity public keys lexicographically (lower first) before encoding,
//! so participant order does not matter.

use std::cmp::Ordering;

use sha2::{Digest, Sha256};

use fscp_crypto::base64url;

/// `flora.fscp.v1.safety-number`.
pub const FSCP_SAFETY_NUMBER_CONTEXT_V1: &str = "flora.fscp.v1.safety-number";

/// `compareBytes`: lexicographic comparison of byte slices.
#[must_use]
pub fn compare_bytes(a: &[u8], b: &[u8]) -> Ordering {
    a.cmp(b)
}

/// Inputs of the v1 safety-number preimage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyNumberInputV1 {
    /// Key epoch id, lowercased into the preimage.
    pub key_epoch_id: String,
    /// Conversation uuid, lowercased into the preimage.
    pub conversation_uuid: String,
    /// Ed25519 epoch account identity public key of participant A (32 bytes).
    pub identity_public_key_a: [u8; 32],
    /// Ed25519 epoch account identity public key of participant B (32 bytes).
    pub identity_public_key_b: [u8; 32],
}

/// `safetyNumberPreimageV1`: the UTF-8 string hashed into the safety number.
#[must_use]
pub fn safety_number_preimage_v1(input: &SafetyNumberInputV1) -> String {
    let (low, high) = if compare_bytes(&input.identity_public_key_a, &input.identity_public_key_b)
        != Ordering::Greater
    {
        (&input.identity_public_key_a, &input.identity_public_key_b)
    } else {
        (&input.identity_public_key_b, &input.identity_public_key_a)
    };
    format!(
        "{FSCP_SAFETY_NUMBER_CONTEXT_V1}|{}|{}|{}|{}",
        input.key_epoch_id.to_lowercase(),
        input.conversation_uuid.to_lowercase(),
        base64url::encode(low),
        base64url::encode(high),
    )
}

/// `computeSafetyNumberV1`: lowercase hex SHA-256 of the UTF-8 preimage.
#[must_use]
pub fn compute_safety_number_v1(input: &SafetyNumberInputV1) -> String {
    let preimage = safety_number_preimage_v1(input);
    hex::encode(Sha256::digest(preimage.as_bytes()))
}
