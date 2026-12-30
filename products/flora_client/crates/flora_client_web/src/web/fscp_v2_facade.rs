#![forbid(unsafe_code)]
//! Web FCS-2 directed-session facade (`FCS2-5a`): establish, send and receive over the
//! realm-local [`WebFscpV2Store`].
//!
//! Owner: `Flora.Client`. The v2 kernel decisions stay in `flora-client-fscp` and `fscp-client`;
//! this module only translates a closed JSON request into the kernel input, routes the store, the
//! device material and the platform entropy source, and maps each typed failure onto
//! [`WebFscpV2FacadeError`]. No crypto, no storage rule and no envelope decision lives here.
//!
//! # Wire shapes
//!
//! Every DTO is a closed camelCase object; an unknown key, a missing field or a value of the
//! wrong JSON type is [`WebFscpV2FacadeError::Malformed`] before the kernel sees anything. The
//! names mirror the frozen bridge vocabulary (`FscpV2HandshakeDto`, `FscpV2SendDmRequest`,
//! `FscpV2ReceiveDmRequest`), so the web host and the native hosts hand over the same JSON.
//!
//! - `establish_outbound` returns `{ sessionId, handshake }`; `handshake` is the block the first
//!   `fscp2:` wire must announce and the session id is the key the send recipient names.
//! - `establish_inbound` takes the sender ids, the sender identity DH key, the received handshake,
//!   the received `sessionIdBase64Url` and the initiator's first ratchet DH key.
//! - `send_dm` takes the envelope ids, the compact plaintext object, one recipient entry per
//!   directed session and the §7.8 policy snapshot, and returns the exact persisted wire.
//! - `receive_dm` takes the wire and the verified sender facts and returns the outcome
//!   (`opened` / `stored` / `dropped`) plus the decrypted compact JSON for the first two.
//!
//! # Secrets
//!
//! `plaintext` and `wire` never reach a log: [`Debug`] for the requests and for
//! [`WebV2ReceiveOutcome`] prints a redaction marker. Private keys never cross this boundary at
//! all — the store keeps the only [`FscpV2DeviceMaterialV2`] and signs through the kernel's
//! [`EnvelopeSignerV2`] port.
//!
//! # Entropy
//!
//! The no-RNG entries draw from [`WebSecureRandom`] (the browser CSPRNG) and exist for the wasm
//! artifact. Every operation that needs randomness also has an `_with_rng` sibling so a host
//! harness can drive the same code path with its own [`SecureRandom`].
//!
//! [`Debug`]: core::fmt::Debug

use std::collections::BTreeSet;
use std::future::{Future, ready};
use std::rc::Rc;

use flora_client_fscp::TransportError;
use flora_client_fscp::v2::{
    AccountIdentityPublicV2, ActiveDeviceBundleV2, DeviceApproveApproverStatusV2,
    DeviceApproveApproverV2, DeviceApproveError, DeviceApproveInputV2, DeviceApproveRecordV2,
    DeviceApproveTargetV2, DeviceKeyRefV2, EnvelopeRecipientPolicyV2, ExpectedInboundSenderV2,
    FscpV2CheckedReceiveError, FscpV2FirstContactError, FscpV2IdentityAnchorSourceV2,
    FscpV2OutboundError, FscpV2ReceiveDmInputV2, FscpV2ReceiveError, FscpV2ReceiveOutcomeV2,
    FscpV2SendDmInputV2, FscpV2SendError, FscpV2SendRecipientV2, FscpV2SendRetryV2,
    FscpV2StoredDeviceStatus, HandshakeInputV2, IdentityBindingVerdictV2, IdentityVerdictActionV2,
    MlKem768Ciphertext, OwnEnvelopeRecipientV2, PqxdhError, SecureRandom, SenderBundleError,
    SenderDeviceStatusV2, SenderInboundStateV2, V2CryptoError, X25519PublicKey,
    answer_inbound_handshake_v2, build_device_approve_v2, conversation_uuid_dm_v2,
    decode_base64url_strict_v2, encode_base64url_v2, identity_verdict_action_v2,
    receive_dm_checked_v2, receive_dm_v2, retry_outbound_send_v2, send_dm_v2,
};
// The outcome/action vocabulary is defined by the v2 kernel; the facade names those kernel types
// directly, as `fscp_facade` already does for the v1/v2 wire helpers.
use flora_client_fscp::v2_backup::{
    BackupSealParamsV2, BackupWatermarkV2, FscpV2BackupApi, FscpV2BackupError,
    FscpV2BackupRejectReasonV2, FscpV2BackupRestoreV2, FscpV2BackupSnapshotV2,
    FscpV2BackupWriteOutcomeV2, FscpV2KeyBackupResealOutcomeV2, FscpV2KeyBackupResealV2,
    FscpV2KeyBackupRestoreOutcomeV2, reseal_key_backup_v2, restore_key_backup_v2,
};
use flora_client_fscp::v2_bootstrap::FscpV2BootstrapError;
use flora_client_fscp::v2_d2d::{
    D2dEpochMaterialV2, D2dRecoveryError, D2dTargetExpectationV2, FscpV2D2dDevicesApi,
    FscpV2D2dError, FscpV2D2dTargetLookupV2, FscpV2DeviceBundleV2, open_d2d_recovery_for_device_v2,
    prepare_d2d_target_v2,
};
use flora_client_fscp::v2_material::{
    DEVICE_REQUEST_PROOF_NONCE_BYTES, FscpV2DeviceMaterialError, FscpV2DeviceMaterialSpecV2,
    FscpV2DeviceMaterialV2, FscpV2MaterialSessionError,
};
use fscp_client::v2::{
    BackupAccountIdentityKeysV2, D2dBuildInputV2, D2dEpochInputV2, D2dSealParamsV2, D2dTargetV2,
    D2dUserConfirmationV2, FSCP_V2_MAX_ONE_TIME_PREKEYS, OutboundError, SendAttemptOutcomeV2,
    SendRetryActionV2, build_d2d_recovery_v2,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroize;

use super::WebSecureRandom;
use super::fscp_transport::{
    FscpTransportOperation, FscpTransportReply, FscpTransportRequest, JsTransport,
    parse_transport_reply,
};
use super::fscp_v2_persist::FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS;
use super::fscp_v2_store::{WebFscpV2Store, WebFscpV2StoreError, WebV2OwnPlaintext};

/// Why one web FCS-2 facade operation was refused.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WebFscpV2FacadeError {
    /// The realm-local store failed (owner gate, taken borrow, existing material).
    #[error(transparent)]
    Store(#[from] WebFscpV2StoreError),
    /// Generating or importing the v2 device material failed.
    #[error(transparent)]
    Material(#[from] FscpV2DeviceMaterialError),
    /// The directed-session establishment was refused.
    #[error(transparent)]
    Session(#[from] FscpV2MaterialSessionError<WebFscpV2StoreError>),
    /// The directed-session send was refused.
    #[error(transparent)]
    Send(#[from] FscpV2SendError<WebFscpV2StoreError>),
    /// The directed-session receive was refused.
    #[error(transparent)]
    Receive(#[from] FscpV2ReceiveError<WebFscpV2StoreError>),
    /// The recipient active bundle does not verify.
    #[error(transparent)]
    Bundle(#[from] PqxdhError),
    /// A request field is not the camelCase/base64url/UUID shape the kernel expects.
    #[error("web FCS-2 facade: malformed `{0}`")]
    Malformed(&'static str),
    /// A crypto field is malformed (for example the ML-KEM-768 ciphertext length).
    #[error(transparent)]
    Crypto(#[from] V2CryptoError),
    /// The store holds no v2 device material yet.
    #[error("web FCS-2 facade: the store holds no v2 device material")]
    MissingDeviceMaterial,
    /// The first-epoch bootstrap was refused or failed.
    #[error(transparent)]
    Bootstrap(#[from] FscpV2BootstrapError<WebFscpV2StoreError>),
    /// The fresh envelope's sender bundle did not verify or rebinds the account identity (D54).
    #[error(transparent)]
    SenderIdentityRebind(#[from] SenderBundleError),
    /// The wire names another sender than the sender pair the receive request pinned.
    #[error("web FCS-2 facade: the wire sender does not match the requested sender")]
    SenderMismatch,
    /// A device approve v2 build or sign was refused.
    #[error(transparent)]
    Approve(#[from] DeviceApproveError),
    /// A D2D target resolution or envelope build was refused.
    #[error("web FCS-2 facade: D2D failed: {0}")]
    D2d(String),
    /// A password-based key-backup restore or passphrase rotation failed.
    #[error("web FCS-2 facade: backup failed: {0}")]
    Backup(String),
}

/// Stable numeric category of [`WebFscpV2FacadeError`] thrown across the wasm boundary.
///
/// A JS caller receives this number (`JsValue::from_f64`), never a Rust or localised message, and
/// branches on it exactly like the v1 [`super::FscpFacadeErrorCode`]. The discriminants are frozen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WebFscpV2FacadeErrorCode {
    /// [`WebFscpV2FacadeError::Store`].
    Store = 1,
    /// [`WebFscpV2FacadeError::Material`].
    Material = 2,
    /// [`WebFscpV2FacadeError::Session`].
    Session = 3,
    /// [`WebFscpV2FacadeError::Send`].
    Send = 4,
    /// [`WebFscpV2FacadeError::Receive`].
    Receive = 5,
    /// [`WebFscpV2FacadeError::Bundle`].
    Bundle = 6,
    /// [`WebFscpV2FacadeError::Malformed`].
    Malformed = 7,
    /// [`WebFscpV2FacadeError::Crypto`].
    Crypto = 8,
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`].
    MissingDeviceMaterial = 9,
    /// [`WebFscpV2FacadeError::Bootstrap`].
    Bootstrap = 10,
    /// [`WebFscpV2FacadeError::SenderIdentityRebind`].
    SenderIdentityRebind = 11,
    /// [`WebFscpV2FacadeError::Approve`].
    Approve = 12,
    /// [`WebFscpV2FacadeError::D2d`].
    D2d = 13,
    /// [`WebFscpV2FacadeError::Backup`].
    Backup = 14,
    /// A transient platform failure while opening the durable store (IndexedDB or WebCrypto
    /// unavailable): the stored document is kept, never wiped.
    StoreUnavailable = 15,
    /// [`WebFscpV2FacadeError::SenderMismatch`]: the wire names another sender than the request
    /// pinned.
    SenderMismatch = 16,
}

/// The code of a raw store failure; a transient persistence failure must stay distinct from the
/// foreign/corrupt document code that makes the host drop the namespace on an account switch.
fn store_error_code(error: &WebFscpV2StoreError) -> WebFscpV2FacadeErrorCode {
    match error {
        WebFscpV2StoreError::Persistence(_) => WebFscpV2FacadeErrorCode::StoreUnavailable,
        _ => WebFscpV2FacadeErrorCode::Store,
    }
}

impl WebFscpV2FacadeError {
    /// Stable code the wasm boundary throws.
    #[must_use]
    pub fn code(&self) -> WebFscpV2FacadeErrorCode {
        match self {
            Self::Store(error) => store_error_code(error),
            Self::Material(_) => WebFscpV2FacadeErrorCode::Material,
            Self::Session(_) => WebFscpV2FacadeErrorCode::Session,
            Self::Send(_) => WebFscpV2FacadeErrorCode::Send,
            Self::Receive(_) => WebFscpV2FacadeErrorCode::Receive,
            Self::Bundle(_) => WebFscpV2FacadeErrorCode::Bundle,
            Self::Malformed(_) => WebFscpV2FacadeErrorCode::Malformed,
            Self::Crypto(_) => WebFscpV2FacadeErrorCode::Crypto,
            Self::MissingDeviceMaterial => WebFscpV2FacadeErrorCode::MissingDeviceMaterial,
            Self::Bootstrap(_) => WebFscpV2FacadeErrorCode::Bootstrap,
            Self::SenderIdentityRebind(_) => WebFscpV2FacadeErrorCode::SenderIdentityRebind,
            Self::SenderMismatch => WebFscpV2FacadeErrorCode::SenderMismatch,
            Self::Approve(_) => WebFscpV2FacadeErrorCode::Approve,
            Self::D2d(_) => WebFscpV2FacadeErrorCode::D2d,
            Self::Backup(_) => WebFscpV2FacadeErrorCode::Backup,
        }
    }
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

type JsonObject = Map<String, Value>;

fn as_object<'a>(
    value: &'a Value,
    field: &'static str,
) -> Result<&'a JsonObject, WebFscpV2FacadeError> {
    value
        .as_object()
        .ok_or(WebFscpV2FacadeError::Malformed(field))
}

fn reject_unknown(
    object: &JsonObject,
    allowed: &[&str],
    field: &'static str,
) -> Result<(), WebFscpV2FacadeError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(WebFscpV2FacadeError::Malformed(field));
    }
    Ok(())
}

fn required_string(object: &JsonObject, key: &'static str) -> Result<String, WebFscpV2FacadeError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(WebFscpV2FacadeError::Malformed(key))
}

fn optional_string(
    object: &JsonObject,
    key: &'static str,
) -> Result<Option<String>, WebFscpV2FacadeError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(WebFscpV2FacadeError::Malformed(key)),
    }
}

fn required_uuid(object: &JsonObject, key: &'static str) -> Result<Uuid, WebFscpV2FacadeError> {
    let raw = required_string(object, key)?;
    Uuid::parse_str(&raw).map_err(|_| WebFscpV2FacadeError::Malformed(key))
}

fn optional_uuid(
    object: &JsonObject,
    key: &'static str,
) -> Result<Option<Uuid>, WebFscpV2FacadeError> {
    match optional_string(object, key)? {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(&raw)
            .map(Some)
            .map_err(|_| WebFscpV2FacadeError::Malformed(key)),
    }
}

fn required_bool(object: &JsonObject, key: &'static str) -> Result<bool, WebFscpV2FacadeError> {
    object
        .get(key)
        .and_then(Value::as_bool)
        .ok_or(WebFscpV2FacadeError::Malformed(key))
}

fn required_i64(object: &JsonObject, key: &'static str) -> Result<i64, WebFscpV2FacadeError> {
    object
        .get(key)
        .and_then(Value::as_i64)
        .ok_or(WebFscpV2FacadeError::Malformed(key))
}

fn required_array<'a>(
    object: &'a JsonObject,
    key: &'static str,
) -> Result<&'a [Value], WebFscpV2FacadeError> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(WebFscpV2FacadeError::Malformed(key))
}

fn optional_object<'a>(
    object: &'a JsonObject,
    key: &'static str,
) -> Result<Option<&'a JsonObject>, WebFscpV2FacadeError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(value)) => Ok(Some(value)),
        Some(_) => Err(WebFscpV2FacadeError::Malformed(key)),
    }
}

fn decode_public_key(
    field: &'static str,
    value: &str,
) -> Result<X25519PublicKey, WebFscpV2FacadeError> {
    let bytes =
        decode_base64url_strict_v2(value).map_err(|_| WebFscpV2FacadeError::Malformed(field))?;
    X25519PublicKey::from_slice(&bytes).map_err(|_| WebFscpV2FacadeError::Malformed(field))
}

// ---------------------------------------------------------------------------
// Owned DTOs
// ---------------------------------------------------------------------------

/// PQXDH handshake block of one unacknowledged directed session (§6.1).
///
/// The two base64url fields are public transcript values. [`Debug`] prints ids only.
#[derive(Clone)]
pub struct WebV2Handshake {
    /// Recipient `deviceKeyId` the handshake is addressed to.
    pub recipient_device_key_id: Uuid,
    /// Recipient signed pre-key used by the PQXDH transcript.
    pub recipient_signed_pre_key_id: Uuid,
    /// Recipient one-time pre-key, or `None` for the signed-pre-key fallback.
    pub recipient_one_time_pre_key_id: Option<Uuid>,
    /// Initiator ephemeral X25519 public key (base64url, 32 bytes).
    pub ephemeral_public_key_base64_url: String,
    /// ML-KEM-768 ciphertext (base64url, 1088 bytes).
    pub ml_kem_ciphertext_base64_url: String,
}

impl WebV2Handshake {
    /// Handshake exactly as the kernel established it.
    fn from_kernel(handshake: &HandshakeInputV2) -> Self {
        Self {
            recipient_device_key_id: handshake.recipient_device_key_id,
            recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id,
            recipient_one_time_pre_key_id: handshake.recipient_one_time_pre_key_id,
            ephemeral_public_key_base64_url: encode_base64url_v2(
                handshake.ephemeral_public_key.as_bytes(),
            ),
            ml_kem_ciphertext_base64_url: encode_base64url_v2(&handshake.ml_kem_ciphertext),
        }
    }

    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field or a non-UUID id.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "handshake")?;
        Self::from_object(object)
    }

    fn from_object(object: &JsonObject) -> Result<Self, WebFscpV2FacadeError> {
        reject_unknown(
            object,
            &[
                "recipientDeviceKeyId",
                "recipientSignedPreKeyId",
                "recipientOneTimePreKeyId",
                "ephemeralPublicKeyBase64Url",
                "mlKemCiphertextBase64Url",
            ],
            "handshake",
        )?;
        Ok(Self {
            recipient_device_key_id: required_uuid(object, "recipientDeviceKeyId")?,
            recipient_signed_pre_key_id: required_uuid(object, "recipientSignedPreKeyId")?,
            recipient_one_time_pre_key_id: optional_uuid(object, "recipientOneTimePreKeyId")?,
            ephemeral_public_key_base64_url: required_string(
                object,
                "ephemeralPublicKeyBase64Url",
            )?,
            ml_kem_ciphertext_base64_url: required_string(object, "mlKemCiphertextBase64Url")?,
        })
    }

    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "recipientDeviceKeyId": self.recipient_device_key_id.to_string(),
            "recipientSignedPreKeyId": self.recipient_signed_pre_key_id.to_string(),
            "recipientOneTimePreKeyId": self
                .recipient_one_time_pre_key_id
                .map(|id| id.to_string()),
            "ephemeralPublicKeyBase64Url": self.ephemeral_public_key_base64_url,
            "mlKemCiphertextBase64Url": self.ml_kem_ciphertext_base64_url,
        })
    }

    fn to_kernel(&self) -> Result<HandshakeInputV2, WebFscpV2FacadeError> {
        let ephemeral = decode_base64url_strict_v2(&self.ephemeral_public_key_base64_url)
            .map_err(|_| WebFscpV2FacadeError::Malformed("ephemeralPublicKeyBase64Url"))?;
        let ephemeral_public_key = X25519PublicKey::from_slice(&ephemeral)
            .map_err(|_| WebFscpV2FacadeError::Malformed("ephemeralPublicKeyBase64Url"))?;
        let raw_ciphertext = decode_base64url_strict_v2(&self.ml_kem_ciphertext_base64_url)
            .map_err(|_| WebFscpV2FacadeError::Malformed("mlKemCiphertextBase64Url"))?;
        // The typed round trip is the length guard for the 1088-byte field.
        let ml_kem_ciphertext = MlKem768Ciphertext::from_bytes(&raw_ciphertext)?
            .as_bytes()
            .to_vec();
        Ok(HandshakeInputV2 {
            recipient_device_key_id: self.recipient_device_key_id,
            recipient_signed_pre_key_id: self.recipient_signed_pre_key_id,
            recipient_one_time_pre_key_id: self.recipient_one_time_pre_key_id,
            ephemeral_public_key,
            ml_kem_ciphertext,
        })
    }
}

impl core::fmt::Debug for WebV2Handshake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2Handshake")
            .field("recipient_device_key_id", &self.recipient_device_key_id)
            .field(
                "recipient_signed_pre_key_id",
                &self.recipient_signed_pre_key_id,
            )
            .field(
                "recipient_one_time_pre_key_id",
                &self.recipient_one_time_pre_key_id,
            )
            .finish_non_exhaustive()
    }
}

/// Everything the responder side hands over to answer one PQXDH handshake.
#[derive(Debug, Clone)]
pub struct WebV2InboundRequest {
    /// Sender user from the verified sender bundle.
    pub sender_user_uuid: Uuid,
    /// Sender device from the verified sender bundle.
    pub sender_device_uuid: Uuid,
    /// Sender key epoch (`initiatorKeyEpochId`).
    pub sender_key_epoch_id: Uuid,
    /// `identityDhPublicKey` of the verified sender bundle (base64url).
    pub sender_identity_dh_public_key_base64_url: String,
    /// Handshake as received on the first `fscp2:` wire.
    pub handshake: WebV2Handshake,
    /// `handshake.sessionIdBase64Url` as received.
    pub received_session_id: String,
    /// First `ratchetHeader.dhPublic` of the initiator (base64url).
    pub initiator_ratchet_dh_public_key_base64_url: String,
}

impl WebV2InboundRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field or a non-UUID id.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "inbound_request")?;
        reject_unknown(
            object,
            &[
                "senderUserUuid",
                "senderDeviceUuid",
                "senderKeyEpochId",
                "senderIdentityDhPublicKeyBase64Url",
                "handshake",
                "receivedSessionId",
                "initiatorRatchetDhPublicKeyBase64Url",
            ],
            "inbound_request",
        )?;
        let handshake = object
            .get("handshake")
            .ok_or(WebFscpV2FacadeError::Malformed("handshake"))?;
        Ok(Self {
            sender_user_uuid: required_uuid(object, "senderUserUuid")?,
            sender_device_uuid: required_uuid(object, "senderDeviceUuid")?,
            sender_key_epoch_id: required_uuid(object, "senderKeyEpochId")?,
            sender_identity_dh_public_key_base64_url: required_string(
                object,
                "senderIdentityDhPublicKeyBase64Url",
            )?,
            handshake: WebV2Handshake::from_json(handshake)?,
            received_session_id: required_string(object, "receivedSessionId")?,
            initiator_ratchet_dh_public_key_base64_url: required_string(
                object,
                "initiatorRatchetDhPublicKeyBase64Url",
            )?,
        })
    }
}

/// One device as the §7.8 recipient policy sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebV2DeviceRef {
    /// Owning user.
    pub user_uuid: Uuid,
    /// Device id.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the device in its own epoch.
    pub device_key_id: Uuid,
}

impl WebV2DeviceRef {
    fn from_object(object: &JsonObject) -> Result<Self, WebFscpV2FacadeError> {
        reject_unknown(
            object,
            &["userUuid", "deviceUuid", "deviceKeyId"],
            "device_ref",
        )?;
        Ok(Self {
            user_uuid: required_uuid(object, "userUuid")?,
            device_uuid: required_uuid(object, "deviceUuid")?,
            device_key_id: required_uuid(object, "deviceKeyId")?,
        })
    }
}

/// One recipient of an outbound DM: the directed session to advance and, for the first message
/// of an unacknowledged session, its handshake block.
#[derive(Debug, Clone)]
pub struct WebV2SendRecipient {
    /// Recipient user.
    pub user_uuid: Uuid,
    /// Recipient device.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the recipient device in its own epoch.
    pub recipient_device_key_id: Uuid,
    /// `sessionId` (base64url, 32 bytes) of the directed session to advance.
    pub session_id: String,
    /// Handshake of the first message of an unacknowledged session, else `None`.
    pub handshake: Option<WebV2Handshake>,
}

impl WebV2SendRecipient {
    fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "recipients")?;
        reject_unknown(
            object,
            &[
                "userUuid",
                "deviceUuid",
                "recipientDeviceKeyId",
                "sessionId",
                "handshake",
            ],
            "recipients",
        )?;
        let handshake = match object.get("handshake") {
            None | Some(Value::Null) => None,
            Some(value) => Some(WebV2Handshake::from_json(value)?),
        };
        Ok(Self {
            user_uuid: required_uuid(object, "userUuid")?,
            device_uuid: required_uuid(object, "deviceUuid")?,
            recipient_device_key_id: required_uuid(object, "recipientDeviceKeyId")?,
            session_id: required_string(object, "sessionId")?,
            handshake,
        })
    }
}

/// Everything the web host hands over to send one DM over persisted sessions.
///
/// [`Debug`] redacts the message `plaintext`, the sender bundle copy and the frank tag.
pub struct WebV2SendRequest {
    /// DM `conversationUuid`; the kernel re-derives and checks it.
    pub conversation_uuid: Uuid,
    /// Sender's primary epoch (`keyEpochId` of the envelope).
    pub key_epoch_id: Uuid,
    /// `messageUuid` the wire is signed with.
    pub message_uuid: Uuid,
    /// `messageKeyId`.
    pub message_key_id: Uuid,
    /// Sender user.
    pub sender_user_uuid: Uuid,
    /// Sender device that owns the sessions.
    pub sender_device_uuid: Uuid,
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`.
    pub created_at: String,
    /// Compact plaintext JSON object (§6.2).
    pub plaintext: Value,
    /// Recipient entries, one per directed session to advance.
    pub recipients: Vec<WebV2SendRecipient>,
    /// Active-bundle copy; required exactly when a handshake is present.
    pub sender_device_key_bundle: Option<Value>,
    /// Base64url frank tag or `None`.
    pub frank_tag_base64_url: Option<String>,
    /// Active devices of the sender in the envelope epoch.
    pub sender_devices: Vec<WebV2DeviceRef>,
    /// Active devices of the receiver in their current primary epoch.
    pub receiver_devices: Vec<WebV2DeviceRef>,
    /// Active sender devices outside the envelope epoch (must be empty).
    pub sender_other_epoch_devices: Vec<WebV2DeviceRef>,
}

impl WebV2SendRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field, a non-object
    /// `plaintext` or a non-UUID id.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "send_request")?;
        reject_unknown(
            object,
            &[
                "conversationUuid",
                "keyEpochId",
                "messageUuid",
                "messageKeyId",
                "senderUserUuid",
                "senderDeviceUuid",
                "createdAt",
                "plaintext",
                "recipients",
                "senderDeviceKeyBundle",
                "frankTagBase64Url",
                "senderDevices",
                "receiverDevices",
                "senderOtherEpochDevices",
            ],
            "send_request",
        )?;
        let plaintext = object
            .get("plaintext")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or(WebFscpV2FacadeError::Malformed("plaintext"))?;
        let sender_device_key_bundle = optional_object(object, "senderDeviceKeyBundle")?
            .map(|bundle| Value::Object(bundle.clone()));
        let recipients = required_array(object, "recipients")?
            .iter()
            .map(WebV2SendRecipient::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        let devices = |key: &'static str| -> Result<Vec<WebV2DeviceRef>, WebFscpV2FacadeError> {
            required_array(object, key)?
                .iter()
                .map(|value| WebV2DeviceRef::from_object(as_object(value, key)?))
                .collect()
        };
        Ok(Self {
            conversation_uuid: required_uuid(object, "conversationUuid")?,
            key_epoch_id: required_uuid(object, "keyEpochId")?,
            message_uuid: required_uuid(object, "messageUuid")?,
            message_key_id: required_uuid(object, "messageKeyId")?,
            sender_user_uuid: required_uuid(object, "senderUserUuid")?,
            sender_device_uuid: required_uuid(object, "senderDeviceUuid")?,
            created_at: required_string(object, "createdAt")?,
            plaintext,
            recipients,
            sender_device_key_bundle,
            frank_tag_base64_url: optional_string(object, "frankTagBase64Url")?,
            sender_devices: devices("senderDevices")?,
            receiver_devices: devices("receiverDevices")?,
            sender_other_epoch_devices: devices("senderOtherEpochDevices")?,
        })
    }
}

impl core::fmt::Debug for WebV2SendRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2SendRequest")
            .field("conversation_uuid", &self.conversation_uuid)
            .field("key_epoch_id", &self.key_epoch_id)
            .field("message_uuid", &self.message_uuid)
            .field("message_key_id", &self.message_key_id)
            .field("sender_user_uuid", &self.sender_user_uuid)
            .field("sender_device_uuid", &self.sender_device_uuid)
            .field("created_at", &self.created_at)
            .field("plaintext", &"<redacted>")
            .field("recipients", &self.recipients)
            .field(
                "sender_device_key_bundle",
                &self.sender_device_key_bundle.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "frank_tag_base64_url",
                &self.frank_tag_base64_url.as_ref().map(|_| "<redacted>"),
            )
            .field("sender_devices", &self.sender_devices)
            .field("receiver_devices", &self.receiver_devices)
            .field(
                "sender_other_epoch_devices",
                &self.sender_other_epoch_devices,
            )
            .finish()
    }
}

/// Registry status of the sender device (client mirror of the kernel vocabulary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebV2SenderDeviceStatus {
    /// Trusted in its epoch.
    Active,
    /// Registered, awaiting approve.
    Pending,
    /// Revoked.
    Revoked,
    /// Not in the local registry snapshot.
    Unknown,
}

impl WebV2SenderDeviceStatus {
    fn from_object(object: &JsonObject) -> Result<Self, WebFscpV2FacadeError> {
        match required_string(object, "senderDeviceStatus")?.as_str() {
            "active" => Ok(Self::Active),
            "pending" => Ok(Self::Pending),
            "revoked" => Ok(Self::Revoked),
            "unknown" => Ok(Self::Unknown),
            _ => Err(WebFscpV2FacadeError::Malformed("senderDeviceStatus")),
        }
    }
}

impl From<WebV2SenderDeviceStatus> for SenderDeviceStatusV2 {
    fn from(status: WebV2SenderDeviceStatus) -> Self {
        match status {
            WebV2SenderDeviceStatus::Active => Self::Active,
            WebV2SenderDeviceStatus::Pending => Self::Pending,
            WebV2SenderDeviceStatus::Revoked => Self::Revoked,
            WebV2SenderDeviceStatus::Unknown => Self::Unknown,
        }
    }
}

/// Everything the web host hands over to receive one DM.
///
/// `sender_user_uuid`/`sender_device_uuid` are the sender pins of the rendered row: the wire must
/// name the same pair or the receive fails with [`WebFscpV2FacadeError::SenderMismatch`] before
/// any replay lookup or decrypt. [`Debug`] redacts the `fscp2:` wire.
#[derive(Clone)]
pub struct WebV2ReceiveRequest {
    /// Exact `fscp2:` wire received from the transport.
    pub wire: String,
    /// Expected sender user: the wire must name the same sender.
    pub sender_user_uuid: Uuid,
    /// Expected sender device: the wire must name the same device.
    pub sender_device_uuid: Uuid,
    /// Registry status of the sender device.
    pub sender_device_status: WebV2SenderDeviceStatus,
    /// Whether the sender epoch is its current primary epoch.
    pub sender_epoch_current: bool,
    /// Whether the sender `bundleRevision` is stored or inside the retained window.
    pub sender_bundle_revision_retained: bool,
    /// Local acceptance time recorded on the stored replay result.
    pub received_at_unix_seconds: i64,
}

impl WebV2ReceiveRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field, an unknown
    /// `senderDeviceStatus` or a non-UUID id.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "receive_request")?;
        reject_unknown(
            object,
            &[
                "wire",
                "senderUserUuid",
                "senderDeviceUuid",
                "senderDeviceStatus",
                "senderEpochCurrent",
                "senderBundleRevisionRetained",
                "receivedAtUnixSeconds",
            ],
            "receive_request",
        )?;
        Ok(Self {
            wire: required_string(object, "wire")?,
            sender_user_uuid: required_uuid(object, "senderUserUuid")?,
            sender_device_uuid: required_uuid(object, "senderDeviceUuid")?,
            sender_device_status: WebV2SenderDeviceStatus::from_object(object)?,
            sender_epoch_current: required_bool(object, "senderEpochCurrent")?,
            sender_bundle_revision_retained: required_bool(object, "senderBundleRevisionRetained")?,
            received_at_unix_seconds: required_i64(object, "receivedAtUnixSeconds")?,
        })
    }
}

impl core::fmt::Debug for WebV2ReceiveRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2ReceiveRequest")
            .field("wire", &"<redacted>")
            .field("sender_user_uuid", &self.sender_user_uuid)
            .field("sender_device_uuid", &self.sender_device_uuid)
            .field("sender_device_status", &self.sender_device_status)
            .field("sender_epoch_current", &self.sender_epoch_current)
            .field(
                "sender_bundle_revision_retained",
                &self.sender_bundle_revision_retained,
            )
            .field("received_at_unix_seconds", &self.received_at_unix_seconds)
            .finish()
    }
}

/// Verdict of one inbound DM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebV2ReceiveOutcomeKind {
    /// Fresh wire decrypted and recorded.
    Opened,
    /// Exact replay of an accepted wire; the stored result is returned as-is.
    Stored,
    /// Ratchet position already consumed without a stored result (silent drop).
    Dropped,
}

