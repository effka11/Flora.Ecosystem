//! FSCP-FRANK client crypto — complaint disclosure, report-key wrap and the
//! jury view (`products/fscp/ts/src/franking.ts`,
//! `products/fscp/ts/src/franking_disclosure.ts`).
//!
//! The kernel half — `commitInput`, `frankTag` and the receipt verdict — lives
//! in [`fscp_core::franking`] and is re-exported here; this module only adds the
//! opaque disclosure and its capability wraps:
//!
//! - disclosure seal: `nonce ‖ XChaCha20-Poly1305(reportContentKey, tuple,
//!   aad = "flora.fscp.franking-disclosure.v1")`; the server sees opaque bytes;
//! - report-key wrap v1 (`persistedMessageUuid` scope) and v2 (`bundleUuid`
//!   scope): the same RKE as message keys, packed as `ephemeral ‖ salt ‖ nonce ‖
//!   ciphertext`;
//! - canonical disclosure/bundle JSON with a strict decoder that mirrors the
//!   TypeScript field, UUID and base64url checks.
//!
//! Deterministic outputs are byte-identical to the checked-in goldens
//! (`franking-v1.json`, `fscp-franking-wire-v1_1.json`,
//! `fscp-franking-disclosure-bundle-v2.json`). A tuple whose key or tag is not
//! 32 bytes cannot be represented by [`FrankingKey`]/[`FrankTag`]; the reviewer
//! maps that case to the same verdict instead of materialising a malformed
//! tuple.

use serde_json::{Map, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

use fscp_core::FrankComplaintV1;
pub use fscp_core::{
    FSCP_FRANK_RECEIPT_SIGNATURE_BYTES, FSCP_FRANK_TAG_BYTES, FSCP_FRANKING_CONTEXT_V1,
    FSCP_FRANKING_KEY_BYTES, FSCP_FRANKING_RECEIPT_CONTEXT_V1, FrankCommitContextV1,
    FrankVerificationV1, frank_commit_input_v1, frank_tag_v1,
};

use crate::aad::javascript_trim;
use crate::aead::{AeadKey, AeadNonce, XCHACHA20_POLY1305_TAG_BYTES, decrypt, encrypt};
use crate::base64url;
use crate::ed25519::{Ed25519PublicKey, Ed25519Signature};
use crate::error::CryptoError;
use crate::random::{SecureRandom, random_bytes};
use crate::rke::{RkeError, fixed_bytes, unwrap_message_key, wrap_message_key};
use crate::x25519::{X25519PublicKey, X25519SecretKey};

/// AAD of the opaque `disclosureCiphertext` (franking.md §4.7).
pub const FSCP_FRANKING_DISCLOSURE_AAD_V1: &str = "flora.fscp.franking-disclosure.v1";
/// Wrap AAD domain for the single-message report (`persistedMessageUuid` scope).
pub const FSCP_FRANKING_WRAP_CONTEXT_V1: &str = "flora.fscp.franking-wrap.v1";
/// Wrap AAD domain for the bundle report (`bundleUuid` scope).
pub const FSCP_FRANKING_WRAP_CONTEXT_V2: &str = "flora.fscp.franking-wrap.v2";
/// Disclosure nonce length (`crypto_aead_xchacha20poly1305_ietf_NPUBBYTES`).
pub const FSCP_FRANKING_DISCLOSURE_NONCE_BYTES: usize = 24;
/// `reportContentKey` — 32 random bytes per report.
pub const FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES: usize = 32;
/// Ephemeral X25519 secret/public inside a packed wrap.
pub const FSCP_FRANKING_WRAP_EPHEMERAL_BYTES: usize = 32;
/// HKDF salt inside a packed wrap.
pub const FSCP_FRANKING_WRAP_SALT_BYTES: usize = 32;
/// AEAD nonce inside a packed wrap.
pub const FSCP_FRANKING_WRAP_NONCE_BYTES: usize = 24;
/// Cap on one complaint bundle (`FSCP_FRANKING_BUNDLE_MAX_MESSAGES`).
pub const FSCP_FRANKING_BUNDLE_MAX_MESSAGES: usize = 20;
/// Cap on one decoded packed report-key wrap (matches the server `wrappedKey` limit).
pub const FSCP_FRANKING_WRAP_MAX_BYTES: usize = 8_192;
/// Cap on one decoded sealed disclosure (`nonce ‖ ciphertext`), matching the server
/// `disclosureCiphertext` limit.
pub const FSCP_FRANKING_DISCLOSURE_MAX_BYTES: usize = 262_144;
/// Longest canonical unpadded base64url string that decodes to at most `bytes` bytes.
#[must_use]
pub const fn fscp_franking_base64url_max_chars(bytes: usize) -> usize {
    (bytes / 3) * 4
        + match bytes % 3 {
            0 => 0,
            1 => 2,
            _ => 3,
        }
}
/// Longest accepted `wrappedKey` string (base64url form of [`FSCP_FRANKING_WRAP_MAX_BYTES`]).
pub const FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS: usize =
    fscp_franking_base64url_max_chars(FSCP_FRANKING_WRAP_MAX_BYTES);
/// Longest accepted `disclosureCiphertext` string (base64url form of
/// [`FSCP_FRANKING_DISCLOSURE_MAX_BYTES`]).
pub const FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS: usize =
    fscp_franking_base64url_max_chars(FSCP_FRANKING_DISCLOSURE_MAX_BYTES);
/// Cap on the plaintext a sealed disclosure carries: the seal adds the nonce and the AEAD tag
/// around it.
pub const FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES: usize = FSCP_FRANKING_DISCLOSURE_MAX_BYTES
    - FSCP_FRANKING_DISCLOSURE_NONCE_BYTES
    - XCHACHA20_POLY1305_TAG_BYTES;
/// Disclosure record version.
pub const FSCP_FRANKING_DISCLOSURE_VERSION_V1: u8 = 1;
/// Complaint bundle version.
pub const FSCP_FRANKING_BUNDLE_VERSION_V2: u8 = 2;

/// `ephemeral ‖ salt ‖ nonce` prefix of a packed report-key wrap.
const FRANKING_WRAP_HEADER_BYTES: usize = FSCP_FRANKING_WRAP_EPHEMERAL_BYTES
    + FSCP_FRANKING_WRAP_SALT_BYTES
    + FSCP_FRANKING_WRAP_NONCE_BYTES;

const DISCLOSURE_KEYS: [&str; 12] = [
    "v",
    "plaintextUtf8Base64Url",
    "frankingKeyBase64Url",
    "frankTagBase64Url",
    "serverFrankReceipt",
    "messageUuid",
    "persistedMessageUuid",
    "conversationUuid",
    "senderUserUuid",
    "senderDeviceUuid",
    "receiverUserUuid",
    "createdAt",
];

const RECEIPT_KEYS: [&str; 3] = [
    "signatureBase64Url",
    "serverFrankingKeyId",
    "serverReceivedAt",
];

const BUNDLE_KEYS: [&str; 3] = ["v", "bundleUuid", "messages"];

/// Failure of a franking disclosure/wrap operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrankingError {
    /// A primitive refused the input (base64url, lengths, AEAD tag, RNG).
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// A packed/opaque blob is shorter than its fixed header.
    #[error("franking: {field} is too short: {actual} bytes, minimum {minimum}")]
    TooShort {
        /// Logical field name.
        field: &'static str,
        /// Smallest accepted length in bytes.
        minimum: usize,
        /// Observed length in bytes.
        actual: usize,
    },
    /// A packed/opaque blob is longer than its size cap.
    #[error("franking: {field} is too long: {actual} bytes, maximum {maximum}")]
    TooLong {
        /// Logical field name.
        field: &'static str,
        /// Largest accepted length in bytes.
        maximum: usize,
        /// Observed length in bytes.
        actual: usize,
    },
    /// The disclosure record does not match the v1 schema.
    #[error("franking disclosure v1: {0}")]
    Disclosure(String),
    /// The complaint bundle does not match the v2 schema.
    #[error("franking complaint bundle v2: {0}")]
    Bundle(String),
    /// The RKE layer refused to wrap/unwrap the report key.
    #[error(transparent)]
    Rke(RkeError),
}

impl From<RkeError> for FrankingError {
    fn from(error: RkeError) -> Self {
        match error {
            RkeError::Crypto(error) => Self::Crypto(error),
            other => Self::Rke(other),
        }
    }
}

/// `frankingKey` — 32 secret bytes, zeroized on drop and redacted in `Debug`.
#[derive(Clone)]
pub struct FrankingKey(Zeroizing<[u8; FSCP_FRANKING_KEY_BYTES]>);

impl FrankingKey {
    /// Wrap existing key bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; FSCP_FRANKING_KEY_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Wrap existing key bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        Ok(Self::from_bytes(fixed_bytes::<FSCP_FRANKING_KEY_BYTES>(
            bytes,
            "franking key",
        )?))
    }

    /// Raw key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; FSCP_FRANKING_KEY_BYTES] {
        &self.0
    }

    /// `frankTag = HMAC-SHA-256(frankingKey, commitInput)`.
    #[must_use]
    pub fn commit_tag(&self, commit_input_utf8: &str) -> FrankTag {
        FrankTag::from_bytes(frank_tag_v1(self.as_bytes(), commit_input_utf8))
    }
}

impl core::fmt::Debug for FrankingKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("FrankingKey(<redacted>)")
    }
}

/// `frankTag` — public 32-byte HMAC.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FrankTag([u8; FSCP_FRANK_TAG_BYTES]);

impl FrankTag {
    /// Wrap existing tag bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; FSCP_FRANK_TAG_BYTES]) -> Self {
        Self(bytes)
    }

    /// Wrap existing tag bytes, rejecting every other length.
    ///
    /// # Errors
    ///
    /// [`CryptoError::Length`] unless `bytes` is exactly 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        Ok(Self::from_bytes(fixed_bytes::<FSCP_FRANK_TAG_BYTES>(
            bytes,
            "frank tag",
        )?))
    }

    /// Raw tag bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; FSCP_FRANK_TAG_BYTES] {
        &self.0
    }
}

impl core::fmt::Debug for FrankTag {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "FrankTag({})", base64url::encode(&self.0))
    }
}

/// `serverFrankReceipt` as it travels in a disclosure (§4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFrankReceiptV1 {
    /// Ed25519 signature over `receiptPayload`, base64url.
    pub signature_base64_url: String,
    /// Rotating server franking key id.
    pub server_franking_key_id: String,
    /// RFC3339 UTC with milliseconds.
    pub server_received_at: String,
}

