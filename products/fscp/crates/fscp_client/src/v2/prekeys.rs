//! Pre-key lease verification and lease-failure recovery (`fscp_v2.md` §3.3,
//! D43/D55/D63).
//!
//! The sender leases exactly one one-time pre-key and receives the *published*
//! active bundle (full `oneTimePreKeys`) plus a lease descriptor in one
//! response. Before Encaps it must verify, in this order:
//!
//! 1. both bundle signatures and the account-identity binding (the single
//!    `fscp_core` verifier, via [`ActiveDeviceBundleV2`]);
//! 2. `bundle.userUuid/deviceUuid/deviceKeyId` equal the lease request fields;
//! 3. the leased `preKeyId` and its public halves are inside the signed
//!    `oneTimePreKeys` array (no mixing of a bundle from one issuance with an
//!    OPK from another);
//! 4. `lease.reservedByDeviceUuid == own deviceUuid`;
//! 5. `lease.expiresAt > now`;
//! 6. the account identity equals the cached/registry identity (D54 identity
//!    rebind rejection).
//!
//! An expired lease is never retried with the same `messageUuid`: the caller
//! re-leases with a fresh `messageUuid`, and falls back to the signed pre-key
//! when the pool/rate limit denies an OPK. The fallback carries a key-change
//! warning and records the residual risk.

use fscp_core::v2::parse_created_at_v2;
use serde_json::Value;
use uuid::Uuid;

use crate::v2::bundle::ActiveDeviceBundleV2;
use crate::v2::identity::{
    AccountIdentityPublicV2, IdentityBindingVerdictV2, classify_account_identity_binding_v2,
};

/// Lease TTL of one reserved one-time pre-key (`fscp_v2.md` §3.3).
pub const FSCP_V2_RESERVED_PREKEY_TTL_SECONDS: i64 = 600;

/// `GET .../epochs/{keyEpochId}/devices/{deviceId}/pre-key` body (D63).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreKeyLeaseRequestV2 {
    /// `recipientUserUuid`.
    pub recipient_user_uuid: Uuid,
    /// `recipientDeviceUuid`.
    pub recipient_device_uuid: Uuid,
    /// Requested `deviceKeyId` — the §4 step 0 trust anchor.
    pub recipient_device_key_id: Uuid,
    /// `idempotencyKey`; the same key returns the same lease/OPK (D43).
    pub idempotency_key: Uuid,
}

impl PreKeyLeaseRequestV2 {
    /// Request body with the exact §3.3 field names.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        serde_json::json!({
            "recipientUserUuid": self.recipient_user_uuid.to_string(),
            "recipientDeviceUuid": self.recipient_device_uuid.to_string(),
            "recipientDeviceKeyId": self.recipient_device_key_id.to_string(),
            "idempotencyKey": self.idempotency_key.to_string(),
        })
    }
}

/// What the sender expects from the lease response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseBundleExpectationV2 {
    /// `recipientUserUuid` from the lease request.
    pub recipient_user_uuid: Uuid,
    /// `recipientDeviceUuid` from the lease request.
    pub recipient_device_uuid: Uuid,
    /// `recipientDeviceKeyId` from the lease request.
    pub requested_device_key_id: Uuid,
    /// Own (sender) `deviceUuid`; must equal `reservedByDeviceUuid`.
    pub sender_device_uuid: Uuid,
    /// Local wall-clock time in Unix seconds.
    pub now_unix_seconds: i64,
}