impl WebV2ReceiveOutcomeKind {
    /// Wire name of the verdict.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Stored => "stored",
            Self::Dropped => "dropped",
        }
    }
}

/// Result of one inbound DM: the verdict plus the decrypted compact JSON when there is one.
#[derive(Clone, PartialEq, Eq)]
pub struct WebV2ReceiveOutcome {
    /// Verdict of the kernel replay gate.
    pub outcome: WebV2ReceiveOutcomeKind,
    /// Decrypted compact JSON for `opened` and `stored`; `None` for `dropped`.
    pub plaintext_json: Option<String>,
}

impl WebV2ReceiveOutcome {
    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "outcome": self.outcome.as_str(),
            "plaintextJson": self.plaintext_json,
        })
    }
}

impl core::fmt::Debug for WebV2ReceiveOutcome {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2ReceiveOutcome")
            .field("outcome", &self.outcome)
            .field(
                "plaintext_json",
                &self.plaintext_json.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Result of one checked inbound DM: the plain outcome plus the D54 account-identity verdict.
///
/// [`Debug`] redacts the `plaintextJson` like [`WebV2ReceiveOutcome`].
#[derive(Clone, PartialEq, Eq)]
pub struct WebV2CheckedReceiveOutcome {
    /// Verdict and decrypted compact JSON of the kernel replay gate.
    pub outcome: WebV2ReceiveOutcome,
    /// D54 identity verdict when the fresh envelope carried `senderDeviceKeyBundle`; `None`
    /// for a bundle-less wire and for both terminal replay outcomes.
    pub identity: Option<IdentityBindingVerdictV2>,
    /// Action to apply for [`Self::identity`]; every flag is false when `identity` is `None`.
    pub action: IdentityVerdictActionV2,
}

impl WebV2CheckedReceiveOutcome {
    /// Serialize to the closed camelCase object.
    ///
    /// `identity: null` always serializes all three action flags as `false`; a refused identity
    /// rebind never reaches this type.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let identity = self.identity.and_then(|verdict| match verdict {
            IdentityBindingVerdictV2::Bound => Some("bound"),
            IdentityBindingVerdictV2::FirstContact => Some("firstContact"),
            // A refused rebind is an error and a future verdict is not named to TS.
            _ => None,
        });
        let (key_change_warning, reset_verified_state, reset_safety_number) = match identity {
            Some(_) => (
                self.action.key_change_warning,
                self.action.reset_verified_state,
                self.action.reset_safety_number,
            ),
            None => (false, false, false),
        };
        json!({
            "outcome": self.outcome.outcome.as_str(),
            "plaintextJson": self.outcome.plaintext_json,
            "identity": identity,
            "keyChangeWarning": key_change_warning,
            "resetVerifiedState": reset_verified_state,
            "resetSafetyNumber": reset_safety_number,
        })
    }
}

