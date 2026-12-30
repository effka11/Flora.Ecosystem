//! Preview v2 server validation (`fscp_v2.md` §14; feature `fcs2`).
//!
//! The server never decrypts a preview. §14.1 checks what it can see:
//!
//! 1. `fscpnp2:` / strict base64url / strict JSON, `version == 2`,
//!    `cryptoSuite == "FCS-2"`;
//! 2. lowercase UUIDs, §8 timestamps, `issuedAt < expiresAt`, TTL ≤ 24 h,
//!    32-byte digest/ephemeral/salt, 1088-byte KEM ciphertext, 24-byte nonce,
//!    decoded canonical JSON ≤ 12 KiB; wire container ≤ 16 392 characters (D69);
//! 3. referenced wire exists and its participants/digest match, the active
//!    registry sender signing key matches, and `recipientPreviewKeyId` is the
//!    active `UserDeviceKey.previewKey` of the recipient installation — the
//!    only v2 source (`previewKey: null` → generic push, D28/D39);
//! 4. both `senderSignature` halves verify over the §14 preimage;
//! 5. any failure is the generic-push path: the message is never blocked.
//!
//! Wire digests and preview keys come from `flora-messaging-contracts` ports;
//! this module never reads Messaging tables and never reads the legacy
//! push-token preview capability columns.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use flora_messaging_contracts::{
    ActivePreviewKeyV2, MessageWireDigestPort, PreviewKeyRegistryPort,
};
use flora_notifications_contracts::{
    PREVIEW_V2_MAX_TTL_SECONDS, PREVIEW_V2_MAX_WIRE_BYTES, PREVIEW_V2_WIRE_PREFIX,
    PreviewEnvelopeV2Dto, PreviewV2SubmitResultDto, StoredPreviewV2Dto,
};
use fscp_core::v2::envelope::{
    FSCP_V2_AEAD_NAME, FSCP_V2_AEAD_NONCE_BYTES, FSCP_V2_CRYPTO_SUITE, FSCP_V2_DH_PUBLIC_BYTES,
    FSCP_V2_ED25519_PUBLIC_KEY_BYTES, FSCP_V2_ED25519_SIGNATURE_BYTES,
    FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES, FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES, parse_created_at_v2,
};
use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
use fscp_core::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};
use fscp_core::v2::preview::{
    PreviewAadInputV2, preview_aad_v2, preview_canonical_without_signature_v2,
    preview_signature_preimage_v2,
};
use serde::Deserialize;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::time::format_utc;

