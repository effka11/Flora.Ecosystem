//! Reviewer-side disclosure and bundle façade — parity with
//! `products/fscp/ts/src/franking_disclosure.ts` (franking.md §4.4, §4.6, §4.7).
//!
//! `fscp-crypto::franking` owns every byte here: encoding, decoding, sealing,
//! opening, the §4.4 verification order and the §4.7 `unverifiable` policy. This
//! module adds only what the TypeScript reviewer module adds on top of it:
//!
//! - the decrypted blocks next to the verdict ([`FscpMessagePlaintext`], `None`
//!   when the complainant attached bytes that are not an FSCP plaintext), parsed
//!   with [`parse_franked_plaintext_v1`] — the same normaliser the recipient path
//!   uses, so the reviewer sees the message the complainant saw;
//! - a `sealed` input in either form the API hands out: raw `nonce ‖ ciphertext`
//!   bytes or the base64url of `disclosureCiphertext`;
//! - one verdict per bundle element and no aggregate result, so an `unverifiable`
//!   message cannot be masked by successful siblings.
//!
//! No I/O and no ambient clock or entropy: the caller supplies the report content
//! key (`unwrap_report_content_key_v1`/`_v2`) and the server public key from the
//! transparency log. Attachments are fetched and decrypted by the consumer (§4.6).
//!
//! Spec: `documents/security/franking.md` §4.4, §4.6, §4.7.

use fscp_crypto::aead::AeadKey;
use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519PublicKey;
use fscp_crypto::franking::{
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FrankComplaintTupleV1, FrankingComplaintBundleV2,
    FrankingComplaintDisclosureV1, FrankingComplaintReviewV1 as CryptoComplaintReviewV1,
    FrankingComplaintVerdictV1, FrankingError,
    review_franking_complaint_bundle_v2 as crypto_review_bundle,
    review_franking_complaint_disclosure_v1 as crypto_review_disclosure,
    review_franking_complaint_record_v1 as crypto_review_record,
};

use crate::franking::parse_franked_plaintext_v1;
use crate::plaintext::FscpMessagePlaintext;

/// One reviewed complaint (`FrankingComplaintReviewV1`).
#[derive(Debug, Clone)]
pub struct FrankingComplaintReviewV1 {
    /// The tuple as the complainant delivered it.
    pub disclosure: FrankingComplaintDisclosureV1,
    /// §4.4 tuple; `None` when the complaint is `unverifiable` or carries bytes
    /// that cannot form a tuple at all.
    pub tuple: Option<FrankComplaintTupleV1>,
    /// Blocks for the reviewer; `None` when the attached bytes are not an FSCP
    /// plaintext — the verdict stays visible either way.
    pub plaintext: Option<FscpMessagePlaintext>,
    pub verification: FrankingComplaintVerdictV1,
}

/// A reviewed bundle (`FrankingComplaintBundleReviewV2`): one independent tuple,
/// plaintext and verdict per element.
#[derive(Debug, Clone)]
pub struct FrankingComplaintBundleReviewV2 {
    pub bundle: FrankingComplaintBundleV2,
    pub messages: Vec<FrankingComplaintReviewV1>,
}