impl core::fmt::Debug for WebV2CheckedReceiveOutcome {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2CheckedReceiveOutcome")
            .field("outcome", &self.outcome.outcome)
            .field(
                "plaintext_json",
                &self.outcome.plaintext_json.as_ref().map(|_| "<redacted>"),
            )
            .field("identity", &self.identity)
            .field("action", &self.action)
            .finish()
    }
}

/// The web receive path supplies only the in-memory anchor cache.
///
/// Residual: the web host has no device-registry identity source yet, so
/// `registry_account_identity` answers `None` and the D54 comparison relies on
/// the locally cached anchor alone. A first contact stays reachable on every
/// fresh sender epoch until a registry anchor is wired in.
impl FscpV2IdentityAnchorSourceV2 for &WebFscpV2Store {
    fn cached_account_identity(
        &self,
        sender_user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        self.cached_sender_identity(sender_user_uuid, key_epoch_id)
    }

    fn registry_account_identity(
        &self,
        _sender_user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> Option<AccountIdentityPublicV2> {
        None
    }
}

/// Device-material ids [`WebFscpV2Store::ensure_material`] generates or returns.
#[derive(Debug, Clone)]
pub struct WebV2MaterialSpec {
    /// Owner account id; must be the store's owner.
    pub owner_user_uuid: Uuid,
    /// Device the material belongs to.
    pub device_uuid: Uuid,
    /// Key epoch this device signs for.
    pub key_epoch_id: Uuid,
    /// `signedPreKeyId`.
    pub signed_pre_key_id: Uuid,
    /// `preKeyId` values of the one-time pre-key pool.
    pub one_time_pre_key_ids: Vec<Uuid>,
}

impl WebV2MaterialSpec {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field or a non-UUID id.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "material_spec")?;
        reject_unknown(
            object,
            &[
                "ownerUserUuid",
                "deviceUuid",
                "keyEpochId",
                "signedPreKeyId",
                "oneTimePreKeyIds",
            ],
            "material_spec",
        )?;
        let entries = required_array(object, "oneTimePreKeyIds")?;
        if entries.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
            return Err(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"));
        }
        let one_time_pre_key_ids = entries
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))
                    .and_then(|raw| {
                        Uuid::parse_str(raw)
                            .map_err(|_| WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            owner_user_uuid: required_uuid(object, "ownerUserUuid")?,
            device_uuid: required_uuid(object, "deviceUuid")?,
            key_epoch_id: required_uuid(object, "keyEpochId")?,
            signed_pre_key_id: required_uuid(object, "signedPreKeyId")?,
            one_time_pre_key_ids,
        })
    }
}

/// Public summary of the stored v2 device material; private halves never cross.
#[derive(Debug, Clone)]
pub struct WebV2MaterialState {
    /// Owner the material is stored under.
    pub owner_user_uuid: Uuid,
    /// Device of the stored material.
    pub device_uuid: Uuid,
    /// Key epoch of the stored material.
    pub key_epoch_id: Uuid,
    /// Kernel-derived public `deviceKeyId`.
    pub device_key_id: Uuid,
    /// The store holds working material for this device and epoch.
    pub has_material: bool,
}

impl WebV2MaterialState {
    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "ownerUserUuid": self.owner_user_uuid.to_string(),
            "deviceUuid": self.device_uuid.to_string(),
            "keyEpochId": self.key_epoch_id.to_string(),
            "deviceKeyId": self.device_key_id.to_string(),
            "hasMaterial": self.has_material,
        })
    }
}

// ---------------------------------------------------------------------------
// Device approve v2 and D2D recovery DTOs (§3.4/§10.4)
// ---------------------------------------------------------------------------

fn parse_stored_device_status(
    raw: &str,
    field: &'static str,
) -> Result<FscpV2StoredDeviceStatus, WebFscpV2FacadeError> {
    match raw {
        "pending" => Ok(FscpV2StoredDeviceStatus::Pending),
        "active" => Ok(FscpV2StoredDeviceStatus::Active),
        "revoked" => Ok(FscpV2StoredDeviceStatus::Revoked),
        _ => Err(WebFscpV2FacadeError::Malformed(field)),
    }
}

/// Per-request proof of possession of the active device signing keys.
///
/// The proof binds the HTTP method, exact path and query, timestamp and a fresh nonce; the
/// server verifies both hybrid signature halves against the stored active bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebV2DeviceRequestProof {
    /// Device that signed the proof.
    pub device_uuid: Uuid,
    /// UTC Unix timestamp in seconds.
    pub timestamp_unix_seconds: i64,
    /// Base64url (no padding) of the 16-byte nonce.
    pub nonce_base64_url: String,
    /// Ed25519 half (base64url).
    pub ed25519_signature_base64_url: String,
    /// ML-DSA-65 half (base64url).
    pub ml_dsa65_signature_base64_url: String,
}

impl WebV2DeviceRequestProof {
    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "deviceUuid": self.device_uuid.to_string(),
            "timestampUnixSeconds": self.timestamp_unix_seconds,
            "nonceBase64Url": self.nonce_base64_url,
            "ed25519SignatureBase64Url": self.ed25519_signature_base64_url,
            "mlDsa65SignatureBase64Url": self.ml_dsa65_signature_base64_url,
        })
    }
}

/// Closed request to build and sign a §3.4 device approve v2 record.
#[derive(Clone)]
pub struct WebV2ApproveDeviceRequest {
    /// Account the approve belongs to.
    pub user_uuid: Uuid,
    /// Epoch of both devices.
    pub key_epoch_id: Uuid,
    /// Registry lifecycle of the approving device.
    pub approver_status: DeviceApproveApproverStatusV2,
    /// Pending device the approve covers.
    pub new_device_uuid: Uuid,
    /// `newDeviceKeyId` of the pending device.
    pub new_device_key_id: Uuid,
    /// `newDeviceSigningEd25519PublicKeyBase64Url` of the pending device.
    pub new_device_signing_ed25519_public_key_base64_url: String,
    /// `newDeviceSigningMlDsa65PublicKeyBase64Url` of the pending device.
    pub new_device_signing_ml_dsa_65_public_key_base64_url: String,
}

impl WebV2ApproveDeviceRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field,
    /// a non-UUID id or an unknown `approverStatus`.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "approve_device_request")?;
        reject_unknown(
            object,
            &[
                "userUuid",
                "keyEpochId",
                "approverStatus",
                "newDeviceUuid",
                "newDeviceKeyId",
                "newDeviceSigningEd25519PublicKeyBase64Url",
                "newDeviceSigningMlDsa65PublicKeyBase64Url",
            ],
            "approve_device_request",
        )?;
        let approver_status = match required_string(object, "approverStatus")?.as_str() {
            "active" => DeviceApproveApproverStatusV2::Active,
            "pending" => DeviceApproveApproverStatusV2::Pending,
            "revoked" => DeviceApproveApproverStatusV2::Revoked,
            _ => return Err(WebFscpV2FacadeError::Malformed("approverStatus")),
        };
        Ok(Self {
            user_uuid: required_uuid(object, "userUuid")?,
            key_epoch_id: required_uuid(object, "keyEpochId")?,
            approver_status,
            new_device_uuid: required_uuid(object, "newDeviceUuid")?,
            new_device_key_id: required_uuid(object, "newDeviceKeyId")?,
            new_device_signing_ed25519_public_key_base64_url: required_string(
                object,
                "newDeviceSigningEd25519PublicKeyBase64Url",
            )?,
            new_device_signing_ml_dsa_65_public_key_base64_url: required_string(
                object,
                "newDeviceSigningMlDsa65PublicKeyBase64Url",
            )?,
        })
    }
}

const D2D_TARGET_REQUEST_KEYS: &[&str] = &[
    "userUuid",
    "keyEpochId",
    "targetDeviceUuid",
    "targetDeviceKeyId",
    "targetBundle",
    "targetStatus",
    "approveRecord",
    "approverBundle",
    "approverStatus",
];

const D2D_SEND_REQUEST_KEYS: &[&str] = &[
    "userUuid",
    "keyEpochId",
    "targetDeviceUuid",
    "targetDeviceKeyId",
    "targetBundle",
    "targetStatus",
    "approveRecord",
    "approverBundle",
    "approverStatus",
    "recoveryRequestId",
    "confirmationHex",
    "trustedDeviceApprovalToken",
];

/// Closed request to resolve and fingerprint a §10.4 D2D target.
#[derive(Clone)]
pub struct WebV2D2dTargetRequest {
    /// Account both devices belong to.
    pub user_uuid: Uuid,
    /// Epoch of the recovery.
    pub key_epoch_id: Uuid,
    /// Target device.
    pub target_device_uuid: Uuid,
    /// `deviceKeyId` of the target.
    pub target_device_key_id: Uuid,
    /// Published target bundle (active or pending).
    pub target_bundle: Value,
    /// Registry lifecycle of the target.
    pub target_status: FscpV2StoredDeviceStatus,
    /// Approve record of a pending target, if any.
    pub approve_record: Option<Value>,
    /// Active bundle of the approving device, if any.
    pub approver_bundle: Option<Value>,
    /// Registry lifecycle of the approving device.
    pub approver_status: Option<FscpV2StoredDeviceStatus>,
}

impl WebV2D2dTargetRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field,
    /// a non-object bundle/record or an unknown status literal.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "d2d_target_request")?;
        reject_unknown(object, D2D_TARGET_REQUEST_KEYS, "d2d_target_request")?;
        Self::from_object(object)
    }

    fn from_object(object: &JsonObject) -> Result<Self, WebFscpV2FacadeError> {
        let target_bundle = object
            .get("targetBundle")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or(WebFscpV2FacadeError::Malformed("targetBundle"))?;
        let approve_record =
            optional_object(object, "approveRecord")?.map(|record| Value::Object(record.clone()));
        let approver_bundle =
            optional_object(object, "approverBundle")?.map(|bundle| Value::Object(bundle.clone()));
        let approver_status = optional_string(object, "approverStatus")?
            .map(|raw| parse_stored_device_status(&raw, "approverStatus"))
            .transpose()?;
        let target_status_raw = required_string(object, "targetStatus")?;
        let target_status = parse_stored_device_status(&target_status_raw, "targetStatus")?;
        Ok(Self {
            user_uuid: required_uuid(object, "userUuid")?,
            key_epoch_id: required_uuid(object, "keyEpochId")?,
            target_device_uuid: required_uuid(object, "targetDeviceUuid")?,
            target_device_key_id: required_uuid(object, "targetDeviceKeyId")?,
            target_bundle,
            target_status,
            approve_record,
            approver_bundle,
            approver_status,
        })
    }
}

/// Closed request to build one §10.4 D2D recovery envelope.
///
/// The optional approval token is wiped on drop.
#[derive(Clone)]
pub struct WebV2D2dSendRequest {
    /// Target fields shared with [`WebV2D2dTargetRequest`].
    pub target: WebV2D2dTargetRequest,
    /// `recoveryRequestId` the envelope is bound to.
    pub recovery_request_id: Uuid,
    /// Fingerprint the user explicitly confirmed.
    pub confirmation_hex: String,
    /// Approve token sent beside the envelope, if any.
    pub trusted_device_approval_token: Option<String>,
}

impl WebV2D2dSendRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown key, a missing field,
    /// a non-object bundle/record or an unknown status literal.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "d2d_send_request")?;
        reject_unknown(object, D2D_SEND_REQUEST_KEYS, "d2d_send_request")?;
        Ok(Self {
            target: WebV2D2dTargetRequest::from_object(object)?,
            recovery_request_id: required_uuid(object, "recoveryRequestId")?,
            confirmation_hex: required_string(object, "confirmationHex")?,
            trusted_device_approval_token: optional_string(object, "trustedDeviceApprovalToken")?,
        })
    }

    /// Wipe the approval token in place; [`Drop`] calls this so a parsed request never leaves it
    /// behind in freed memory.
    fn wipe_secrets(&mut self) {
        if let Some(token) = self.trusted_device_approval_token.as_mut() {
            token.zeroize();
        }
    }
}

impl Drop for WebV2D2dSendRequest {
    fn drop(&mut self) {
        self.wipe_secrets();
    }
}

/// Closed input of [`WebFscpV2Store::apply_d2d_envelope`].
#[derive(Debug, Clone)]
pub struct WebV2ApplyD2dRequest {
    /// Recovery request this envelope answers.
    pub recovery_request_id: Uuid,
    /// Active source device that sealed the envelope.
    pub source_device_uuid: Uuid,
    /// Server expiry of the stored envelope as Unix seconds.
    pub expires_at_unix_seconds: i64,
    /// Current time as Unix seconds for the fail-closed local TTL check.
    pub now_unix_seconds: i64,
    /// The stored `DeviceToDeviceRecoveryEnvelopeV2` object.
    pub envelope: Value,
    /// The verified public active bundle of the source device.
    pub source_bundle: Value,
}

const APPLY_D2D_REQUEST_KEYS: &[&str] = &[
    "recoveryRequestId",
    "sourceDeviceUuid",
    "expiresAtUnixSeconds",
    "nowUnixSeconds",
    "envelope",
    "sourceBundle",
];

impl WebV2ApplyD2dRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown/missing key, a non-UUID id, a non-
    /// integer timestamp or a non-object envelope/source bundle.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "apply_d2d_request")?;
        reject_unknown(object, APPLY_D2D_REQUEST_KEYS, "apply_d2d_request")?;
        let envelope = object
            .get("envelope")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or(WebFscpV2FacadeError::Malformed("envelope"))?;
        let source_bundle = object
            .get("sourceBundle")
            .filter(|value| value.is_object())
            .cloned()
            .ok_or(WebFscpV2FacadeError::Malformed("sourceBundle"))?;
        Ok(Self {
            recovery_request_id: required_uuid(object, "recoveryRequestId")?,
            source_device_uuid: required_uuid(object, "sourceDeviceUuid")?,
            expires_at_unix_seconds: required_i64(object, "expiresAtUnixSeconds")?,
            now_unix_seconds: required_i64(object, "nowUnixSeconds")?,
            envelope,
            source_bundle,
        })
    }
}

/// Overwrite the caller-supplied `nowUnixSeconds` with the platform clock.
///
/// The local TTL check must use the platform time, never a timestamp the JS caller supplies;
/// the reading is passed in so a host test exercises the same boundary seam.
#[cfg(any(all(target_arch = "wasm32", feature = "bindings"), test))]
fn stamp_platform_time(request: &mut WebV2ApplyD2dRequest, platform_now_unix_seconds: i64) {
    request.now_unix_seconds = platform_now_unix_seconds;
}

/// Result of one applied D2D recovery envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebV2D2dApplied {
    /// Recovery request the applied envelope carried.
    pub recovery_request_id: Uuid,
    /// Number of epochs whose material was applied.
    pub epochs_applied: usize,
}

impl WebV2D2dApplied {
    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "recoveryRequestId": self.recovery_request_id.to_string(),
            "epochsApplied": self.epochs_applied,
        })
    }
}

/// Closed target fingerprint shown to the user before any D2D build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebV2D2dTargetFingerprint {
    /// `deviceUuid` of the target.
    pub device_uuid: Uuid,
    /// `deviceKeyId` of the target.
    pub device_key_id: Uuid,
    /// 64 lowercase hex characters over ids and signing keys.
    pub fingerprint_hex: String,
}

impl WebV2D2dTargetFingerprint {
    /// Serialize to the closed camelCase object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "deviceUuid": self.device_uuid.to_string(),
            "deviceKeyId": self.device_key_id.to_string(),
            "fingerprintHex": self.fingerprint_hex,
        })
    }
}

/// In-memory device-registry view built from the closed D2D request JSON.
struct WebV2D2dDevicesApi {
    key_epoch_id: Uuid,
    target_device_uuid: Uuid,
    target_bundle: Value,
    target_status: FscpV2StoredDeviceStatus,
    approve_record: Option<Value>,
    approver_bundle: Option<Value>,
    approver_status: Option<FscpV2StoredDeviceStatus>,
}

