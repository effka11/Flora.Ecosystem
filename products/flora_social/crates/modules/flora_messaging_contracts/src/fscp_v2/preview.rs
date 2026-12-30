//! Preview v2 read ports (`fscp_v2.md` §14; task `FCS2-4a`).
//!
//! `flora-notifications` validates a submitted `fscpnp2:` preview without
//! reading Messaging tables. The two ports below are the whole cut:
//!
//! * [`MessageWireDigestPort`] — the digest/participants/sender signing keys of
//!   the referenced exact `fscp2:` wire. The wire itself never leaves
//!   `flora-messaging`;
//! * [`PreviewKeyRegistryPort`] — the active `UserDeviceKey.previewKey` of a
//!   recipient installation (`previewKey: null` is a first-class answer, D39).
//!
//! Implementations live in `flora-messaging`; contracts stay DTO/trait only.

use uuid::Uuid;

use crate::BoxFuture;
use crate::fscp_v2::PreviewKeyV2Dto;

/// Everything §14.1 needs from the referenced wire, without the wire itself.
///
/// The digest is `b64u(SHA-256(exact UTF-8 fscp2 wire))` and must be compared
/// verbatim with `wireSha256Base64Url` from the preview envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageWireDigestV2 {
    /// `messageUuid` of the referenced wire (the preview's `wireMessageUuid`).
    pub message_uuid: Uuid,
    /// `conversationUuid` of the referenced wire.
    pub conversation_uuid: Uuid,
    /// Authenticated sender of the referenced wire.
    pub sender_user_uuid: Uuid,
    /// Recipient of the referenced wire (DM peer).
    pub recipient_user_uuid: Uuid,
    /// `senderDeviceUuid` of the referenced wire.
    pub sender_device_uuid: Uuid,
    /// Active registry Ed25519 signing key of `sender_device_uuid`.
    pub sender_signing_ed25519_public_key_base64_url: String,
    /// Active registry ML-DSA-65 signing key of `sender_device_uuid`.
    pub sender_signing_ml_dsa65_public_key_base64_url: String,
    /// `b64u(SHA-256(exact UTF-8 fscp2 wire))` (§14).
    pub wire_sha256_base64_url: String,
}

/// Read port over the stored v2 wire state.
///
/// Lookup is scoped by the authenticated sender: the replay key in §7.7 is
/// `(senderUserUuid, messageUuid)`, so a caller cannot probe another user's
/// messages. The return value carries no ciphertext and no wire bytes.
pub trait MessageWireDigestPort: Send + Sync {
    /// Stored wire digest for `(sender_user_uuid, wire_message_uuid)`.
    fn message_wire_digest(
        &self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<MessageWireDigestV2>, String>>;
}

/// No port configured: every lookup misses, so preview validation fails closed
/// into the generic push (§14.1 step 5).
pub struct NoopMessageWireDigestPort;

impl MessageWireDigestPort for NoopMessageWireDigestPort {
    fn message_wire_digest(
        &self,
        _sender_user_uuid: Uuid,
        _wire_message_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<MessageWireDigestV2>, String>> {
        Box::pin(async { Ok(None) })
    }
}

/// State of the active `previewKey` for one recipient installation (§14/D39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivePreviewKeyV2 {
    /// Active device publishes a preview key; `key_id` is the only v2 source.
    Present(PreviewKeyV2Dto),
    /// Active device publishes `previewKey: null` (web, D28/D39): generic push.
    Absent,
    /// No active device/epoch record for this installation: generic push.
    Unknown,
}

/// Read port over the v2 device registry (`UserDeviceKey.previewKey`).
///
/// `installation_uuid` equals `deviceUuid` when the client has no separate
/// installations (§14). Legacy `secure_push_previews` capability rows are
/// never consulted through this port.
pub trait PreviewKeyRegistryPort: Send + Sync {
    /// Active `previewKey` of `(user_uuid, installation_uuid)` in the user's
    /// current primary v2 epoch.
    fn active_preview_key(
        &self,
        user_uuid: Uuid,
        installation_uuid: Uuid,
    ) -> BoxFuture<'_, Result<ActivePreviewKeyV2, String>>;

    /// Batch form for the stored-preview list: one registry round-trip for
    /// every requested installation; missing installations map to
    /// [`ActivePreviewKeyV2::Unknown`].
    fn active_preview_keys(
        &self,
        user_uuid: Uuid,
        installation_uuids: &[Uuid],
    ) -> BoxFuture<'_, Result<Vec<(Uuid, ActivePreviewKeyV2)>, String>> {
        let installation_uuids = installation_uuids.to_vec();
        Box::pin(async move {
            let mut result = Vec::with_capacity(installation_uuids.len());
            for installation_uuid in installation_uuids {
                let state = self
                    .active_preview_key(user_uuid, installation_uuid)
                    .await?;
                result.push((installation_uuid, state));
            }
            Ok(result)
        })
    }
}

/// No registry wired: `Unknown` for every installation (generic push).
pub struct NoopPreviewKeyRegistryPort;

impl PreviewKeyRegistryPort for NoopPreviewKeyRegistryPort {
    fn active_preview_key(
        &self,
        _user_uuid: Uuid,
        _installation_uuid: Uuid,
    ) -> BoxFuture<'_, Result<ActivePreviewKeyV2, String>> {
        Box::pin(async { Ok(ActivePreviewKeyV2::Unknown) })
    }
}
