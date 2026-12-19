//! Device bundle v2: pending enrollment, approve v2, active bundle update
//! (`fscp_v2.md` §3.2–§3.4; D20/D30/D34/D42/D54).
//!
//! `PUT .../epochs/{keyEpochId}/devices/{deviceId}/bundle` — единственный путь
//! пополнения OPK-пула и ротации `previewKey`: active bundle принимается только с
//! `bundleRevision == stored + 1`, pending bundle этим эндпоинтом не обновляется.
//! Approve v2 проверяет **обе** гибридные подписи active-устройства той же epoch
//! над canonical payload §3.4 против сохранённого signing key; server-side TOFU
//! отсутствует. Pending cap 16 / TTL 24 h применяется на enroll (§3.3).

use std::sync::Arc;

use flora_auth_contracts::{DeviceApprovalPolicy, StepUpTokenVerifier, TrustedDeviceVerifier};
use flora_messaging_contracts::{
    ApproveDeviceResponseDto, ApproveDeviceV2RequestDto, AutoApproveConsentV2RequestDto,
    DeviceKeyStatusV2, FSCP_V2_MAX_DEVICE_BUNDLE_BYTES, FSCP_V2_MAX_ONE_TIME_PREKEYS,
    FscpV2ErrorCode, PendingDevicesV2Dto, UserDeviceKeyV2Dto, UserDeviceRefV2Dto, UserDevicesV2Dto,
};
use flora_shared::time_fmt::format_utc_millis;
use fscp_core::v2::bundle::{DEVICE_KEY_BUNDLE_DOMAIN, verify_active_device_bundle_v2};
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
use fscp_core::v2::ids::{decode_base64url_strict_v2, device_key_id_v2};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::error::{FscpV2LifecycleReject, lifecycle_internal};
use crate::application::fscp_v2::registry::{self, PendingAdmission};
use crate::application::fscp_v2::step_up::StepUpGate;
use crate::application::fscp_v2::types::{
    FscpV2ApproveOutcome, FscpV2ApproveWrite, FscpV2DeviceBundleOutcome, FscpV2DeviceBundleWrite,
    FscpV2DeviceRecord, FscpV2EpochIdentity, FscpV2Store,
};
use crate::infrastructure::{AutoApproveConsents, E2eProofTokens};

/// Canonical payload §3.4:
///
/// ```text
/// flora.messaging.device-approve.v2 | userUuid | keyEpochId | newDeviceUuid |
/// approvingDeviceUuid | newDeviceKeyId | newDeviceSigningEd25519PublicKey |
/// newDeviceSigningMlDsa65PublicKey
/// ```
pub const DEVICE_APPROVE_DOMAIN_V2: &str = "flora.messaging.device-approve.v2";

/// Причина отказа, которую store возвращает для active-bundle publish.
fn approve_required() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::BadRequest(
        "an approved device record (approve v2) is required before an active bundle.".into(),
    )
}

fn bundle_revision_conflict() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Code(FscpV2ErrorCode::DevicesBundleRevisionConflict)
}

fn identity_conflict() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupIdentityConflict)
}

fn approval_signature_invalid(detail: impl Into<String>) -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.devices.approval_signature_invalid",
        status: 400,
    }
    .detail(detail)
}

/// `404` with the stable §16/D70 code `messaging.e2e.devices.approval_not_found`:
/// the request is always owner-scoped, so another account's record is never
/// revealed.
fn approval_not_found() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::LegacyCode {
        code: "messaging.e2e.devices.approval_not_found",
        status: 404,
    }
}

/// Response of `GET .../devices/{deviceId}/approve` (G1): the exact shape the
/// pending-target D2D client adapter parses. Carries only public keys and the
/// approve signature the server has already verified.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceApprovalV2ResponseDto {
    pub approving_device_uuid: Uuid,
    pub new_device_key_id: Uuid,
    pub new_device_signing_ed25519_public_key_base64_url: String,
    pub new_device_signing_ml_dsa65_public_key_base64_url: String,
    pub approval_signature_base64_url: String,
    pub approval_ml_dsa65_signature_base64_url: String,
    pub approved_at: String,
}

