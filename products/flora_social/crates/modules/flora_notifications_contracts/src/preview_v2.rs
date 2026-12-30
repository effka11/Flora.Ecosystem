//! Notification preview v2 wire and API DTOs (`fscp_v2.md` §14; task `FCS2-4a`).
//!
//! The `fscpnp2:` envelope is a standalone compact wire, not a
//! `MessageEnvelopeV2`. `flora-notifications` validates it against the
//! referenced wire digest and the active `UserDeviceKey.previewKey`; clients
//! verify both signature halves, the AAD and the exact wire digest before
//! displaying a preview (§14).
//!
//! Web preview is not shipped (D28): web devices publish `previewKey: null`,
//! which the server reports as `ActivePreviewKeyV2::Absent` and answers with a
//! generic push.
//!
//! The read ports (`MessageWireDigestPort`, `PreviewKeyRegistryPort`) live in
//! `flora-messaging-contracts`: notifications consumes them and never reads
//! Messaging tables.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Wire prefix of the notification preview envelope (`fscpnp2:`).
pub const PREVIEW_V2_WIRE_PREFIX: &str = "fscpnp2:";

/// Maximum decoded preview envelope JSON size (§14/§14.1 step 2): 12 KiB.
///
/// Errata D69 (2026-11-28): the §14 limit applies to the decoded canonical
/// JSON; the base64url wire container (`fscpnp2:` prefix + payload) is bounded
/// separately at 16 392 characters. A golden envelope with real ML-DSA-65 /
/// ML-KEM-768 material is ~9.7 KiB of JSON, while its container is ~1.34x
/// larger and cannot fit a literal 12 KiB string bound.
pub const PREVIEW_V2_MAX_WIRE_BYTES: usize = 12 * 1024;

/// Maximum preview lifetime (§14: `expiresAt - issuedAt` ≤ 24 h).
pub const PREVIEW_V2_MAX_TTL_SECONDS: i64 = 24 * 60 * 60;

/// AEAD parameters of the preview body (§14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewAeadV2Dto {
    /// Must be `xchacha20-poly1305`.
    pub name: String,
    /// 24-byte nonce, base64url without padding.
    pub nonce_base64_url: String,
}

/// Hybrid public key (`Ed25519 + ML-DSA-65`), §8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewHybridPublicKeyV2Dto {
    /// Ed25519 public key (32 bytes), base64url.
    pub ed25519_base64_url: String,
    /// ML-DSA-65 public key (1952 bytes), base64url.
    pub ml_dsa65_base64_url: String,
}

/// Hybrid signature (`Ed25519 + ML-DSA-65`), §8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewHybridSignatureV2Dto {
    /// Ed25519 signature (64 bytes), base64url.
    pub ed25519_base64_url: String,
    /// ML-DSA-65 signature (3309 bytes), base64url.
    pub ml_dsa65_base64_url: String,
}

/// The §14 `fscpnp2:` envelope (base64url payload form).
///
/// Field names and presence are exact: `senderSignature` is always part of the
/// wire; the signature preimage is the canonical envelope without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewEnvelopeV2Dto {
    /// Always `2`.
    pub version: u64,
    /// Always `FCS-2`.
    pub crypto_suite: String,
    /// Preview instance id (UUID).
    pub preview_id: Uuid,
    /// Referenced wire `messageUuid`.
    pub wire_message_uuid: Uuid,
    /// `b64u(SHA-256(exact UTF-8 fscp2 wire))`.
    pub wire_sha256_base64_url: String,
    /// Referenced wire `conversationUuid`.
    pub conversation_uuid: Uuid,
    /// Sender of the referenced wire.
    pub sender_user_uuid: Uuid,
    /// Recipient (`previewKey` owner).
    pub recipient_user_uuid: Uuid,
    /// Recipient installation id (`deviceUuid` when installations are not
    /// separate).
    pub recipient_installation_uuid: Uuid,
    /// Must equal the active `previewKey.keyId`.
    pub recipient_preview_key_id: Uuid,
    /// §8 UTC timestamp.
    pub issued_at: String,
    /// §8 UTC timestamp; `≤ issuedAt + 24 h`.
    pub expires_at: String,
    /// 32-byte X25519 ephemeral public key.
    pub ephemeral_public_key_base64_url: String,
    /// 1088-byte ML-KEM-768 ciphertext.
    pub kem_ciphertext_base64_url: String,
    /// 32-byte HKDF salt.
    pub salt_base64_url: String,
    /// XChaCha20-Poly1305 ciphertext of the padded preview plaintext.
    pub ciphertext_base64_url: String,
    /// Body AEAD parameters.
    pub aead: PreviewAeadV2Dto,
    /// Sender signing key; must equal the active registry key of the
    /// referenced wire's `senderDeviceUuid`.
    pub sender_signing_public_key: PreviewHybridPublicKeyV2Dto,
    /// Hybrid signature over the §14 preimage.
    pub sender_signature: PreviewHybridSignatureV2Dto,
}

/// `POST` body for preview submission: the exact opaque `fscpnp2:` wire.
///
/// The wire is carried as text so the server can enforce strict base64url/JSON
/// and canonical signature bytes instead of re-serializing a parsed object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewV2SubmitRequestDto {
    /// `fscpnp2:` wire (decoded canonical JSON ≤ 12 KiB; container ≤ 16 392 characters, D69).
    pub envelope: String,
}

/// `POST` response: whether the preview was accepted for delivery.
///
/// `previewAccepted: false` is the generic-push path (§14.1 step 5): the
/// referenced message is unaffected and its generic push stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewV2SubmitResultDto {
    /// `true` only after every §14.1 check passed.
    pub preview_accepted: bool,
    /// Always `true`: a rejected preview never blocks the message.
    pub generic_push: bool,
}

/// One validated preview stored for the recipient installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreviewV2Dto {
    /// `previewId` of the stored envelope.
    pub preview_id: Uuid,
    /// Referenced wire `messageUuid`.
    pub wire_message_uuid: Uuid,
    /// Exact `fscpnp2:` wire; clients re-verify signature/AAD/digest before display.
    pub envelope: String,
    /// §8 UTC timestamp.
    pub expires_at: String,
}

/// `GET` response: previews for one referenced wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPreviewsV2Dto {
    /// Stored previews still valid for this recipient's active `previewKey`.
    pub items: Vec<StoredPreviewV2Dto>,
}
