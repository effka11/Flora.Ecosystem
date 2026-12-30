//! Single FCS-2 hybrid signature verifier (Ed25519 + ML-DSA-65).
//!
//! `fscp_core` owns this verifier; `fscp_crypto` reuses it. Both components are
//! mandatory: a valid Ed25519 signature with an invalid ML-DSA-65 signature (or
//! vice versa) is a rejection.

use ed25519_dalek::{Signature as Ed25519Signature, VerifyingKey as Ed25519VerifyingKey};
use ml_dsa::{
    KeyInit as _, MlDsa65, Signature as MlDsaSignature, Verifier as _,
    VerifyingKey as MlDsaVerifyingKey,
};

/// Verify both halves over the exact preimage.
pub fn verify_hybrid_signature_v2(
    ed25519_public_key: &[u8; 32],
    ml_dsa_65_public_key: &[u8],
    preimage: &[u8],
    ed25519_signature: &[u8; 64],
    ml_dsa_65_signature: &[u8],
) -> Result<(), String> {
    let ed25519_key = Ed25519VerifyingKey::from_bytes(ed25519_public_key)
        .map_err(|_| "FCS-2 hybrid signature: invalid Ed25519 public key".to_string())?;
    ed25519_key
        .verify_strict(preimage, &Ed25519Signature::from_bytes(ed25519_signature))
        .map_err(|_| "FCS-2 hybrid signature: Ed25519 verification failed".to_string())?;

    let ml_dsa_key = MlDsaVerifyingKey::<MlDsa65>::new_from_slice(ml_dsa_65_public_key)
        .map_err(|_| "FCS-2 hybrid signature: invalid ML-DSA-65 public key".to_string())?;
    let ml_dsa_signature = MlDsaSignature::<MlDsa65>::try_from(ml_dsa_65_signature)
        .map_err(|_| "FCS-2 hybrid signature: invalid ML-DSA-65 signature".to_string())?;
    ml_dsa_key
        .verify(preimage, &ml_dsa_signature)
        .map_err(|_| "FCS-2 hybrid signature: ML-DSA-65 verification failed".to_string())
}
