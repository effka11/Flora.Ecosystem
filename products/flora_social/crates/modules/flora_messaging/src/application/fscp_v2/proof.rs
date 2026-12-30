//! Per-request device proof verification (`fscp_v2.md` §3.4; feature `fcs2`).
//!
//! A signed proof binds `(userUuid, deviceUuid, method, pathAndQuery, timestamp, nonce)` to the
//! active/pending signing keys of a device registered in the current primary v2 key epoch. The
//! service verifies the hybrid Ed25519 + ML-DSA-65 signature over the canonical preimage, checks
//! the timestamp skew, consumes the one-time nonce durably and reports the verified device so
//! HTTP handlers and middleware never trust a `deviceUuid` taken from a query/path/body alone.

use std::sync::Arc;

use flora_auth_contracts::{DeviceApprovalPolicy, TrustedDeviceVerifier};
use flora_messaging_contracts::DeviceKeyStatusV2;
use fscp_core::v2::device_proof::{
    DEVICE_REQUEST_PROOF_MAX_SKEW_SECONDS_V2, DeviceRequestProofFieldsV2,
    device_request_proof_preimage_v2, parse_device_request_proof_header_v2,
};
use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
use fscp_core::v2::ids::decode_base64url_strict_v2;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::application::fscp_v2::registry;
use crate::application::fscp_v2::types::FscpV2Store;

/// Request header carrying the signed per-request FCS-2 device proof.
pub const DEVICE_PROOF_HEADER: &str = "X-Flora-Device-Proof";

/// Device identity proved by a valid `X-Flora-Device-Proof` header of this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedV2Device {
    /// Authenticated account owner.
    pub user_uuid: Uuid,
    /// Device whose registered signing keys produced the proof.
    pub device_uuid: Uuid,
}

/// Why a device request proof was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceProofReject {
    /// The request requires a proof and the header is absent.
    Missing,
    /// The header is not the closed canonical JSON object or carries malformed fields.
    Malformed,
    /// The timestamp is outside the accepted clock skew window.
    Stale,
    /// No non-revoked device record of the current primary epoch matches the proof device.
    UnknownDevice,
    /// The hybrid signature does not verify over the exact request preimage.
    SignatureInvalid,
    /// This nonce was already consumed for the device (replay).
    Replayed,
    /// The proved device is not trusted while the account protects chats/history.
    NotTrusted,
    /// Store or port failure: fail closed.
    Internal(String),
}

impl DeviceProofReject {
    /// HTTP status of the refusal.
    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::Internal(_) => 500,
            _ => 403,
        }
    }

    /// Stable, non-secret description for the response body.
    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            Self::Missing => "Device proof is required.",
            Self::Malformed => "Device proof is malformed.",
            Self::Stale => "Device proof timestamp is outside the accepted window.",
            Self::UnknownDevice => "Device proof does not match a registered device.",
            Self::SignatureInvalid => "Device proof signature is invalid.",
            Self::Replayed => "Device proof was already used.",
            Self::NotTrusted => "Device is not trusted for this operation.",
            Self::Internal(_) => "Device proof verification is unavailable.",
        }
    }
}

/// Verifies per-request device proofs and exposes the account protection policy to the HTTP gate.
pub struct FscpV2DeviceProofService {
    store: Arc<dyn FscpV2Store>,
    device_approval_policy: Option<Arc<dyn DeviceApprovalPolicy>>,
    trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
}

impl FscpV2DeviceProofService {
    /// Bind the verifier to the v2 store and the Auth-owned protection ports.
    #[must_use]
    pub fn new(
        store: Arc<dyn FscpV2Store>,
        device_approval_policy: Option<Arc<dyn DeviceApprovalPolicy>>,
        trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
    ) -> Self {
        Self {
            store,
            device_approval_policy,
            trusted_devices,
        }
    }