/// Response of `GET .../epochs/{keyEpochId}/devices/{deviceUuid}`: the stored
/// published bundle and the server-side lifecycle status beside it (§3.2).
#[derive(Debug, Clone, serde::Serialize)]
pub struct DeviceBundleV2ResponseDto {
    pub status: &'static str,
    pub bundle: Value,
}

/// Pending/approve/active-bundle v2 устройства.
pub struct FscpV2DeviceService {
    store: Arc<dyn FscpV2Store>,
    tokens: Arc<E2eProofTokens>,
    step_up: StepUpGate,
    auto_approve_consents: Arc<AutoApproveConsents>,
    device_approval_policy: Option<Arc<dyn DeviceApprovalPolicy>>,
    trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
}

impl FscpV2DeviceService {
    pub fn new(
        store: Arc<dyn FscpV2Store>,
        tokens: Arc<E2eProofTokens>,
        step_up: Option<Arc<dyn StepUpTokenVerifier>>,
        auto_approve_consents: Arc<AutoApproveConsents>,
    ) -> Self {
        Self {
            store,
            tokens,
            step_up: StepUpGate::new(step_up),
            auto_approve_consents,
            device_approval_policy: None,
            trusted_devices: None,
        }
    }

    /// Attach the Auth-owned account setting port. Without it new devices
    /// always require an approval record (fail closed).
    #[must_use]
    pub fn with_device_approval_policy(
        mut self,
        policy: Option<Arc<dyn DeviceApprovalPolicy>>,
    ) -> Self {
        self.device_approval_policy = policy;
        self
    }

    pub fn with_trusted_device_verifier(
        mut self,
        verifier: Option<Arc<dyn TrustedDeviceVerifier>>,
    ) -> Self {
        self.trusted_devices = verifier;
        self
    }

    /// `PUT .../devices/{deviceId}/bundle` (D42). `now` — серверное время.
    pub async fn put_bundle(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
        bundle: UserDeviceKeyV2Dto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        self.require_write_state(user_uuid).await?;
        let value = validate_bundle_shape(&bundle, user_uuid, key_epoch_id, device_uuid)?;
        let canonical = canonical_json_v2_bytes(&value)
            .map_err(|error| lifecycle_internal(format!("device bundle canonical: {error}")))?;
        let canonical_json =
            String::from_utf8(canonical).map_err(|error| lifecycle_internal(error.to_string()))?;

        let epochs = self
            .store
            .epoch_records(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(epoch) = epochs
            .iter()
            .find(|epoch| epoch.key_epoch_id == key_epoch_id)
        else {
            return Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::KeyBackupEpochMismatch,
            ));
        };

        let records = self
            .store
            .device_records(user_uuid, device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let existing = records
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id);

        let active = bundle.account_identity.is_some();
        let account_identity = if active {
            let verified = verify_active_device_bundle_v2(&value).map_err(|error| {
                FscpV2LifecycleReject::BadRequest(format!("active bundle: {error}"))
            })?;
            if verified.device_key_id != bundle.device_key_id
                || verified.key_epoch_id != key_epoch_id
                || verified.user_uuid != user_uuid
            {
                return Err(FscpV2LifecycleReject::BadRequest(
                    "verified bundle ids do not match the request.".into(),
                ));
            }
            let (ed25519, ml_dsa65) =
                registry::bundle_account_identity_keys(&value).map_err(lifecycle_internal)?;
            if ed25519 != epoch.ed25519_public_key_base64_url
                || ml_dsa65 != epoch.ml_dsa65_public_key_base64_url
            {
                // D54: другая identity для того же (user, epoch) — rebind.
                return Err(identity_conflict());
            }
            Some(FscpV2EpochIdentity {
                ed25519_public_key_base64_url: ed25519,
                ml_dsa65_public_key_base64_url: ml_dsa65,
            })
        } else {
            verify_pending_bundle_signature(&value, &bundle)?;
            None
        };