pub type PreviewStoreFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// One validated preview held for the recipient installation.
#[derive(Debug, Clone)]
pub struct PreviewV2Write {
    pub preview_id: Uuid,
    pub recipient_user_uuid: Uuid,
    pub wire_message_uuid: Uuid,
    pub sender_user_uuid: Uuid,
    pub conversation_uuid: Uuid,
    pub recipient_installation_uuid: Uuid,
    pub recipient_preview_key_id: Uuid,
    /// Exact `fscpnp2:` wire; clients re-verify before display.
    pub envelope: String,
    pub issued_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

/// Stored row read back for one `(recipient, wireMessageUuid)`.
#[derive(Debug, Clone)]
pub struct PreviewV2Row {
    pub preview_id: Uuid,
    pub recipient_installation_uuid: Uuid,
    pub recipient_preview_key_id: Uuid,
    pub envelope: String,
    pub expires_at: OffsetDateTime,
}

/// Storage port for validated previews (PostgreSQL in `infrastructure`).
pub trait PreviewV2Store: Send + Sync {
    /// Insert or replace the preview of `(recipient, wire, installation)`.
    fn upsert(&self, write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>>;

    /// Previews stored for `(recipient_user_uuid, wire_message_uuid)`.
    fn previews_for(
        &self,
        recipient_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>>;

    /// Best-effort expiry sweep (`expires_at <= now`).
    fn delete_expired(&self, now: OffsetDateTime) -> PreviewStoreFuture<'_, Result<u64, String>>;
}

/// Why a preview was not accepted; the client only learns "generic push".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewV2Reject {
    /// Prefix/base64url/JSON/field set/version/suite/length/timestamp broken.
    MalformedWire,
    /// `expiresAt` already passed, or TTL above 24 h.
    Stale,
    /// No stored wire for `(sender, wireMessageUuid)`.
    WireUnknown,
    /// Participants, conversation or digest differ from the referenced wire.
    WireMismatch,
    /// `senderSigningPublicKey` differs from the active registry key.
    SenderKeyMismatch,
    /// Either hybrid signature half is invalid.
    SignatureInvalid,
    /// Active device publishes `previewKey: null` (web, D28/D39).
    PreviewKeyAbsent,
    /// No active device/epoch record for `recipientInstallationUuid`.
    PreviewKeyUnknown,
    /// `recipientPreviewKeyId` is not the active `previewKey.keyId`.
    PreviewKeyMismatch,
}

/// Outcome of a preview submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewV2Outcome {
    /// §14.1 passed and the preview is stored.
    Accepted { preview_id: Uuid },
    /// Generic push: nothing was stored and the message is unaffected.
    GenericPush(PreviewV2Reject),
}

impl PreviewV2Outcome {
    fn to_dto(self) -> PreviewV2SubmitResultDto {
        PreviewV2SubmitResultDto {
            preview_accepted: matches!(self, Self::Accepted { .. }),
            generic_push: true,
        }
    }
}

/// Parsed and structurally valid preview wire.
#[derive(Debug)]
pub(crate) struct ParsedPreviewV2 {
    pub(crate) envelope: PreviewEnvelopeV2Dto,
    pub(crate) issued_at_ms: i64,
    pub(crate) expires_at_ms: i64,
    raw: Map<String, Value>,
}

struct PreviewPorts {
    digest: Arc<dyn MessageWireDigestPort>,
    keys: Arc<dyn PreviewKeyRegistryPort>,
}

/// §14.1 validator + preview store. Ports are attached by the host
/// (`NotificationsModule`), so a module composed without them fails closed
/// into the generic push.
pub struct PreviewV2Service {
    store: Arc<dyn PreviewV2Store>,
    ports: RwLock<PreviewPorts>,
    clock: fn() -> OffsetDateTime,
}

impl PreviewV2Service {
    /// Fail-closed default: no digest/registry ports wired.
    pub fn new(store: Arc<dyn PreviewV2Store>) -> Self {
        Self {
            store,
            ports: RwLock::new(PreviewPorts {
                digest: Arc::new(flora_messaging_contracts::NoopMessageWireDigestPort),
                keys: Arc::new(flora_messaging_contracts::NoopPreviewKeyRegistryPort),
            }),
            clock: OffsetDateTime::now_utc,
        }
    }

    /// Attach the Messaging-owned read ports (`flora-messaging`).
    #[must_use]
    pub fn with_ports(
        self,
        digest: Arc<dyn MessageWireDigestPort>,
        keys: Arc<dyn PreviewKeyRegistryPort>,
    ) -> Self {
        self.set_ports(digest, keys);
        self
    }

    /// Attach/replace ports after composition (host wiring in `FCS2-5a`).
    pub fn set_ports(
        &self,
        digest: Arc<dyn MessageWireDigestPort>,
        keys: Arc<dyn PreviewKeyRegistryPort>,
    ) {
        let mut ports = match self.ports.write() {
            Ok(ports) => ports,
            Err(poisoned) => poisoned.into_inner(),
        };
        *ports = PreviewPorts { digest, keys };
    }

    /// Test seam for `now`.
    #[must_use]
    pub fn with_clock(mut self, clock: fn() -> OffsetDateTime) -> Self {
        self.clock = clock;
        self
    }

    fn ports(
        &self,
    ) -> (
        Arc<dyn MessageWireDigestPort>,
        Arc<dyn PreviewKeyRegistryPort>,
    ) {
        let ports = match self.ports.read() {
            Ok(ports) => ports,
            Err(poisoned) => poisoned.into_inner(),
        };
        (Arc::clone(&ports.digest), Arc::clone(&ports.keys))
    }

    /// Validate and store a preview submitted by `sender_user_uuid`.
    ///
    /// `Err` means the store failed (500, retryable); every validation failure
    /// is `Ok(GenericPush)` because §14.1 never blocks the message.
    pub async fn submit(
        &self,
        sender_user_uuid: Uuid,
        wire: &str,
    ) -> Result<PreviewV2Outcome, String> {
        let outcome = self.validate(sender_user_uuid, wire).await?;
        match outcome {
            PreviewV2Outcome::GenericPush(reject) => {
                tracing::debug!(?reject, %sender_user_uuid, "preview v2 rejected; generic push");
                Ok(outcome)
            }
            PreviewV2Outcome::Accepted { .. } => Ok(outcome),
        }
    }