    /// Verify one `X-Flora-Device-Proof` value against the exact request and consume its nonce.
    ///
    /// Checks, in order: closed header shape, device UUID, timestamp skew, a non-revoked device
    /// record in the current primary epoch, both signature halves over the canonical preimage,
    /// and the durable one-time nonce. Any failure is returned as a closed refusal; a store or
    /// port error is `Internal` (fail closed).
    pub async fn verify(
        &self,
        user_uuid: Uuid,
        method: &str,
        path_and_query: &str,
        header_value: &str,
        now: OffsetDateTime,
    ) -> Result<VerifiedV2Device, DeviceProofReject> {
        let header = parse_device_request_proof_header_v2(header_value.trim())
            .map_err(|_| DeviceProofReject::Malformed)?;
        let device_uuid =
            Uuid::parse_str(header.device_uuid.trim()).map_err(|_| DeviceProofReject::Malformed)?;
        if (now.unix_timestamp() - header.timestamp_unix_seconds).abs()
            > DEVICE_REQUEST_PROOF_MAX_SKEW_SECONDS_V2
        {
            return Err(DeviceProofReject::Stale);
        }
        let Some(primary_key_epoch_id) = self
            .store
            .current_primary_epoch(user_uuid)
            .await
            .map_err(DeviceProofReject::Internal)?
        else {
            return Err(DeviceProofReject::UnknownDevice);
        };
        let records = self
            .store
            .device_records(user_uuid, device_uuid)
            .await
            .map_err(DeviceProofReject::Internal)?;
        let record = records
            .iter()
            .find(|record| {
                record.key_epoch_id == primary_key_epoch_id
                    && record.status != DeviceKeyStatusV2::Revoked
            })
            .ok_or(DeviceProofReject::UnknownDevice)?;
        let bundle = registry::bundle_value(&record.bundle_canonical_json)
            .map_err(DeviceProofReject::Internal)?;
        let (ed25519_public_key, ml_dsa_65_public_key) =
            registry::bundle_signing_keys(&bundle).map_err(DeviceProofReject::Internal)?;
        let ed25519_public_key: [u8; 32] = ed25519_public_key
            .try_into()
            .map_err(|_| DeviceProofReject::UnknownDevice)?;
        let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
            method,
            path_and_query,
            timestamp_unix_seconds: header.timestamp_unix_seconds,
            nonce_base64_url: &header.nonce_base64_url,
        })
        .map_err(|_| DeviceProofReject::Malformed)?;
        let ed25519_signature = decode_base64url_strict_v2(&header.ed25519_signature_base64_url)
            .map_err(|_| DeviceProofReject::Malformed)?;
        let ed25519_signature: [u8; 64] = ed25519_signature
            .try_into()
            .map_err(|_| DeviceProofReject::Malformed)?;
        let ml_dsa_65_signature = decode_base64url_strict_v2(&header.ml_dsa65_signature_base64_url)
            .map_err(|_| DeviceProofReject::Malformed)?;
        verify_hybrid_signature_v2(
            &ed25519_public_key,
            &ml_dsa_65_public_key,
            preimage.as_bytes(),
            &ed25519_signature,
            &ml_dsa_65_signature,
        )
        .map_err(|_| DeviceProofReject::SignatureInvalid)?;

        // The nonce stays live for twice the skew window plus a safety margin: a proof accepted
        // near the future bound stays valid for another skew window, so the nonce must outlive it.
        let expires_at = now + Duration::seconds(DEVICE_REQUEST_PROOF_MAX_SKEW_SECONDS_V2 * 2 + 60);
        let fresh = self
            .store
            .consume_device_request_nonce(
                user_uuid,
                device_uuid,
                &header.nonce_base64_url,
                expires_at,
                now,
            )
            .await
            .map_err(DeviceProofReject::Internal)?;
        if !fresh {
            return Err(DeviceProofReject::Replayed);
        }
        Ok(VerifiedV2Device {
            user_uuid,
            device_uuid,
        })
    }

    /// Whether the account has a v2 primary key epoch (and therefore a device registry).
    ///
    /// A device proof can only exist for a registered device of the current primary epoch; an
    /// account without one keeps the legacy authenticated-session behavior.
    pub async fn has_primary_epoch(&self, user_uuid: Uuid) -> Result<bool, DeviceProofReject> {
        self.store
            .current_primary_epoch(user_uuid)
            .await
            .map(|epoch| epoch.is_some())
            .map_err(DeviceProofReject::Internal)
    }

    /// Whether the account protects history (history protection or stricter chat protection).
    pub async fn requires_history_protection(
        &self,
        user_uuid: Uuid,
    ) -> Result<bool, DeviceProofReject> {
        let Some(policy) = &self.device_approval_policy else {
            return Ok(false);
        };
        policy
            .requires_new_device_approval(user_uuid)
            .await
            .map_err(DeviceProofReject::Internal)
    }

    /// Whether the account denies reading/sending chats to untrusted devices.
    pub async fn requires_chat_protection(
        &self,
        user_uuid: Uuid,
    ) -> Result<bool, DeviceProofReject> {
        let Some(policy) = &self.device_approval_policy else {
            return Ok(false);
        };
        policy
            .requires_chat_protection(user_uuid)
            .await
            .map_err(DeviceProofReject::Internal)
    }

    /// Whether `device_uuid` is trusted for the account (fail closed without a verifier).
    pub async fn is_trusted(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<bool, DeviceProofReject> {
        let Some(verifier) = &self.trusted_devices else {
            return Ok(false);
        };
        verifier
            .is_trusted_device(user_uuid, device_uuid)
            .await
            .map_err(DeviceProofReject::Internal)
    }
}