        // Revision- и state-правила §3.2/§3.4 (store повторяет их под блокировкой).
        let reuse_identity = match (existing, active) {
            (None, false) => {
                if bundle.bundle_revision != 1 {
                    return Err(bundle_revision_conflict());
                }
                match registry::pending_admission(
                    &self
                        .store
                        .pending_devices(user_uuid, key_epoch_id)
                        .await
                        .map_err(lifecycle_internal)?,
                    now,
                ) {
                    PendingAdmission::LimitExceeded => {
                        return Err(FscpV2LifecycleReject::Code(
                            FscpV2ErrorCode::DevicesPendingLimitExceeded,
                        ));
                    }
                    PendingAdmission::Allowed => Vec::new(),
                    PendingAdmission::AllowedAfterReaping(stale) => stale,
                }
            }
            (None, true) => {
                return Err(FscpV2LifecycleReject::BadRequest(
                    "an active bundle requires a pending enrollment row.".into(),
                ));
            }
            (Some(record), false) => {
                let _ = record;
                return Err(bundle_revision_conflict());
            }
            (Some(record), true) => {
                if record.status == DeviceKeyStatusV2::Revoked {
                    return Err(bundle_revision_conflict());
                }
                if record.status == DeviceKeyStatusV2::Pending {
                    // Pending → active: revision не меняется (D30), device-поля
                    // (signing/identity DH/SPK) — те же, что approve привязал (§3.2).
                    if bundle.bundle_revision != record.bundle_revision {
                        return Err(bundle_revision_conflict());
                    }
                    let stored = registry::bundle_value(&record.bundle_canonical_json)
                        .map_err(lifecycle_internal)?;
                    if !registry::bundle_device_fields_equal(&stored, &value) {
                        return Err(FscpV2LifecycleReject::BadRequest(
                            "device keys must not change between the pending and active bundle (§3.2)."
                                .into(),
                        ));
                    }
                } else {
                    if bundle.bundle_revision != record.bundle_revision + 1 {
                        return Err(bundle_revision_conflict());
                    }
                    reject_active_key_change(record, &value)?;
                }
                require_signed_pre_key_unchanged(record, &value)?;
                Vec::new()
            }
        };

        let (require_history_protection, require_chat_protection) =
            match &self.device_approval_policy {
                Some(policy) => (
                    policy
                        .requires_new_device_approval(user_uuid)
                        .await
                        .map_err(lifecycle_internal)?,
                    policy
                        .requires_chat_protection(user_uuid)
                        .await
                        .map_err(lifecycle_internal)?,
                ),
                None => (true, true),
            };