    async fn validate(
        &self,
        sender_user_uuid: Uuid,
        wire: &str,
    ) -> Result<PreviewV2Outcome, String> {
        let parsed = match parse_preview_wire_v2(wire) {
            Ok(parsed) => parsed,
            Err(reject) => return Ok(PreviewV2Outcome::GenericPush(reject)),
        };
        let now_ms = unix_millis((self.clock)());
        if parsed.expires_at_ms <= now_ms {
            return Ok(PreviewV2Outcome::GenericPush(PreviewV2Reject::Stale));
        }
        // The preview is authorized by the authenticated sender (JWT), not by
        // the envelope's claim.
        if parsed.envelope.sender_user_uuid != sender_user_uuid {
            return Ok(PreviewV2Outcome::GenericPush(PreviewV2Reject::WireMismatch));
        }

        let (digest_port, key_port) = self.ports();
        let Some(digest) = digest_port
            .message_wire_digest(sender_user_uuid, parsed.envelope.wire_message_uuid)
            .await?
        else {
            return Ok(PreviewV2Outcome::GenericPush(PreviewV2Reject::WireUnknown));
        };
        if digest.message_uuid != parsed.envelope.wire_message_uuid
            || digest.conversation_uuid != parsed.envelope.conversation_uuid
            || digest.sender_user_uuid != parsed.envelope.sender_user_uuid
            || digest.recipient_user_uuid != parsed.envelope.recipient_user_uuid
            || digest.wire_sha256_base64_url != parsed.envelope.wire_sha256_base64_url
        {
            return Ok(PreviewV2Outcome::GenericPush(PreviewV2Reject::WireMismatch));
        }
        let public_key = &parsed.envelope.sender_signing_public_key;
        if digest.sender_signing_ed25519_public_key_base64_url != public_key.ed25519_base64_url
            || digest.sender_signing_ml_dsa65_public_key_base64_url
                != public_key.ml_dsa65_base64_url
        {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::SenderKeyMismatch,
            ));
        }