/// Tuple the jury verifies (§4.4).
#[derive(Debug, Clone)]
pub struct FrankComplaintTupleV1 {
    /// Exactly the bytes that were encrypted into the body (including `pad`).
    pub plaintext_utf8: Vec<u8>,
    /// Per-message key revealed by the complainant.
    pub franking_key: FrankingKey,
    /// Tag from the envelope.
    pub frank_tag: FrankTag,
    /// Blind server receipt.
    pub receipt: ServerFrankReceiptV1,
    /// Metadata that binds the tuple to one message.
    pub commit: FrankCommitContextV1,
}

/// Full jury verification of an already materialised tuple.
///
/// Delegates to [`fscp_core::verify_franked_message_v1`] so the crate has one
/// implementation of the §4.4 order.
#[must_use]
pub fn verify_franked_complaint_v1(
    tuple: &FrankComplaintTupleV1,
    receipt_signature: &Ed25519Signature,
    server_franking_public_key: &Ed25519PublicKey,
) -> FrankVerificationV1 {
    fscp_core::verify_franked_message_v1(
        &FrankComplaintV1 {
            commit: &tuple.commit,
            plaintext_utf8: &tuple.plaintext_utf8,
            franking_key: tuple.franking_key.as_bytes(),
            frank_tag: tuple.frank_tag.as_bytes(),
            receipt_signature: receipt_signature.as_bytes(),
            server_received_at: &tuple.receipt.server_received_at,
        },
        server_franking_public_key.as_bytes(),
    )
}

/// Complaint tuple before its plaintext is base64url-encoded for the record.
#[derive(Debug, Clone)]
pub struct FrankingComplaintDisclosureInputV1 {
    pub plaintext_utf8: Vec<u8>,
    pub franking_key_base64_url: Option<String>,
    pub frank_tag_base64_url: Option<String>,
    pub server_frank_receipt: Option<ServerFrankReceiptV1>,
    pub message_uuid: String,
    pub persisted_message_uuid: String,
    pub conversation_uuid: String,
    pub sender_user_uuid: String,
    pub sender_device_uuid: String,
    pub receiver_user_uuid: String,
    pub created_at: String,
}

/// Canonical v1 disclosure record (the JSON that gets sealed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrankingComplaintDisclosureV1 {
    pub v: u8,
    pub plaintext_utf8_base64_url: String,
    pub franking_key_base64_url: Option<String>,
    pub frank_tag_base64_url: Option<String>,
    pub server_frank_receipt: Option<ServerFrankReceiptV1>,
    pub message_uuid: String,
    pub persisted_message_uuid: String,
    pub conversation_uuid: String,
    pub sender_user_uuid: String,
    pub sender_device_uuid: String,
    pub receiver_user_uuid: String,
    pub created_at: String,
}

/// Complaint bundle input (N independent v1 records).
#[derive(Debug, Clone)]
pub struct FrankingComplaintBundleInputV2 {
    pub bundle_uuid: String,
    pub messages: Vec<FrankingComplaintDisclosureInputV1>,
}

/// Canonical v2 complaint bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrankingComplaintBundleV2 {
    pub v: u8,
    pub bundle_uuid: String,
    pub messages: Vec<FrankingComplaintDisclosureV1>,
}

/// Result of sealing one disclosure.
#[derive(Debug)]
pub struct FrankingDisclosureSealV1 {
    /// Key the disclosure was sealed with.
    pub report_content_key: AeadKey,
    /// `nonce ‖ ciphertext ‖ tag`.
    pub sealed: Vec<u8>,
}

/// One sealed single-message report.
#[derive(Debug)]
pub struct FrankingSealedReportV1 {
    pub report_content_key: AeadKey,
    pub disclosure_ciphertext: String,
}

/// One sealed bundle report.
#[derive(Debug)]
pub struct FrankingSealedReportV2 {
    pub bundle_uuid: String,
    pub report_content_key: AeadKey,
    pub disclosure_ciphertext: String,
}

/// Wrap target: one reviewer device agreement key.
#[derive(Debug, Clone, Copy)]
pub struct FrankingWrapTarget<'a> {
    pub user_uuid: &'a str,
    pub device_uuid: &'a str,
    pub agreement_public_key: X25519PublicKey,
}

/// One capability row `{userUuid, deviceUuid, wrappedKey}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrankingWrappedKey {
    pub user_uuid: String,
    pub device_uuid: String,
    pub wrapped_key: String,
}

/// AAD fields of a v1 report-key wrap.
#[derive(Debug, Clone, Copy)]
pub struct FrankingWrapAadParamsV1<'a> {
    pub persisted_message_uuid: &'a str,
    pub user_uuid: &'a str,
    pub device_uuid: &'a str,
}

/// AAD fields of a v2 report-key wrap.
#[derive(Debug, Clone, Copy)]
pub struct FrankingWrapAadParamsV2<'a> {
    pub bundle_uuid: &'a str,
    pub user_uuid: &'a str,
    pub device_uuid: &'a str,
}

/// Assembled v1 report: ciphertext plus one wrap per target.
#[derive(Debug)]
pub struct FrankingReportV1 {
    pub disclosure_ciphertext: String,
    pub wraps: Vec<FrankingWrappedKey>,
}

/// Assembled v2 report: bundle ciphertext plus one wrap per target.
#[derive(Debug)]
pub struct FrankingReportV2 {
    pub bundle_uuid: String,
    pub disclosure_ciphertext: String,
    pub wraps: Vec<FrankingWrappedKey>,
}

/// Missing tuple member that makes a complaint unverifiable (§4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrankingComplaintMissingFieldV1 {
    FrankingKeyBase64Url,
    FrankTagBase64Url,
    ServerFrankReceipt,
}

/// Reviewer verdict: the jury result or the policy-level `unverifiable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrankingComplaintVerdictV1 {
    Verified {
        commit_input_utf8: String,
        receipt_payload_utf8: String,
    },
    CommitMismatch,
    ReceiptSignatureInvalid,
    Unverifiable {
        missing: Vec<FrankingComplaintMissingFieldV1>,
    },
}

impl From<FrankVerificationV1> for FrankingComplaintVerdictV1 {
    fn from(verdict: FrankVerificationV1) -> Self {
        match verdict {
            FrankVerificationV1::Verified {
                commit_input_utf8,
                receipt_payload_utf8,
            } => Self::Verified {
                commit_input_utf8,
                receipt_payload_utf8,
            },
            FrankVerificationV1::CommitMismatch => Self::CommitMismatch,
            FrankVerificationV1::ReceiptSignatureInvalid => Self::ReceiptSignatureInvalid,
        }
    }
}

/// One reviewed complaint.
#[derive(Debug, Clone)]
pub struct FrankingComplaintReviewV1 {
    pub disclosure: FrankingComplaintDisclosureV1,
    /// `None` when the complaint is unverifiable or carries unusable bytes.
    pub tuple: Option<FrankComplaintTupleV1>,
    pub verification: FrankingComplaintVerdictV1,
}

/// A reviewed bundle: every element gets its own verdict.
#[derive(Debug, Clone)]
pub struct FrankingComplaintBundleReviewV2 {
    pub bundle: FrankingComplaintBundleV2,
    pub messages: Vec<FrankingComplaintReviewV1>,
}

/// Seal a complaint tuple on a fresh `reportContentKey` and nonce.
///
/// The server sees only attached opaque bytes; format: `nonce ‖ ciphertext`.
///
/// # Errors
///
/// [`FrankingError::TooLong`] when the plaintext exceeds
/// [`FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES`], and [`FrankingError::Crypto`] when the
/// host entropy source fails or the AEAD rejects the plaintext size.
pub fn seal_franking_disclosure_v1<R>(
    random: &mut R,
    plaintext: &[u8],
) -> Result<FrankingDisclosureSealV1, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    if plaintext.len() > FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES {
        return Err(FrankingError::TooLong {
            field: "franking disclosure plaintext",
            maximum: FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
            actual: plaintext.len(),
        });
    }
    let report_content_key = AeadKey::from_bytes(random_bytes::<
        FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES,
        R,
    >(random)?);
    let nonce = AeadNonce::from_bytes(random_bytes::<FSCP_FRANKING_DISCLOSURE_NONCE_BYTES, R>(
        random,
    )?);
    let ciphertext = encrypt(
        &report_content_key,
        &nonce,
        Some(FSCP_FRANKING_DISCLOSURE_AAD_V1.as_bytes()),
        plaintext,
    )?;
    let mut sealed = Vec::with_capacity(nonce.as_bytes().len() + ciphertext.len());
    sealed.extend_from_slice(nonce.as_bytes());
    sealed.extend_from_slice(&ciphertext);
    Ok(FrankingDisclosureSealV1 {
        report_content_key,
        sealed,
    })
}

/// Open a sealed disclosure with the report key from a wrap.
///
/// # Errors
///
/// [`FrankingError::TooLong`] when `sealed` exceeds [`FSCP_FRANKING_DISCLOSURE_MAX_BYTES`],
/// [`FrankingError::TooShort`] when `sealed` has no room for ciphertext, and
/// [`FrankingError::Crypto`] with [`CryptoError::AeadAuthentication`] for a
/// wrong key or a tampered/corrupted blob.
pub fn open_franking_disclosure_v1(
    sealed: &[u8],
    report_content_key: &AeadKey,
) -> Result<Zeroizing<Vec<u8>>, FrankingError> {
    if sealed.len() > FSCP_FRANKING_DISCLOSURE_MAX_BYTES {
        return Err(FrankingError::TooLong {
            field: "franking disclosure",
            maximum: FSCP_FRANKING_DISCLOSURE_MAX_BYTES,
            actual: sealed.len(),
        });
    }
    if sealed.len() <= FSCP_FRANKING_DISCLOSURE_NONCE_BYTES {
        return Err(FrankingError::TooShort {
            field: "franking disclosure",
            minimum: FSCP_FRANKING_DISCLOSURE_NONCE_BYTES + 1,
            actual: sealed.len(),
        });
    }
    let (nonce, ciphertext) = sealed.split_at(FSCP_FRANKING_DISCLOSURE_NONCE_BYTES);
    decrypt(
        report_content_key,
        &AeadNonce::from_slice(nonce)?,
        Some(FSCP_FRANKING_DISCLOSURE_AAD_V1.as_bytes()),
        ciphertext,
    )
    .map_err(FrankingError::from)
}

