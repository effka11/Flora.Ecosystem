//! FSCP local-material storage — the storage half of `products/fscp/ts/src/keys.ts`.
//!
//! Ports `clearFscpMaterialForUser`, `loadFscpLocalMaterial` and `persistFscpLocalMaterial`. All
//! three are I/O-free: persistence goes through the [`KeyStorage`] port, so the platform adapter
//! (IndexedDB in `flora-client-web`, a secure store in `flora-client-ffi`, a BFF) owns the bytes.
//! The record codec itself stays in the kernel — `fscp_client::{profile_record_from_local_material,
//! local_material_from_profile_record}` pin the canonical unpadded base64url variant and the
//! `"" → None` device rule — so this module owns only the owner normalisation and the store calls.
//!
//! The deprecated `loadOrCreateFscpLocalMaterial` is deliberately not ported: it calls the upload
//! endpoint, and its modern replacement (`resolveFscpMaterialOnDevice`) arrives in a later wave
//! together with the identity/RNG seam.
//!
//! The SoT's asymmetric owner handling is preserved exactly: `clear` treats an owner that is empty
//! after normalisation as a silent no-op, `load` treats it as "nothing stored" (`None`), and
//! `persist` rejects it.

use fscp_client::{local_material_from_profile_record, profile_record_from_local_material};
use fscp_crypto::base64url;
use fscp_crypto::x25519::X25519SecretKey;

use crate::port::KeyStorage;

// Types named by this module's public surface and the kernel helpers callers need (parity with
// `deriveAgreementPublicKeyBytes`, `agreementPublicKeyBase64Url`, `localMaterialSelfCheck`).
// Re-exported, never redefined: the kernel already pins the base64url variant and the device rule.
pub use fscp_client::{
    FscpDeviceKeys, FscpLocalMaterial, FscpLocalMaterialError, FscpProfileRecord,
    agreement_public_key_base64_url, derive_agreement_public_key_bytes, local_material_self_check,
};

/// Agreement public key of the device identity (device halves when present).
///
/// The registry and the D2D envelope use the device keypair; a legacy profile
/// without distinct device halves derives the epoch root, exactly like
/// [`agreement_public_key_base64_url`].
#[must_use]
pub fn device_agreement_public_key_base64_url(material: &FscpLocalMaterial) -> String {
    let secret = X25519SecretKey::from_bytes(*material.device_agreement_private_key());
    base64url::encode(secret.public_key().as_bytes())
}

/// Failure of a local-material store operation.
///
/// A closed union over the two failures the SoT can raise plus the owner guard. Not every variant
/// is reachable from every function — [`clear_fscp_material_for_user`] produces only `Storage` and
/// [`load_fscp_local_material`] never produces `EmptyOwner` — but a caller can funnel all three
/// operations through one type.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpKeyMaterialError<E> {
    /// The owner was empty after normalisation, which only `persist` rejects (TS: `throw new
    /// Error("FSCP: empty owner userUuid.")`).
    #[error("FSCP: empty owner userUuid.")]
    EmptyOwner,
    /// A stored record could not be decoded into local material.
    ///
    /// Not `#[from]`: a blanket `From<FscpLocalMaterialError>` would collide with `#[from] E` for
    /// `E = FscpLocalMaterialError`, so the decode error is mapped at its single call site.
    #[error(transparent)]
    Material(FscpLocalMaterialError),
    /// The backing store failed.
    #[error(transparent)]
    Storage(#[from] E),
}

/// Owner normalisation: `ownerUserUuid.trim().toLowerCase()`.
///
/// Shared with the bootstrap orchestration (`crate::bootstrap`) so every owner-keyed store call
/// funnels through the same rule. Public because platform adapters that key their own stores
/// (`flora-client-native`, the FFI host) must not restate the rule.
#[must_use]
pub fn normalize_owner(owner_user_uuid: &str) -> String {
    owner_user_uuid.trim().to_lowercase()
}

/// `clearFscpMaterialForUser`: remove the stored profile for the owner.
///
/// An owner that is empty after normalisation is a silent no-op, exactly as the SoT.
///
/// # Errors
///
/// [`FscpKeyMaterialError::Storage`] when the store cannot be cleared.
pub async fn clear_fscp_material_for_user<S>(
    storage: &mut S,
    owner_user_uuid: &str,
) -> Result<(), FscpKeyMaterialError<S::Error>>
where
    S: KeyStorage,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Ok(());
    }
    storage.clear_profile(&owner_norm).await?;
    Ok(())
}

/// `loadFscpLocalMaterial`: load and decode the stored profile for the owner.
///
/// Returns `None` when the owner is empty after normalisation or when nothing is stored.
///
/// # Errors
///
/// [`FscpKeyMaterialError::Storage`] when the store cannot be read, and
/// [`FscpKeyMaterialError::Material`] when the stored record is not decodable local material.
pub async fn load_fscp_local_material<S>(
    storage: &S,
    owner_user_uuid: &str,
) -> Result<Option<FscpLocalMaterial>, FscpKeyMaterialError<S::Error>>
where
    S: KeyStorage,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Ok(None);
    }
    let Some(record) = storage.get_profile(&owner_norm).await? else {
        return Ok(None);
    };
    let material =
        local_material_from_profile_record(&record).map_err(FscpKeyMaterialError::Material)?;
    Ok(Some(material))
}

/// `persistFscpLocalMaterial`: encode the material and overwrite the stored profile.
///
/// An owner that is empty after normalisation is rejected, exactly as the SoT.
///
/// # Errors
///
/// [`FscpKeyMaterialError::EmptyOwner`] for an empty owner, and
/// [`FscpKeyMaterialError::Storage`] when the store cannot be written.
pub async fn persist_fscp_local_material<S>(
    storage: &mut S,
    owner_user_uuid: &str,
    material: &FscpLocalMaterial,
) -> Result<(), FscpKeyMaterialError<S::Error>>
where
    S: KeyStorage,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() {
        return Err(FscpKeyMaterialError::EmptyOwner);
    }
    storage
        .set_profile(&owner_norm, &profile_record_from_local_material(material))
        .await?;
    Ok(())
}