        let canonical = match preview_canonical_without_signature_v2(&parsed.raw) {
            Ok(canonical) => canonical,
            Err(error) => {
                tracing::warn!(%error, "preview v2 canonical envelope failed; generic push");
                return Ok(PreviewV2Outcome::GenericPush(
                    PreviewV2Reject::MalformedWire,
                ));
            }
        };
        let preimage = preview_signature_preimage_v2(&canonical);
        let Some(ed25519_key) = decode_array::<FSCP_V2_ED25519_PUBLIC_KEY_BYTES>(
            public_key.ed25519_base64_url.as_str(),
        ) else {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::MalformedWire,
            ));
        };
        let Some(ml_dsa_key) = decode_vec(
            public_key.ml_dsa65_base64_url.as_str(),
            FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES,
        ) else {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::MalformedWire,
            ));
        };
        let signature = &parsed.envelope.sender_signature;
        let Some(ed25519_signature) =
            decode_array::<FSCP_V2_ED25519_SIGNATURE_BYTES>(signature.ed25519_base64_url.as_str())
        else {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::MalformedWire,
            ));
        };
        let Some(ml_dsa_signature) = decode_vec(
            signature.ml_dsa65_base64_url.as_str(),
            FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
        ) else {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::MalformedWire,
            ));
        };
        if verify_hybrid_signature_v2(
            &ed25519_key,
            &ml_dsa_key,
            &preimage,
            &ed25519_signature,
            &ml_dsa_signature,
        )
        .is_err()
        {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::SignatureInvalid,
            ));
        }

        match key_port
            .active_preview_key(
                parsed.envelope.recipient_user_uuid,
                parsed.envelope.recipient_installation_uuid,
            )
            .await?
        {
            ActivePreviewKeyV2::Present(active)
                if active.key_id == parsed.envelope.recipient_preview_key_id => {}
            ActivePreviewKeyV2::Present(_) => {
                return Ok(PreviewV2Outcome::GenericPush(
                    PreviewV2Reject::PreviewKeyMismatch,
                ));
            }
            ActivePreviewKeyV2::Absent => {
                return Ok(PreviewV2Outcome::GenericPush(
                    PreviewV2Reject::PreviewKeyAbsent,
                ));
            }
            ActivePreviewKeyV2::Unknown => {
                return Ok(PreviewV2Outcome::GenericPush(
                    PreviewV2Reject::PreviewKeyUnknown,
                ));
            }
        }

        let now = (self.clock)();
        let (Ok(issued_at), Ok(expires_at)) = (
            millis_to_time(parsed.issued_at_ms),
            millis_to_time(parsed.expires_at_ms),
        ) else {
            return Ok(PreviewV2Outcome::GenericPush(
                PreviewV2Reject::MalformedWire,
            ));
        };
        self.store
            .upsert(PreviewV2Write {
                preview_id: parsed.envelope.preview_id,
                recipient_user_uuid: parsed.envelope.recipient_user_uuid,
                wire_message_uuid: parsed.envelope.wire_message_uuid,
                sender_user_uuid,
                conversation_uuid: parsed.envelope.conversation_uuid,
                recipient_installation_uuid: parsed.envelope.recipient_installation_uuid,
                recipient_preview_key_id: parsed.envelope.recipient_preview_key_id,
                envelope: wire.to_string(),
                issued_at,
                expires_at,
                created_at: now,
            })
            .await?;
        // Cheap indexed sweep: previews are stored per message and would
        // otherwise linger when the recipient never fetches them.
        match self.store.delete_expired(now).await {
            Ok(removed) if removed > 0 => {
                tracing::debug!(removed, "expired preview v2 rows removed");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "preview v2 expiry sweep failed"),
        }
        Ok(PreviewV2Outcome::Accepted {
            preview_id: parsed.envelope.preview_id,
        })
    }

    /// Previews the recipient can still open: not expired and still bound to
    /// the installation's active `previewKey` (rotation invalidates older ids).
    pub async fn pending(
        &self,
        recipient_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> Result<Vec<StoredPreviewV2Dto>, String> {
        let now = (self.clock)();
        match self.store.delete_expired(now).await {
            Ok(removed) if removed > 0 => {
                tracing::debug!(removed, "expired preview v2 rows removed");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "preview v2 expiry sweep failed"),
        }
        let rows = self
            .store
            .previews_for(recipient_user_uuid, wire_message_uuid)
            .await?;
        let (_, key_port) = self.ports();
        let mut installations: Vec<Uuid> = rows
            .iter()
            .filter(|row| row.expires_at > now)
            .map(|row| row.recipient_installation_uuid)
            .collect();
        installations.sort_unstable();
        installations.dedup();
        let keys: HashMap<Uuid, ActivePreviewKeyV2> = key_port
            .active_preview_keys(recipient_user_uuid, &installations)
            .await?
            .into_iter()
            .collect();
        let mut items = Vec::new();
        for row in rows {
            if row.expires_at <= now {
                continue;
            }
            match keys.get(&row.recipient_installation_uuid) {
                Some(ActivePreviewKeyV2::Present(active))
                    if active.key_id == row.recipient_preview_key_id =>
                {
                    items.push(StoredPreviewV2Dto {
                        preview_id: row.preview_id,
                        wire_message_uuid,
                        envelope: row.envelope,
                        expires_at: format_utc(row.expires_at)?,
                    });
                }
                _ => {
                    tracing::debug!(
                        installation = %row.recipient_installation_uuid,
                        "stored preview skipped: preview key rotated or absent"
                    );
                }
            }
        }
        Ok(items)
    }
}

/// `POST` result mapping (§14.1 step 5: failure is never an HTTP error).
#[must_use]
pub fn submit_result(outcome: PreviewV2Outcome) -> PreviewV2SubmitResultDto {
    outcome.to_dto()
}

const ENVELOPE_KEYS: [&str; 19] = [
    "version",
    "cryptoSuite",
    "previewId",
    "wireMessageUuid",
    "wireSha256Base64Url",
    "conversationUuid",
    "senderUserUuid",
    "recipientUserUuid",
    "recipientInstallationUuid",
    "recipientPreviewKeyId",
    "issuedAt",
    "expiresAt",
    "ephemeralPublicKeyBase64Url",
    "kemCiphertextBase64Url",
    "saltBase64Url",
    "ciphertextBase64Url",
    "aead",
    "senderSigningPublicKey",
    "senderSignature",
];