        let outcome = self
            .store
            .put_device_bundle(FscpV2DeviceBundleWrite {
                user_uuid,
                key_epoch_id,
                device_uuid,
                device_key_id: bundle.device_key_id,
                bundle_revision: bundle.bundle_revision,
                bundle_canonical_json: canonical_json,
                account_identity,
                active,
                // Either protection keeps a new device pending until a trusted device
                // approves it: activation needs the account identity keys that live in the
                // password-sealed key backup, which untrusted devices must not receive.
                allow_unapproved_activation: active
                    && !require_history_protection
                    && !require_chat_protection,
                trust_on_activation: active && !require_history_protection,
                reap: reuse_identity,
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        match outcome {
            FscpV2DeviceBundleOutcome::Written => Ok(()),
            FscpV2DeviceBundleOutcome::RevisionConflict => Err(bundle_revision_conflict()),
            FscpV2DeviceBundleOutcome::PendingLimitExceeded => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::DevicesPendingLimitExceeded,
            )),
            FscpV2DeviceBundleOutcome::EnrollmentRequired => {
                Err(FscpV2LifecycleReject::BadRequest(
                    "an active bundle requires a pending enrollment row.".into(),
                ))
            }
            FscpV2DeviceBundleOutcome::ApprovalMissing => Err(approve_required()),
            FscpV2DeviceBundleOutcome::IdentityConflict => Err(identity_conflict()),
        }
    }

    /// `GET .../devices/{deviceId}/approve` (G1). Authorization is account
    /// ownership: the read is always scoped by `user_uuid`, so another account
    /// gets `404` without an existence leak. FSM is not checked: this read-only
    /// path is also needed during `active_new_epoch`/`recovering`.
    pub async fn get_approval(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<DeviceApprovalV2ResponseDto, FscpV2LifecycleReject> {
        let stored = self
            .store
            .device_approval(user_uuid, device_uuid)
            .await
            .map_err(lifecycle_internal)?
            .ok_or_else(approval_not_found)?;
        Ok(DeviceApprovalV2ResponseDto {
            approving_device_uuid: stored.approving_device_uuid,
            new_device_key_id: stored.device_key_id,
            new_device_signing_ed25519_public_key_base64_url: stored
                .new_device_signing_ed25519_public_key_base64_url,
            new_device_signing_ml_dsa65_public_key_base64_url: stored
                .new_device_signing_ml_dsa65_public_key_base64_url,
            approval_signature_base64_url: stored.approval_signature_base64_url,
            approval_ml_dsa65_signature_base64_url: stored.approval_ml_dsa65_signature_base64_url,
            approved_at: format_utc_millis(stored.approved_at)
                .map_err(|error| lifecycle_internal(error.to_string()))?,
        })
    }

    /// `GET .../e2e/users/{userId}/devices` (FCS2-5a): the active devices of the
    /// recipient's current v2 primary epoch, used by the sender to address every
    /// device (§7 step 8). The read is not FSM-gated and not owner-scoped: an
    /// unknown account has no primary epoch and yields an empty set instead of
    /// `404`, so the endpoint never reveals account existence.
    pub async fn list_devices(&self, user_uuid: Uuid) -> Result<UserDevicesV2Dto, String> {
        let Some(primary_key_epoch_id) = self.store.current_primary_epoch(user_uuid).await? else {
            return Ok(UserDevicesV2Dto {
                primary_key_epoch_id: None,
                devices: Vec::new(),
            });
        };
        let devices = self
            .store
            .active_devices(user_uuid, primary_key_epoch_id)
            .await?
            .into_iter()
            .map(|device| UserDeviceRefV2Dto {
                device_uuid: device.device_uuid,
                device_key_id: device.device_key_id,
            })
            .collect();
        Ok(UserDevicesV2Dto {
            primary_key_epoch_id: Some(primary_key_epoch_id),
            devices,
        })
    }

    /// `GET .../epochs/{keyEpochId}/pending-devices` (owner-scoped): pending
    /// enrollments of `user_uuid` in `key_epoch_id` for the D2D source flow.
    /// `deviceKeyId` is derived server-side from `(user, device, epoch)` rather
    /// than read from stored JSON. `autoApproveDeviceUuids` carries the pending
    /// devices of the same epoch with a live consent at `now`, sorted by
    /// `deviceUuid`. An account/epoch without rows yields an empty list, never
    /// `404`.
    pub async fn list_pending_devices(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        now: OffsetDateTime,
    ) -> Result<PendingDevicesV2Dto, String> {
        let mut devices: Vec<UserDeviceRefV2Dto> = self
            .store
            .pending_devices(user_uuid, key_epoch_id)
            .await?
            .into_iter()
            .map(|device| UserDeviceRefV2Dto {
                device_uuid: device.device_uuid,
                device_key_id: device_key_id_v2(&user_uuid, &device.device_uuid, &key_epoch_id),
            })
            .collect();
        // Under history-only protection a new device activates untrusted; surface it in the
        // same pending list so a trusted device's auto-approve pass can mark it trusted.
        if let Some(verifier) = &self.trusted_devices {
            if self.store.current_primary_epoch(user_uuid).await? == Some(key_epoch_id) {
                let active = self.store.active_devices(user_uuid, key_epoch_id).await?;
                for device in active {
                    if devices
                        .iter()
                        .any(|entry| entry.device_uuid == device.device_uuid)
                    {
                        continue;
                    }
                    let trusted = verifier
                        .is_trusted_device(user_uuid, device.device_uuid)
                        .await?;
                    if !trusted {
                        devices.push(UserDeviceRefV2Dto {
                            device_uuid: device.device_uuid,
                            device_key_id: device_key_id_v2(
                                &user_uuid,
                                &device.device_uuid,
                                &key_epoch_id,
                            ),
                        });
                    }
                }
            }
        }
        devices.sort_by_key(|device| device.device_uuid);
        let auto_approve_device_uuids = devices
            .iter()
            .filter(|device| {
                self.auto_approve_consents.is_active(
                    user_uuid,
                    key_epoch_id,
                    device.device_uuid,
                    now,
                )
            })
            .map(|device| device.device_uuid)
            .collect();
        Ok(PendingDevicesV2Dto {
            devices,
            auto_approve_device_uuids,
        })
    }

    /// `POST .../epochs/{keyEpochId}/devices/{deviceUuid}/auto-approve-consent`
    /// (fcs2): records a 300 s in-process consent for a pending device of the
    /// caller after a fresh Auth step-up. Refusals write nothing.
    pub async fn register_auto_approve_consent(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
        request: AutoApproveConsentV2RequestDto,
        now: OffsetDateTime,
    ) -> Result<(), FscpV2LifecycleReject> {
        if request.step_up_token.trim().is_empty() {
            return Err(FscpV2LifecycleReject::BadRequest(
                "stepUpToken must not be empty.".into(),
            ));
        }
        self.require_write_state(user_uuid).await?;
        let records = self
            .store
            .device_records(user_uuid, device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(record) = records
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id)
        else {
            return Err(FscpV2LifecycleReject::NotFound(format!(
                "Device {device_uuid} not found for epoch {key_epoch_id}."
            )));
        };
        match record.status {
            DeviceKeyStatusV2::Pending => {}
            DeviceKeyStatusV2::Revoked => return Err(bundle_revision_conflict()),
            DeviceKeyStatusV2::Active => {
                return Err(FscpV2LifecycleReject::BadRequest(
                    "auto-approve consent requires a pending device.".into(),
                ));
            }
        }
        self.step_up
            .require_step_up(user_uuid, Some(request.step_up_token.as_str()))
            .await
            .map_err(FscpV2LifecycleReject::Code)?;
        self.auto_approve_consents
            .register(user_uuid, key_epoch_id, device_uuid, now);
        Ok(())
    }

    /// `GET .../epochs/{keyEpochId}/devices/{deviceUuid}`: owner-scoped read of
    /// one published bundle plus its lifecycle status for the D2D source flow.
    /// A foreign or unknown `(key_epoch_id, device_uuid)` yields `404` without
    /// an existence leak; broken stored JSON fails closed as an internal error.
    pub async fn get_device_bundle(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
    ) -> Result<DeviceBundleV2ResponseDto, FscpV2LifecycleReject> {
        let records = self
            .store
            .device_records(user_uuid, device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let record = records
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id)
            .ok_or_else(|| {
                FscpV2LifecycleReject::NotFound(format!(
                    "Device {device_uuid} not found for epoch {key_epoch_id}."
                ))
            })?;
        let bundle: Value = serde_json::from_str(&record.bundle_canonical_json)
            .map_err(|error| lifecycle_internal(format!("stored device bundle: {error}")))?;
        Ok(DeviceBundleV2ResponseDto {
            status: device_status_str(record.status),
            bundle,
        })
    }

    /// `POST .../devices/{deviceId}/approve` v2 (D30).
    pub async fn approve(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        device_uuid: Uuid,
        request: ApproveDeviceV2RequestDto,
        now: OffsetDateTime,
    ) -> Result<ApproveDeviceResponseDto, FscpV2LifecycleReject> {
        self.require_write_state(user_uuid).await?;
        if request.new_device_key_id.is_nil()
            || request
                .new_device_signing_ed25519_public_key_base64_url
                .is_empty()
            || request
                .new_device_signing_ml_dsa65_public_key_base64_url
                .is_empty()
        {
            return Err(FscpV2LifecycleReject::BadRequest(
                "newDeviceKeyId and both new device signing keys are required.".into(),
            ));
        }
        if request.approving_device_uuid == device_uuid {
            return Err(FscpV2LifecycleReject::BadRequest(
                "a device cannot approve itself.".into(),
            ));
        }

        // Approving-устройство: active в этой же epoch; ключи — из registry, не из тела.
        let approvers = self
            .store
            .device_records(user_uuid, request.approving_device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(approver) = approvers
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id && record.is_active())
        else {
            return Err(FscpV2LifecycleReject::Forbidden(
                "approving device must be active in this key epoch.".into(),
            ));
        };

        let approver_trusted = match &self.trusted_devices {
            Some(verifier) => verifier
                .is_trusted_device(user_uuid, request.approving_device_uuid)
                .await
                .map_err(lifecycle_internal)?,
            None => {
                self.store
                    .epoch_records(user_uuid)
                    .await
                    .map_err(lifecycle_internal)?
                    .iter()
                    .find(|epoch| epoch.is_primary)
                    .map(|epoch| epoch.key_epoch_id)
                    == Some(key_epoch_id)
            }
        };
        if !approver_trusted {
            return Err(FscpV2LifecycleReject::Forbidden(
                "approving device must be trusted in the current primary key epoch.".into(),
            ));
        }

        // Target: pending/active строка этой epoch.
        let targets = self
            .store
            .device_records(user_uuid, device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let Some(target) = targets
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id)
        else {
            return Err(FscpV2LifecycleReject::NotFound(format!(
                "Device {device_uuid} not found for epoch {key_epoch_id}."
            )));
        };
        if target.status == DeviceKeyStatusV2::Revoked {
            return Err(bundle_revision_conflict());
        }

        // Approve привязывает `newDeviceKeyId` + оба signing key к pending bundle.
        let target_bundle =
            registry::bundle_value(&target.bundle_canonical_json).map_err(lifecycle_internal)?;
        let (target_ed25519, target_ml_dsa) =
            registry::bundle_signing_keys(&target_bundle).map_err(lifecycle_internal)?;
        let approved_ed25519 =
            decode_base64url_strict_v2(&request.new_device_signing_ed25519_public_key_base64_url)
                .map_err(|_| approval_signature_invalid("ed25519 key is not base64url"))?;
        let approved_ml_dsa =
            decode_base64url_strict_v2(&request.new_device_signing_ml_dsa65_public_key_base64_url)
                .map_err(|_| approval_signature_invalid("ml-dsa-65 key is not base64url"))?;
        if target.device_key_id != request.new_device_key_id
            || target_ed25519 != approved_ed25519
            || target_ml_dsa != approved_ml_dsa
        {
            return Err(approval_signature_invalid(
                "approve does not match the stored pending bundle keys",
            ));
        }

        let payload = device_approve_payload(user_uuid, key_epoch_id, device_uuid, &request);
        let (approver_ed25519, approver_ml_dsa) = registry::bundle_signing_keys(
            &registry::bundle_value(&approver.bundle_canonical_json).map_err(lifecycle_internal)?,
        )
        .map_err(lifecycle_internal)?;
        let approver_ed25519: [u8; 32] = approver_ed25519
            .try_into()
            .map_err(|_| approval_signature_invalid("stored approver ed25519 key is malformed"))?;
        let signature_ed25519 = decode_base64url_strict_v2(&request.approval_signature_base64_url)
            .map_err(|_| approval_signature_invalid("approval signature is not base64url"))?;
        let signature_ed25519: [u8; 64] = signature_ed25519
            .try_into()
            .map_err(|_| approval_signature_invalid("approval signature has the wrong length"))?;
        let signature_ml_dsa = decode_base64url_strict_v2(
            &request.approval_ml_dsa65_signature_base64_url,
        )
        .map_err(|_| approval_signature_invalid("ml-dsa approval signature is not base64url"))?;
        verify_hybrid_signature_v2(
            &approver_ed25519,
            &approver_ml_dsa,
            payload.as_bytes(),
            &signature_ed25519,
            &signature_ml_dsa,
        )
        .map_err(approval_signature_invalid)?;

        let outcome = self
            .store
            .approve_device(FscpV2ApproveWrite {
                user_uuid,
                key_epoch_id,
                device_uuid,
                device_key_id: target.device_key_id,
                approving_device_uuid: request.approving_device_uuid,
                new_device_signing_ed25519_public_key_base64_url: request
                    .new_device_signing_ed25519_public_key_base64_url
                    .clone(),
                new_device_signing_ml_dsa65_public_key_base64_url: request
                    .new_device_signing_ml_dsa65_public_key_base64_url
                    .clone(),
                approval_signature_base64_url: request.approval_signature_base64_url.clone(),
                approval_ml_dsa65_signature_base64_url: request
                    .approval_ml_dsa65_signature_base64_url
                    .clone(),
                now,
            })
            .await
            .map_err(lifecycle_internal)?;
        match outcome {
            FscpV2ApproveOutcome::Recorded | FscpV2ApproveOutcome::AlreadyActive => {}
            FscpV2ApproveOutcome::ApprovalConflict => {
                return Err(approval_signature_invalid(
                    "another approval is already recorded for this device",
                ));
            }
        }

        // Approve без active bundle оставляет устройство `pending` (D30); токен нужен
        // D2D/unlock flow как proof подтверждения (v1-паритет response shape).
        let token = if self.tokens.is_enabled() {
            self.tokens.issue_device_approval(
                user_uuid,
                key_epoch_id,
                device_uuid,
                request.approving_device_uuid,
            )
        } else {
            None
        };
        Ok(ApproveDeviceResponseDto {
            device_uuid,
            trusted_device_approval_token: token.as_ref().map(|(token, _)| token.clone()),
            trusted_device_approval_token_expires_at: token
                .as_ref()
                .and_then(|(_, expires_at)| format_utc_millis(*expires_at).ok()),
        })
    }

    /// FSM аккаунта для enroll/approve/update: `active`/`active_new_epoch`.
    async fn require_write_state(&self, user_uuid: Uuid) -> Result<(), FscpV2LifecycleReject> {
        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let allowed = state.as_ref().is_some_and(|state| {
            !state.freeze && matches!(state.state.as_str(), "Active" | "ActiveNewEpoch")
        });
        if !allowed {
            return Err(FscpV2LifecycleReject::LegacyCode {
                code: "messaging.e2e.devices.not_allowed_in_current_account_state",
                status: 403,
            });
        }
        Ok(())
    }
}