/// Canonical UTF-8 bytes of a v1 disclosure record.
#[must_use]
pub fn encode_franking_complaint_disclosure_v1(
    input: &FrankingComplaintDisclosureInputV1,
) -> Vec<u8> {
    crate::canonical_json(&disclosure_value(input)).into_bytes()
}

/// Parse a v1 disclosure record with the strict TypeScript rules: exact fields,
/// version first, UUIDs in 8-4-4-4-12 form, unpadded base64url.
///
/// # Errors
///
/// [`FrankingError::Disclosure`] for any schema deviation: bytes over
/// [`FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES`], non-JSON bytes,
/// non-object root, wrong/missing version, extra or missing field, a non-UUID
/// id, or a value outside unpadded base64url.
pub fn decode_franking_complaint_disclosure_v1(
    bytes: &[u8],
) -> Result<FrankingComplaintDisclosureV1, FrankingError> {
    let scope = DecodeScope::Disclosure;
    if bytes.len() > FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES {
        return Err(scope.error(format!(
            "bytes exceed the {} byte cap; got {}",
            FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
            bytes.len()
        )));
    }
    let parsed: Value = serde_json::from_slice(bytes).map_err(|_| {
        scope.error("bytes do not parse as JSON (truncated or corrupted disclosure)")
    })?;
    let Value::Object(object) = parsed else {
        return Err(scope.error("expected a JSON object"));
    };
    match object.get("v") {
        None => {
            return Err(scope.error("missing version field `v`; only v=1 is supported"));
        }
        Some(Value::Number(number))
            if number.as_u64() == Some(u64::from(FSCP_FRANKING_DISCLOSURE_VERSION_V1)) => {}
        Some(other) => {
            return Err(scope.error(format!("version v={other} is not supported; expected v=1")));
        }
    }
    assert_exact_keys(&object, &DISCLOSURE_KEYS, "", scope)?;
    disclosure_from_object(&object, "", scope)
}

/// Canonical UTF-8 bytes of a v2 complaint bundle.
///
/// # Errors
///
/// [`FrankingError::Bundle`] when `bundle_uuid` is not a UUID or the message
/// count is outside `1..=20`.
pub fn encode_franking_complaint_bundle_v2(
    input: &FrankingComplaintBundleInputV2,
) -> Result<Vec<u8>, FrankingError> {
    let scope = DecodeScope::Bundle;
    if !is_uuid_8_4_4_4_12(&input.bundle_uuid) {
        return Err(scope.error("bundleUuid: expected a UUID in 8-4-4-4-12 form"));
    }
    assert_bundle_message_count(input.messages.len(), scope)?;
    let mut object = Map::new();
    object.insert(
        String::from("v"),
        Value::from(FSCP_FRANKING_BUNDLE_VERSION_V2),
    );
    object.insert(
        String::from("bundleUuid"),
        Value::from(input.bundle_uuid.clone()),
    );
    object.insert(
        String::from("messages"),
        Value::Array(input.messages.iter().map(disclosure_value).collect()),
    );
    Ok(crate::canonical_json(&Value::Object(object)).into_bytes())
}

/// Parse a v2 complaint bundle with the strict TypeScript rules.
///
/// # Errors
///
/// [`FrankingError::Bundle`] for any schema deviation.
pub fn decode_franking_complaint_bundle_v2(
    bytes: &[u8],
) -> Result<FrankingComplaintBundleV2, FrankingError> {
    let scope = DecodeScope::Bundle;
    if bytes.len() > FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES {
        return Err(scope.error(format!(
            "bytes exceed the {} byte cap; got {}",
            FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
            bytes.len()
        )));
    }
    let parsed: Value = serde_json::from_slice(bytes)
        .map_err(|_| scope.error("bytes do not parse as JSON (truncated or corrupted bundle)"))?;
    let Value::Object(object) = parsed else {
        return Err(scope.error("expected a JSON object"));
    };
    match object.get("v") {
        Some(Value::Number(number))
            if number.as_u64() == Some(u64::from(FSCP_FRANKING_BUNDLE_VERSION_V2)) => {}
        Some(other) => {
            return Err(scope.error(format!("version v={other} is not supported; expected v=2")));
        }
        None => {
            return Err(scope.error("missing version field `v`; only v=2 is supported"));
        }
    }
    assert_exact_keys(&object, &BUNDLE_KEYS, "", scope)?;
    let Some(Value::Array(messages)) = object.get("messages") else {
        return Err(scope.error("messages: expected an array"));
    };
    assert_bundle_message_count(messages.len(), scope)?;
    Ok(FrankingComplaintBundleV2 {
        v: FSCP_FRANKING_BUNDLE_VERSION_V2,
        bundle_uuid: read_uuid(&object, "bundleUuid", "bundle", scope)?,
        messages: messages
            .iter()
            .enumerate()
            .map(|(index, message)| read_bundle_message(message, index, scope))
            .collect::<Result<Vec<_>, _>>()?,
    })
}

/// Seal the canonical disclosure record (v1) on a fresh report key.
///
/// # Errors
///
/// [`FrankingError::Crypto`] from the entropy source or the AEAD.
pub fn seal_franking_complaint_disclosure_v1<R>(
    random: &mut R,
    input: &FrankingComplaintDisclosureInputV1,
) -> Result<FrankingSealedReportV1, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let sealed =
        seal_franking_disclosure_v1(random, &encode_franking_complaint_disclosure_v1(input))?;
    Ok(FrankingSealedReportV1 {
        report_content_key: sealed.report_content_key,
        disclosure_ciphertext: base64url::encode(&sealed.sealed),
    })
}

/// Seal the canonical bundle (v2) on a fresh report key.
///
/// # Errors
///
/// [`FrankingError::Bundle`] for an invalid bundle, and
/// [`FrankingError::Crypto`] from the entropy source or the AEAD.
pub fn seal_franking_complaint_bundle_v2<R>(
    random: &mut R,
    input: &FrankingComplaintBundleInputV2,
) -> Result<FrankingSealedReportV2, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let plaintext = encode_franking_complaint_bundle_v2(input)?;
    let sealed = seal_franking_disclosure_v1(random, &plaintext)?;
    Ok(FrankingSealedReportV2 {
        bundle_uuid: input.bundle_uuid.clone(),
        report_content_key: sealed.report_content_key,
        disclosure_ciphertext: base64url::encode(&sealed.sealed),
    })
}

/// `flora.fscp.franking-wrap.v1 | persistedMessageUuid | userUuid | deviceUuid`.
#[must_use]
pub fn franking_wrap_aad_v1(params: &FrankingWrapAadParamsV1<'_>) -> String {
    [
        String::from(FSCP_FRANKING_WRAP_CONTEXT_V1),
        params.persisted_message_uuid.to_lowercase(),
        params.user_uuid.to_lowercase(),
        params.device_uuid.to_lowercase(),
    ]
    .join(" | ")
}

/// `flora.fscp.franking-wrap.v2 | bundleUuid | userUuid | deviceUuid`.
#[must_use]
pub fn franking_wrap_aad_v2(params: &FrankingWrapAadParamsV2<'_>) -> String {
    [
        String::from(FSCP_FRANKING_WRAP_CONTEXT_V2),
        params.bundle_uuid.to_lowercase(),
        params.user_uuid.to_lowercase(),
        params.device_uuid.to_lowercase(),
    ]
    .join(" | ")
}

/// Wrap `report_content_key` for one reviewer device (v1 scope).
///
/// Draws the salt, the ephemeral secret and the AEAD nonce from `random` in the
/// TS order, so a deterministic source reproduces the checked-in vector.
///
/// # Errors
///
/// [`FrankingError::Crypto`] for a failing entropy source, a low-order target
/// point or an AEAD failure.
pub fn wrap_report_content_key_v1<R>(
    random: &mut R,
    report_content_key: &AeadKey,
    persisted_message_uuid: &str,
    target: &FrankingWrapTarget<'_>,
) -> Result<FrankingWrappedKey, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let salt = random_bytes::<FSCP_FRANKING_WRAP_SALT_BYTES, R>(random)?;
    let ephemeral_secret = X25519SecretKey::from_bytes(random_bytes::<
        FSCP_FRANKING_WRAP_EPHEMERAL_BYTES,
        R,
    >(random)?);
    let aad = franking_wrap_aad_v1(&FrankingWrapAadParamsV1 {
        persisted_message_uuid,
        user_uuid: target.user_uuid,
        device_uuid: target.device_uuid,
    });
    let wrapped = wrap_message_key(
        random,
        &ephemeral_secret,
        &target.agreement_public_key,
        &salt,
        &aad,
        report_content_key,
    )?;
    Ok(pack_wrapped_key(&wrapped, &salt, target))
}

/// Recover the report key from a v1 wrap addressed to this device.
///
/// # Errors
///
/// [`FrankingError::TooLong`] for a wrap over [`FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS`],
/// [`FrankingError::TooShort`] for a truncated packed blob and
/// [`FrankingError::Crypto`] for malformed base64url/lengths, a low-order
/// ephemeral point or a failed AEAD tag (wrong device, scope or metadata).
pub fn unwrap_report_content_key_v1(
    wrapped_key: &str,
    persisted_message_uuid: &str,
    user_uuid: &str,
    device_uuid: &str,
    agreement_private_key: &X25519SecretKey,
) -> Result<AeadKey, FrankingError> {
    let aad = franking_wrap_aad_v1(&FrankingWrapAadParamsV1 {
        persisted_message_uuid,
        user_uuid,
        device_uuid,
    });
    unwrap_packed_report_content_key(wrapped_key, &aad, agreement_private_key)
}

/// Wrap `report_content_key` for one reviewer device (v2 bundle scope).
///
/// # Errors
///
/// [`FrankingError::Crypto`] for a failing entropy source, a low-order target
/// point or an AEAD failure.
pub fn wrap_report_content_key_v2<R>(
    random: &mut R,
    report_content_key: &AeadKey,
    bundle_uuid: &str,
    target: &FrankingWrapTarget<'_>,
) -> Result<FrankingWrappedKey, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let salt = random_bytes::<FSCP_FRANKING_WRAP_SALT_BYTES, R>(random)?;
    let ephemeral_secret = X25519SecretKey::from_bytes(random_bytes::<
        FSCP_FRANKING_WRAP_EPHEMERAL_BYTES,
        R,
    >(random)?);
    let aad = franking_wrap_aad_v2(&FrankingWrapAadParamsV2 {
        bundle_uuid,
        user_uuid: target.user_uuid,
        device_uuid: target.device_uuid,
    });
    let wrapped = wrap_message_key(
        random,
        &ephemeral_secret,
        &target.agreement_public_key,
        &salt,
        &aad,
        report_content_key,
    )?;
    Ok(pack_wrapped_key(&wrapped, &salt, target))
}