impl FscpV2D2dDevicesApi for WebV2D2dDevicesApi {
    fn get_device_bundle(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2DeviceBundleV2>, TransportError>> {
        let result = if key_epoch_id == &self.key_epoch_id {
            if device_uuid == &self.target_device_uuid {
                Some(FscpV2DeviceBundleV2 {
                    bundle: self.target_bundle.clone(),
                    status: self.target_status,
                })
            } else {
                match (&self.approver_bundle, self.approver_status) {
                    (Some(bundle), Some(status)) => Some(FscpV2DeviceBundleV2 {
                        bundle: bundle.clone(),
                        status,
                    }),
                    _ => None,
                }
            }
        } else {
            None
        };
        ready(Ok(result))
    }

    fn get_approve_record(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<Value>, TransportError>> {
        let result =
            if key_epoch_id == &self.key_epoch_id && device_uuid == &self.target_device_uuid {
                self.approve_record.clone()
            } else {
                None
            };
        ready(Ok(result))
    }
}

fn d2d_recovery_error(error: D2dRecoveryError) -> WebFscpV2FacadeError {
    WebFscpV2FacadeError::D2d(error.to_string())
}

fn map_d2d_error(error: FscpV2D2dError<WebFscpV2StoreError>) -> WebFscpV2FacadeError {
    match error {
        FscpV2D2dError::D2d(error) => WebFscpV2FacadeError::D2d(error.to_string()),
        FscpV2D2dError::Approve(error) => WebFscpV2FacadeError::D2d(error.to_string()),
        FscpV2D2dError::MissingTarget { device_uuid } => {
            WebFscpV2FacadeError::D2d(format!("target device {device_uuid} has no bundle"))
        }
        FscpV2D2dError::Owner => WebFscpV2FacadeError::D2d("owner id is empty".to_owned()),
        FscpV2D2dError::Storage(error) => WebFscpV2FacadeError::D2d(error.to_string()),
        FscpV2D2dError::Transport(_) => WebFscpV2FacadeError::D2d("transport failed".to_owned()),
        // A future orchestration failure is still a refused D2D operation.
        _ => WebFscpV2FacadeError::D2d("D2D request failed".to_owned()),
    }
}

// ---------------------------------------------------------------------------
// Persisted-wire retry/ack DTOs (`fscp_v2.md` §7.16a, D37/D42)
// ---------------------------------------------------------------------------

/// Outcome of one upload attempt, as the transport reports it.
///
/// Closed vocabulary matching [`SendAttemptOutcomeV2`]; an unknown string is refused as
/// [`WebFscpV2FacadeError::Malformed`]`("outcome")` before the kernel decides anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebV2SendAttemptOutcome {
    /// Stored and accepted.
    Acked,
    /// Network/timeout/deadline: the server may or may not have stored it.
    TransportFailure,
    /// `409 messaging.e2e.wire.recipients_incomplete`.
    RecipientsIncomplete,
    /// `409 messaging.e2e.wire.message_uuid_conflict`.
    MessageUuidConflict,
    /// Any other non-retryable rejection.
    Rejected,
}

impl WebV2SendAttemptOutcome {
    /// Map the closed web vocabulary onto the kernel outcome.
    const fn to_kernel(self) -> SendAttemptOutcomeV2 {
        match self {
            Self::Acked => SendAttemptOutcomeV2::Acked,
            Self::TransportFailure => SendAttemptOutcomeV2::TransportFailure,
            Self::RecipientsIncomplete => SendAttemptOutcomeV2::RecipientsIncomplete,
            Self::MessageUuidConflict => SendAttemptOutcomeV2::MessageUuidConflict,
            Self::Rejected => SendAttemptOutcomeV2::Rejected,
        }
    }
}

impl std::str::FromStr for WebV2SendAttemptOutcome {
    type Err = WebFscpV2FacadeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "acked" => Ok(Self::Acked),
            "transportFailure" => Ok(Self::TransportFailure),
            "recipientsIncomplete" => Ok(Self::RecipientsIncomplete),
            "messageUuidConflict" => Ok(Self::MessageUuidConflict),
            "rejected" => Ok(Self::Rejected),
            _ => Err(WebFscpV2FacadeError::Malformed("outcome")),
        }
    }
}

/// What the upload layer must do with the persisted send, as its closed JSON name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebV2SendRetryActionKind {
    /// Clear the stored wire; the send is done.
    ClearStored,
    /// Re-send the stored exact wire under the same `messageUuid`.
    RetryPersistedWire,
    /// Rebuild the envelope and sign again under a new `messageUuid`.
    Rebuild,
    /// Stop retrying.
    Fail,
}

impl WebV2SendRetryActionKind {
    /// Closed camelCase name the JSON carries.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClearStored => "clearStored",
            Self::RetryPersistedWire => "retryPersistedWire",
            Self::Rebuild => "rebuild",
            Self::Fail => "fail",
        }
    }
}

/// Kernel retry decision in the closed camelCase shape the host consumes.
///
/// The kernel owns the decision; this type only projects [`FscpV2SendRetryV2`] and carries the exact
/// stored wire for [`WebV2SendRetryActionKind::RetryPersistedWire`].
#[derive(Clone, PartialEq, Eq)]
pub struct WebV2SendRetryAction {
    /// Action to apply.
    pub action: WebV2SendRetryActionKind,
    /// Message being retried; its persisted wire is keyed by it.
    pub message_uuid: Uuid,
    /// Fresh `messageUuid` for a rebuild, `None` otherwise.
    pub new_message_uuid: Option<Uuid>,
    /// Exact stored `fscp2:` wire for a resend, `None` otherwise.
    pub wire: Option<String>,
    /// Stable failure code for [`WebV2SendRetryActionKind::Fail`].
    pub code: Option<&'static str>,
}

impl WebV2SendRetryAction {
    fn from_kernel(
        message_uuid: Uuid,
        retry: FscpV2SendRetryV2,
    ) -> Result<Self, WebFscpV2FacadeError> {
        let FscpV2SendRetryV2 { action, wire } = retry;
        match action {
            SendRetryActionV2::ClearStored { .. } => Ok(Self {
                action: WebV2SendRetryActionKind::ClearStored,
                message_uuid,
                new_message_uuid: None,
                wire: None,
                code: None,
            }),
            SendRetryActionV2::RetryPersistedWire { .. } => {
                let wire = wire.ok_or(WebFscpV2FacadeError::Malformed("wire"))?;
                Ok(Self {
                    action: WebV2SendRetryActionKind::RetryPersistedWire,
                    message_uuid,
                    new_message_uuid: None,
                    wire: Some(wire),
                    code: None,
                })
            }
            SendRetryActionV2::Rebuild { new_message_uuid } => Ok(Self {
                action: WebV2SendRetryActionKind::Rebuild,
                message_uuid,
                new_message_uuid: Some(new_message_uuid),
                wire: None,
                code: None,
            }),
            SendRetryActionV2::Fail { code, .. } => Ok(Self {
                action: WebV2SendRetryActionKind::Fail,
                message_uuid,
                new_message_uuid: None,
                wire: None,
                code: Some(code),
            }),
            // A future kernel action this build cannot name must not be reported as a known one.
            _ => Err(WebFscpV2FacadeError::Malformed("outcome")),
        }
    }

    /// Closed camelCase JSON: every field is always present, optional ones as `null`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "action": self.action.as_str(),
            "messageUuid": self.message_uuid.to_string(),
            "newMessageUuid": self.new_message_uuid.map(|uuid| uuid.to_string()),
            "wire": self.wire,
            "code": self.code,
        })
    }
}

impl core::fmt::Debug for WebV2SendRetryAction {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2SendRetryAction")
            .field("action", &self.action)
            .field("message_uuid", &self.message_uuid)
            .field("new_message_uuid", &self.new_message_uuid)
            .field("wire", &self.wire.as_ref().map(|_| "<redacted>"))
            .field("code", &self.code)
            .finish()
    }
}

/// Map an outbox orchestration failure onto the facade error (no new numeric code).
fn map_outbound_error(error: FscpV2OutboundError<WebFscpV2StoreError>) -> WebFscpV2FacadeError {
    match error {
        FscpV2OutboundError::Storage(error) => WebFscpV2FacadeError::Store(error),
        // No persisted record (never built, already cleared, or already acked).
        FscpV2OutboundError::MissingPersistedSend { .. } => {
            WebFscpV2FacadeError::Malformed("messageUuid")
        }
        FscpV2OutboundError::Policy(OutboundError::MessageUuidNotRegenerated) => {
            WebFscpV2FacadeError::Malformed("regeneratedMessageUuid")
        }
        FscpV2OutboundError::Policy(_) => WebFscpV2FacadeError::Malformed("outcome"),
        _ => WebFscpV2FacadeError::Malformed("outcome"),
    }
}

// ---------------------------------------------------------------------------
// Password-based key backup: transport adapter, restore and passphrase rotation
// ---------------------------------------------------------------------------

/// [`FscpV2BackupApi`] over one [`JsTransport`].
///
/// GET parses `{ keyBackup, watermark }`; a `404` means the account has no v2
/// backup yet (restore reports `Missing`). PUT maps the frozen HTTP statuses
/// onto the retry/refusal vocabulary the kernel expects.
pub struct WebV2BackupApi<T> {
    transport: T,
}

impl<T> WebV2BackupApi<T> {
    /// Wrap one host transport.
    #[must_use]
    pub fn new(transport: T) -> Self {
        Self { transport }
    }
}

impl<T: JsTransport> WebV2BackupApi<T> {
    async fn exchange(
        &self,
        operation: FscpTransportOperation,
        payload: Option<&Value>,
    ) -> Result<Value, TransportError> {
        let request = FscpTransportRequest {
            operation,
            owner_user_uuid: None,
            payload,
        };
        let raw = self.transport.send(request.to_json()).await;
        match parse_transport_reply(&raw) {
            Some(FscpTransportReply::Ok(body)) => Ok(body),
            Some(FscpTransportReply::Failure(error)) => Err(error),
            None => Err(TransportError::Protocol),
        }
    }
}

fn parse_backup_snapshot(body: &Value) -> Result<FscpV2BackupSnapshotV2, TransportError> {
    let object = body.as_object().ok_or(TransportError::Protocol)?;
    let record = object
        .get("keyBackup")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or(TransportError::Protocol)?;
    let watermark = object
        .get("watermark")
        .and_then(Value::as_object)
        .ok_or(TransportError::Protocol)?;
    let primary_key_epoch_id = watermark
        .get("primaryKeyEpochId")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or(TransportError::Protocol)?;
    let last_backup_revision = watermark
        .get("lastBackupRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    let last_recovery_revision = watermark
        .get("lastRecoveryRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    Ok(FscpV2BackupSnapshotV2 {
        record,
        watermark: BackupWatermarkV2 {
            primary_key_epoch_id,
            last_backup_revision,
            last_recovery_revision,
        },
    })
}

fn parse_put_watermark(key_backup: &Value) -> Result<BackupWatermarkV2, TransportError> {
    let primary_key_epoch_id = key_backup
        .get("primaryKeyEpochId")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or(TransportError::Protocol)?;
    let last_backup_revision = key_backup
        .get("backupRevision")
        .and_then(Value::as_u64)
        .ok_or(TransportError::Protocol)?;
    Ok(BackupWatermarkV2 {
        primary_key_epoch_id,
        last_backup_revision,
        last_recovery_revision: 0,
    })
}

impl<T: JsTransport> FscpV2BackupApi for WebV2BackupApi<T> {
    async fn get_key_backup(&self) -> Result<Option<FscpV2BackupSnapshotV2>, TransportError> {
        match self
            .exchange(FscpTransportOperation::KeyBackupGet, None)
            .await
        {
            Ok(body) => parse_backup_snapshot(&body).map(Some),
            Err(TransportError::Status { status: 404 }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn put_key_backup(
        &self,
        key_backup: &Value,
        epoch_set_manifest: &Value,
    ) -> Result<FscpV2BackupWriteOutcomeV2, TransportError> {
        let payload = json!({
            "keyBackup": key_backup,
            "epochSetManifest": epoch_set_manifest,
        });
        match self
            .exchange(FscpTransportOperation::KeyBackupPut, Some(&payload))
            .await
        {
            Ok(_) => Ok(FscpV2BackupWriteOutcomeV2::Accepted(
                FscpV2BackupSnapshotV2 {
                    record: key_backup.clone(),
                    watermark: parse_put_watermark(key_backup)?,
                },
            )),
            Err(TransportError::Status { status: 409 }) => {
                Ok(FscpV2BackupWriteOutcomeV2::RevisionConflict { stored_revision: 0 })
            }
            Err(TransportError::Status { status: 413 }) => Ok(
                FscpV2BackupWriteOutcomeV2::Rejected(FscpV2BackupRejectReasonV2::TooLarge),
            ),
            Err(TransportError::Status { status: 400 }) => Ok(
                FscpV2BackupWriteOutcomeV2::Rejected(FscpV2BackupRejectReasonV2::KdfNotAllowed),
            ),
            Err(error) => Err(error),
        }
    }

    async fn get_recovery_backup(&self) -> Result<Option<FscpV2BackupSnapshotV2>, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn put_recovery_backup(
        &self,
        _recovery_backup: &Value,
    ) -> Result<FscpV2BackupWriteOutcomeV2, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn put_unlock_complete(&self, _request: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }
}

/// Closed input of the password-based backup restore.
///
/// The account password is wiped on drop.
#[derive(Clone)]
pub struct WebV2RestoreBackupRequest {
    /// Account password that opens the backup record.
    pub password: String,
    /// Current primary epoch reported by the device registry.
    pub primary_key_epoch_id: Uuid,
}

const RESTORE_BACKUP_REQUEST_KEYS: &[&str] = &["password", "primaryKeyEpochId"];
/// Upper bound of a backup-password field accepted from the JS boundary.
const MAX_BACKUP_PASSWORD_BYTES: usize = 1024;

impl WebV2RestoreBackupRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown/missing key or a
    /// malformed epoch id, and a non-empty password is required.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "restore_backup_request")?;
        reject_unknown(
            object,
            RESTORE_BACKUP_REQUEST_KEYS,
            "restore_backup_request",
        )?;
        let password = required_string(object, "password")?;
        if password.trim().is_empty() || password.len() > MAX_BACKUP_PASSWORD_BYTES {
            return Err(WebFscpV2FacadeError::Malformed("password"));
        }
        Ok(Self {
            password,
            primary_key_epoch_id: required_uuid(object, "primaryKeyEpochId")?,
        })
    }

    /// Wipe the password in place; [`Drop`] calls this so a parsed request never leaves it behind
    /// in freed memory.
    fn wipe_secrets(&mut self) {
        self.password.zeroize();
    }
}

impl Drop for WebV2RestoreBackupRequest {
    fn drop(&mut self) {
        self.wipe_secrets();
    }
}

impl core::fmt::Debug for WebV2RestoreBackupRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2RestoreBackupRequest")
            .field("password", &"<redacted>")
            .field("primary_key_epoch_id", &self.primary_key_epoch_id)
            .finish()
    }
}

/// Closed input of the backup passphrase rotation.
///
/// Both passphrases are wiped on drop.
#[derive(Clone)]
pub struct WebV2RotateBackupRequest {
    /// Current passphrase opening the stored record.
    pub old_password: String,
    /// New passphrase sealing the record.
    pub new_password: String,
    /// `updatedAt` of the new outer record.
    pub updated_at: String,
}

const ROTATE_BACKUP_REQUEST_KEYS: &[&str] = &["oldPassword", "newPassword", "updatedAt"];

impl WebV2RotateBackupRequest {
    /// Parse the closed camelCase object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for an unknown/missing key or a
    /// blank passphrase.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "rotate_backup_request")?;
        reject_unknown(object, ROTATE_BACKUP_REQUEST_KEYS, "rotate_backup_request")?;
        let old_password = required_string(object, "oldPassword")?;
        let new_password = required_string(object, "newPassword")?;
        if old_password.trim().is_empty()
            || new_password.trim().is_empty()
            || old_password.len() > MAX_BACKUP_PASSWORD_BYTES
            || new_password.len() > MAX_BACKUP_PASSWORD_BYTES
        {
            return Err(WebFscpV2FacadeError::Malformed("passphrase"));
        }
        Ok(Self {
            old_password,
            new_password,
            updated_at: required_string(object, "updatedAt")?,
        })
    }

    /// Wipe both passphrases in place; [`Drop`] calls this so a parsed request never leaves them
    /// behind in freed memory.
    fn wipe_secrets(&mut self) {
        self.old_password.zeroize();
        self.new_password.zeroize();
    }
}

impl Drop for WebV2RotateBackupRequest {
    fn drop(&mut self) {
        self.wipe_secrets();
    }
}

impl core::fmt::Debug for WebV2RotateBackupRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WebV2RotateBackupRequest")
            .field("old_password", &"<redacted>")
            .field("new_password", &"<redacted>")
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

fn map_backup_error(error: FscpV2BackupError<WebFscpV2StoreError>) -> WebFscpV2FacadeError {
    match error {
        FscpV2BackupError::Vault(error) => WebFscpV2FacadeError::Store(error),
        FscpV2BackupError::Malformed(field) => WebFscpV2FacadeError::Malformed(field),
        other => WebFscpV2FacadeError::Backup(other.to_string()),
    }
}

/// Restore the account key backup with the account password and apply every
/// recovered epoch and directed session to `store`.
///
/// The store must already hold v2 device material for `primary_key_epoch_id`
/// (the new device's own keys); its account identity is replaced by the
/// restored one for that epoch. On success the caller persists the store and
/// publishes the active device bundle.
///
/// # Errors
///
/// [`WebFscpV2FacadeError`] for a missing/unreadable/mismatched backup, a
/// missing or foreign device material, or a store failure.
pub async fn restore_key_backup_with_api<A>(
    store: &WebFscpV2Store,
    api: &A,
    request: &WebV2RestoreBackupRequest,
) -> Result<usize, WebFscpV2FacadeError>
where
    A: FscpV2BackupApi,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid =
        Uuid::parse_str(&owner).map_err(|_| WebFscpV2FacadeError::Malformed("owner"))?;
    let material = store
        .device_material()?
        .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
    if material.key_epoch_id() != request.primary_key_epoch_id {
        return Err(WebFscpV2FacadeError::Backup(
            "device material epoch does not match the primary epoch".to_owned(),
        ));
    }
    let mut vault = store;
    let outcome = restore_key_backup_v2(
        api,
        &mut vault,
        &FscpV2BackupRestoreV2 {
            owner_user_uuid: &owner,
            user_uuid,
            passphrase: &request.password,
            current_primary_key_epoch_id: request.primary_key_epoch_id,
        },
    )
    .await
    .map_err(map_backup_error)?;
    match outcome {
        FscpV2KeyBackupRestoreOutcomeV2::Restored { opened, .. } => {
            let epochs = D2dEpochMaterialV2::from_backup_plaintext_v2(opened.plaintext())
                .map_err(|error| WebFscpV2FacadeError::Backup(error.to_string()))?;
            let epochs_applied = epochs.len();
            store.apply_recovered_epochs(&owner, &epochs)?;
            Ok(epochs_applied)
        }
        FscpV2KeyBackupRestoreOutcomeV2::Missing => {
            Err(WebFscpV2FacadeError::Backup("missing".to_owned()))
        }
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowWatermark { watermark, found } => {
            Err(WebFscpV2FacadeError::Backup(format!(
                "backup revision {found} is below the watermark {watermark}"
            )))
        }
        FscpV2KeyBackupRestoreOutcomeV2::RevisionBelowPin {
            field,
            pinned,
            found,
        } => Err(WebFscpV2FacadeError::Backup(format!(
            "{field} {found} is below the sealed pin {pinned}"
        ))),
        FscpV2KeyBackupRestoreOutcomeV2::EpochMismatch => {
            Err(WebFscpV2FacadeError::Backup("epoch mismatch".to_owned()))
        }
        FscpV2KeyBackupRestoreOutcomeV2::Unreadable(error) => {
            Err(WebFscpV2FacadeError::Backup(format!("unreadable: {error}")))
        }
        _ => Err(WebFscpV2FacadeError::Backup(
            "unknown restore outcome".to_owned(),
        )),
    }
}