/// Failure of lease-bundle verification.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PreKeyLeaseError {
    /// The published bundle failed signature/binding verification.
    #[error("pre-key lease: bundle rejected: {0}")]
    BundleRejected(String),
    /// The lease descriptor is missing a field or is malformed.
    #[error("pre-key lease: malformed field `{0}`")]
    Malformed(&'static str),
    /// `bundle.userUuid` differs from `recipientUserUuid`.
    #[error("pre-key lease: bundle user does not match the lease request")]
    UserMismatch,
    /// `bundle.deviceUuid` differs from `recipientDeviceUuid`.
    #[error("pre-key lease: bundle device does not match the lease request")]
    DeviceMismatch,
    /// `bundle.deviceKeyId` differs from the requested `deviceKeyId`.
    #[error("pre-key lease: bundle deviceKeyId does not match the lease request")]
    DeviceKeyIdMismatch,
    /// The leased `preKeyId` is not inside the signed `oneTimePreKeys`.
    #[error("pre-key lease: leased pre-key is not part of the signed bundle")]
    PreKeyNotInSignedBundle,
    /// The lease was reserved for another device.
    #[error("pre-key lease: lease is reserved for another device")]
    LeaseOwnerMismatch,
    /// `expiresAt` is not in the future.
    #[error("pre-key lease: lease has expired")]
    LeaseExpired,
    /// The account identity differs from the cached/registry identity (D54).
    #[error("pre-key lease: account identity rebind")]
    IdentityRebind,
}

impl PreKeyLeaseError {
    /// Stable reason code (`messaging.e2e.wire.*`-style, client-side).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::LeaseExpired => "prekey_lease_expired",
            Self::BundleRejected(_) | Self::IdentityRebind => "envelope_rejected",
            Self::Malformed(_)
            | Self::UserMismatch
            | Self::DeviceMismatch
            | Self::DeviceKeyIdMismatch
            | Self::PreKeyNotInSignedBundle
            | Self::LeaseOwnerMismatch => "prekey_lease_request_invalid",
        }
    }
}

/// A lease whose bundle, OPK inclusion, owner and expiry verified.
pub struct VerifiedPreKeyLeaseV2 {
    bundle: ActiveDeviceBundleV2,
    lease_id: Uuid,
    pre_key_id: Uuid,
    expires_at_unix_millis: i64,
}

impl VerifiedPreKeyLeaseV2 {
    /// The published active bundle (full `oneTimePreKeys`).
    #[must_use]
    pub fn bundle(&self) -> &ActiveDeviceBundleV2 {
        &self.bundle
    }

    /// `leaseId` — an idempotency handle, never a trust anchor.
    #[must_use]
    pub fn lease_id(&self) -> Uuid {
        self.lease_id
    }

    /// Leased one-time pre-key id.
    #[must_use]
    pub fn pre_key_id(&self) -> Uuid {
        self.pre_key_id
    }

    /// Leased pre-key id as the lowercase UUID string of the wire field.
    #[must_use]
    pub fn pre_key_id_string(&self) -> String {
        self.pre_key_id.to_string()
    }

    /// `expiresAt` in Unix milliseconds.
    #[must_use]
    pub fn expires_at_unix_millis(&self) -> i64 {
        self.expires_at_unix_millis
    }
}

impl core::fmt::Debug for VerifiedPreKeyLeaseV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VerifiedPreKeyLeaseV2")
            .field("lease_id", &self.lease_id)
            .field("pre_key_id", &self.pre_key_id)
            .field("expires_at_unix_millis", &self.expires_at_unix_millis)
            .finish_non_exhaustive()
    }
}