fn device_status_str(status: DeviceKeyStatusV2) -> &'static str {
    match status {
        DeviceKeyStatusV2::Pending => "pending",
        DeviceKeyStatusV2::Active => "active",
        DeviceKeyStatusV2::Revoked => "revoked",
    }
}

fn validate_bundle_shape(
    bundle: &UserDeviceKeyV2Dto,
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    device_uuid: Uuid,
) -> Result<Value, FscpV2LifecycleReject> {
    if bundle.version != 2
        || bundle.user_uuid.is_nil()
        || bundle.device_uuid.is_nil()
        || bundle.key_epoch_id.is_nil()
        || bundle.device_key_id.is_nil()
    {
        return Err(FscpV2LifecycleReject::BadRequest(
            "device bundle v2 requires non-nil ids and version 2.".into(),
        ));
    }
    if bundle.user_uuid != user_uuid {
        return Err(FscpV2LifecycleReject::Forbidden(
            "bundle.userUuid does not match the authenticated user.".into(),
        ));
    }
    if bundle.device_uuid != device_uuid || bundle.key_epoch_id != key_epoch_id {
        return Err(FscpV2LifecycleReject::BadRequest(
            "bundle device/epoch do not match the route.".into(),
        ));
    }
    if bundle.device_key_id != device_key_id_v2(&user_uuid, &device_uuid, &key_epoch_id) {
        return Err(FscpV2LifecycleReject::BadRequest(
            "bundle.deviceKeyId does not match the UUIDv5 derivation.".into(),
        ));
    }
    if bundle.one_time_pre_keys.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return Err(FscpV2LifecycleReject::BadRequest(
            "bundle.oneTimePreKeys exceeds FSCP_V2_MAX_ONE_TIME_PREKEYS.".into(),
        ));
    }
    let value = serde_json::to_value(bundle)
        .map_err(|error| lifecycle_internal(format!("device bundle json: {error}")))?;
    let canonical = canonical_json_v2_bytes(&value)
        .map_err(|error| lifecycle_internal(format!("device bundle canonical: {error}")))?;
    if canonical.len() > FSCP_V2_MAX_DEVICE_BUNDLE_BYTES {
        return Err(FscpV2LifecycleReject::BadRequest(
            "bundle exceeds FSCP_V2_MAX_DEVICE_BUNDLE_BYTES.".into(),
        ));
    }
    Ok(value)
}