/// Re-seal the server key backup under a new passphrase.
///
/// Returns `Ok(None)` when there is no backup record, `Ok(Some(revision))`
/// after a successful write and an error otherwise.
///
/// # Errors
///
/// [`WebFscpV2FacadeError`] for transport/store/seal failures or an unreadable
/// record under `old_password`.
pub async fn rotate_key_backup_passphrase_with_api<A>(
    store: &WebFscpV2Store,
    api: &A,
    request: &WebV2RotateBackupRequest,
) -> Result<Option<u64>, WebFscpV2FacadeError>
where
    A: FscpV2BackupApi,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid =
        Uuid::parse_str(&owner).map_err(|_| WebFscpV2FacadeError::Malformed("owner"))?;
    let mut rng = WebSecureRandom;
    let seal = BackupSealParamsV2::generate_backup(&mut rng)?;
    let mut vault = store;
    let outcome = reseal_key_backup_v2(
        api,
        &mut vault,
        &FscpV2KeyBackupResealV2 {
            owner_user_uuid: &owner,
            user_uuid,
            old_passphrase: &request.old_password,
            new_passphrase: &request.new_password,
            seal: &seal,
            updated_at: &request.updated_at,
            max_attempts: None,
        },
    )
    .await
    .map_err(map_backup_error)?;
    match outcome {
        FscpV2KeyBackupResealOutcomeV2::Resealed { backup_revision } => Ok(Some(backup_revision)),
        FscpV2KeyBackupResealOutcomeV2::Missing => Ok(None),
        FscpV2KeyBackupResealOutcomeV2::Unreadable(error) => {
            Err(WebFscpV2FacadeError::Backup(format!("unreadable: {error}")))
        }
        _ => Err(WebFscpV2FacadeError::Backup(
            "unknown reseal outcome".to_owned(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Store orchestration
// ---------------------------------------------------------------------------

/// Why a directed session cannot be bound to this send.
fn receiver_user_uuid(
    receiver_devices: &[DeviceKeyRefV2],
    recipients: &[FscpV2SendRecipientV2],
) -> Result<Uuid, WebFscpV2FacadeError> {
    let candidate = receiver_devices
        .first()
        .map(|device| device.user_uuid)
        .or_else(|| recipients.first().map(|recipient| recipient.user_uuid))
        .ok_or(WebFscpV2FacadeError::Malformed("receiverDevices"))?;
    if receiver_devices
        .iter()
        .any(|device| device.user_uuid != candidate)
    {
        return Err(WebFscpV2FacadeError::Malformed("receiverDevices"));
    }
    Ok(candidate)
}

fn policy_devices(refs: &[WebV2DeviceRef]) -> Vec<DeviceKeyRefV2> {
    refs.iter()
        .map(|device| DeviceKeyRefV2 {
            user_uuid: device.user_uuid,
            device_uuid: device.device_uuid,
            device_key_id: device.device_key_id,
        })
        .collect()
}

impl WebFscpV2Store {
    /// Generate the v2 device material from `spec`, or return the stored ids unchanged.
    ///
    /// This is the wasm entry ([`WebSecureRandom`] is the browser CSPRNG); a host harness imports
    /// material through [`WebFscpV2Store::import_device_material`] instead.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Store`] when the owner gate or the store fails, and
    /// [`WebFscpV2FacadeError::Material`] when the spec is malformed.
    pub fn ensure_material(
        &self,
        spec: &WebV2MaterialSpec,
    ) -> Result<WebV2MaterialState, WebFscpV2FacadeError> {
        let material = self.ensure_device_material(&FscpV2DeviceMaterialSpecV2 {
            user_uuid: spec.owner_user_uuid,
            device_uuid: spec.device_uuid,
            key_epoch_id: spec.key_epoch_id,
            signed_pre_key_id: spec.signed_pre_key_id,
            one_time_pre_key_ids: spec.one_time_pre_key_ids.clone(),
        })?;
        Ok(WebV2MaterialState {
            owner_user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            key_epoch_id: material.key_epoch_id(),
            device_key_id: material.device_key_id(),
            has_material: true,
        })
    }

    /// Sign one canonical per-request device proof for `(method, pathAndQuery)`.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::Material`] when entropy or signing fails, and
    /// [`WebFscpV2FacadeError::Malformed`] for fields outside the preimage contract.
    pub fn sign_device_request_proof(
        &self,
        method: &str,
        path_and_query: &str,
        timestamp_unix_seconds: i64,
    ) -> Result<WebV2DeviceRequestProof, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let mut nonce = [0u8; DEVICE_REQUEST_PROOF_NONCE_BYTES];
        let mut rng = WebSecureRandom;
        rng.fill_bytes(&mut nonce)
            .map_err(|_| WebFscpV2FacadeError::Material(FscpV2DeviceMaterialError::RandomSource))?;
        let halves = material
            .sign_device_request_proof(method, path_and_query, timestamp_unix_seconds, &nonce)
            .map_err(|error| {
                WebFscpV2FacadeError::Material(FscpV2DeviceMaterialError::Signing(error))
            })?;
        Ok(WebV2DeviceRequestProof {
            device_uuid: material.device_uuid(),
            timestamp_unix_seconds,
            nonce_base64_url: encode_base64url_v2(&nonce),
            ed25519_signature_base64_url: halves.ed25519_base64_url,
            ml_dsa65_signature_base64_url: halves.ml_dsa65_base64_url,
        })
    }

    /// The §3.2 pending bundle of the stored device, signed over its full one-time pre-key pool.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material, and
    /// [`WebFscpV2FacadeError::Material`] wrapping the kernel's bundle assembly failure.
    pub fn pending_device_bundle(&self) -> Result<Value, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        Ok(material.pending_device_bundle()?)
    }

    /// The §3.2 active bundle of the stored device, with its full one-time pre-key pool.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material, and
    /// [`WebFscpV2FacadeError::Material`] wrapping the kernel's bundle assembly failure.
    pub fn active_device_bundle(&self) -> Result<Value, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        Ok(material.active_device_bundle()?)
    }

    /// Open and atomically apply one verified §10.4 D2D recovery envelope.
    ///
    /// The kernel verifies the source bundle, TTL and envelope against the stored material
    /// before the store applies every recovered epoch and session in one borrow.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material, and
    /// [`WebFscpV2FacadeError::D2d`] for a refused TTL, source signature, envelope or store apply.
    pub fn apply_d2d_envelope(
        &self,
        request: &WebV2ApplyD2dRequest,
    ) -> Result<WebV2D2dApplied, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let expectation = D2dTargetExpectationV2 {
            user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            device_key_id: material.device_key_id(),
            recovery_request_id: request.recovery_request_id,
            source_device_uuid: request.source_device_uuid,
            expires_at_unix_seconds: request.expires_at_unix_seconds,
            now_unix_seconds: request.now_unix_seconds,
        };
        let opened = open_d2d_recovery_for_device_v2(
            &request.envelope,
            &expectation,
            &request.source_bundle,
            material.as_ref(),
        )
        .map_err(d2d_recovery_error)?;
        let recovery_request_id = opened.recovery_request_id();
        let epochs_applied = opened.epochs().len();
        let epochs = opened.into_epochs();
        self.apply_recovered_epochs(self.owner_norm(), &epochs)?;
        Ok(WebV2D2dApplied {
            recovery_request_id,
            epochs_applied,
        })
    }

    /// The §3.3 envelope copy of the stored device's active bundle, as the closed JSON the wire
    /// carries.
    ///
    /// The kernel assembles and signs the bundle through the stored material, so the host never
    /// touches a private key. This is the copy a send that opens a PQXDH handshake assigns to the
    /// envelope's `senderDeviceKeyBundle`: an active §3.2 bundle with an empty `oneTimePreKeys`
    /// pool and both signatures recomputed over that copy, so the envelope verifier accepts it and
    /// the registry comparison still matches by security fields (§3.3/§6.5).
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material, and
    /// [`WebFscpV2FacadeError::Material`] wrapping the kernel's bundle assembly or signature
    /// failure.
    pub fn device_bundle(&self) -> Result<Value, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        Ok(material.envelope_device_bundle()?)
    }

    /// Build and sign one §3.4 device approve v2 record with the stored device material.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::Approve`] when the request names another user/epoch or the
    /// kernel refuses the approver, key id, keys or signature, and
    /// [`WebFscpV2FacadeError::Store`] when the store cannot be read.
    pub fn approve_device(
        &self,
        request: &WebV2ApproveDeviceRequest,
    ) -> Result<DeviceApproveRecordV2, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        if material.user_uuid() != request.user_uuid {
            return Err(WebFscpV2FacadeError::Approve(
                DeviceApproveError::Malformed("userUuid"),
            ));
        }
        if material.key_epoch_id() != request.key_epoch_id {
            return Err(WebFscpV2FacadeError::Approve(
                DeviceApproveError::ApproverEpochMismatch,
            ));
        }
        let new_device = DeviceApproveTargetV2 {
            device_uuid: request.new_device_uuid,
            device_key_id: request.new_device_key_id,
            signing_ed25519_public_key_base64_url: request
                .new_device_signing_ed25519_public_key_base64_url
                .clone(),
            signing_ml_dsa_65_public_key_base64_url: request
                .new_device_signing_ml_dsa_65_public_key_base64_url
                .clone(),
        };
        let approving_device = DeviceApproveApproverV2 {
            device_uuid: material.device_uuid(),
            key_epoch_id: request.key_epoch_id,
            status: request.approver_status,
        };
        let input = DeviceApproveInputV2 {
            user_uuid: request.user_uuid,
            key_epoch_id: request.key_epoch_id,
            new_device: &new_device,
            approving_device: &approving_device,
        };
        build_device_approve_v2(&input, material.as_ref()).map_err(WebFscpV2FacadeError::from)
    }

    fn d2d_source_material(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> Result<Rc<FscpV2DeviceMaterialV2>, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        if material.user_uuid() != user_uuid {
            return Err(WebFscpV2FacadeError::D2d(
                "source device material belongs to another user".to_owned(),
            ));
        }
        if material.key_epoch_id() != key_epoch_id {
            return Err(WebFscpV2FacadeError::D2d(
                "source device material belongs to another epoch".to_owned(),
            ));
        }
        Ok(material)
    }

    async fn resolve_d2d_target(
        &self,
        request: &WebV2D2dTargetRequest,
    ) -> Result<D2dTargetV2, WebFscpV2FacadeError> {
        if request.approver_bundle.is_some() && request.approver_status.is_none() {
            return Err(WebFscpV2FacadeError::D2d(
                "approverStatus is required when approverBundle is present".to_owned(),
            ));
        }
        let devices = WebV2D2dDevicesApi {
            key_epoch_id: request.key_epoch_id,
            target_device_uuid: request.target_device_uuid,
            target_bundle: request.target_bundle.clone(),
            target_status: request.target_status,
            approve_record: request.approve_record.clone(),
            approver_bundle: request.approver_bundle.clone(),
            approver_status: request.approver_status,
        };
        let lookup = FscpV2D2dTargetLookupV2 {
            owner_user_uuid: self.owner_norm(),
            user_uuid: request.user_uuid,
            key_epoch_id: request.key_epoch_id,
            target_device_uuid: request.target_device_uuid,
            target_device_key_id: request.target_device_key_id,
        };
        prepare_d2d_target_v2::<_, WebFscpV2StoreError>(&devices, &lookup)
            .await
            .map_err(map_d2d_error)
    }

    /// Resolve and verify the D2D target and return its closed fingerprint object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::D2d`] for a refused target, approval or source/epoch mismatch,
    /// and [`WebFscpV2FacadeError::Store`] when the store cannot be read.
    pub async fn prepare_d2d_target(
        &self,
        request: &WebV2D2dTargetRequest,
    ) -> Result<WebV2D2dTargetFingerprint, WebFscpV2FacadeError> {
        self.d2d_source_material(request.user_uuid, request.key_epoch_id)?;
        let target = self.resolve_d2d_target(request).await?;
        let fingerprint = target.fingerprint(request.user_uuid);
        Ok(WebV2D2dTargetFingerprint {
            device_uuid: fingerprint.device_uuid,
            device_key_id: fingerprint.device_key_id,
            fingerprint_hex: fingerprint.hex,
        })
    }

    /// Build and sign one §10.4 D2D recovery envelope for the verified target.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::D2d`] for a refused target/confirmation/epoch or a missing
    /// applied epoch material, and [`WebFscpV2FacadeError::Store`] when the store cannot be read.
    pub async fn send_d2d_recovery(
        &self,
        request: &WebV2D2dSendRequest,
    ) -> Result<Value, WebFscpV2FacadeError> {
        self.send_d2d_recovery_with_rng(&mut WebSecureRandom, request)
            .await
    }

    /// [`Self::send_d2d_recovery`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::send_d2d_recovery`].
    pub async fn send_d2d_recovery_with_rng<R>(
        &self,
        rng: &mut R,
        request: &WebV2D2dSendRequest,
    ) -> Result<Value, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let material =
            self.d2d_source_material(request.target.user_uuid, request.target.key_epoch_id)?;
        let target = self.resolve_d2d_target(&request.target).await?;
        let epoch_data = self
            .d2d_epoch_data(request.target.key_epoch_id)?
            .ok_or_else(|| {
                WebFscpV2FacadeError::D2d("applied epoch material is missing".to_owned())
            })?;
        let mut salt = [0_u8; 32];
        let mut nonce = [0_u8; 24];
        rng.fill_bytes(&mut salt)
            .map_err(|_| WebFscpV2FacadeError::D2d("seal salt entropy source failed".to_owned()))?;
        rng.fill_bytes(&mut nonce).map_err(|_| {
            WebFscpV2FacadeError::D2d("seal nonce entropy source failed".to_owned())
        })?;
        let seal = D2dSealParamsV2 { salt, nonce };
        let identity = BackupAccountIdentityKeysV2 {
            ed25519_private_key: epoch_data.ed25519_private_key.as_slice(),
            ml_dsa65_private_key: epoch_data.ml_dsa_65_private_key.as_slice(),
            ed25519_public_key: &epoch_data.ed25519_public_key,
            ml_dsa65_public_key: &epoch_data.ml_dsa_65_public_key,
        };
        let epochs = [D2dEpochInputV2 {
            key_epoch_id: request.target.key_epoch_id,
            root_key: &epoch_data.root_key,
            identity,
            conversation_sessions: &epoch_data.conversation_sessions,
        }];
        let confirmation = D2dUserConfirmationV2::confirmed(request.confirmation_hex.clone());
        let input = D2dBuildInputV2 {
            recovery_request_id: request.recovery_request_id,
            user_uuid: request.target.user_uuid,
            source_device_uuid: material.device_uuid(),
            target: &target,
            confirmation: Some(&confirmation),
            epochs: &epochs,
            seal: &seal,
        };
        let built = build_d2d_recovery_v2(&input, material.as_ref(), rng)
            .map_err(|error| WebFscpV2FacadeError::D2d(error.to_string()))?;
        let envelope = built.into_envelope();
        if !envelope.is_object() {
            return Err(WebFscpV2FacadeError::Malformed("envelope"));
        }
        Ok(envelope)
    }

    fn annotate_new_sessions(
        &self,
        sessions_before: &BTreeSet<String>,
        own_user_uuid: Uuid,
        peer_user_uuid: Uuid,
        peer_device_uuid: Uuid,
    ) -> Result<(), WebFscpV2FacadeError> {
        let conversation_uuid = conversation_uuid_dm_v2(&own_user_uuid, &peer_user_uuid);
        let sessions_after = self.session_ids()?;
        for session_id in sessions_after.difference(sessions_before) {
            self.set_session_metadata(
                session_id,
                conversation_uuid,
                peer_user_uuid,
                peer_device_uuid,
            )?;
        }
        Ok(())
    }

    /// Establish the initiator side of a directed session against `recipient_bundle`.
    ///
    /// The bundle is re-verified with the single kernel verifier; a rejected bundle writes
    /// nothing. The return value is `{ sessionId, handshake }` — the session id the send recipient
    /// names and the block the first wire must announce.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::Bundle`] when the bundle does not verify, and
    /// [`WebFscpV2FacadeError::Session`] wrapping the kernel establishment failure.
    pub async fn establish_outbound_session(
        &self,
        recipient_bundle: &Value,
        recipient_one_time_pre_key_id: Option<&str>,
    ) -> Result<Value, WebFscpV2FacadeError> {
        self.establish_outbound_session_with_rng(
            &mut WebSecureRandom,
            recipient_bundle,
            recipient_one_time_pre_key_id,
        )
        .await
    }

    /// [`Self::establish_outbound_session`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::establish_outbound_session`].
    pub async fn establish_outbound_session_with_rng<R>(
        &self,
        rng: &mut R,
        recipient_bundle: &Value,
        recipient_one_time_pre_key_id: Option<&str>,
    ) -> Result<Value, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let recipient = ActiveDeviceBundleV2::verify(recipient_bundle)?;
        let owner = self.owner_norm().to_owned();
        let mut store = self;
        let established = material
            .establish_outbound_session(
                &mut store,
                rng,
                &owner,
                &recipient,
                recipient_one_time_pre_key_id,
            )
            .await?;
        self.set_session_metadata(
            &established.session_id,
            conversation_uuid_dm_v2(&material.user_uuid(), &recipient.user_uuid()),
            recipient.user_uuid(),
            recipient.device_uuid(),
        )?;
        Ok(json!({
            "sessionId": established.session_id,
            "handshake": WebV2Handshake::from_kernel(&established.handshake).to_json(),
        }))
    }

    /// Answer one PQXDH handshake and persist the responder side, returning the session id.
    ///
    /// The handshake ids travel as received; the kernel compares them with this device's own
    /// pre-keys and the recomputed `sessionId`, and refuses a mismatch before anything is written.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::Malformed`] / `Crypto` for a bad base64url or ciphertext field, and
    /// [`WebFscpV2FacadeError::Session`] wrapping the kernel establishment failure.
    pub async fn establish_inbound_session(
        &self,
        request: WebV2InboundRequest,
    ) -> Result<String, WebFscpV2FacadeError> {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let handshake = request.handshake.to_kernel()?;
        let sender_identity_dh_public_key = decode_public_key(
            "senderIdentityDhPublicKeyBase64Url",
            &request.sender_identity_dh_public_key_base64_url,
        )?;
        let initiator_ratchet_dh_public_key = decode_public_key(
            "initiatorRatchetDhPublicKeyBase64Url",
            &request.initiator_ratchet_dh_public_key_base64_url,
        )?;
        let owner = self.owner_norm().to_owned();
        let mut store = self;
        let established = material
            .establish_inbound_session(
                &mut store,
                &owner,
                request.sender_user_uuid,
                request.sender_device_uuid,
                request.sender_key_epoch_id,
                sender_identity_dh_public_key,
                &handshake,
                &request.received_session_id,
                initiator_ratchet_dh_public_key,
            )
            .await?;
        self.set_session_metadata(
            &established.session_id,
            conversation_uuid_dm_v2(&material.user_uuid(), &request.sender_user_uuid),
            request.sender_user_uuid,
            request.sender_device_uuid,
        )?;
        Ok(established.session_id)
    }

    /// Advance every recipient session, then build, sign and persist one DM; returns the exact
    /// `fscp2:` wire the host uploads unchanged.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::Malformed`] / `Crypto` for a bad handshake field, and
    /// [`WebFscpV2FacadeError::Send`] wrapping every kernel send refusal (missing session, epoch
    /// mismatch, ratchet, envelope, outbox).
    pub async fn send_dm(&self, request: WebV2SendRequest) -> Result<String, WebFscpV2FacadeError> {
        self.send_dm_with_rng(&mut WebSecureRandom, request).await
    }

    /// [`Self::send_dm`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::send_dm`].
    pub async fn send_dm_with_rng<R>(
        &self,
        rng: &mut R,
        request: WebV2SendRequest,
    ) -> Result<String, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        if !request.plaintext.is_object() {
            return Err(WebFscpV2FacadeError::Malformed("plaintext"));
        }
        let owner = self.owner_norm().to_owned();

        let mut recipients = Vec::with_capacity(request.recipients.len());
        for recipient in &request.recipients {
            let handshake = recipient
                .handshake
                .as_ref()
                .map(WebV2Handshake::to_kernel)
                .transpose()?;
            recipients.push(FscpV2SendRecipientV2 {
                user_uuid: recipient.user_uuid,
                device_uuid: recipient.device_uuid,
                recipient_device_key_id: recipient.recipient_device_key_id,
                session_id: recipient.session_id.clone(),
                handshake,
            });
        }

        let sender_devices = policy_devices(&request.sender_devices);
        let receiver_devices = policy_devices(&request.receiver_devices);
        let sender_other_epoch_devices = policy_devices(&request.sender_other_epoch_devices);
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: request.sender_user_uuid,
            sender_device_uuid: request.sender_device_uuid,
            receiver_user_uuid: receiver_user_uuid(&receiver_devices, &recipients)?,
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &sender_other_epoch_devices,
        };

        let input = FscpV2SendDmInputV2 {
            conversation_uuid: request.conversation_uuid,
            key_epoch_id: request.key_epoch_id,
            message_uuid: request.message_uuid,
            message_key_id: request.message_key_id,
            sender_user_uuid: request.sender_user_uuid,
            sender_device_uuid: request.sender_device_uuid,
            created_at: request.created_at.as_str(),
            plaintext: &request.plaintext,
            recipients: &recipients,
            sender_device_key_bundle: request.sender_device_key_bundle.as_ref(),
            frank_tag_base64_url: request.frank_tag_base64_url.as_deref(),
        };

        let mut store = self;
        let sent = send_dm_v2(&mut store, material.as_ref(), rng, &owner, &input, &policy).await?;
        // The sending device is not a recipient of its own send (§6.3): without this record the
        // reload would have to open its own wire as a foreign one. The write happens strictly
        // after the kernel persisted the send, so a refused send leaves nothing behind.
        self.put_own_plaintext(WebV2OwnPlaintext {
            message_uuid: request.message_uuid,
            conversation_uuid: request.conversation_uuid,
            wire_prefix: sent
                .built
                .wire
                .chars()
                .take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
                .collect(),
            created_at: request.created_at.clone(),
            plaintext: request.plaintext.clone(),
        });
        for recipient in &request.recipients {
            self.set_session_metadata(
                &recipient.session_id,
                request.conversation_uuid,
                recipient.user_uuid,
                recipient.device_uuid,
            )?;
        }
        Ok(sent.built.wire)
    }

    /// The plaintext this device sent as `message_uuid`, as the closed camelCase JSON record.
    ///
    /// §6.3 keeps the `bodyKey` on the sending device and does not make it a recipient, so this
    /// local copy is what the thread and the preview show after a reload. Read-only: the store is
    /// not mutated, and `None` means "this device did not send it" — the caller then falls back to
    /// the receive path.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] when the record cannot be serialized.
    pub fn own_plaintext(
        &self,
        message_uuid: Uuid,
    ) -> Result<Option<String>, WebFscpV2FacadeError> {
        self.own_plaintext_record(message_uuid)
            .map(|record| own_plaintext_json(&record))
            .transpose()
    }

    /// The plaintext this device sent whose exact wire starts with `prefix`.
    ///
    /// `prefix` may be a shorter slice of the wire; the store matches it against the recorded
    /// 96-character index and prefers the most recent record when several match.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] when the record cannot be serialized.
    pub fn own_plaintext_by_wire_prefix(
        &self,
        prefix: &str,
    ) -> Result<Option<String>, WebFscpV2FacadeError> {
        self.own_plaintext_record_by_wire_prefix(prefix)
            .map(|record| own_plaintext_json(&record))
            .transpose()
    }

    /// Decide what the upload layer does with the persisted wire of `message_uuid`.
    ///
    /// The kernel owns the decision (persisted exact wire until ack, rebuild under a fresh
    /// `messageUuid` after `recipients_incomplete`, fail on a conflict/rejection); this entry only
    /// projects it and returns the stored bytes for a resend. The record is cleared when the
    /// kernel clears it (ack or rebuild); a transport failure leaves it intact for a second retry.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Store`] when the outbox fails, and
    /// [`WebFscpV2FacadeError::Malformed`] when there is no persisted record
    /// (`MissingPersistedSend`) or the rebuild reuses the stored `messageUuid`
    /// (`MessageUuidNotRegenerated`).
    pub async fn retry_pending_send(
        &self,
        message_uuid: Uuid,
        outcome: WebV2SendAttemptOutcome,
        regenerated_message_uuid: Uuid,
    ) -> Result<WebV2SendRetryAction, WebFscpV2FacadeError> {
        let mut store = self;
        let retry = retry_outbound_send_v2(
            &mut store,
            &message_uuid,
            outcome.to_kernel(),
            regenerated_message_uuid,
        )
        .await
        .map_err(map_outbound_error)?;
        WebV2SendRetryAction::from_kernel(message_uuid, retry)
    }

    /// Gate, verify, decrypt and record one inbound DM.
    ///
    /// This device's recipient view is built from the stored material ids, so the host never
    /// names its own key. The kernel owns the replay gate, verification, unwrap and both
    /// persistence writes. The request sender pair is pinned: a wire that names another
    /// `senderUserUuid`/`senderDeviceUuid` is refused before any replay lookup or decrypt. A wire
    /// announcing a session this device does not hold yet is a first contact: its PQXDH handshake
    /// is answered from the verified envelope, then the same wire is opened.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::SenderMismatch`] when the wire names another sender than the
    /// request pinned, and [`WebFscpV2FacadeError::Receive`] wrapping every other kernel receive
    /// refusal.
    pub async fn receive_dm(
        &self,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2ReceiveOutcome, WebFscpV2FacadeError> {
        self.receive_dm_with_rng(&mut WebSecureRandom, request)
            .await
    }

    /// [`Self::receive_dm`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::receive_dm`]; an outcome this build does not know is refused
    /// as [`WebFscpV2FacadeError::Malformed`] instead of being treated as fresh.
    pub async fn receive_dm_with_rng<R>(
        &self,
        rng: &mut R,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2ReceiveOutcome, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let sender_user_uuid = request.sender_user_uuid;
        let sender_device_uuid = request.sender_device_uuid;
        let sessions_before = self.session_ids()?;
        let owner = self.owner_norm().to_owned();
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            device_key_id: material.device_key_id(),
        };
        let sender = SenderInboundStateV2 {
            status: request.sender_device_status.into(),
            epoch_current: request.sender_epoch_current,
            bundle_revision_retained: request.sender_bundle_revision_retained,
        };
        let input = FscpV2ReceiveDmInputV2 {
            wire: &request.wire,
            owner_user_uuid: &owner,
            own: &own,
            sender: &sender,
            expected_sender: Some(ExpectedInboundSenderV2 {
                user_uuid: sender_user_uuid,
                device_uuid: sender_device_uuid,
            }),
            received_at_unix_seconds: request.received_at_unix_seconds,
        };

        let mut store = self;
        let outcome = match receive_dm_v2(&mut store, &input, rng).await {
            Ok(outcome) => outcome,
            // First contact: the wire announces a PQXDH handshake this device has not answered
            // yet. The kernel answers it from the verified envelope, then the same wire is opened.
            Err(FscpV2ReceiveError::MissingSession { session_id }) => {
                answer_inbound_handshake_v2(
                    &material,
                    &mut store,
                    &owner,
                    &request.wire,
                    &own,
                    &session_id,
                )
                .await
                .map_err(map_first_contact_error)?;
                receive_dm_v2(&mut store, &input, rng)
                    .await
                    .map_err(map_receive_facade_error)?
            }
            Err(error) => return Err(map_receive_facade_error(error)),
        };
        let outcome = match outcome {
            FscpV2ReceiveOutcomeV2::Opened(opened) => WebV2ReceiveOutcome {
                outcome: WebV2ReceiveOutcomeKind::Opened,
                plaintext_json: Some(opened.opened.plaintext_json),
            },
            FscpV2ReceiveOutcomeV2::Stored(stored) => WebV2ReceiveOutcome {
                outcome: WebV2ReceiveOutcomeKind::Stored,
                plaintext_json: Some(stored.plaintext_json),
            },
            FscpV2ReceiveOutcomeV2::Duplicate => WebV2ReceiveOutcome {
                outcome: WebV2ReceiveOutcomeKind::Dropped,
                plaintext_json: None,
            },
            // A future kernel verdict is not treated as fresh: an unknown result must not be
            // reported as an opened message.
            _ => return Err(WebFscpV2FacadeError::Malformed("outcome")),
        };
        self.annotate_new_sessions(
            &sessions_before,
            material.user_uuid(),
            sender_user_uuid,
            sender_device_uuid,
        )?;
        Ok(outcome)
    }

    /// [`Self::receive_dm`] with the D54 account-identity check on a fresh wire.
    ///
    /// The kernel resolves `(senderUserUuid, keyEpochId)` from the verified envelope and compares
    /// the sender bundle's account identity with this store's in-memory anchor cache. On a fresh
    /// `Opened` that carried a verified bundle, the extracted account identity is recorded as the
    /// anchor for the next receive; `Stored`/`Dropped` never touch the cache. A rebind or a
    /// rejected bundle is [`WebFscpV2FacadeError::SenderIdentityRebind`]. The request sender pair
    /// is pinned: a wire that names another sender is [`WebFscpV2FacadeError::SenderMismatch`]
    /// before any replay lookup or anchor check. First-contact recovery matches
    /// [`Self::receive_dm`]: a wire announcing an unknown session is answered through its PQXDH
    /// handshake, then the checked receive is retried.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::MissingDeviceMaterial`] when the store holds no material,
    /// [`WebFscpV2FacadeError::SenderMismatch`] when the wire names another sender than the
    /// request pinned, [`WebFscpV2FacadeError::Receive`] wrapping every other kernel receive
    /// refusal, and [`WebFscpV2FacadeError::SenderIdentityRebind`] when the fresh sender bundle
    /// does not verify or rebinds the cached account identity.
    pub async fn receive_dm_checked(
        &self,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError> {
        self.receive_dm_checked_with_rng(&mut WebSecureRandom, request)
            .await
    }

    /// [`Self::receive_dm_checked`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::receive_dm_checked`]; an outcome this build does not know is
    /// refused as [`WebFscpV2FacadeError::Malformed`] instead of being treated as fresh.
    pub async fn receive_dm_checked_with_rng<R>(
        &self,
        rng: &mut R,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        self.receive_dm_checked_inner(rng, request, true).await
    }

    async fn receive_dm_checked_inner<R>(
        &self,
        rng: &mut R,
        request: WebV2ReceiveRequest,
        annotate_session_metadata: bool,
    ) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let material = self
            .device_material()?
            .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;
        let sender_user_uuid = request.sender_user_uuid;
        let sender_device_uuid = request.sender_device_uuid;
        let sessions_before = self.session_ids()?;
        let owner = self.owner_norm().to_owned();
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: material.user_uuid(),
            device_uuid: material.device_uuid(),
            device_key_id: material.device_key_id(),
        };
        let sender = SenderInboundStateV2 {
            status: request.sender_device_status.into(),
            epoch_current: request.sender_epoch_current,
            bundle_revision_retained: request.sender_bundle_revision_retained,
        };
        let input = FscpV2ReceiveDmInputV2 {
            wire: &request.wire,
            owner_user_uuid: &owner,
            own: &own,
            sender: &sender,
            expected_sender: Some(ExpectedInboundSenderV2 {
                user_uuid: sender_user_uuid,
                device_uuid: sender_device_uuid,
            }),
            received_at_unix_seconds: request.received_at_unix_seconds,
        };

        let mut store = self;
        // The anchor source borrows this store's in-memory cache; the store is passed separately
        // as a replay/session port, matching `receive_dm_v2`'s split of state and ports.
        let checked =
            match receive_dm_checked_v2::<_, _, &WebFscpV2Store>(&mut store, &input, &self, rng)
                .await
            {
                Ok(checked) => checked,
                // First contact: the wire announces a PQXDH handshake this device has not answered
                // yet. The kernel answers it from the verified envelope, then the checked receive runs
                // again and re-checks the identity on the now-verified retry.
                Err(FscpV2CheckedReceiveError::Receive(FscpV2ReceiveError::MissingSession {
                    session_id,
                })) => {
                    answer_inbound_handshake_v2(
                        &material,
                        &mut store,
                        &owner,
                        &request.wire,
                        &own,
                        &session_id,
                    )
                    .await
                    .map_err(map_first_contact_error)?;
                    receive_dm_checked_v2::<_, _, &WebFscpV2Store>(&mut store, &input, &self, rng)
                        .await
                        .map_err(map_checked_receive_error)?
                }
                Err(error) => return Err(map_checked_receive_error(error)),
            };

        let action = checked.identity.map_or(
            IdentityVerdictActionV2 {
                reject: false,
                key_change_warning: false,
                reset_verified_state: false,
                reset_safety_number: false,
            },
            identity_verdict_action_v2,
        );
        let outcome = match checked.outcome {
            FscpV2ReceiveOutcomeV2::Opened(opened) => {
                // Only a fresh open that carried a verified bundle yields an account identity.
                // The verified envelope names the exact cache key, so no second wire parse is
                // needed here.
                if let Some(account_identity) = checked.account_identity {
                    self.record_sender_identity(
                        opened.opened.envelope.sender_user_uuid,
                        opened.opened.envelope.key_epoch_id,
                        account_identity,
                    );
                }
                WebV2ReceiveOutcome {
                    outcome: WebV2ReceiveOutcomeKind::Opened,
                    plaintext_json: Some(opened.opened.plaintext_json),
                }
            }
            FscpV2ReceiveOutcomeV2::Stored(stored) => WebV2ReceiveOutcome {
                outcome: WebV2ReceiveOutcomeKind::Stored,
                plaintext_json: Some(stored.plaintext_json),
            },
            FscpV2ReceiveOutcomeV2::Duplicate => WebV2ReceiveOutcome {
                outcome: WebV2ReceiveOutcomeKind::Dropped,
                plaintext_json: None,
            },
            // A future kernel verdict is not treated as fresh: an unknown result must not be
            // reported as an opened message.
            _ => return Err(WebFscpV2FacadeError::Malformed("outcome")),
        };
        if annotate_session_metadata {
            self.annotate_new_sessions(
                &sessions_before,
                material.user_uuid(),
                sender_user_uuid,
                sender_device_uuid,
            )?;
        }
        Ok(WebV2CheckedReceiveOutcome {
            outcome,
            identity: checked.identity,
            action,
        })
    }

    /// Non-persisting [`Self::receive_dm_checked`] for a chat-list preview.
    ///
    /// Runs the exact checked-receive logic against a [`WebFscpV2Store::preview_clone`] and
    /// discards it, so the D54 verdict and session decryption match a real receive while this
    /// store keeps no anchor, replay row, session advance or outbox write and never persists. The
    /// base state stays byte-identical, so a later [`Self::receive_dm_checked`] on the same wire
    /// still reports `firstContact` instead of a `Stored` replay.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::receive_dm_checked`]; a rebind is still
    /// [`WebFscpV2FacadeError::SenderIdentityRebind`].
    pub async fn receive_dm_preview(
        &self,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError> {
        self.receive_dm_preview_with_rng(&mut WebSecureRandom, request)
            .await
    }

    /// [`Self::receive_dm_preview`] with an explicit host entropy source.
    ///
    /// # Errors
    ///
    /// The same variants as [`Self::receive_dm_checked_with_rng`], including
    /// [`WebFscpV2FacadeError::Store`] when the base state is already borrowed.
    pub async fn receive_dm_preview_with_rng<R>(
        &self,
        rng: &mut R,
        request: WebV2ReceiveRequest,
    ) -> Result<WebV2CheckedReceiveOutcome, WebFscpV2FacadeError>
    where
        R: SecureRandom + ?Sized,
    {
        let preview = self.preview_clone()?;
        preview.receive_dm_checked_inner(rng, request, false).await
    }
}