/// Parse and validate the §14 envelope up to (but excluding) port lookups.
pub(crate) fn parse_preview_wire_v2(wire: &str) -> Result<ParsedPreviewV2, PreviewV2Reject> {
    if !wire.starts_with(PREVIEW_V2_WIRE_PREFIX) {
        return Err(PreviewV2Reject::MalformedWire);
    }
    let payload = &wire[PREVIEW_V2_WIRE_PREFIX.len()..];
    // Cheap guard before decoding: `4/3 × 12288` chars + prefix is the largest
    // canonical container of an accepted payload.
    if payload.len() > PREVIEW_V2_MAX_WIRE_BYTES / 3 * 4 + 8 {
        return Err(PreviewV2Reject::MalformedWire);
    }
    let bytes = decode_base64url_strict_v2(payload).map_err(|_| PreviewV2Reject::MalformedWire)?;
    // §14 caps the decoded canonical JSON at 12 KiB (container 16 392 chars, D69). The golden envelope with real PQ material
    // (ML-DSA-65 key + signature, ML-KEM-768 ciphertext) is ~9.7 KiB of JSON;
    // the base64url container is ~1.34x larger, so the cap is applied to the
    // decoded envelope bytes (see the FCS2-4a deviation note).
    if bytes.len() > PREVIEW_V2_MAX_WIRE_BYTES {
        return Err(PreviewV2Reject::MalformedWire);
    }
    if encode_base64url_v2(&bytes) != payload {
        return Err(PreviewV2Reject::MalformedWire);
    }
    let value = parse_strict_json(&bytes)?;
    let object = value.as_object().ok_or(PreviewV2Reject::MalformedWire)?;
    if object.len() != ENVELOPE_KEYS.len()
        || object
            .keys()
            .any(|key| !ENVELOPE_KEYS.contains(&key.as_str()))
    {
        return Err(PreviewV2Reject::MalformedWire);
    }
    let envelope: PreviewEnvelopeV2Dto =
        serde_json::from_value(value.clone()).map_err(|_| PreviewV2Reject::MalformedWire)?;
    if envelope.version != 2 || envelope.crypto_suite != FSCP_V2_CRYPTO_SUITE {
        return Err(PreviewV2Reject::MalformedWire);
    }
    // §8: UUID fields are lowercase; serde accepts uppercase, so pin the raw text.
    for (field, uuid) in [
        ("previewId", envelope.preview_id),
        ("wireMessageUuid", envelope.wire_message_uuid),
        ("conversationUuid", envelope.conversation_uuid),
        ("senderUserUuid", envelope.sender_user_uuid),
        ("recipientUserUuid", envelope.recipient_user_uuid),
        (
            "recipientInstallationUuid",
            envelope.recipient_installation_uuid,
        ),
        ("recipientPreviewKeyId", envelope.recipient_preview_key_id),
    ] {
        if object.get(field).and_then(Value::as_str) != Some(uuid.to_string().as_str()) {
            return Err(PreviewV2Reject::MalformedWire);
        }
    }

    require_length(&envelope.wire_sha256_base64_url, 32)?;
    require_length(
        &envelope.ephemeral_public_key_base64_url,
        FSCP_V2_DH_PUBLIC_BYTES,
    )?;
    require_length(
        &envelope.kem_ciphertext_base64_url,
        FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES,
    )?;
    require_length(&envelope.salt_base64_url, 32)?;
    require_length(&envelope.aead.nonce_base64_url, FSCP_V2_AEAD_NONCE_BYTES)?;
    if envelope.aead.name != FSCP_V2_AEAD_NAME
        || envelope.ciphertext_base64_url.is_empty()
        || decode_base64url_strict_v2(&envelope.ciphertext_base64_url).is_err()
    {
        return Err(PreviewV2Reject::MalformedWire);
    }
    require_length(
        &envelope.sender_signing_public_key.ed25519_base64_url,
        FSCP_V2_ED25519_PUBLIC_KEY_BYTES,
    )?;
    require_length(
        &envelope.sender_signing_public_key.ml_dsa65_base64_url,
        FSCP_V2_ML_DSA_65_PUBLIC_KEY_BYTES,
    )?;
    require_length(
        &envelope.sender_signature.ed25519_base64_url,
        FSCP_V2_ED25519_SIGNATURE_BYTES,
    )?;
    require_length(
        &envelope.sender_signature.ml_dsa65_base64_url,
        FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    )?;

    let issued_at_ms =
        parse_created_at_v2(&envelope.issued_at).map_err(|_| PreviewV2Reject::MalformedWire)?;
    let expires_at_ms =
        parse_created_at_v2(&envelope.expires_at).map_err(|_| PreviewV2Reject::MalformedWire)?;
    if expires_at_ms <= issued_at_ms {
        return Err(PreviewV2Reject::MalformedWire);
    }
    if expires_at_ms.saturating_sub(issued_at_ms) > PREVIEW_V2_MAX_TTL_SECONDS.saturating_mul(1000)
    {
        return Err(PreviewV2Reject::Stale);
    }

    let aad = preview_aad_v2(&PreviewAadInputV2 {
        preview_id: &envelope.preview_id.to_string(),
        wire_message_uuid: &envelope.wire_message_uuid.to_string(),
        wire_sha256_base64_url: &envelope.wire_sha256_base64_url,
        conversation_uuid: &envelope.conversation_uuid.to_string(),
        sender_user_uuid: &envelope.sender_user_uuid.to_string(),
        recipient_user_uuid: &envelope.recipient_user_uuid.to_string(),
        recipient_installation_uuid: &envelope.recipient_installation_uuid.to_string(),
        recipient_preview_key_id: &envelope.recipient_preview_key_id.to_string(),
        issued_at: &envelope.issued_at,
        expires_at: &envelope.expires_at,
    })
    .map_err(|_| PreviewV2Reject::MalformedWire)?;
    // The server cannot open the AEAD body, but recomputing the §14 AAD line
    // pins the exact field set/order the client must use; a broken line is a
    // malformed envelope, not a preview.
    debug_assert_eq!(aad.matches(" | ").count(), 10);

    Ok(ParsedPreviewV2 {
        envelope,
        issued_at_ms,
        expires_at_ms,
        raw: object.clone(),
    })
}

