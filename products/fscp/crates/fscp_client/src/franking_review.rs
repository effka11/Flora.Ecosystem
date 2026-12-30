//! Own-device franking disclosure review — parity with
//! `reviewFrankingDisclosureWithIdentityFromResponses` in
//! `packages/flora_client_core/src/api/franking.ts`.
//!
//! A reviewer receives the disclosure ciphertext, the per-device wraps and the
//! `wrapTargets.ownItems` roster. The TypeScript reviewer derives its agreement public key,
//! matches it against the roster, finds the wrap of that device and only then unwraps the report
//! key. [`review_franking_disclosure`] is that composition in Rust, so the agreement private key
//! never has to cross into JavaScript:
//!
//! 1. derive the profile's agreement public key ([`agreement_public_key_base64_url`]) and match it
//!    against the first `ownItems` entry;
//! 2. find the disclosure wrap whose `deviceUuid` equals the matched item's device;
//! 3. unwrap the report content key with this profile's agreement secret;
//! 4. open and review the disclosure, returning the blocks and the verdict.
//!
//! No I/O and no ambient clock or entropy: the caller supplies the material and every wire
//! fragment. Blocks are the FSCP plaintext model (`FscpMessageBlock`), parsed by the same
//! normaliser the recipient path uses.
//!
//! Spec: `documents/security/franking.md` §4.4, §4.7.

use fscp_crypto::base64url;
use fscp_crypto::ed25519::Ed25519PublicKey;
use fscp_crypto::franking::{
    FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS, FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS,
    FrankingComplaintMissingFieldV1, FrankingComplaintVerdictV1, unwrap_report_content_key_v1,
};
use fscp_crypto::x25519::X25519SecretKey;

use crate::franking_disclosure::review_franking_complaint_disclosure_v1_from_base64_url;
use crate::local_material::{FscpLocalMaterial, agreement_public_key_base64_url};
use crate::plaintext::FscpMessageBlock;

/// Cap on `wraps[]` rows one review accepts (reporter devices, viewers and forwards).
pub const FSCP_FRANKING_MAX_WRAP_ROWS: usize = 256;
/// Cap on `wrapTargets.ownItems` rows one review accepts.
pub const FSCP_FRANKING_MAX_OWN_ITEM_ROWS: usize = 256;
/// Cap on UUID-shaped review fields; a UUID is 36 chars, and the device compare trims and
/// case-folds, so the cap leaves headroom for surrounding whitespace.
pub const FSCP_FRANKING_MAX_UUID_CHARS: usize = 64;
/// Cap on base64url public-key fields; a 32-byte key encodes to 43 chars, and the matched
/// roster key is trimmed before the compare.
pub const FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS: usize = 64;

/// One disclosure wrap as the API returns it (`wraps[].deviceUuid` / `.wrappedKey`).
#[derive(Debug, Clone, Copy)]
pub struct FrankingReviewWrapRef<'a> {
    pub device_uuid: &'a str,
    pub wrapped_key: &'a str,
}

/// One entry of `serverKey.wrapTargets.ownItems`.
#[derive(Debug, Clone, Copy)]
pub struct FrankingReviewOwnItem<'a> {
    pub device_uuid: &'a str,
    pub agreement_public_key_base64_url: &'a str,
}

/// Reviewer inputs: the report scope, the disclosure and the roster to match against.
#[derive(Debug, Clone, Copy)]
pub struct FrankingReviewParams<'a> {
    pub persisted_message_uuid: &'a str,
    pub viewer_user_uuid: &'a str,
    pub disclosure_ciphertext: &'a str,
    pub wraps: &'a [FrankingReviewWrapRef<'a>],
    pub own_items: &'a [FrankingReviewOwnItem<'a>],
    pub server_franking_public_key_base64_url: &'a str,
}

/// Verdict for the reviewer: the crypto result without the tuple payload.
///
/// Mirrors [`fscp_crypto::franking::FrankingComplaintVerdictV1`] minus the commit and receipt
/// strings the screen does not render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrankingReviewVerdict {
    /// Commit and receipt both check out.
    Verified,
    /// The complaint contradicts the franking commit — show the blocks, refuse the report.
    CommitMismatch,
    /// The server receipt does not verify — show the blocks, refuse the report.
    ReceiptSignatureInvalid,
    /// The complaint lacks the tuple members a cryptographic check needs (§4.7).
    Unverifiable {
        missing: Vec<FrankingComplaintMissingFieldV1>,
    },
}

/// One reviewed disclosure: the blocks for display (when the plaintext parses) and the verdict.
#[derive(Debug, Clone)]
pub struct FrankingReviewResult {
    pub blocks: Option<Vec<FscpMessageBlock>>,
    pub verdict: FrankingReviewVerdict,
}

/// Failure of [`review_franking_disclosure`]; no underlying message crosses this boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrankingReviewError {
    /// No `ownItems` entry matches this profile's agreement key, or no wrap matches that device.
    #[error("no franking disclosure wrap is addressed to this device")]
    NoDeviceWrap,
    /// The server franking public key is not 32 bytes of canonical base64url.
    #[error("the server franking public key is not a 32-byte base64url Ed25519 key")]
    InvalidServerKey,
    /// The own wrap did not unwrap for this profile (wrong key, scope or tampered bytes).
    #[error("the franking disclosure wrap did not unwrap for this profile")]
    WrapRejected,
    /// The disclosure did not open with the recovered report key or violated its schema.
    #[error("the franking disclosure did not open or review")]
    InvalidDisclosure,
    /// The review input exceeds the roster row or field length caps.
    #[error("the franking review input exceeds its size caps")]
    InputTooLarge,
}

