//! Chat Organizer contracts — opaque FSCP-ORG wire, no business logic.
//!
//! v2 (§13) adds a read-only owner device-registry port: the organizer module
//! never reads Messaging tables; it asks the data owner through this port.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Response of `GET /api/chat-organizer`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChatOrganizerBlobDto {
    pub revision: i64,
    /// Opaque `fscporg1:`/`fscporg2:` wire (the server never decrypts it).
    pub wire: String,
    pub updated_at: String,
}

/// Body of `PUT`/`POST /api/chat-organizer`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PutChatOrganizerRequest {
    pub wire: String,
}

/// Boxed future alias for port methods (`async fn` in traits is not dyn-safe).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Public key material of one active owner device in a v2 epoch (`fscp_v2.md` §13).
///
/// Public halves only: the organizer server needs them to check that the
/// envelope signs for exactly the active device set and wraps for their signed
/// pre-keys. No private or secret material crosses this port.
#[derive(Clone, PartialEq, Eq)]
pub struct OrganizerDeviceKeysV2 {
    /// `UserDeviceKey.deviceUuid`.
    pub device_uuid: Uuid,
    /// `UserDeviceKey.deviceKeyId` (UUIDv5 of owner/device/epoch).
    pub device_key_id: Uuid,
    /// `signedPreKeyDhPublicKeyBase64Url`.
    pub signed_pre_key_dh_public_key_base64_url: String,
    /// `signedPreKeyMlKemPublicKeyBase64Url`.
    pub signed_pre_key_ml_kem_public_key_base64_url: String,
    /// `signingEd25519PublicKeyBase64Url`.
    pub signing_ed25519_public_key_base64_url: String,
    /// `signingMlDsa65PublicKeyBase64Url`.
    pub signing_ml_dsa65_public_key_base64_url: String,
    /// `accountIdentity.ed25519PublicKeyBase64Url` of the same bundle.
    pub account_identity_ed25519_public_key_base64_url: String,
    /// `accountIdentity.mlDsa65PublicKeyBase64Url` of the same bundle.
    pub account_identity_ml_dsa65_public_key_base64_url: String,
}

impl core::fmt::Debug for OrganizerDeviceKeysV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OrganizerDeviceKeysV2")
            .field("device_uuid", &self.device_uuid)
            .field("device_key_id", &self.device_key_id)
            .field("signed_pre_key", &"<redacted>")
            .field("signing_keys", &"<redacted>")
            .field("account_identity", &"<redacted>")
            .finish()
    }
}

/// Active device registry snapshot of one owner in its current primary v2 epoch.
///
/// `Ok(None)` from the port means the owner has no active v2 primary epoch, so
/// the organizer v2 surface fails closed.
#[derive(Clone, PartialEq, Eq)]
pub struct OrganizerOwnerRegistryV2 {
    /// Owner (`ownerUserUuid` of the envelope).
    pub owner_user_uuid: Uuid,
    /// Current primary `keyEpochId`.
    pub key_epoch_id: Uuid,
    /// `KeyEpochPublicIdentity` Ed25519 half of that epoch.
    pub epoch_account_identity_ed25519_public_key_base64_url: String,
    /// `KeyEpochPublicIdentity` ML-DSA-65 half of that epoch.
    pub epoch_account_identity_ml_dsa65_public_key_base64_url: String,
    /// Active devices of `(owner, key_epoch_id)`; order is not significant.
    pub active_devices: Vec<OrganizerDeviceKeysV2>,
}

impl core::fmt::Debug for OrganizerOwnerRegistryV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OrganizerOwnerRegistryV2")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("epoch_account_identity", &"<redacted>")
            .field("active_devices", &self.active_devices)
            .finish()
    }
}

/// Read-only device-registry port for organizer v2 server validation (§13).
///
/// Implemented by `flora-messaging` over its `user_e2e_key_epochs_v2` /
/// `user_device_keys_v2` store, because Messaging owns those tables. The
/// organizer module never reads them directly.
pub trait OrganizerDeviceRegistryPort: Send + Sync {
    /// Active device registry of `owner_user_uuid` in its current primary v2
    /// epoch, or `None` when the owner has no active v2 primary epoch.
    fn owner_primary_registry(
        &self,
        owner_user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>>;
}

/// No registry wired: every organizer v2 write fails closed (`503`).
pub struct NoopOrganizerDeviceRegistryPort;

impl OrganizerDeviceRegistryPort for NoopOrganizerDeviceRegistryPort {
    fn owner_primary_registry(
        &self,
        _owner_user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>> {
        Box::pin(async { Ok(None) })
    }
}