fn require_length(value: &str, expected: usize) -> Result<(), PreviewV2Reject> {
    let decoded = decode_base64url_strict_v2(value).map_err(|_| PreviewV2Reject::MalformedWire)?;
    if decoded.len() != expected {
        return Err(PreviewV2Reject::MalformedWire);
    }
    Ok(())
}

fn decode_array<const N: usize>(value: &str) -> Option<[u8; N]> {
    decode_base64url_strict_v2(value).ok()?.try_into().ok()
}

fn decode_vec(value: &str, expected: usize) -> Option<Vec<u8>> {
    let decoded = decode_base64url_strict_v2(value).ok()?;
    (decoded.len() == expected).then_some(decoded)
}

fn millis_to_time(value: i64) -> Result<OffsetDateTime, String> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(value) * 1_000_000)
        .map_err(|error| error.to_string())
}

fn unix_millis(at: OffsetDateTime) -> i64 {
    at.unix_timestamp()
        .saturating_mul(1000)
        .saturating_add(i64::from(at.millisecond()))
}

/// Strict JSON: duplicate object keys are rejected (§8 strict mode).
fn parse_strict_json(bytes: &[u8]) -> Result<Value, PreviewV2Reject> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = StrictValue::deserialize(&mut deserializer)
        .map_err(|_| PreviewV2Reject::MalformedWire)?
        .0;
    deserializer
        .end()
        .map_err(|_| PreviewV2Reject::MalformedWire)?;
    Ok(value)
}

struct StrictValue(Value);

impl<'de> Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(StrictValueVisitor)
    }
}

struct StrictValueVisitor;

impl<'de> Visitor<'de> for StrictValueVisitor {
    type Value = StrictValue;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("strict JSON without duplicate keys")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Bool(value)))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(value.into())))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Number(value.into())))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        serde_json::Number::from_f64(value)
            .map(|number| StrictValue(Value::Number(number)))
            .ok_or_else(|| E::custom("non-finite JSON number"))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::String(value.to_string())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::String(value)))
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(Value::Null))
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        StrictValue::deserialize(deserializer)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<StrictValue>()? {
            items.push(item.0);
        }
        Ok(StrictValue(Value::Array(items)))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut object = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(de::Error::custom("duplicate JSON key"));
            }
            let value: StrictValue = map.next_value()?;
            object.insert(key, value.0);
        }
        Ok(StrictValue(Value::Object(object)))
    }
}
#[cfg(test)]
#[path = "preview_v2_tests.rs"]
mod tests;