/// Match the profile's agreement key against `ownItems`, unwrap the own wrap and review the
/// disclosure.
///
/// # Errors
///
/// [`FrankingReviewError::NoDeviceWrap`] when the roster carries no matching public key or no wrap
/// for the matched device, [`FrankingReviewError::WrapRejected`] when the wrap does not open,
/// [`FrankingReviewError::InvalidServerKey`] for a malformed server key,
/// [`FrankingReviewError::InvalidDisclosure`] when the sealed disclosure or its plaintext is
/// rejected, and [`FrankingReviewError::InputTooLarge`] when the roster rows or fields exceed the
/// caps in this module.
pub fn review_franking_disclosure(
    material: &FscpLocalMaterial,
    params: &FrankingReviewParams<'_>,
) -> Result<FrankingReviewResult, FrankingReviewError> {
    if !review_params_in_bounds(params) {
        return Err(FrankingReviewError::InputTooLarge);
    }
    let identity_public_key = agreement_public_key_base64_url(material);
    let own_item = params
        .own_items
        .iter()
        .find(|item| item.agreement_public_key_base64_url.trim() == identity_public_key)
        .ok_or(FrankingReviewError::NoDeviceWrap)?;
    let wrap = params
        .wraps
        .iter()
        .find(|wrap| same_device_uuid(wrap.device_uuid, own_item.device_uuid))
        .ok_or(FrankingReviewError::NoDeviceWrap)?;

    let agreement_secret = X25519SecretKey::from_bytes(*material.agreement_private_key());
    // The wrap row carries the AAD scope it was sealed with, exactly as the TypeScript reviewer
    // passes `wrap.deviceUuid` into `unwrapReportContentKeyV1`.
    let report_content_key = unwrap_report_content_key_v1(
        wrap.wrapped_key,
        params.persisted_message_uuid,
        params.viewer_user_uuid,
        wrap.device_uuid,
        &agreement_secret,
    )
    .map_err(|_| FrankingReviewError::WrapRejected)?;

    let server_public_key = Ed25519PublicKey::from_slice(
        &base64url::decode(params.server_franking_public_key_base64_url)
            .map_err(|_| FrankingReviewError::InvalidServerKey)?,
    )
    .map_err(|_| FrankingReviewError::InvalidServerKey)?;

    let reviewed = review_franking_complaint_disclosure_v1_from_base64_url(
        params.disclosure_ciphertext,
        &report_content_key,
        &server_public_key,
    )
    .map_err(|_| FrankingReviewError::InvalidDisclosure)?;

    Ok(FrankingReviewResult {
        blocks: reviewed.plaintext.map(|plaintext| plaintext.blocks),
        verdict: review_verdict(reviewed.verification),
    })
}

fn review_params_in_bounds(params: &FrankingReviewParams<'_>) -> bool {
    params.persisted_message_uuid.len() <= FSCP_FRANKING_MAX_UUID_CHARS
        && params.viewer_user_uuid.len() <= FSCP_FRANKING_MAX_UUID_CHARS
        && params.server_franking_public_key_base64_url.len()
            <= FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS
        && params.disclosure_ciphertext.len() <= FSCP_FRANKING_DISCLOSURE_MAX_BASE64URL_CHARS
        && params.wraps.len() <= FSCP_FRANKING_MAX_WRAP_ROWS
        && params.own_items.len() <= FSCP_FRANKING_MAX_OWN_ITEM_ROWS
        && params.wraps.iter().all(|row| {
            row.device_uuid.len() <= FSCP_FRANKING_MAX_UUID_CHARS
                && row.wrapped_key.len() <= FSCP_FRANKING_WRAP_MAX_BASE64URL_CHARS
        })
        && params.own_items.iter().all(|item| {
            item.device_uuid.len() <= FSCP_FRANKING_MAX_UUID_CHARS
                && item.agreement_public_key_base64_url.len()
                    <= FSCP_FRANKING_MAX_PUBLIC_KEY_BASE64URL_CHARS
        })
}

fn same_device_uuid(left: &str, right: &str) -> bool {
    left.trim().eq_ignore_ascii_case(right.trim())
}

fn review_verdict(verdict: FrankingComplaintVerdictV1) -> FrankingReviewVerdict {
    match verdict {
        FrankingComplaintVerdictV1::Verified { .. } => FrankingReviewVerdict::Verified,
        FrankingComplaintVerdictV1::CommitMismatch => FrankingReviewVerdict::CommitMismatch,
        FrankingComplaintVerdictV1::ReceiptSignatureInvalid => {
            FrankingReviewVerdict::ReceiptSignatureInvalid
        }
        FrankingComplaintVerdictV1::Unverifiable { missing } => {
            FrankingReviewVerdict::Unverifiable { missing }
        }
    }
}