/// Recover the report key from a v2 wrap addressed to this device.
///
/// # Errors
///
/// [`FrankingError::TooLong`] for a wrap over [`FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS`],
/// [`FrankingError::TooShort`] for a truncated packed blob and
/// [`FrankingError::Crypto`] for malformed base64url/lengths, a low-order
/// ephemeral point or a failed AEAD tag (wrong bundle scope or device).
pub fn unwrap_report_content_key_v2(
    wrapped_key: &str,
    bundle_uuid: &str,
    user_uuid: &str,
    device_uuid: &str,
    agreement_private_key: &X25519SecretKey,
) -> Result<AeadKey, FrankingError> {
    let aad = franking_wrap_aad_v2(&FrankingWrapAadParamsV2 {
        bundle_uuid,
        user_uuid,
        device_uuid,
    });
    unwrap_packed_report_content_key(wrapped_key, &aad, agreement_private_key)
}

/// Seal one complaint and wrap its report key for every target (v1).
///
/// # Errors
///
/// [`FrankingError::Crypto`] from the entropy source, a low-order target point
/// or an AEAD failure.
pub fn assemble_franking_report_v1<R>(
    random: &mut R,
    complaint: &FrankingComplaintDisclosureInputV1,
    wrap_targets: &[FrankingWrapTarget<'_>],
) -> Result<FrankingReportV1, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let sealed = seal_franking_complaint_disclosure_v1(random, complaint)?;
    let mut wraps = Vec::with_capacity(wrap_targets.len());
    for target in wrap_targets {
        wraps.push(wrap_report_content_key_v1(
            random,
            &sealed.report_content_key,
            &complaint.persisted_message_uuid,
            target,
        )?);
    }
    Ok(FrankingReportV1 {
        disclosure_ciphertext: sealed.disclosure_ciphertext,
        wraps,
    })
}