/// Verify one lease response before Encaps (`fscp_v2.md` §3.3/§4 step 0).
///
/// `bundle` is the published active bundle, `lease` the descriptor
/// (`leaseId`, `reservedByDeviceUuid`, `expiresAt`, `preKeyId`).
///
/// # Errors
///
/// [`PreKeyLeaseError`] per the checks above; the caller aborts and re-leases
/// rather than proceeding with a partially trusted issuance.
pub fn verify_prekey_lease_v2(
    bundle: &Value,
    lease: &Value,
    expectation: &LeaseBundleExpectationV2,
    known_account_identity: Option<&AccountIdentityPublicV2>,
) -> Result<VerifiedPreKeyLeaseV2, PreKeyLeaseError> {
    let active = ActiveDeviceBundleV2::verify(bundle)
        .map_err(|error| PreKeyLeaseError::BundleRejected(error.to_string()))?;

    if active.user_uuid() != expectation.recipient_user_uuid {
        return Err(PreKeyLeaseError::UserMismatch);
    }
    if active.device_uuid() != expectation.recipient_device_uuid {
        return Err(PreKeyLeaseError::DeviceMismatch);
    }
    if active.device_key_id() != expectation.requested_device_key_id {
        return Err(PreKeyLeaseError::DeviceKeyIdMismatch);
    }

    let identity = AccountIdentityPublicV2::from_verified_bundle(&active);
    if classify_account_identity_binding_v2(&identity, known_account_identity, None)
        == IdentityBindingVerdictV2::Rebind
    {
        return Err(PreKeyLeaseError::IdentityRebind);
    }

    let lease_id = uuid_field(lease, "leaseId")?;
    let reserved_by_device_uuid = uuid_field(lease, "reservedByDeviceUuid")?;
    let pre_key_id = uuid_field(lease, "preKeyId")?;
    let expires_at = lease
        .get("expiresAt")
        .and_then(Value::as_str)
        .ok_or(PreKeyLeaseError::Malformed("expiresAt"))?;
    let expires_at_unix_millis = parse_expires_at_millis(expires_at)?;

    if active.one_time_pre_key(&pre_key_id.to_string()).is_none() {
        return Err(PreKeyLeaseError::PreKeyNotInSignedBundle);
    }

    if reserved_by_device_uuid != expectation.sender_device_uuid {
        return Err(PreKeyLeaseError::LeaseOwnerMismatch);
    }
    if expires_at_unix_millis <= expectation.now_unix_seconds.saturating_mul(1000) {
        return Err(PreKeyLeaseError::LeaseExpired);
    }

    Ok(VerifiedPreKeyLeaseV2 {
        bundle: active,
        lease_id,
        pre_key_id,
        expires_at_unix_millis,
    })
}

fn uuid_field(value: &Value, field: &'static str) -> Result<Uuid, PreKeyLeaseError> {
    let raw = value
        .get(field)
        .and_then(Value::as_str)
        .ok_or(PreKeyLeaseError::Malformed(field))?;
    let parsed = Uuid::parse_str(raw).map_err(|_| PreKeyLeaseError::Malformed(field))?;
    if parsed.to_string() != raw {
        return Err(PreKeyLeaseError::Malformed(field));
    }
    Ok(parsed)
}

fn parse_expires_at_millis(expires_at: &str) -> Result<i64, PreKeyLeaseError> {
    parse_created_at_v2(expires_at).map_err(|_| PreKeyLeaseError::Malformed("expiresAt"))
}

/// Why a lease attempt did not produce a usable OPK.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LeaseFailureV2 {
    /// The lease TTL elapsed before send (`prekey_lease_expired`).
    Expired,
    /// The lease rate limit denied a new OPK.
    RateLimited,
    /// The recipient's pool has no available one-time pre-key.
    NoPreKeyAvailable,
}

/// How the sender continues after a failed lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LeaseRecoveryV2 {
    /// Re-lease with a fresh `messageUuid`; the old wire must not be reused.
    ReLease {
        /// Fresh `messageUuid` for the retried send.
        message_uuid: Uuid,
    },
    /// Send with `oneTimePreKeyId = null`, recording the key-change warning
    /// and residual risk (§6.5).
    SignedPreKeyFallback {
        /// `messageUuid` of the send that uses the fallback.
        message_uuid: Uuid,
        /// The UI must show the key-change warning.
        key_change_warning: bool,
        /// The caller must record the residual risk.
        residual_risk_recorded: bool,
    },
}

/// Decide between re-lease and signed-pre-key fallback.
///
/// An expired lease is re-leased with a *new* `messageUuid` while OPKs are
/// available; any denial (rate limit, empty pool) falls back to the signed
/// pre-key instead of blocking the send.
#[must_use]
pub fn lease_failure_recovery_v2(
    failure: LeaseFailureV2,
    one_time_pre_key_available: bool,
    rate_limited: bool,
    regenerated_message_uuid: Uuid,
) -> LeaseRecoveryV2 {
    if failure == LeaseFailureV2::Expired && one_time_pre_key_available && !rate_limited {
        return LeaseRecoveryV2::ReLease {
            message_uuid: regenerated_message_uuid,
        };
    }
    LeaseRecoveryV2::SignedPreKeyFallback {
        message_uuid: regenerated_message_uuid,
        key_change_warning: true,
        residual_risk_recorded: true,
    }
}