// ---------------------------------------------------------------------------
// Own sent plaintext records
// ---------------------------------------------------------------------------

/// Closed camelCase JSON record of one own sent plaintext.
fn own_plaintext_json(record: &WebV2OwnPlaintext) -> Result<String, WebFscpV2FacadeError> {
    serde_json::to_string(&json!({
        "messageUuid": record.message_uuid,
        "conversationUuid": record.conversation_uuid,
        "wirePrefix": record.wire_prefix,
        "createdAt": record.created_at,
        "plaintext": record.plaintext,
    }))
    .map_err(|_| WebFscpV2FacadeError::Malformed("ownPlaintext"))
}

// ---------------------------------------------------------------------------
// First-contact error mapping
// ---------------------------------------------------------------------------

/// Map the kernel first-contact refusal onto the facade error.
fn map_first_contact_error(
    error: FscpV2FirstContactError<WebFscpV2StoreError>,
) -> WebFscpV2FacadeError {
    match error {
        FscpV2FirstContactError::Envelope(error) => {
            WebFscpV2FacadeError::Receive(FscpV2ReceiveError::Envelope(error))
        }
        FscpV2FirstContactError::Malformed(field) => WebFscpV2FacadeError::Malformed(field),
        FscpV2FirstContactError::Material(error) => WebFscpV2FacadeError::Session(error),
        // A future kernel variant is refused instead of being treated as a known answer.
        _ => WebFscpV2FacadeError::Malformed("firstContact"),
    }
}

