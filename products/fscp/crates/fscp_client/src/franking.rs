//! Message-franking client façade — parity with `products/fscp/ts/src/franking.ts`
//! plus the reviewer helpers of `franking_disclosure.ts`.
//!
//! The v1.1 wire delta (`frankingKey` inside the body plaintext, `frankTag` on the
//! envelope, tag in the body AAD, tag covered by the sender signature) is already
//! handled by [`crate::envelope`]. This module is the *complaint* side: it
//! re-exports the public `fscp-crypto::franking` and `fscp-core` franking surface
//! unchanged — no crypto lives here — and adds the two pure helpers the
//! TypeScript client keeps next to it:
//!
//! - [`franking_report_blocked_by_missing_receipt`] — §4.3 policy: a tagged
//!   message without a server receipt is a delivery error, so the complaint
//!   button must not be offered; an untagged v1 message stays reportable and its
//!   complaint is `unverifiable` (§4.7);
//! - [`parse_franked_plaintext_v1`] — tuple plaintext bytes → blocks, normalised
//!   exactly as the recipient path normalises them, so the reviewer sees the same
//!   message the complainant saw.
//!
//! The reviewer façade that pairs a verdict with those blocks
//! (`reviewFrankingComplaintDisclosureV1`/`…BundleV2`) lives in
//! [`crate::franking_disclosure`], next to the TypeScript module it mirrors.
//!
//! Key-material types (`AeadKey`, `X25519SecretKey`, `Ed25519PublicKey`, …) stay
//! with `fscp_crypto`: this façade only moves franking records and verdicts.
//! Nothing here reads an ambient clock or entropy source; report keys and the
//! ephemeral secrets of a wrap come from the injected
//! [`SecureRandom`](fscp_crypto::random::SecureRandom).
//!
//! Spec: `documents/security/franking.md` (§4.1–§4.4, §4.7).

use serde_json::Value;

use crate::error::PlaintextError;
use crate::plaintext::{FscpMessagePlaintext, normalize_fscp_message_plaintext};

// ── Kernel surface (`fscp-core`): commit, tag, receipt, verdict ───────────────

pub use fscp_core::{
    FSCP_FRANK_RECEIPT_SIGNATURE_BYTES, FSCP_FRANK_TAG_BYTES, FSCP_FRANKING_RECEIPT_CONTEXT_V1,
    FrankComplaintV1, FrankReceiptContextV1, frank_receipt_payload_v1, franking_public_key,
    server_franking_key_id, sign_frank_receipt, verify_frank_receipt, verify_franked_message_v1,
};
// Re-exported by `fscp_crypto::franking` as well; taking them from one path only
// keeps the façade free of duplicate definitions.
pub use fscp_crypto::franking::{
    FSCP_FRANKING_BUNDLE_MAX_MESSAGES, FSCP_FRANKING_BUNDLE_VERSION_V2, FSCP_FRANKING_CONTEXT_V1,
    FSCP_FRANKING_DISCLOSURE_AAD_V1, FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS,
    FSCP_FRANKING_DISCLOSURE_MAX_BYTES, FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES,
    FSCP_FRANKING_DISCLOSURE_NONCE_BYTES, FSCP_FRANKING_DISCLOSURE_VERSION_V1,
    FSCP_FRANKING_KEY_BYTES, FSCP_FRANKING_REPORT_CONTENT_KEY_BYTES, FSCP_FRANKING_WRAP_CONTEXT_V1,
    FSCP_FRANKING_WRAP_CONTEXT_V2, FSCP_FRANKING_WRAP_EPHEMERAL_BYTES,
    FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS, FSCP_FRANKING_WRAP_MAX_BYTES,
    FSCP_FRANKING_WRAP_NONCE_BYTES, FSCP_FRANKING_WRAP_SALT_BYTES, FrankCommitContextV1,
    FrankComplaintTupleV1, FrankTag, FrankVerificationV1, FrankingComplaintBundleInputV2,
    FrankingComplaintBundleV2, FrankingComplaintDisclosureInputV1, FrankingComplaintDisclosureV1,
    FrankingComplaintMissingFieldV1, FrankingComplaintVerdictV1, FrankingDisclosureSealV1,
    FrankingError, FrankingKey, FrankingReportV1, FrankingReportV2, FrankingSealedReportV1,
    FrankingSealedReportV2, FrankingWrapAadParamsV1, FrankingWrapAadParamsV2, FrankingWrapTarget,
    FrankingWrappedKey, ServerFrankReceiptV1, assemble_franking_report_v1,
    assemble_franking_report_v2, decode_franking_complaint_bundle_v2,
    decode_franking_complaint_disclosure_v1, encode_franking_complaint_bundle_v2,
    encode_franking_complaint_disclosure_v1, frank_commit_input_v1, frank_tag_v1,
    franking_wrap_aad_v1, franking_wrap_aad_v2, fscp_franking_base64url_max_chars,
    open_franking_disclosure_v1, seal_franking_complaint_bundle_v2,
    seal_franking_complaint_disclosure_v1, seal_franking_disclosure_v1,
    unwrap_report_content_key_v1, unwrap_report_content_key_v2, verify_franked_complaint_v1,
    wrap_report_content_key_v1, wrap_report_content_key_v2,
};