/// Review one already-decoded disclosure (`reviewFrankingComplaintRecordV1`).
///
/// Same verdict and blocks as [`review_franking_complaint_disclosure_v1`] for a
/// record the caller already holds — for example one decoded with
/// [`decode_franking_complaint_disclosure_v1`](fscp_crypto::franking::decode_franking_complaint_disclosure_v1).
///
/// # Errors
///
/// [`FrankingError`] when a field that passed the schema is not a parseable UUID
/// (unreachable for decoded records) or the plaintext field is not base64url.
pub fn review_franking_complaint_record_v1(
    disclosure: FrankingComplaintDisclosureV1,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintReviewV1, FrankingError> {
    crypto_review_record(disclosure, server_franking_public_key).map(project_review)
}

/// `sealed` + `reportContentKey` + server public key → disclosure, tuple, blocks
/// and verdict.
///
/// # Errors
///
/// [`FrankingError`] from the AEAD (wrong key or tampered `sealed`), the bundle or
/// disclosure schema, or a plaintext field outside canonical base64url.
pub fn review_franking_complaint_disclosure_v1(
    sealed: &[u8],
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintReviewV1, FrankingError> {
    crypto_review_disclosure(sealed, report_content_key, server_franking_public_key)
        .map(project_review)
}

/// [`review_franking_complaint_disclosure_v1`] for the base64url form of
/// `disclosureCiphertext` the API returns.
///
/// # Errors
///
/// [`FrankingError::TooLong`] when the string exceeds
/// [`FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS`], [`FrankingError::Crypto`] when the string
/// is not canonical base64url, plus everything the byte form reports.
pub fn review_franking_complaint_disclosure_v1_from_base64_url(
    sealed_base64_url: &str,
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintReviewV1, FrankingError> {
    review_franking_complaint_disclosure_v1(
        &sealed_bytes(sealed_base64_url)?,
        report_content_key,
        server_franking_public_key,
    )
}

/// Open one bundle seal and review every element independently.
///
/// There is deliberately no aggregate verdict: one `unverifiable` element must
/// not be masked by successful siblings.
///
/// # Errors
///
/// [`FrankingError`] from the AEAD or the schema, and [`FrankingError::Crypto`]
/// for a plaintext field outside canonical base64url.
pub fn review_franking_complaint_bundle_v2(
    sealed: &[u8],
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintBundleReviewV2, FrankingError> {
    let reviewed = crypto_review_bundle(sealed, report_content_key, server_franking_public_key)?;
    Ok(FrankingComplaintBundleReviewV2 {
        bundle: reviewed.bundle,
        messages: reviewed.messages.into_iter().map(project_review).collect(),
    })
}

/// [`review_franking_complaint_bundle_v2`] for the base64url form of
/// `disclosureCiphertext` the API returns.
///
/// # Errors
///
/// [`FrankingError::TooLong`] when the string exceeds
/// [`FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS`], [`FrankingError::Crypto`] when the string
/// is not canonical base64url, plus everything the byte form reports.
pub fn review_franking_complaint_bundle_v2_from_base64_url(
    sealed_base64_url: &str,
    report_content_key: &AeadKey,
    server_franking_public_key: &Ed25519PublicKey,
) -> Result<FrankingComplaintBundleReviewV2, FrankingError> {
    review_franking_complaint_bundle_v2(
        &sealed_bytes(sealed_base64_url)?,
        report_content_key,
        server_franking_public_key,
    )
}

fn sealed_bytes(sealed_base64_url: &str) -> Result<Vec<u8>, FrankingError> {
    if sealed_base64_url.len() > FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS {
        return Err(FrankingError::TooLong {
            field: "franking disclosure base64url",
            maximum: FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS,
            actual: sealed_base64_url.len(),
        });
    }
    base64url::decode(sealed_base64_url).map_err(FrankingError::from)
}

/// Attach the reviewer-facing blocks to a verdict the crypto layer already made.
fn project_review(reviewed: CryptoComplaintReviewV1) -> FrankingComplaintReviewV1 {
    let plaintext = reviewer_plaintext(&reviewed.disclosure);
    FrankingComplaintReviewV1 {
        disclosure: reviewed.disclosure,
        tuple: reviewed.tuple,
        plaintext,
        verification: reviewed.verification,
    }
}

/// `parseFrankedPlaintextV1` of `plaintextUtf8Base64Url`, with the TypeScript
/// tolerance: unreadable bytes yield `None` instead of hiding the verdict.
fn reviewer_plaintext(disclosure: &FrankingComplaintDisclosureV1) -> Option<FscpMessagePlaintext> {
    let bytes = base64url::decode(&disclosure.plaintext_utf8_base64_url).ok()?;
    parse_franked_plaintext_v1(&bytes).ok()
}