/// Seal one bundle and wrap its report key for every target (v2).
///
/// `bundle_uuid` is injected by the caller: `floraNewUuid()` belongs to the
/// client shell, not to this I/O-free crate.
///
/// # Errors
///
/// [`FrankingError::Bundle`] for an invalid bundle, and
/// [`FrankingError::Crypto`] from the entropy source, a low-order target point
/// or an AEAD failure.
pub fn assemble_franking_report_v2<R>(
    random: &mut R,
    bundle_uuid: &str,
    messages: &[FrankingComplaintDisclosureInputV1],
    wrap_targets: &[FrankingWrapTarget<'_>],
) -> Result<FrankingReportV2, FrankingError>
where
    R: SecureRandom + ?Sized,
{
    let sealed = seal_franking_complaint_bundle_v2(
        random,
        &FrankingComplaintBundleInputV2 {
            bundle_uuid: bundle_uuid.to_string(),
            messages: messages.to_vec(),
        },
    )?;
    let mut wraps = Vec::with_capacity(wrap_targets.len());
    for target in wrap_targets {
        wraps.push(wrap_report_content_key_v2(
            random,
            &sealed.report_content_key,
            bundle_uuid,
            target,
        )?);
    }
    Ok(FrankingReportV2 {
        bundle_uuid: sealed.bundle_uuid,
        disclosure_ciphertext: sealed.disclosure_ciphertext,
        wraps,
    })
}

/// Review one decoded disclosure: rebuild the tuple, then run the §4.4 verdict.
///
/// A missing key, tag or receipt is `unverifiable` (policy, not crypto). A
/// key/tag that does not decode to 32 bytes or a signature that is not 64 bytes
/// maps to the same verdict the TypeScript flow declares, without materialising
/// a malformed tuple.
///
/// # Errors
///
/// [`CryptoError::Base64Url`] when `plaintextUtf8Base64Url` is not canonical
/// base64url, and [`FrankingError::Disclosure`] when a field that passed the
/// schema is not a parseable UUID (should be unreachable for decoded records).
pub fn review_franking_complaint_record_v1(
    disclosure: FrankingComplaintDisclosureV1,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintReviewV1, FrankingError> {
    let plaintext_utf8 = base64url::decode(&disclosure.plaintext_utf8_base64_url)?;

    let franking_key_base64_url = present_string(&disclosure.franking_key_base64_url);
    let frank_tag_base64_url = present_string(&disclosure.frank_tag_base64_url);
    let mut missing = Vec::new();
    if franking_key_base64_url.is_none() {
        missing.push(FrankingComplaintMissingFieldV1::FrankingKeyBase64Url);
    }
    if frank_tag_base64_url.is_none() {
        missing.push(FrankingComplaintMissingFieldV1::FrankTagBase64Url);
    }
    if disclosure.server_frank_receipt.is_none() {
        missing.push(FrankingComplaintMissingFieldV1::ServerFrankReceipt);
    }
    let (Some(franking_key_base64_url), Some(frank_tag_base64_url), Some(receipt)) = (
        franking_key_base64_url,
        frank_tag_base64_url,
        disclosure.server_frank_receipt.clone(),
    ) else {
        return Ok(FrankingComplaintReviewV1 {
            disclosure,
            tuple: None,
            verification: FrankingComplaintVerdictV1::Unverifiable { missing },
        });
    };

    let commit = commit_context(&disclosure)?;
    let Ok(franking_key_bytes) = base64url::decode(&franking_key_base64_url) else {
        return Ok(commit_mismatch(disclosure));
    };
    let Ok(franking_key) = FrankingKey::from_slice(&franking_key_bytes) else {
        return Ok(commit_mismatch(disclosure));
    };
    let Ok(frank_tag_bytes) = base64url::decode(&frank_tag_base64_url) else {
        return Ok(commit_mismatch(disclosure));
    };
    let Ok(frank_tag) = FrankTag::from_slice(&frank_tag_bytes) else {
        return Ok(commit_mismatch(disclosure));
    };
    let Ok(receipt_signature_bytes) = base64url::decode(&receipt.signature_base64_url) else {
        return Ok(receipt_signature_invalid(disclosure));
    };
    let Ok(receipt_signature) = Ed25519Signature::from_slice(&receipt_signature_bytes) else {
        return Ok(receipt_signature_invalid(disclosure));
    };

    let tuple = FrankComplaintTupleV1 {
        plaintext_utf8,
        franking_key,
        frank_tag,
        receipt,
        commit,
    };
    let verification =
        verify_franked_complaint_v1(&tuple, &receipt_signature, server_franking_public_key);
    Ok(FrankingComplaintReviewV1 {
        disclosure,
        tuple: Some(tuple),
        verification: verification.into(),
    })
}

/// `sealed` + `reportContentKey` + server public key → disclosure and verdict.
///
/// # Errors
///
/// [`FrankingError`] from the AEAD (wrong key or tampered blob) or the schema,
/// and [`CryptoError::Base64Url`] for the plaintext field.
pub fn review_franking_complaint_disclosure_v1(
    sealed: &[u8],
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintReviewV1, FrankingError> {
    let plaintext = open_franking_disclosure_v1(sealed, report_content_key)?;
    let disclosure = decode_franking_complaint_disclosure_v1(&plaintext)?;
    review_franking_complaint_record_v1(disclosure, server_franking_public_key)
}

/// Open one bundle seal and review every element independently.
///
/// There is deliberately no aggregate verdict: one unverifiable element must
/// not be masked by successful siblings.
///
/// # Errors
///
/// [`FrankingError`] from the AEAD or the schema, and
/// [`CryptoError::Base64Url`] for a plaintext field.
pub fn review_franking_complaint_bundle_v2(
    sealed: &[u8],
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintBundleReviewV2, FrankingError> {
    let plaintext = open_franking_disclosure_v1(sealed, report_content_key)?;
    let bundle = decode_franking_complaint_bundle_v2(&plaintext)?;
    let messages = bundle
        .messages
        .iter()
        .cloned()
        .map(|disclosure| {
            review_franking_complaint_record_v1(disclosure, server_franking_public_key)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FrankingComplaintBundleReviewV2 { bundle, messages })
}

fn disclosure_value(input: &FrankingComplaintDisclosureInputV1) -> Value {
    let mut object = Map::new();
    object.insert(
        String::from("v"),
        Value::from(FSCP_FRANKING_DISCLOSURE_VERSION_V1),
    );
    object.insert(
        String::from("plaintextUtf8Base64Url"),
        Value::from(base64url::encode(&input.plaintext_utf8)),
    );
    object.insert(
        String::from("frankingKeyBase64Url"),
        nullable_string(&input.franking_key_base64_url),
    );
    object.insert(
        String::from("frankTagBase64Url"),
        nullable_string(&input.frank_tag_base64_url),
    );
    object.insert(
        String::from("serverFrankReceipt"),
        input
            .server_frank_receipt
            .as_ref()
            .map_or(Value::Null, receipt_value),
    );
    object.insert(
        String::from("messageUuid"),
        Value::from(input.message_uuid.clone()),
    );
    object.insert(
        String::from("persistedMessageUuid"),
        Value::from(input.persisted_message_uuid.clone()),
    );
    object.insert(
        String::from("conversationUuid"),
        Value::from(input.conversation_uuid.clone()),
    );
    object.insert(
        String::from("senderUserUuid"),
        Value::from(input.sender_user_uuid.clone()),
    );
    object.insert(
        String::from("senderDeviceUuid"),
        Value::from(input.sender_device_uuid.clone()),
    );
    object.insert(
        String::from("receiverUserUuid"),
        Value::from(input.receiver_user_uuid.clone()),
    );
    object.insert(
        String::from("createdAt"),
        Value::from(input.created_at.clone()),
    );
    Value::Object(object)
}

fn receipt_value(receipt: &ServerFrankReceiptV1) -> Value {
    let mut object = Map::new();
    object.insert(
        String::from("signatureBase64Url"),
        Value::from(receipt.signature_base64_url.clone()),
    );
    object.insert(
        String::from("serverFrankingKeyId"),
        Value::from(receipt.server_franking_key_id.clone()),
    );
    object.insert(
        String::from("serverReceivedAt"),
        Value::from(receipt.server_received_at.clone()),
    );
    Value::Object(object)
}

fn nullable_string(value: &Option<String>) -> Value {
    value
        .as_ref()
        .map_or(Value::Null, |value| Value::from(value.clone()))
}

#[derive(Clone, Copy)]
enum DecodeScope {
    Disclosure,
    Bundle,
}

impl DecodeScope {
    fn error(self, detail: impl Into<String>) -> FrankingError {
        match self {
            Self::Disclosure => FrankingError::Disclosure(detail.into()),
            Self::Bundle => FrankingError::Bundle(detail.into()),
        }
    }
}

fn field_path(object_name: &str, key: &str) -> String {
    if object_name.is_empty() {
        String::from(key)
    } else {
        format!("{object_name}.{key}")
    }
}

fn assert_exact_keys(
    object: &Map<String, Value>,
    expected: &[&str],
    object_name: &str,
    scope: DecodeScope,
) -> Result<(), FrankingError> {
    let prefix = if object_name.is_empty() {
        String::new()
    } else {
        format!("{object_name}: ")
    };
    for key in object.keys() {
        if !expected.contains(&key.as_str()) {
            return Err(scope.error(format!("{prefix}unexpected field `{key}`")));
        }
    }
    for key in expected {
        if !object.contains_key(*key) {
            return Err(scope.error(format!("{prefix}missing field `{key}`")));
        }
    }
    Ok(())
}

fn read_string(
    object: &Map<String, Value>,
    key: &str,
    object_name: &str,
    scope: DecodeScope,
) -> Result<String, FrankingError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            scope.error(format!(
                "{}: expected a string",
                field_path(object_name, key)
            ))
        })
}

fn read_uuid(
    object: &Map<String, Value>,
    key: &str,
    object_name: &str,
    scope: DecodeScope,
) -> Result<String, FrankingError> {
    let value = read_string(object, key, object_name, scope)?;
    if !is_uuid_8_4_4_4_12(&value) {
        return Err(scope.error(format!(
            "{}: expected a UUID in 8-4-4-4-12 form",
            field_path(object_name, key)
        )));
    }
    Ok(value)
}

fn read_base64url(
    object: &Map<String, Value>,
    key: &str,
    object_name: &str,
    scope: DecodeScope,
) -> Result<String, FrankingError> {
    let value = read_string(object, key, object_name, scope)?;
    if !is_unpadded_base64url(&value) {
        return Err(scope.error(format!(
            "{}: not unpadded base64url",
            field_path(object_name, key)
        )));
    }
    Ok(value)
}

fn read_nullable_base64_url(
    object: &Map<String, Value>,
    key: &str,
    object_name: &str,
    scope: DecodeScope,
) -> Result<Option<String>, FrankingError> {
    if object.get(key) == Some(&Value::Null) {
        return Ok(None);
    }
    read_base64url(object, key, object_name, scope).map(Some)
}

fn read_receipt(
    raw: Option<&Value>,
    object_name: &str,
    scope: DecodeScope,
) -> Result<Option<ServerFrankReceiptV1>, FrankingError> {
    let Some(raw) = raw else {
        return Err(scope.error(format!("{object_name}: expected an object or null")));
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Value::Object(receipt) = raw else {
        return Err(scope.error(format!("{object_name}: expected an object or null")));
    };
    assert_exact_keys(receipt, &RECEIPT_KEYS, object_name, scope)?;
    Ok(Some(ServerFrankReceiptV1 {
        signature_base64_url: read_base64url(receipt, "signatureBase64Url", object_name, scope)?,
        server_franking_key_id: read_string(receipt, "serverFrankingKeyId", object_name, scope)?,
        server_received_at: read_string(receipt, "serverReceivedAt", object_name, scope)?,
    }))
}

fn read_bundle_message(
    raw: &Value,
    index: usize,
    scope: DecodeScope,
) -> Result<FrankingComplaintDisclosureV1, FrankingError> {
    let object_name = format!("messages[{index}]");
    let Value::Object(message) = raw else {
        return Err(scope.error(format!("{object_name}: expected a JSON object")));
    };
    match message.get("v") {
        Some(Value::Number(number))
            if number.as_u64() == Some(u64::from(FSCP_FRANKING_DISCLOSURE_VERSION_V1)) => {}
        Some(other) => {
            return Err(scope.error(format!(
                "{object_name}.v={other} is not supported; expected v=1"
            )));
        }
        None => {
            return Err(scope.error(format!("{object_name}.v: missing; only v=1 is supported")));
        }
    }
    assert_exact_keys(message, &DISCLOSURE_KEYS, &object_name, scope)?;
    disclosure_from_object(message, &object_name, scope)
}

/// Fields common to a standalone record and one bundle element.
fn disclosure_from_object(
    object: &Map<String, Value>,
    object_name: &str,
    scope: DecodeScope,
) -> Result<FrankingComplaintDisclosureV1, FrankingError> {
    let receipt_name = field_path(object_name, "serverFrankReceipt");
    Ok(FrankingComplaintDisclosureV1 {
        v: FSCP_FRANKING_DISCLOSURE_VERSION_V1,
        plaintext_utf8_base64_url: read_base64url(
            object,
            "plaintextUtf8Base64Url",
            object_name,
            scope,
        )?,
        franking_key_base64_url: read_nullable_base64_url(
            object,
            "frankingKeyBase64Url",
            object_name,
            scope,
        )?,
        frank_tag_base64_url: read_nullable_base64_url(
            object,
            "frankTagBase64Url",
            object_name,
            scope,
        )?,
        server_frank_receipt: read_receipt(object.get("serverFrankReceipt"), &receipt_name, scope)?,
        message_uuid: read_uuid(object, "messageUuid", object_name, scope)?,
        persisted_message_uuid: read_uuid(object, "persistedMessageUuid", object_name, scope)?,
        conversation_uuid: read_uuid(object, "conversationUuid", object_name, scope)?,
        sender_user_uuid: read_uuid(object, "senderUserUuid", object_name, scope)?,
        sender_device_uuid: read_uuid(object, "senderDeviceUuid", object_name, scope)?,
        receiver_user_uuid: read_uuid(object, "receiverUserUuid", object_name, scope)?,
        created_at: read_string(object, "createdAt", object_name, scope)?,
    })
}

fn assert_bundle_message_count(count: usize, scope: DecodeScope) -> Result<(), FrankingError> {
    if count == 0 || count > FSCP_FRANKING_BUNDLE_MAX_MESSAGES {
        return Err(scope.error(format!(
            "messages must contain 1 to {FSCP_FRANKING_BUNDLE_MAX_MESSAGES} records; got {count}"
        )));
    }
    Ok(())
}

fn is_uuid_8_4_4_4_12(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let expected_dash = matches!(index, 8 | 13 | 18 | 23);
        if expected_dash {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn is_unpadded_base64url(value: &str) -> bool {
    value.len() % 4 != 1
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn present_string(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(javascript_trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn commit_context(
    disclosure: &FrankingComplaintDisclosureV1,
) -> Result<FrankCommitContextV1, FrankingError> {
    Ok(FrankCommitContextV1 {
        conversation_uuid: parse_uuid(&disclosure.conversation_uuid)?,
        message_uuid: parse_uuid(&disclosure.message_uuid)?,
        sender_user_uuid: parse_uuid(&disclosure.sender_user_uuid)?,
        sender_device_uuid: parse_uuid(&disclosure.sender_device_uuid)?,
        receiver_user_uuid: parse_uuid(&disclosure.receiver_user_uuid)?,
        created_at: disclosure.created_at.clone(),
    })
}

fn parse_uuid(value: &str) -> Result<Uuid, FrankingError> {
    Uuid::parse_str(value).map_err(|_| {
        FrankingError::Disclosure(format!("{value}: expected a UUID in 8-4-4-4-12 form"))
    })
}

fn commit_mismatch(disclosure: FrankingComplaintDisclosureV1) -> FrankingComplaintReviewV1 {
    FrankingComplaintReviewV1 {
        disclosure,
        tuple: None,
        verification: FrankingComplaintVerdictV1::CommitMismatch,
    }
}

fn receipt_signature_invalid(
    disclosure: FrankingComplaintDisclosureV1,
) -> FrankingComplaintReviewV1 {
    FrankingComplaintReviewV1 {
        disclosure,
        tuple: None,
        verification: FrankingComplaintVerdictV1::ReceiptSignatureInvalid,
    }
}

fn pack_wrapped_key(
    wrapped: &crate::rke::WrappedMessageKey,
    salt: &[u8; FSCP_FRANKING_WRAP_SALT_BYTES],
    target: &FrankingWrapTarget<'_>,
) -> FrankingWrappedKey {
    let mut packed = Vec::with_capacity(FRANKING_WRAP_HEADER_BYTES + wrapped.ciphertext.len());
    packed.extend_from_slice(wrapped.ephemeral_public_key.as_bytes());
    packed.extend_from_slice(salt);
    packed.extend_from_slice(wrapped.nonce.as_bytes());
    packed.extend_from_slice(&wrapped.ciphertext);
    FrankingWrappedKey {
        user_uuid: target.user_uuid.to_string(),
        device_uuid: target.device_uuid.to_string(),
        wrapped_key: base64url::encode(&packed),
    }
}

fn unwrap_packed_report_content_key(
    wrapped_key: &str,
    aad_utf8_line: &str,
    agreement_private_key: &X25519SecretKey,
) -> Result<AeadKey, FrankingError> {
    if wrapped_key.len() > FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS {
        return Err(FrankingError::TooLong {
            field: "franking wrap base64url",
            maximum: FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
            actual: wrapped_key.len(),
        });
    }
    let packed = base64url::decode(wrapped_key)?;
    if packed.len() <= FRANKING_WRAP_HEADER_BYTES {
        return Err(FrankingError::TooShort {
            field: "franking wrap",
            minimum: FRANKING_WRAP_HEADER_BYTES + 1,
            actual: packed.len(),
        });
    }
    let (ephemeral, rest) = packed.split_at(FSCP_FRANKING_WRAP_EPHEMERAL_BYTES);
    let (salt, rest) = rest.split_at(FSCP_FRANKING_WRAP_SALT_BYTES);
    let (nonce, ciphertext) = rest.split_at(FSCP_FRANKING_WRAP_NONCE_BYTES);
    let ephemeral_public_key = X25519PublicKey::from_slice(ephemeral)?;
    let salt = fixed_bytes::<FSCP_FRANKING_WRAP_SALT_BYTES>(salt, "franking wrap salt")?;
    let nonce = AeadNonce::from_slice(nonce)?;
    unwrap_message_key(
        agreement_private_key,
        &ephemeral_public_key,
        &salt,
        aad_utf8_line,
        &nonce,
        ciphertext,
    )
    .map_err(FrankingError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const FRANKING_VECTOR: &str =
        include_str!("../../../../../documents/test-vectors/franking-v1.json");
    const FRANKING_WIRE_VECTOR: &str =
        include_str!("../../../../../documents/test-vectors/fscp-franking-wire-v1_1.json");
    const BUNDLE_VECTOR: &str = include_str!(
        "../../../../../documents/test-vectors/fscp-franking-disclosure-bundle-v2.json"
    );

    fn vector(source: &str) -> Value {
        serde_json::from_str(source).expect("checked-in vector is valid JSON")
    }

    fn s<'a>(value: &'a Value, key: &str) -> &'a str {
        value[key]
            .as_str()
            .unwrap_or_else(|| panic!("no string field {key}"))
    }

    fn bytes(value: &str) -> Vec<u8> {
        base64url::decode(value).expect("vector value is canonical base64url")
    }

    fn array<const N: usize>(value: &str) -> [u8; N] {
        bytes(value)
            .try_into()
            .unwrap_or_else(|_| panic!("vector value has length {N}"))
    }

    fn sequence_random(items: Vec<Vec<u8>>) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
        let mut index = 0;
        move |dst: &mut [u8]| {
            let Some(next) = items.get(index) else {
                return Err(CryptoError::RandomSource);
            };
            assert_eq!(next.len(), dst.len(), "unexpected draw length");
            dst.copy_from_slice(next);
            index += 1;
            Ok(())
        }
    }

    fn golden_tuple(vector: &Value) -> FrankComplaintTupleV1 {
        let uuids = &vector["uuids"];
        FrankComplaintTupleV1 {
            plaintext_utf8: s(vector, "plaintextUtf8").as_bytes().to_vec(),
            franking_key: FrankingKey::from_slice(&bytes(s(vector, "frankingKeyBase64Url")))
                .expect("32-byte franking key"),
            frank_tag: FrankTag::from_slice(&bytes(s(vector, "frankTagBase64Url")))
                .expect("32-byte frank tag"),
            receipt: ServerFrankReceiptV1 {
                signature_base64_url: s(&vector["receipt"], "signatureBase64Url").to_string(),
                server_franking_key_id: s(&vector["receipt"], "serverFrankingKeyId").to_string(),
                server_received_at: s(&vector["receipt"], "serverReceivedAt").to_string(),
            },
            commit: FrankCommitContextV1 {
                conversation_uuid: Uuid::parse_str(s(uuids, "conversationUuid"))
                    .expect("conversation uuid"),
                message_uuid: Uuid::parse_str(s(uuids, "messageUuid")).expect("message uuid"),
                sender_user_uuid: Uuid::parse_str(s(uuids, "senderUserUuid")).expect("sender uuid"),
                sender_device_uuid: Uuid::parse_str(s(uuids, "senderDeviceUuid"))
                    .expect("device uuid"),
                receiver_user_uuid: Uuid::parse_str(s(uuids, "receiverUserUuid"))
                    .expect("receiver uuid"),
                created_at: s(vector, "createdAt").to_string(),
            },
        }
    }

    fn receipt_from_json(value: &Value) -> Option<ServerFrankReceiptV1> {
        if value.is_null() {
            return None;
        }
        Some(ServerFrankReceiptV1 {
            signature_base64_url: s(value, "signatureBase64Url").to_string(),
            server_franking_key_id: s(value, "serverFrankingKeyId").to_string(),
            server_received_at: s(value, "serverReceivedAt").to_string(),
        })
    }

    fn complaint_from_json(value: &Value) -> FrankingComplaintDisclosureInputV1 {
        FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: s(value, "plaintextUtf8").as_bytes().to_vec(),
            franking_key_base64_url: value["frankingKeyBase64Url"].as_str().map(str::to_string),
            frank_tag_base64_url: value["frankTagBase64Url"].as_str().map(str::to_string),
            server_frank_receipt: receipt_from_json(&value["serverFrankReceipt"]),
            message_uuid: s(value, "messageUuid").to_string(),
            persisted_message_uuid: s(value, "persistedMessageUuid").to_string(),
            conversation_uuid: s(value, "conversationUuid").to_string(),
            sender_user_uuid: s(value, "senderUserUuid").to_string(),
            sender_device_uuid: s(value, "senderDeviceUuid").to_string(),
            receiver_user_uuid: s(value, "receiverUserUuid").to_string(),
            created_at: s(value, "createdAt").to_string(),
        }
    }

    #[test]
    fn commit_input_and_tag_match_franking_v1() {
        let v = vector(FRANKING_VECTOR);
        let tuple = golden_tuple(&v);
        let commit_input = frank_commit_input_v1(&tuple.commit, &tuple.plaintext_utf8);

        assert_eq!(commit_input, s(&v, "commitInputUtf8"));
        assert_eq!(
            base64url::encode(tuple.franking_key.commit_tag(&commit_input).as_bytes()),
            s(&v, "frankTagBase64Url")
        );
    }

    #[test]
    fn commit_input_and_tag_match_algorithm_a_of_the_wire_vector() {
        let v = vector(FRANKING_WIRE_VECTOR);
        let inputs = &v["deterministicAlgorithmA"]["inputs"];
        let expected = &v["deterministicAlgorithmA"]["expected"];
        let commit = &inputs["commit"];
        let context = FrankCommitContextV1 {
            conversation_uuid: Uuid::parse_str(s(commit, "conversationUuid"))
                .expect("conversation uuid"),
            message_uuid: Uuid::parse_str(s(commit, "messageUuid")).expect("message uuid"),
            sender_user_uuid: Uuid::parse_str(s(commit, "senderUserUuid")).expect("sender uuid"),
            sender_device_uuid: Uuid::parse_str(s(commit, "senderDeviceUuid"))
                .expect("device uuid"),
            receiver_user_uuid: Uuid::parse_str(s(commit, "receiverUserUuid"))
                .expect("receiver uuid"),
            created_at: s(commit, "createdAt").to_string(),
        };
        let commit_input = frank_commit_input_v1(&context, s(inputs, "plaintextUtf8").as_bytes());
        assert_eq!(commit_input, s(expected, "commitInputUtf8"));

        let franking_key = FrankingKey::from_slice(&bytes(s(inputs, "frankingKeyBase64Url")))
            .expect("32-byte franking key");
        assert_eq!(
            base64url::encode(franking_key.commit_tag(&commit_input).as_bytes()),
            s(expected, "frankTagBase64Url")
        );
    }

    #[test]
    fn jury_verdict_matches_the_golden_and_its_negatives() {
        let v = vector(FRANKING_VECTOR);
        let server_public_key =
            Ed25519PublicKey::from_slice(&bytes(s(&v["server"], "frankingPublicKeyBase64Url")))
                .expect("32-byte server key");
        let base = golden_tuple(&v);
        let base_signature =
            Ed25519Signature::from_slice(&bytes(s(&v["receipt"], "signatureBase64Url")))
                .expect("64-byte signature");

        match verify_franked_complaint_v1(&base, &base_signature, &server_public_key) {
            FrankVerificationV1::Verified {
                commit_input_utf8,
                receipt_payload_utf8,
            } => {
                assert_eq!(commit_input_utf8, s(&v, "commitInputUtf8"));
                assert_eq!(receipt_payload_utf8, s(&v, "receiptPayloadUtf8"));
            }
            other => panic!("golden complaint must verify, got {other:?}"),
        }

        let negatives = v["negatives"].as_array().expect("negatives array");
        for negative in negatives {
            let case_id = s(negative, "caseId");
            let mut tuple = base.clone();
            if let Some(plaintext) = negative["plaintextUtf8"].as_str() {
                tuple.plaintext_utf8 = plaintext.as_bytes().to_vec();
            }
            if let Some(key) = negative["frankingKeyBase64Url"].as_str() {
                tuple.franking_key = FrankingKey::from_slice(&bytes(key)).expect("32-byte key");
            }
            if let Some(message_uuid) = negative["messageUuid"].as_str() {
                tuple.commit.message_uuid = Uuid::parse_str(message_uuid).expect("message uuid");
            }
            if let Some(received_at) = negative["serverReceivedAt"].as_str() {
                tuple.receipt.server_received_at = received_at.to_string();
            }
            let signature = negative["receiptSignatureBase64Url"]
                .as_str()
                .map_or(base_signature, |value| {
                    Ed25519Signature::from_slice(&bytes(value)).expect("64-byte signature")
                });

            let expected = match s(negative, "expectedFailure") {
                "commit-mismatch" => FrankVerificationV1::CommitMismatch,
                "receipt-signature-invalid" => FrankVerificationV1::ReceiptSignatureInvalid,
                other => panic!("undeclared negative reason {other}"),
            };
            assert_eq!(
                verify_franked_complaint_v1(&tuple, &signature, &server_public_key),
                expected,
                "negative {case_id}"
            );
        }
    }

    #[test]
    fn disclosure_encoding_matches_the_bundle_vector() {
        let v = vector(BUNDLE_VECTOR);
        let input = complaint_from_json(&v["disclosureV1"]["input"]);
        let encoded = encode_franking_complaint_disclosure_v1(&input);

        assert_eq!(
            String::from_utf8(encoded.clone()).expect("canonical JSON is UTF-8"),
            s(&v["disclosureV1"]["expected"], "canonicalUtf8")
        );
        assert_eq!(
            base64url::encode(&encoded),
            s(&v["disclosureV1"]["expected"], "canonicalBytesBase64Url")
        );

        let decoded = decode_franking_complaint_disclosure_v1(&encoded).expect("v1 record");
        assert_eq!(decoded.v, FSCP_FRANKING_DISCLOSURE_VERSION_V1);
        assert_eq!(decoded.message_uuid, input.message_uuid);
        assert_eq!(
            decoded.plaintext_utf8_base64_url,
            base64url::encode(&input.plaintext_utf8)
        );
        assert_eq!(decoded.server_frank_receipt, input.server_frank_receipt);
    }

    #[test]
    fn bundle_encoding_matches_the_bundle_vector() {
        let v = vector(BUNDLE_VECTOR);
        let messages: Vec<_> = v["bundleV2"]["input"]["messages"]
            .as_array()
            .expect("messages array")
            .iter()
            .map(complaint_from_json)
            .collect();
        let input = FrankingComplaintBundleInputV2 {
            bundle_uuid: s(&v["bundleV2"]["input"], "bundleUuid").to_string(),
            messages,
        };
        let encoded = encode_franking_complaint_bundle_v2(&input).expect("bundle v2");

        assert_eq!(
            String::from_utf8(encoded.clone()).expect("canonical JSON is UTF-8"),
            s(&v["bundleV2"]["expected"], "canonicalUtf8")
        );
        assert_eq!(
            base64url::encode(&encoded),
            s(&v["bundleV2"]["expected"], "canonicalBytesBase64Url")
        );

        let decoded = decode_franking_complaint_bundle_v2(&encoded).expect("bundle v2");
        assert_eq!(decoded.bundle_uuid, input.bundle_uuid);
        assert_eq!(decoded.messages.len(), input.messages.len());
        assert_eq!(
            decoded.messages[1].franking_key_base64_url, None,
            "untagged tuple keeps nulls"
        );
    }

    #[test]
    fn bundle_seal_reproduces_and_opens_the_vector() {
        let v = vector(BUNDLE_VECTOR);
        let messages: Vec<_> = v["bundleV2"]["input"]["messages"]
            .as_array()
            .expect("messages array")
            .iter()
            .map(complaint_from_json)
            .collect();
        let input = FrankingComplaintBundleInputV2 {
            bundle_uuid: s(&v["bundleV2"]["input"], "bundleUuid").to_string(),
            messages,
        };
        let report_content_key =
            array::<32>(s(&v["bundleV2"]["sealed"], "reportContentKeyBase64Url"));
        let nonce = bytes(s(&v["bundleV2"]["sealed"], "nonceBase64Url"));

        let mut rng = sequence_random(vec![report_content_key.to_vec(), nonce]);
        let sealed = seal_franking_complaint_bundle_v2(&mut rng, &input).expect("seal bundle");
        assert_eq!(sealed.report_content_key.as_bytes(), &report_content_key);
        assert_eq!(
            sealed.disclosure_ciphertext,
            s(&v["bundleV2"]["sealed"], "disclosureCiphertextBase64Url")
        );

        let opened = open_franking_disclosure_v1(
            &bytes(&sealed.disclosure_ciphertext),
            &sealed.report_content_key,
        )
        .expect("open bundle seal");
        assert_eq!(
            String::from_utf8(opened.to_vec()).expect("UTF-8"),
            s(&v["bundleV2"]["expected"], "canonicalUtf8")
        );
        let review = review_franking_complaint_bundle_v2(
            &bytes(&sealed.disclosure_ciphertext),
            &sealed.report_content_key,
            &Ed25519PublicKey::from_bytes([0_u8; 32]),
        )
        .expect("review bundle");
        assert_eq!(review.messages.len(), 2);
    }

    #[test]
    fn wrap_v2_reproduces_and_unwraps_the_vector() {
        let v = vector(BUNDLE_VECTOR);
        let wrap = &v["wrapV2"];
        let target = &wrap["target"];
        let report_content_key = AeadKey::from_bytes(array::<32>(s(
            &v["bundleV2"]["sealed"],
            "reportContentKeyBase64Url",
        )));
        let agreement_public_key =
            X25519PublicKey::from_bytes(array::<32>(s(target, "agreementPublicKeyBase64Url")));
        let agreement_private_key =
            X25519SecretKey::from_bytes(array::<32>(s(target, "agreementPrivateKeyBase64Url")));
        let bundle_uuid = s(&v["bundleV2"]["input"], "bundleUuid");

        assert_eq!(
            franking_wrap_aad_v2(&FrankingWrapAadParamsV2 {
                bundle_uuid,
                user_uuid: s(target, "userUuid"),
                device_uuid: s(target, "deviceUuid"),
            }),
            s(&wrap["expected"], "aadUtf8")
        );

        let mut rng = sequence_random(vec![
            bytes(s(&wrap["randomInputs"], "saltBase64Url")),
            bytes(s(&wrap["randomInputs"], "ephemeralSecretBase64Url")),
            bytes(s(&wrap["randomInputs"], "nonceBase64Url")),
        ]);
        let wrapped = wrap_report_content_key_v2(
            &mut rng,
            &report_content_key,
            bundle_uuid,
            &FrankingWrapTarget {
                user_uuid: s(target, "userUuid"),
                device_uuid: s(target, "deviceUuid"),
                agreement_public_key,
            },
        )
        .expect("wrap vector target");
        assert_eq!(wrapped.wrapped_key, s(&wrap["expected"], "wrappedKey"));

        let opened = unwrap_report_content_key_v2(
            &wrapped.wrapped_key,
            bundle_uuid,
            &wrapped.user_uuid,
            &wrapped.device_uuid,
            &agreement_private_key,
        )
        .expect("unwrap vector wrap");
        assert_eq!(opened.as_bytes(), report_content_key.as_bytes());

        assert_eq!(
            unwrap_report_content_key_v2(
                &wrapped.wrapped_key,
                "ffffffff-ffff-4fff-8fff-ffffffffffff",
                &wrapped.user_uuid,
                &wrapped.device_uuid,
                &agreement_private_key,
            )
            .err(),
            Some(FrankingError::Crypto(CryptoError::AeadAuthentication)),
            "another bundle scope must not unwrap"
        );
    }

    #[test]
    fn wrap_v1_round_trips_and_rejects_scope_changes() {
        let report_content_key = AeadKey::from_bytes([3_u8; 32]);
        let agreement_keypair = {
            let secret = X25519SecretKey::from_bytes([5_u8; 32]);
            let public = crate::x25519::scalarmult_base(&secret);
            (secret, public)
        };
        let target = FrankingWrapTarget {
            user_uuid: "22222222-2222-4222-8222-222222222222",
            device_uuid: "33333333-3333-4333-8333-333333333333",
            agreement_public_key: agreement_keypair.1,
        };
        let mut rng = sequence_random(vec![vec![7_u8; 32], vec![9_u8; 32], vec![11_u8; 24]]);
        let wrapped = wrap_report_content_key_v1(
            &mut rng,
            &report_content_key,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            &target,
        )
        .expect("wrap");
        assert_eq!(wrapped.user_uuid, target.user_uuid);
        assert_eq!(wrapped.device_uuid, target.device_uuid);
        assert_eq!(
            franking_wrap_aad_v1(&FrankingWrapAadParamsV1 {
                persisted_message_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                user_uuid: target.user_uuid,
                device_uuid: target.device_uuid,
            }),
            "flora.fscp.franking-wrap.v1 | aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa | 22222222-2222-4222-8222-222222222222 | 33333333-3333-4333-8333-333333333333"
        );

        let opened = unwrap_report_content_key_v1(
            &wrapped.wrapped_key,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            target.user_uuid,
            target.device_uuid,
            &agreement_keypair.0,
        )
        .expect("unwrap");
        assert_eq!(opened.as_bytes(), report_content_key.as_bytes());

        assert_eq!(
            unwrap_report_content_key_v1(
                &wrapped.wrapped_key,
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
                target.user_uuid,
                target.device_uuid,
                &agreement_keypair.0,
            )
            .err(),
            Some(FrankingError::Crypto(CryptoError::AeadAuthentication))
        );
    }

    #[test]
    fn seal_and_open_reject_tampering_and_wrong_keys() {
        let plaintext = b"{\"v\":1}";
        let mut rng = sequence_random(vec![vec![1_u8; 32], vec![2_u8; 24]]);
        let sealed = seal_franking_disclosure_v1(&mut rng, plaintext).expect("seal");
        assert_eq!(
            open_franking_disclosure_v1(&sealed.sealed, &sealed.report_content_key)
                .expect("open")
                .as_slice(),
            plaintext
        );

        let mut tampered = sealed.sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert_eq!(
            open_franking_disclosure_v1(&tampered, &sealed.report_content_key).err(),
            Some(FrankingError::Crypto(CryptoError::AeadAuthentication))
        );

        let wrong_key = AeadKey::from_bytes([4_u8; 32]);
        assert_eq!(
            open_franking_disclosure_v1(&sealed.sealed, &wrong_key).err(),
            Some(FrankingError::Crypto(CryptoError::AeadAuthentication))
        );

        assert_eq!(
            open_franking_disclosure_v1(&sealed.sealed[..24], &sealed.report_content_key).err(),
            Some(FrankingError::TooShort {
                field: "franking disclosure",
                minimum: 25,
                actual: 24,
            })
        );
    }

    #[test]
    fn disclosure_decode_rejects_structural_damage() {
        let v = vector(BUNDLE_VECTOR);
        let canonical = s(&v["disclosureV1"]["expected"], "canonicalUtf8").to_string();
        let mut value: Value = serde_json::from_str(&canonical).expect("canonical JSON");

        let extra = {
            let mut copy = value.clone();
            copy["extra"] = Value::from(1);
            copy
        };
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(extra.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("unexpected field")
        ));

        let mut missing = value.clone();
        missing
            .as_object_mut()
            .expect("object")
            .remove("frankingKeyBase64Url");
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(missing.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("missing field")
        ));

        let mut wrong_version = value.clone();
        wrong_version["v"] = Value::from(2);
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(wrong_version.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("version")
        ));

        let mut bad_uuid = value.clone();
        bad_uuid["messageUuid"] = Value::from("not-a-uuid");
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(bad_uuid.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("UUID")
        ));

        let mut bad_base64 = value.clone();
        bad_base64["frankingKeyBase64Url"] = Value::from("a");
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(bad_base64.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("base64url")
        ));

        let mut bad_receipt = value.clone();
        bad_receipt["serverFrankReceipt"]["extra"] = Value::from(1);
        assert!(matches!(
            decode_franking_complaint_disclosure_v1(bad_receipt.to_string().as_bytes()),
            Err(FrankingError::Disclosure(detail)) if detail.contains("unexpected field")
        ));

        assert!(decode_franking_complaint_disclosure_v1(b"[]").is_err());
        assert!(decode_franking_complaint_disclosure_v1(b"{").is_err());

        value["frankingKeyBase64Url"] = Value::Null;
        value["frankTagBase64Url"] = Value::Null;
        value["serverFrankReceipt"] = Value::Null;
        let decoded = decode_franking_complaint_disclosure_v1(value.to_string().as_bytes())
            .expect("nulls are valid");
        assert_eq!(decoded.franking_key_base64_url, None);
    }

    #[test]
    fn bundle_decode_rejects_structural_damage_and_keeps_the_cap() {
        let v = vector(BUNDLE_VECTOR);
        let input = FrankingComplaintBundleInputV2 {
            bundle_uuid: s(&v["bundleV2"]["input"], "bundleUuid").to_string(),
            messages: v["bundleV2"]["input"]["messages"]
                .as_array()
                .expect("messages")
                .iter()
                .map(complaint_from_json)
                .collect(),
        };
        let canonical =
            String::from_utf8(encode_franking_complaint_bundle_v2(&input).expect("bundle encodes"))
                .expect("UTF-8");

        let mut value: Value = serde_json::from_str(&canonical).expect("canonical JSON");
        value["extra"] = Value::from(1);
        assert!(matches!(
            decode_franking_complaint_bundle_v2(value.to_string().as_bytes()),
            Err(FrankingError::Bundle(detail)) if detail.contains("unexpected field")
        ));

        let mut wrong_version: Value = serde_json::from_str(&canonical).expect("canonical JSON");
        wrong_version["v"] = Value::from(1);
        assert!(matches!(
            decode_franking_complaint_bundle_v2(wrong_version.to_string().as_bytes()),
            Err(FrankingError::Bundle(detail)) if detail.contains("version")
        ));

        let mut message_version: Value = serde_json::from_str(&canonical).expect("canonical JSON");
        message_version["messages"][0]["v"] = Value::from(2);
        assert!(matches!(
            decode_franking_complaint_bundle_v2(message_version.to_string().as_bytes()),
            Err(FrankingError::Bundle(detail)) if detail.contains("messages[0].v")
        ));

        let too_many = FrankingComplaintBundleInputV2 {
            bundle_uuid: input.bundle_uuid.clone(),
            messages: vec![input.messages[0].clone(); FSCP_FRANKING_BUNDLE_MAX_MESSAGES + 1],
        };
        assert!(matches!(
            encode_franking_complaint_bundle_v2(&too_many),
            Err(FrankingError::Bundle(detail)) if detail.contains("1 to 20")
        ));
        let empty = FrankingComplaintBundleInputV2 {
            bundle_uuid: input.bundle_uuid.clone(),
            messages: Vec::new(),
        };
        assert!(encode_franking_complaint_bundle_v2(&empty).is_err());

        let bad_uuid = FrankingComplaintBundleInputV2 {
            bundle_uuid: String::from("not-a-uuid"),
            messages: input.messages.clone(),
        };
        assert!(matches!(
            encode_franking_complaint_bundle_v2(&bad_uuid),
            Err(FrankingError::Bundle(detail)) if detail.contains("bundleUuid")
        ));
    }

    #[test]
    fn review_verifies_a_sealed_complaint_and_reports_unverifiable() {
        let v = vector(FRANKING_VECTOR);
        let uuids = &v["uuids"];
        let input = FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: s(&v, "plaintextUtf8").as_bytes().to_vec(),
            franking_key_base64_url: Some(s(&v, "frankingKeyBase64Url").to_string()),
            frank_tag_base64_url: Some(s(&v, "frankTagBase64Url").to_string()),
            server_frank_receipt: receipt_from_json(&v["receipt"]),
            message_uuid: s(uuids, "messageUuid").to_string(),
            persisted_message_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
            conversation_uuid: s(uuids, "conversationUuid").to_string(),
            sender_user_uuid: s(uuids, "senderUserUuid").to_string(),
            sender_device_uuid: s(uuids, "senderDeviceUuid").to_string(),
            receiver_user_uuid: s(uuids, "receiverUserUuid").to_string(),
            created_at: s(&v, "createdAt").to_string(),
        };
        let server_public_key =
            Ed25519PublicKey::from_slice(&bytes(s(&v["server"], "frankingPublicKeyBase64Url")))
                .expect("32-byte server key");
        let mut rng = sequence_random(vec![vec![21_u8; 32], vec![22_u8; 24]]);
        let sealed = seal_franking_complaint_disclosure_v1(&mut rng, &input).expect("seal");

        let review = review_franking_complaint_disclosure_v1(
            &bytes(&sealed.disclosure_ciphertext),
            &sealed.report_content_key,
            &server_public_key,
        )
        .expect("review");
        match review.verification {
            FrankingComplaintVerdictV1::Verified {
                commit_input_utf8,
                receipt_payload_utf8,
            } => {
                assert_eq!(commit_input_utf8, s(&v, "commitInputUtf8"));
                assert_eq!(receipt_payload_utf8, s(&v, "receiptPayloadUtf8"));
            }
            other => panic!("golden complaint must verify, got {other:?}"),
        }
        assert!(review.tuple.is_some());

        let unverifiable = FrankingComplaintDisclosureInputV1 {
            franking_key_base64_url: None,
            frank_tag_base64_url: None,
            server_frank_receipt: None,
            ..input.clone()
        };
        let mut rng = sequence_random(vec![vec![31_u8; 32], vec![32_u8; 24]]);
        let sealed = seal_franking_complaint_disclosure_v1(&mut rng, &unverifiable).expect("seal");
        let review = review_franking_complaint_disclosure_v1(
            &bytes(&sealed.disclosure_ciphertext),
            &sealed.report_content_key,
            &server_public_key,
        )
        .expect("review");
        assert!(review.tuple.is_none());
        assert_eq!(review.disclosure.v, FSCP_FRANKING_DISCLOSURE_VERSION_V1);
        assert_eq!(
            review.verification,
            FrankingComplaintVerdictV1::Unverifiable {
                missing: vec![
                    FrankingComplaintMissingFieldV1::FrankingKeyBase64Url,
                    FrankingComplaintMissingFieldV1::FrankTagBase64Url,
                    FrankingComplaintMissingFieldV1::ServerFrankReceipt,
                ],
            }
        );

        let tampered = FrankingComplaintDisclosureInputV1 {
            plaintext_utf8: s(&v["negatives"][0], "plaintextUtf8").as_bytes().to_vec(),
            ..input
        };
        let mut rng = sequence_random(vec![vec![41_u8; 32], vec![42_u8; 24]]);
        let sealed = seal_franking_complaint_disclosure_v1(&mut rng, &tampered).expect("seal");
        let review = review_franking_complaint_disclosure_v1(
            &bytes(&sealed.disclosure_ciphertext),
            &sealed.report_content_key,
            &server_public_key,
        )
        .expect("review");
        assert_eq!(
            review.verification,
            FrankingComplaintVerdictV1::CommitMismatch
        );
    }

    #[test]
    fn disclosure_record_with_unusable_key_or_signature_lengths_is_a_verdict() {
        let v = vector(FRANKING_VECTOR);
        let uuids = &v["uuids"];
        let record = FrankingComplaintDisclosureV1 {
            v: FSCP_FRANKING_DISCLOSURE_VERSION_V1,
            plaintext_utf8_base64_url: base64url::encode(s(&v, "plaintextUtf8").as_bytes()),
            franking_key_base64_url: Some(base64url::encode(&[0_u8; 16])),
            frank_tag_base64_url: Some(s(&v, "frankTagBase64Url").to_string()),
            server_frank_receipt: receipt_from_json(&v["receipt"]),
            message_uuid: s(uuids, "messageUuid").to_string(),
            persisted_message_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
            conversation_uuid: s(uuids, "conversationUuid").to_string(),
            sender_user_uuid: s(uuids, "senderUserUuid").to_string(),
            sender_device_uuid: s(uuids, "senderDeviceUuid").to_string(),
            receiver_user_uuid: s(uuids, "receiverUserUuid").to_string(),
            created_at: s(&v, "createdAt").to_string(),
        };
        let review =
            review_franking_complaint_record_v1(record, &Ed25519PublicKey::from_bytes([0_u8; 32]))
                .expect("review");
        assert_eq!(
            review.verification,
            FrankingComplaintVerdictV1::CommitMismatch
        );
        assert!(review.tuple.is_none());
    }

    #[test]
    fn wrap_and_disclosure_size_caps_reject_oversized_inputs() {
        let key = AeadKey::from_bytes([0x11_u8; 32]);
        let oversized_wrap = "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS + 1);
        let error = unwrap_report_content_key_v1(
            &oversized_wrap,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            &X25519SecretKey::from_bytes([0x22_u8; 32]),
        )
        .expect_err("an oversized wrap must be rejected");
        assert_eq!(
            error,
            FrankingError::TooLong {
                field: "franking wrap base64url",
                maximum: FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
                actual: oversized_wrap.len(),
            }
        );

        let boundary_wrap = "A".repeat(FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS);
        let error = unwrap_report_content_key_v1(
            &boundary_wrap,
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            &X25519SecretKey::from_bytes([0x22_u8; 32]),
        )
        .expect_err("a max-size wrap must still reach the RKE check");
        assert!(
            !matches!(error, FrankingError::TooLong { .. }),
            "the max-size wrap must pass the size cap: {error}"
        );

        let oversized_sealed = vec![0_u8; FSCP_FRANKING_DISCLOSURE_MAX_BYTES + 1];
        let error = match open_franking_disclosure_v1(&oversized_sealed, &key) {
            Ok(_) => panic!("an oversized disclosure must be rejected"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            FrankingError::TooLong {
                field: "franking disclosure",
                maximum: FSCP_FRANKING_DISCLOSURE_MAX_BYTES,
                actual: oversized_sealed.len(),
            }
        );

        let oversized_plaintext = vec![0x5a_u8; FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES + 1];
        let mut rng = sequence_random(vec![vec![0x31_u8; 32], vec![0x32_u8; 24]]);
        let error = seal_franking_disclosure_v1(&mut rng, &oversized_plaintext)
            .expect_err("an oversized plaintext must be rejected before sealing");
        assert_eq!(
            error,
            FrankingError::TooLong {
                field: "franking disclosure plaintext",
                maximum: FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
                actual: oversized_plaintext.len(),
            }
        );

        let max_plaintext = vec![0x5a_u8; FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES];
        let mut rng = sequence_random(vec![vec![0x41_u8; 32], vec![0x42_u8; 24]]);
        let sealed =
            seal_franking_disclosure_v1(&mut rng, &max_plaintext).expect("max plaintext seals");
        assert_eq!(sealed.sealed.len(), FSCP_FRANKING_DISCLOSURE_MAX_BYTES);
        let opened = open_franking_disclosure_v1(&sealed.sealed, &sealed.report_content_key)
            .expect("the max-size disclosure opens");
        assert_eq!(opened.as_slice(), max_plaintext.as_slice());
    }

    #[test]
    fn disclosure_and_bundle_decoders_reject_oversized_records() {
        let oversized = vec![b' '; FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES + 1];
        let error = decode_franking_complaint_disclosure_v1(&oversized)
            .expect_err("an oversized record must be rejected");
        assert!(
            matches!(error, FrankingError::Disclosure(ref message) if message.contains("byte cap")),
            "unexpected error: {error}"
        );
        let error = decode_franking_complaint_bundle_v2(&oversized)
            .expect_err("an oversized bundle must be rejected");
        assert!(
            matches!(error, FrankingError::Bundle(ref message) if message.contains("byte cap")),
            "unexpected error: {error}"
        );
    }
}