/// `frankingReportBlockedByMissingReceipt` input shape.
#[derive(Debug, Clone, Copy)]
pub struct FrankingReportReceiptInput<'a> {
    /// `frankTagBase64Url` of the message, as delivered to the recipient.
    pub frank_tag_base64_url: Option<&'a str>,
    /// Whether the message arrived with its `serverFrankReceipt`.
    pub has_server_frank_receipt: bool,
}

/// `frankingReportBlockedByMissingReceipt`: tagged v1.1+ without a receipt — do
/// not complain.
///
/// §4.3 makes a missing receipt a *delivery* error, not a cryptographic verdict:
/// the server refused to attest transit, so there is nothing to prove. An
/// untagged v1 message has no receipt by design and stays reportable; its
/// complaint is handled as `unverifiable` (§4.7). A whitespace-only tag counts as
/// untagged, matching the empty check of the TypeScript SoT.
#[must_use]
pub fn franking_report_blocked_by_missing_receipt(input: FrankingReportReceiptInput<'_>) -> bool {
    input
        .frank_tag_base64_url
        .is_some_and(|tag| !tag.trim().is_empty())
        && !input.has_server_frank_receipt
}

/// Failure of [`parse_franked_plaintext_v1`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrankedPlaintextError {
    /// The tuple plaintext is not JSON at all (truncated, corrupted or not UTF-8).
    #[error("franking disclosure v1: plaintext кортежа не разбирается как JSON.")]
    InvalidJson,
    /// The JSON parses but is not an FSCP message plaintext.
    #[error(transparent)]
    Plaintext(#[from] PlaintextError),
}

/// `parseFrankedPlaintextV1`: complaint tuple plaintext bytes → message blocks.
///
/// Normalisation is [`normalize_fscp_message_plaintext`] — the very function the
/// recipient decryption path uses — so the reviewer sees the complainant's
/// message, not a second interpretation of it. Unknown block kinds become
/// `Unknown` placeholders, and unknown top-level fields (`pad`,
/// `frankingKeyBase64Url`, `replyTo`, …) do not reach the blocks.
///
/// # Errors
///
/// [`FrankedPlaintextError::InvalidJson`] when the bytes exceed
/// [`FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES`] or are not JSON, and
/// [`FrankedPlaintextError::Plaintext`] when the object is not a `blocks` (or
/// legacy `text`) plaintext.
pub fn parse_franked_plaintext_v1(
    plaintext_utf8: &[u8],
) -> Result<FscpMessagePlaintext, FrankedPlaintextError> {
    if plaintext_utf8.len() > FSCP_FRANKING_DISCLOSURE_MAX_PLAINTEXT_BYTES {
        return Err(FrankedPlaintextError::InvalidJson);
    }
    let parsed: Value =
        serde_json::from_slice(plaintext_utf8).map_err(|_| FrankedPlaintextError::InvalidJson)?;
    normalize_fscp_message_plaintext(&parsed).map_err(FrankedPlaintextError::from)
}