/// Pending bundle: только `deviceSignature` (§3.2) над canonical bundle без
/// `deviceSignature` (и без `accountIdentity`), домен `device-key-bundle`.
fn verify_pending_bundle_signature(
    value: &Value,
    bundle: &UserDeviceKeyV2Dto,
) -> Result<(), FscpV2LifecycleReject> {
    let mut preimage = value.clone();
    let object = preimage.as_object_mut().ok_or_else(|| {
        FscpV2LifecycleReject::BadRequest("device bundle must be an object.".into())
    })?;
    object.remove("deviceSignature");
    let canonical = canonical_json_v2_bytes(&preimage)
        .map_err(|error| lifecycle_internal(format!("device bundle preimage: {error}")))?;
    let mut signed = Vec::with_capacity(DEVICE_KEY_BUNDLE_DOMAIN.len() + 3 + canonical.len());
    signed.extend_from_slice(DEVICE_KEY_BUNDLE_DOMAIN.as_bytes());
    signed.extend_from_slice(b" | ");
    signed.extend_from_slice(&canonical);

    let ed25519_public = decode_base64url_strict_v2(&bundle.signing_ed25519_public_key_base64_url)
        .map_err(|_| pending_signature_invalid())?;
    let ed25519_public: [u8; 32] = ed25519_public
        .try_into()
        .map_err(|_| pending_signature_invalid())?;
    let ml_dsa_public = decode_base64url_strict_v2(&bundle.signing_ml_dsa65_public_key_base64_url)
        .map_err(|_| pending_signature_invalid())?;
    let ed25519_signature = decode_base64url_strict_v2(&bundle.device_signature.ed25519_base64_url)
        .map_err(|_| pending_signature_invalid())?;
    let ed25519_signature: [u8; 64] = ed25519_signature
        .try_into()
        .map_err(|_| pending_signature_invalid())?;
    let ml_dsa_signature = decode_base64url_strict_v2(&bundle.device_signature.ml_dsa65_base64_url)
        .map_err(|_| pending_signature_invalid())?;
    verify_hybrid_signature_v2(
        &ed25519_public,
        &ml_dsa_public,
        &signed,
        &ed25519_signature,
        &ml_dsa_signature,
    )
    .map_err(|error| pending_signature_invalid().detail(error))
}

