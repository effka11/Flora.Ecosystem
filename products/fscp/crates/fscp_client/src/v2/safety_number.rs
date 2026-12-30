//! FCS-2 safety number v2 (`fscp_v2.md` §9).
//!
//! Preimage (UTF-8, no BOM), single `|` separators:
//!
//! ```text
//! flora.fscp.v2.safety-number|<conversationUuid>|<userUuidLow>|<keyEpochIdLow>|
//! <edLowB64u>|<mlDsaLowB64u>|<userUuidHigh>|<keyEpochIdHigh>|
//! <edHighB64u>|<mlDsaHighB64u>
//! ```
//!
//! Identities are ordered by Ed25519 public key memcmp, then by ML-DSA-65
//! public key memcmp; `userUuid`/`keyEpochId` travel with their keys. The
//! output is lowercase hex SHA-512 (128 characters). Both participants compute
//! the same number while their epochs differ.

use fscp_core::v2::encode_base64url_v2;
use sha2::{Digest, Sha512};
use uuid::Uuid;

use crate::v2::error::SafetyNumberError;

/// Safety-number preimage domain (§8 KDF/preimage list).
pub const SAFETY_NUMBER_DOMAIN_V2: &str = "flora.fscp.v2.safety-number";
/// Hex characters of the SHA-512 output.
pub const SAFETY_NUMBER_HEX_CHARS_V2: usize = 128;
/// ML-DSA-65 public key length.
pub const SAFETY_NUMBER_ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1952;

/// One participant identity of the 1:1 session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyNumberIdentityV2 {
    /// Account `userUuid`.
    pub user_uuid: Uuid,
    /// Epoch identity used in this session (each side may differ).
    pub key_epoch_id: Uuid,
    /// Account identity Ed25519 public key.
    pub ed25519_public_key: [u8; 32],
    /// Account identity ML-DSA-65 public key.
    pub ml_dsa_65_public_key: Vec<u8>,
}

/// Safety number plus its exact preimage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyNumberV2 {
    preimage: String,
    hex: String,
}

impl SafetyNumberV2 {
    /// Exact §9 preimage.
    #[must_use]
    pub fn preimage(&self) -> &str {
        &self.preimage
    }

    /// Lowercase hex SHA-512, 128 characters.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.hex
    }

    /// Constant-time comparison for an OOB-verified number.
    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        use subtle::ConstantTimeEq as _;
        self.hex.as_bytes().ct_eq(candidate.as_bytes()).into()
    }
}

/// Compute the §9 safety number from the two participant identities.
///
/// Input order is irrelevant; the keys decide the ordering.
///
/// # Errors
///
/// [`SafetyNumberError::MlDsaKeyLength`] for a non-1952-byte ML-DSA-65 key;
/// [`SafetyNumberError::IdenticalSigningKeys`] when ordering would be ambiguous.
pub fn safety_number_v2(
    conversation_uuid: &Uuid,
    first: &SafetyNumberIdentityV2,
    second: &SafetyNumberIdentityV2,
) -> Result<SafetyNumberV2, SafetyNumberError> {
    for identity in [first, second] {
        if identity.ml_dsa_65_public_key.len() != SAFETY_NUMBER_ML_DSA_65_PUBLIC_KEY_BYTES {
            return Err(SafetyNumberError::MlDsaKeyLength);
        }
    }
    if first.ed25519_public_key == second.ed25519_public_key
        && first.ml_dsa_65_public_key == second.ml_dsa_65_public_key
    {
        return Err(SafetyNumberError::IdenticalSigningKeys);
    }
    let (low, high) = if (&first.ed25519_public_key, &first.ml_dsa_65_public_key)
        <= (&second.ed25519_public_key, &second.ml_dsa_65_public_key)
    {
        (first, second)
    } else {
        (second, first)
    };
    let preimage = [
        SAFETY_NUMBER_DOMAIN_V2.to_string(),
        conversation_uuid.to_string(),
        low.user_uuid.to_string(),
        low.key_epoch_id.to_string(),
        encode_base64url_v2(&low.ed25519_public_key),
        encode_base64url_v2(&low.ml_dsa_65_public_key),
        high.user_uuid.to_string(),
        high.key_epoch_id.to_string(),
        encode_base64url_v2(&high.ed25519_public_key),
        encode_base64url_v2(&high.ml_dsa_65_public_key),
    ]
    .join("|");
    let digest = Sha512::digest(preimage.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    debug_assert_eq!(hex.len(), SAFETY_NUMBER_HEX_CHARS_V2);
    Ok(SafetyNumberV2 { preimage, hex })
}