/// Map one kernel receive refusal onto the facade error.
///
/// A wire that names another sender than the request pinned keeps its own
/// [`WebFscpV2FacadeError::SenderMismatch`] category; every other refusal stays
/// [`WebFscpV2FacadeError::Receive`].
fn map_receive_facade_error(
    error: FscpV2ReceiveError<WebFscpV2StoreError>,
) -> WebFscpV2FacadeError {
    match error {
        FscpV2ReceiveError::SenderMismatch => WebFscpV2FacadeError::SenderMismatch,
        other => other.into(),
    }
}

/// Map the kernel checked-receive refusal onto the facade error.
///
/// Every replay/session/store failure keeps the [`WebFscpV2FacadeError::Receive`] mapping
/// [`WebFscpV2Store::receive_dm`] already uses; a sender-pin mismatch keeps its
/// [`WebFscpV2FacadeError::SenderMismatch`] category, and a rejected or rebinding sender bundle
/// is the checked path's own category.
fn map_checked_receive_error(
    error: FscpV2CheckedReceiveError<WebFscpV2StoreError>,
) -> WebFscpV2FacadeError {
    match error {
        FscpV2CheckedReceiveError::Receive(FscpV2ReceiveError::SenderMismatch) => {
            WebFscpV2FacadeError::SenderMismatch
        }
        FscpV2CheckedReceiveError::Receive(error) => WebFscpV2FacadeError::Receive(error),
        FscpV2CheckedReceiveError::SenderBundle(error) => {
            WebFscpV2FacadeError::SenderIdentityRebind(error)
        }
    }
}

// ---------------------------------------------------------------------------
// Wasm boundary
// ---------------------------------------------------------------------------

/// The wasm entry is compiled only into the JS-facing browser artifact (`bindings`); the Rust
/// API above is the surface `social_web/wasm_entry` links without exporting JS symbols.
#[cfg(all(feature = "fcs2", feature = "bindings", target_arch = "wasm32"))]
mod wasm {
    use std::rc::Rc;

    use wasm_bindgen::JsValue;
    use wasm_bindgen::prelude::wasm_bindgen;

    use super::{
        Value, WebFscpV2FacadeError, WebFscpV2Store, WebV2ApplyD2dRequest,
        WebV2ApproveDeviceRequest, WebV2BackupApi, WebV2D2dSendRequest, WebV2D2dTargetRequest,
        WebV2InboundRequest, WebV2MaterialSpec, WebV2ReceiveRequest, WebV2RestoreBackupRequest,
        WebV2RotateBackupRequest, WebV2SendAttemptOutcome, WebV2SendRequest,
        restore_key_backup_with_api, rotate_key_backup_passphrase_with_api,
    };
    #[cfg(feature = "bindings")]
    use crate::web::WebSecureRandom;
    #[cfg(feature = "bindings")]
    use crate::web::fscp_transport::{WasmJsTransport, configured_transport};
    #[cfg(feature = "bindings")]
    use crate::web::fscp_v2_epoch::{
        WebV2BootstrapRequestV2, WebV2EpochApi, bootstrap_epoch_with, discard_pending_bootstrap,
    };
    use crate::web::fscp_v2_persist::{FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS, clear_v2_store};
    #[cfg(feature = "bindings")]
    use flora_client::TransportError;
    #[cfg(feature = "bindings")]
    use flora_client_fscp::v2_bootstrap::FscpV2BootstrapError;

    fn js_error(error: &WebFscpV2FacadeError) -> JsValue {
        JsValue::from_f64(f64::from(error.code() as u32))
    }

    fn parse_request<T>(
        json: &str,
        parse: impl FnOnce(&Value) -> Result<T, WebFscpV2FacadeError>,
    ) -> Result<T, WebFscpV2FacadeError> {
        let value: Value =
            serde_json::from_str(json).map_err(|_| WebFscpV2FacadeError::Malformed("json"))?;
        parse(&value)
    }

    fn to_js_json(value: &Value) -> Result<String, WebFscpV2FacadeError> {
        serde_json::to_string(value).map_err(|_| WebFscpV2FacadeError::Malformed("response_json"))
    }

    /// Remove the sealed `fscp.v2` envelope of `profileId` from the origin namespace.
    ///
    /// Used after the durable `open` for another owner failed: the namespace holds one envelope,
    /// cryptographically bound to its owner, so a foreign document is dropped before the current
    /// account opens an empty store (the v1 profile store resets on account switch the same way).
    ///
    /// # Trust boundary
    ///
    /// Any script of the same origin can call this export and can already delete the state
    /// database or its `CryptoKey` handles directly, so this is not an authorization gate; a
    /// caller-supplied owner could not authenticate the call either. The host calls it only after
    /// `open` failed with the foreign/unreadable/corrupt `Store` code, never on
    /// `StoreUnavailable` (`documents/known/security.md` `fscp-web-clear-exports`).
    ///
    /// # Errors
    ///
    /// Throws the `Store` code when IndexedDB is unavailable or the removal fails.
    #[wasm_bindgen]
    pub async fn fscp_v2_store_clear(profile_id: &str) -> Result<(), JsValue> {
        clear_v2_store(profile_id)
            .await
            .map_err(|error| js_error(&WebFscpV2FacadeError::Store(error)))
    }

    /// One owner-bound FCS-2 session handle for the browser artifact.
    ///
    /// Input and output cross the boundary as JSON strings; errors are the numeric
    /// [`super::WebFscpV2FacadeErrorCode`].
    #[wasm_bindgen]
    pub struct FscpV2Handle {
        inner: Rc<WebFscpV2Store>,
    }

    #[wasm_bindgen]
    impl FscpV2Handle {
        /// Open an empty handle for `ownerUserUuid`.
        ///
        /// # Errors
        ///
        /// Throws the `Store` code when the owner normalizes to an empty string.
        #[wasm_bindgen(constructor)]
        pub fn new(owner_user_uuid: &str) -> Result<FscpV2Handle, JsValue> {
            let inner = WebFscpV2Store::new(owner_user_uuid)
                .map_err(|error| js_error(&WebFscpV2FacadeError::Store(error)))?;
            Ok(Self {
                inner: Rc::new(inner),
            })
        }

        /// Open the durable handle of `profileId`/`ownerUserUuid`.
        ///
        /// [`Self::new`] is realm-local (a reload starts empty); `open` restores the sealed
        /// `fscp.v2` envelope of this origin namespace and pairs the handle with the platform
        /// [`Self::persist`] writes through.
        ///
        /// # Errors
        ///
        /// Throws the `Store` code when the owner normalizes to an empty string or the stored
        /// envelope cannot be read, authenticated or decoded.
        pub async fn open(
            profile_id: &str,
            owner_user_uuid: &str,
        ) -> Result<FscpV2Handle, JsValue> {
            let inner = WebFscpV2Store::open(profile_id, owner_user_uuid)
                .await
                .map_err(|error| js_error(&WebFscpV2FacadeError::Store(error)))?;
            Ok(Self {
                inner: Rc::new(inner),
            })
        }

        /// Seal the current state and write it at the next revision.
        ///
        /// # Errors
        ///
        /// Throws the `Store` code for a realm-local handle, a taken borrow, a state that cannot
        /// be encoded, or a vault/DEK/AEAD failure.
        pub async fn persist(&self) -> Result<(), JsValue> {
            self.inner
                .persist()
                .await
                .map_err(|error| js_error(&WebFscpV2FacadeError::Store(error)))
        }

        /// Whether this handle is durable ([`Self::open`]) rather than realm-local ([`Self::new`]).
        #[must_use]
        pub fn is_durable(&self) -> bool {
            self.inner.is_durable()
        }

        /// Generate (or return) the device material for `spec_json`.
        ///
        /// # Errors
        ///
        /// Throws the `Store`/`Material`/`Malformed` code.
        pub fn ensure_material(&self, spec_json: &str) -> Result<String, JsValue> {
            let spec = parse_request(spec_json, WebV2MaterialSpec::from_json)
                .map_err(|error| js_error(&error))?;
            let state = self
                .inner
                .ensure_material(&spec)
                .map_err(|error| js_error(&error))?;
            to_js_json(&state.to_json()).map_err(|error| js_error(&error))
        }

        /// Return the §3.3 envelope copy of the stored device's active bundle as JSON.
        ///
        /// # Errors
        ///
        /// Throws the `Material`/`MissingDeviceMaterial` code.
        pub fn device_bundle(&self) -> Result<String, JsValue> {
            let bundle = self
                .inner
                .device_bundle()
                .map_err(|error| js_error(&error))?;
            to_js_json(&bundle).map_err(|error| js_error(&error))
        }

        /// Return the §3.2 pending bundle with its full one-time pre-key pool as JSON.
        ///
        /// # Errors
        ///
        /// Throws the `Material`/`MissingDeviceMaterial` code.
        pub fn pending_device_bundle(&self) -> Result<String, JsValue> {
            let bundle = self
                .inner
                .pending_device_bundle()
                .map_err(|error| js_error(&error))?;
            to_js_json(&bundle).map_err(|error| js_error(&error))
        }

        /// Return the §3.2 active bundle with its full one-time pre-key pool as JSON.
        ///
        /// # Errors
        ///
        /// Throws the `Material`/`MissingDeviceMaterial` code.
        pub fn active_device_bundle(&self) -> Result<String, JsValue> {
            let bundle = self
                .inner
                .active_device_bundle()
                .map_err(|error| js_error(&error))?;
            to_js_json(&bundle).map_err(|error| js_error(&error))
        }

        /// Open and atomically apply one §10.4 D2D recovery envelope.
        ///
        /// # Errors
        ///
        /// Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
        pub fn apply_d2d_envelope(&self, request_json: &str) -> Result<String, JsValue> {
            let mut request = parse_request(request_json, WebV2ApplyD2dRequest::from_json)
                .map_err(|error| js_error(&error))?;
            // The local TTL check uses the platform clock, never a caller-supplied timestamp.
            super::stamp_platform_time(&mut request, (js_sys::Date::now() / 1000.0).floor() as i64);
            let applied = self
                .inner
                .apply_d2d_envelope(&request)
                .map_err(|error| js_error(&error))?;
            to_js_json(&applied.to_json()).map_err(|error| js_error(&error))
        }

        /// Sign one canonical per-request device proof for the stored active device material.
        ///
        /// Returns `{ deviceUuid, timestampUnixSeconds, nonceBase64Url,
        /// ed25519SignatureBase64Url, mlDsa65SignatureBase64Url }` as JSON.
        ///
        /// # Errors
        ///
        /// Throws the `MissingDeviceMaterial`/`Material`/`Malformed` code.
        pub fn sign_device_proof(
            &self,
            method: &str,
            path_and_query: &str,
        ) -> Result<String, JsValue> {
            let timestamp = (js_sys::Date::now() / 1000.0).floor() as i64;
            let proof = self
                .inner
                .sign_device_request_proof(method, path_and_query, timestamp)
                .map_err(|error| js_error(&error))?;
            to_js_json(&proof.to_json()).map_err(|error| js_error(&error))
        }

        /// Build and sign one §3.4 device approve v2 record; returns its six-field JSON body.
        ///
        /// # Errors
        ///
        /// Throws the `Approve`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
        pub fn approve_device(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2ApproveDeviceRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let record = self
                .inner
                .approve_device(&request)
                .map_err(|error| js_error(&error))?;
            to_js_json(&record.to_request_json_v2()).map_err(|error| js_error(&error))
        }

        /// Resolve and verify a §10.4 D2D target; returns `{ deviceUuid, deviceKeyId, fingerprintHex }`.
        ///
        /// # Errors
        ///
        /// Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
        pub async fn prepare_d2d_target(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2D2dTargetRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let fingerprint = self
                .inner
                .prepare_d2d_target(&request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&fingerprint.to_json()).map_err(|error| js_error(&error))
        }

        /// Build and sign one §10.4 D2D recovery envelope; returns the public envelope object.
        ///
        /// # Errors
        ///
        /// Throws the `D2d`/`Malformed`/`MissingDeviceMaterial`/`Store` code.
        pub async fn send_d2d_recovery(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2D2dSendRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let envelope = self
                .inner
                .send_d2d_recovery(&request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&envelope).map_err(|error| js_error(&error))
        }

        /// Establish the initiator side and return `{ sessionId, handshake }`.
        ///
        /// # Errors
        ///
        /// Throws the `Store`/`Session`/`Bundle`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
        pub async fn establish_outbound(
            &self,
            bundle_json: &str,
            recipient_one_time_pre_key_id: Option<String>,
        ) -> Result<String, JsValue> {
            let bundle: Value = serde_json::from_str(bundle_json)
                .map_err(|_| js_error(&WebFscpV2FacadeError::Malformed("bundle_json")))?;
            let established = self
                .inner
                .establish_outbound_session(&bundle, recipient_one_time_pre_key_id.as_deref())
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&established).map_err(|error| js_error(&error))
        }