fn pending_signature_invalid() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::BadRequest("pending deviceSignature is invalid.".into())
}

/// D54/§3.4: active→active не меняет ни одну пару security-полей §3.2.
/// Смена account identity — `identity_conflict` (key-change warning); любая другая
/// смена signing/identity DH/signed pre-key — только новым `deviceUuid` + approve.
fn reject_active_key_change(
    record: &FscpV2DeviceRecord,
    incoming: &Value,
) -> Result<(), FscpV2LifecycleReject> {
    let stored =
        registry::bundle_value(&record.bundle_canonical_json).map_err(lifecycle_internal)?;
    if !registry::bundle_account_identity_equal(&stored, incoming) {
        return Err(identity_conflict());
    }
    if !registry::security_fields_equal(&stored, incoming) {
        return Err(FscpV2LifecycleReject::BadRequest(
            "device signing/identity keys must not change without a new deviceUuid and approve (§3.4/D54)."
                .into(),
        ));
    }
    Ok(())
}

/// D34: `signedPreKey*` меняется только новой epoch; в update — byte-equality.
fn require_signed_pre_key_unchanged(
    record: &FscpV2DeviceRecord,
    incoming: &Value,
) -> Result<(), FscpV2LifecycleReject> {
    let stored =
        registry::bundle_value(&record.bundle_canonical_json).map_err(lifecycle_internal)?;
    for field in [
        "signedPreKeyId",
        "signedPreKeyDhPublicKeyBase64Url",
        "signedPreKeyMlKemPublicKeyBase64Url",
    ] {
        if stored.get(field) != incoming.get(field) {
            return Err(FscpV2LifecycleReject::BadRequest(
                "signedPreKey must not rotate inside a key epoch (D34).".into(),
            ));
        }
    }
    Ok(())
}

fn device_approve_payload(
    user_uuid: Uuid,
    key_epoch_id: Uuid,
    new_device_uuid: Uuid,
    request: &ApproveDeviceV2RequestDto,
) -> String {
    [
        DEVICE_APPROVE_DOMAIN_V2,
        &user_uuid.to_string(),
        &key_epoch_id.to_string(),
        &new_device_uuid.to_string(),
        &request.approving_device_uuid.to_string(),
        &request.new_device_key_id.to_string(),
        &request.new_device_signing_ed25519_public_key_base64_url,
        &request.new_device_signing_ml_dsa65_public_key_base64_url,
    ]
    .join(" | ")
}