        /// Answer one handshake and return the stored `sessionId`.
        ///
        /// # Errors
        ///
        /// Throws the same codes as [`Self::establish_outbound`].
        pub async fn establish_inbound(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2InboundRequest::from_json)
                .map_err(|error| js_error(&error))?;
            self.inner
                .establish_inbound_session(request)
                .await
                .map_err(|error| js_error(&error))
        }

        /// Build, sign and persist one DM; returns the exact `fscp2:` wire.
        ///
        /// # Errors
        ///
        /// Throws the `Store`/`Send`/`Malformed`/`Crypto`/`MissingDeviceMaterial` code.
        pub async fn send_dm(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2SendRequest::from_json)
                .map_err(|error| js_error(&error))?;
            self.inner
                .send_dm(request)
                .await
                .map_err(|error| js_error(&error))
        }

        /// The plaintext this handle sent as `messageUuid`, as the JSON record or `null`.
        ///
        /// `null` means "this device did not send it": the caller then opens the wire on the
        /// receive path. The read never mutates the store.
        ///
        /// # Errors
        ///
        /// Throws the `Malformed` code for a non-UUID id.
        pub async fn own_plaintext(&self, message_uuid: &str) -> Result<Option<String>, JsValue> {
            let message_uuid = uuid::Uuid::parse_str(message_uuid)
                .map_err(|_| js_error(&WebFscpV2FacadeError::Malformed("messageUuid")))?;
            self.inner
                .own_plaintext(message_uuid)
                .map_err(|error| js_error(&error))
        }

        /// The plaintext this handle sent for `wire`, as the JSON record or `null`.
        ///
        /// The 96-character index prefix is computed here from the exact wire, so the host never
        /// slices the wire itself.
        ///
        /// # Errors
        ///
        /// Throws the same `Malformed` code as [`Self::own_plaintext`].
        pub async fn own_plaintext_for_wire(&self, wire: &str) -> Result<Option<String>, JsValue> {
            let prefix: String = wire
                .chars()
                .take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
                .collect();
            self.inner
                .own_plaintext_by_wire_prefix(&prefix)
                .map_err(|error| js_error(&error))
        }

        /// Gate, verify and decrypt one DM; returns `{ outcome, plaintextJson }`.
        ///
        /// # Errors
        ///
        /// Throws the `Store`/`Receive`/`Malformed`/`MissingDeviceMaterial` code.
        pub async fn receive_dm(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2ReceiveRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let outcome = self
                .inner
                .receive_dm(request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&outcome.to_json()).map_err(|error| js_error(&error))
        }

        /// Gate, verify, check the D54 sender identity and decrypt one DM.
        ///
        /// Returns the closed checked-outcome object
        /// (`outcome`/`plaintextJson`/`identity`/`keyChangeWarning`/`resetVerifiedState`/
        /// `resetSafetyNumber`). A rejected or rebinding sender bundle throws the
        /// `SenderIdentityRebind` code (11).
        ///
        /// # Errors
        ///
        /// Throws the `Store`/`Receive`/`Malformed`/`MissingDeviceMaterial` code, and
        /// `SenderIdentityRebind` for a rejected or rebinding sender bundle.
        pub async fn receive_dm_checked(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2ReceiveRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let outcome = self
                .inner
                .receive_dm_checked(request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&outcome.to_json()).map_err(|error| js_error(&error))
        }

        /// Checked receive that persists nothing, for a chat-list preview.
        ///
        /// Returns the same closed checked-outcome object as [`Self::receive_dm_checked`] but runs
        /// against a discarded store snapshot, so the base engine keeps its replay rows, sessions
        /// and identity anchors. A later real receive of the same wire still reports `firstContact`.
        ///
        /// # Errors
        ///
        /// Throws the same codes as [`Self::receive_dm_checked`], including `SenderIdentityRebind`
        /// (11) for a rejected or rebinding sender bundle.
        pub async fn receive_dm_preview(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2ReceiveRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let outcome = self
                .inner
                .receive_dm_preview(request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&outcome.to_json()).map_err(|error| js_error(&error))
        }

        /// Decide the retry for a persisted send; returns the closed retry-action JSON.
        ///
        /// `outcome` is one of `acked|transportFailure|recipientsIncomplete|messageUuidConflict|
        /// rejected`; `regeneratedMessageUuid` is the fresh id a rebuild would use. The stored
        /// wire is returned only for `retryPersistedWire`.
        ///
        /// # Errors
        ///
        /// Throws the `Store` code when the outbox fails, and `Malformed` for a bad UUID, an
        /// unknown outcome, a missing persisted record or a rebuild that reuses the stored id.
        pub async fn retry_pending_send(
            &self,
            message_uuid: &str,
            outcome: &str,
            regenerated_message_uuid: &str,
        ) -> Result<String, JsValue> {
            let message_uuid = uuid::Uuid::parse_str(message_uuid)
                .map_err(|_| js_error(&WebFscpV2FacadeError::Malformed("messageUuid")))?;
            let outcome = outcome
                .parse::<WebV2SendAttemptOutcome>()
                .map_err(|error| js_error(&error))?;
            let regenerated_message_uuid = uuid::Uuid::parse_str(regenerated_message_uuid)
                .map_err(|_| {
                    js_error(&WebFscpV2FacadeError::Malformed("regeneratedMessageUuid"))
                })?;
            let action = self
                .inner
                .retry_pending_send(message_uuid, outcome, regenerated_message_uuid)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&action.to_json()).map_err(|error| js_error(&error))
        }

        /// Create the first v2 primary epoch for this handle's owner.
        ///
        /// `request_json` is the closed camelCase bootstrap request; the result is the closed
        /// outcome JSON (`{"status":"bootstrapped",...}` or `{"status":"rejected",...}`).
        /// The host transport must be configured first; without the callback the call fails
        /// closed with the `Bootstrap` code instead of reaching the store.
        ///
        /// # Errors
        ///
        /// Throws the `Malformed` code for a bad request and the `Bootstrap` code for a missing
        /// transport, a kernel refusal or a transport failure.
        #[cfg(feature = "bindings")]
        pub async fn bootstrap_epoch(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2BootstrapRequestV2::from_json)
                .map_err(|error| js_error(&error))?;
            let callback = configured_transport().ok_or_else(|| {
                js_error(&WebFscpV2FacadeError::Bootstrap(
                    FscpV2BootstrapError::Transport(TransportError::Protocol),
                ))
            })?;
            let api = WebV2EpochApi::new(Rc::clone(&self.inner), WasmJsTransport::new(callback));
            let mut rng = WebSecureRandom;
            let outcome = bootstrap_epoch_with(&self.inner, &api, &mut rng, &request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&outcome.to_json()).map_err(|error| js_error(&error))
        }

        /// Drop a persisted bootstrap attempt without touching the local history.
        ///
        /// # Errors
        ///
        /// Throws the `Bootstrap` code when the kernel refuses the owner or the vault fails, and
        /// the `Store` code when the durable write fails.
        #[cfg(feature = "bindings")]
        pub async fn bootstrap_discard(&self) -> Result<(), JsValue> {
            discard_pending_bootstrap(&self.inner)
                .await
                .map_err(|error| js_error(&error))
        }

        /// Restore the account key backup with the account password and apply
        /// every recovered epoch/session to the sealed store.
        ///
        /// `request_json` is `{ password, primaryKeyEpochId }`; the result is
        /// `{ primaryKeyEpochId, epochsApplied }`. The host transport must be
        /// configured first; the caller persists the store afterwards.
        ///
        /// # Errors
        ///
        /// Throws `Malformed` for a bad request, `Backup` for a missing,
        /// unreadable or mismatched backup, `MissingDeviceMaterial` when the
        /// store has no material for the primary epoch, and `Store` for a
        /// store failure.
        #[cfg(feature = "bindings")]
        pub async fn restore_key_backup(&self, request_json: &str) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2RestoreBackupRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let callback = configured_transport().ok_or_else(|| {
                js_error(&WebFscpV2FacadeError::Backup(
                    "transport unavailable".to_owned(),
                ))
            })?;
            let api = WebV2BackupApi::new(WasmJsTransport::new(callback));
            let epochs_applied = restore_key_backup_with_api(&self.inner, &api, &request)
                .await
                .map_err(|error| js_error(&error))?;
            to_js_json(&serde_json::json!({
                "primaryKeyEpochId": request.primary_key_epoch_id.to_string(),
                "epochsApplied": epochs_applied,
            }))
            .map_err(|error| js_error(&error))
        }

        /// Re-seal the server key backup under a new passphrase.
        ///
        /// `request_json` is `{ oldPassword, newPassword, updatedAt }`; the
        /// result is `{ backupRevision: number | null }` (`null` when no backup
        /// exists). Calls `/api/messaging/e2e/key-backup` through the installed
        /// transport.
        ///
        /// # Errors
        ///
        /// Throws `Malformed` for a bad request, `Backup` for an unreadable
        /// record/transport refusal and `Store` for a store failure.
        #[cfg(feature = "bindings")]
        pub async fn rotate_key_backup_passphrase(
            &self,
            request_json: &str,
        ) -> Result<String, JsValue> {
            let request = parse_request(request_json, WebV2RotateBackupRequest::from_json)
                .map_err(|error| js_error(&error))?;
            let callback = configured_transport().ok_or_else(|| {
                js_error(&WebFscpV2FacadeError::Backup(
                    "transport unavailable".to_owned(),
                ))
            })?;
            let api = WebV2BackupApi::new(WasmJsTransport::new(callback));
            let backup_revision =
                rotate_key_backup_passphrase_with_api(&self.inner, &api, &request)
                    .await
                    .map_err(|error| js_error(&error))?;
            to_js_json(&serde_json::json!({
                "backupRevision": backup_revision,
            }))
            .map_err(|error| js_error(&error))
        }
    }
}

#[cfg(all(feature = "fcs2", feature = "bindings", target_arch = "wasm32"))]
pub use wasm::FscpV2Handle;

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        FSCP_V2_MAX_ONE_TIME_PREKEYS, MAX_BACKUP_PASSWORD_BYTES, WebFscpV2FacadeError,
        WebFscpV2FacadeErrorCode, WebFscpV2StoreError, WebV2ApplyD2dRequest, WebV2D2dSendRequest,
        WebV2MaterialSpec, WebV2RestoreBackupRequest, WebV2RotateBackupRequest,
        stamp_platform_time, store_error_code,
    };

    fn uuid_string(value: u128) -> String {
        Uuid::from_u128(value).to_string()
    }

    /// The browser artifact exposes exactly these methods; an unlisted export must fail the
    /// review instead of silently widening the Stage 2B allowlist.
    ///
    /// `own_plaintext` and `own_plaintext_for_wire` are the wave 68 local sender read path
    /// (FCS-2 §6.3): the sending device is not a recipient of its own send, so its own plaintext
    /// comes from the sealed store instead of the receive path.
    #[test]
    fn the_v2_wasm_exports_are_the_expected_set() {
        let source = include_str!("fscp_v2_facade.rs");
        let gate =
            "#[cfg(all(feature = \"fcs2\", feature = \"bindings\", target_arch = \"wasm32\"))]";
        assert!(source.contains(gate), "the wasm module must carry its gate");
        let start = source.find("mod wasm {").expect("wasm module");
        let end = source.find("#[cfg(test)]").expect("test module");
        let wasm = &source[start..end];
        let mut actual = Vec::new();
        for prefix in ["pub fn ", "pub async fn "] {
            for (at, _) in wasm.match_indices(prefix) {
                let rest = &wasm[at + prefix.len()..];
                let name_end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .expect("fn name end");
                actual.push(&rest[..name_end]);
            }
        }
        if !cfg!(feature = "bindings") {
            // These exports sit behind `bindings`; the source scan sees them in every profile,
            // but only a bindings build compiles them into the artifact.
            actual.retain(|name| {
                !matches!(
                    *name,
                    "bootstrap_discard"
                        | "bootstrap_epoch"
                        | "restore_key_backup"
                        | "rotate_key_backup_passphrase"
                )
            });
        }
        actual.sort_unstable();
        let mut expected = vec![
            "active_device_bundle",
            "apply_d2d_envelope",
            "approve_device",
            "device_bundle",
            "ensure_material",
            "establish_inbound",
            "establish_outbound",
            "fscp_v2_store_clear",
            "is_durable",
            "new",
            "open",
            "own_plaintext",
            "own_plaintext_for_wire",
            "pending_device_bundle",
            "persist",
            "prepare_d2d_target",
            "receive_dm",
            "receive_dm_checked",
            "receive_dm_preview",
            "retry_pending_send",
            "send_d2d_recovery",
            "send_dm",
            "sign_device_proof",
        ];
        if cfg!(feature = "bindings") {
            expected.push("bootstrap_discard");
            expected.push("bootstrap_epoch");
            expected.push("restore_key_backup");
            expected.push("rotate_key_backup_passphrase");
        }
        expected.sort_unstable();
        assert_eq!(actual, expected);
    }

    /// The numeric codes are frozen across the wasm boundary; new categories extend the table
    /// without renumbering the existing ones.
    #[test]
    fn the_v2_facade_error_codes_are_frozen() {
        use super::WebFscpV2FacadeErrorCode as Code;
        let _ = Code::StoreUnavailable;
        for (code, expected) in [
            (Code::Store, 1),
            (Code::Material, 2),
            (Code::Session, 3),
            (Code::Send, 4),
            (Code::Receive, 5),
            (Code::Bundle, 6),
            (Code::Malformed, 7),
            (Code::Crypto, 8),
            (Code::MissingDeviceMaterial, 9),
            (Code::Bootstrap, 10),
            (Code::SenderIdentityRebind, 11),
            (Code::Approve, 12),
            (Code::Backup, 14),
            (Code::D2d, 13),
            (Code::StoreUnavailable, 15),
        ] {
            assert_eq!(code as u32, expected);
        }
    }

    #[test]
    fn a_transient_store_failure_has_its_own_code() {
        assert!(matches!(
            store_error_code(&WebFscpV2StoreError::Persistence(Box::new(std::fmt::Error))),
            WebFscpV2FacadeErrorCode::StoreUnavailable
        ));
        assert_eq!(
            WebFscpV2FacadeError::Store(WebFscpV2StoreError::Persistence(Box::new(
                std::fmt::Error
            )))
            .code(),
            WebFscpV2FacadeErrorCode::StoreUnavailable
        );
        for error in [
            WebFscpV2StoreError::EmptyOwner,
            WebFscpV2StoreError::ForeignOwner,
            WebFscpV2StoreError::Unreadable,
            WebFscpV2StoreError::Corrupt,
            WebFscpV2StoreError::UnsupportedVersion { found: 99 },
        ] {
            assert!(matches!(
                store_error_code(&error),
                WebFscpV2FacadeErrorCode::Store
            ));
        }
    }

    #[test]
    fn the_material_spec_refuses_a_pre_key_pool_above_the_protocol_cap() {
        let ids_at_cap: Vec<String> = (0..FSCP_V2_MAX_ONE_TIME_PREKEYS)
            .map(|index| uuid_string(0x1000 + index as u128))
            .collect();
        let spec = |ids: &[String]| {
            json!({
                "ownerUserUuid": uuid_string(1),
                "deviceUuid": uuid_string(2),
                "keyEpochId": uuid_string(3),
                "signedPreKeyId": uuid_string(4),
                "oneTimePreKeyIds": ids,
            })
        };
        let parsed = WebV2MaterialSpec::from_json(&spec(&ids_at_cap)).expect("pool at the cap");
        assert_eq!(
            parsed.one_time_pre_key_ids.len(),
            FSCP_V2_MAX_ONE_TIME_PREKEYS
        );

        let mut ids_over_cap = ids_at_cap;
        ids_over_cap.push(uuid_string(0x1000 + FSCP_V2_MAX_ONE_TIME_PREKEYS as u128));
        assert_eq!(ids_over_cap.len(), FSCP_V2_MAX_ONE_TIME_PREKEYS + 1);
        assert!(matches!(
            WebV2MaterialSpec::from_json(&spec(&ids_over_cap)),
            Err(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))
        ));
    }

    #[test]
    fn backup_password_fields_are_capped_at_the_boundary() {
        let at_cap = "p".repeat(MAX_BACKUP_PASSWORD_BYTES);
        let over_cap = "p".repeat(MAX_BACKUP_PASSWORD_BYTES + 1);
        let epoch = uuid_string(0x42);

        let restore = |password: &str| {
            json!({
                "password": password,
                "primaryKeyEpochId": epoch.as_str(),
            })
        };
        assert!(WebV2RestoreBackupRequest::from_json(&restore(&at_cap)).is_ok());
        assert!(matches!(
            WebV2RestoreBackupRequest::from_json(&restore(&over_cap)),
            Err(WebFscpV2FacadeError::Malformed("password"))
        ));

        let rotate = |old_password: &str, new_password: &str| {
            json!({
                "oldPassword": old_password,
                "newPassword": new_password,
                "updatedAt": "2026-01-01T00:00:00Z",
            })
        };
        assert!(WebV2RotateBackupRequest::from_json(&rotate(&at_cap, &at_cap)).is_ok());
        for (old_password, new_password) in [
            (over_cap.as_str(), at_cap.as_str()),
            (at_cap.as_str(), over_cap.as_str()),
        ] {
            assert!(matches!(
                WebV2RotateBackupRequest::from_json(&rotate(old_password, new_password)),
                Err(WebFscpV2FacadeError::Malformed("passphrase"))
            ));
        }
    }

    #[test]
    fn request_secret_fields_are_wiped_in_place() {
        let epoch = uuid_string(0x42);
        let mut restore = WebV2RestoreBackupRequest::from_json(&json!({
            "password": "account password",
            "primaryKeyEpochId": epoch,
        }))
        .expect("restore request");
        restore.wipe_secrets();
        assert!(restore.password.is_empty());

        let mut rotate = WebV2RotateBackupRequest::from_json(&json!({
            "oldPassword": "old passphrase",
            "newPassword": "new passphrase",
            "updatedAt": "2026-01-01T00:00:00Z",
        }))
        .expect("rotate request");
        rotate.wipe_secrets();
        assert!(rotate.old_password.is_empty());
        assert!(rotate.new_password.is_empty());

        let mut d2d = WebV2D2dSendRequest::from_json(&json!({
            "userUuid": uuid_string(0x50),
            "keyEpochId": uuid_string(0x51),
            "targetDeviceUuid": uuid_string(0x52),
            "targetDeviceKeyId": uuid_string(0x53),
            "targetBundle": {},
            "targetStatus": "active",
            "approveRecord": null,
            "approverBundle": null,
            "approverStatus": null,
            "recoveryRequestId": uuid_string(0x54),
            "confirmationHex": "00",
            "trustedDeviceApprovalToken": "approval-token",
        }))
        .expect("d2d send request");
        assert_eq!(
            d2d.trusted_device_approval_token.as_deref(),
            Some("approval-token")
        );
        d2d.wipe_secrets();
        assert!(
            d2d.trusted_device_approval_token
                .as_deref()
                .is_none_or(str::is_empty)
        );
    }

    #[test]
    fn apply_d2d_envelope_overrides_the_caller_supplied_clock() {
        let forged = json!({
            "recoveryRequestId": uuid_string(0x10),
            "sourceDeviceUuid": uuid_string(0x11),
            "expiresAtUnixSeconds": 1_800_000_000_i64,
            "nowUnixSeconds": 1_i64,
            "envelope": {},
            "sourceBundle": {},
        });
        let mut request =
            WebV2ApplyD2dRequest::from_json(&forged).expect("well-formed forged request");
        assert_eq!(request.now_unix_seconds, 1);

        let platform_now_unix_seconds = 1_750_000_000_i64;
        stamp_platform_time(&mut request, platform_now_unix_seconds);
        assert_eq!(request.now_unix_seconds, platform_now_unix_seconds);
    }
}
