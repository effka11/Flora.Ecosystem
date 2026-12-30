//! D2D recovery v2 server checks (`fscp_v2.md` §10.4; D61/D64/D65/D67).
//!
//! Транспорт `POST`/`GET .../recover-key` не меняется: сервер хранит opaque
//! canonical JSON конверта и не расшифровывает ciphertext. Для v2 проверяются:
//! `version = 2`, single-envelope G1/G2 (`subsetCount = 1`, `subsetIndex = 0`,
//! `subsetKeyEpochIds == transferredKeyEpochIds`; D67), outer ≤ 4 MiB (D61),
//! `transferredKeyEpochIds` ≤ 64, AEAD-длины, target/source identity equality с
//! registry и обе подписи source-устройства против **сохранённого** signing key
//! (не из конверта). Per-epoch plaintext 2 MiB (D65) — target-side проверка:
//! сервер plaintext не видит.

use std::sync::Arc;

use flora_messaging_contracts::{
    DeviceKeyStatusV2, DeviceRecoveryEnvelopeResponseDto, DeviceToDeviceRecoveryEnvelopeV2Dto,
    PostDeviceRecoveryEnvelopeRequestDto, PostDeviceRecoveryEnvelopeResponseDto,
};
use flora_shared::time_fmt::format_utc_millis;
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::d2d::{
    D2D_AEAD_NAME_V2, MAX_D2D_ENVELOPE_BYTES_V2, d2d_canonical_without_signature_v2,
    d2d_signature_preimage_v2, validate_d2d_envelope_limits_v2, validate_d2d_epoch_lists_v2,
};
use fscp_core::v2::envelope::{
    FSCP_V2_AEAD_NONCE_BYTES, FSCP_V2_DH_PUBLIC_BYTES, FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES,
};
use fscp_core::v2::hybrid_signature::verify_hybrid_signature_v2;
use fscp_core::v2::ids::decode_base64url_strict_v2;
use serde_json::Value;
use uuid::Uuid;

use crate::application::fscp_v2::error::{FscpV2LifecycleReject, lifecycle_internal};
use crate::application::fscp_v2::registry;
use crate::application::fscp_v2::types::{
    FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError, FscpV2DeviceRecord, FscpV2Store,
};
use crate::infrastructure::E2eProofTokens;

/// Salt wrap-ключа §10.4 — 32 B.
const D2D_SALT_BYTES: usize = 32;

/// D2D recovery v2.
pub struct FscpV2D2dService {
    store: Arc<dyn FscpV2Store>,
    tokens: Arc<E2eProofTokens>,
}

impl FscpV2D2dService {
    pub fn new(store: Arc<dyn FscpV2Store>, tokens: Arc<E2eProofTokens>) -> Self {
        Self { store, tokens }
    }

    /// `POST .../recover-key` v2: source публикует opaque envelope для target.
    pub async fn post_envelope(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        target_device_uuid: Uuid,
        request: PostDeviceRecoveryEnvelopeRequestDto,
    ) -> Result<PostDeviceRecoveryEnvelopeResponseDto, FscpV2LifecycleReject> {
        self.require_state(user_uuid).await?;
        let envelope: DeviceToDeviceRecoveryEnvelopeV2Dto =
            serde_json::from_value(request.envelope).map_err(|_| envelope_invalid())?;
        if envelope.version != 2 {
            return Err(envelope_invalid());
        }
        if envelope.user_uuid != user_uuid {
            return Err(FscpV2LifecycleReject::Forbidden(
                "Recovery envelope is bound to another user.".into(),
            ));
        }
        if envelope.target_device_uuid != target_device_uuid {
            return Err(envelope_invalid());
        }
        if envelope.aead.name != D2D_AEAD_NAME_V2 {
            return Err(envelope_invalid());
        }
        for (value, expected) in [
            (
                &envelope.ephemeral_public_key_base64_url,
                FSCP_V2_DH_PUBLIC_BYTES,
            ),
            (
                &envelope.kem_ciphertext_base64_url,
                FSCP_V2_ML_KEM_768_CIPHERTEXT_BYTES,
            ),
            (&envelope.salt_base64_url, D2D_SALT_BYTES),
            (&envelope.aead.nonce_base64_url, FSCP_V2_AEAD_NONCE_BYTES),
        ] {
            let decoded = decode_base64url_strict_v2(value).map_err(|_| envelope_invalid())?;
            if decoded.len() != expected {
                return Err(envelope_invalid());
            }
        }

        let transferred: Vec<String> = envelope
            .transferred_key_epoch_ids
            .iter()
            .map(ToString::to_string)
            .collect();
        let subset: Vec<String> = envelope
            .subset_key_epoch_ids
            .iter()
            .map(ToString::to_string)
            .collect();
        let transferred_refs: Vec<&str> = transferred.iter().map(String::as_str).collect();
        let subset_refs: Vec<&str> = subset.iter().map(String::as_str).collect();
        // G1/G2 (D67): только subsetCount = 1, subsetIndex = 0, subset == transferred.
        validate_d2d_epoch_lists_v2(
            &transferred_refs,
            &subset_refs,
            envelope.subset_index,
            envelope.subset_count,
        )
        .map_err(|_| envelope_invalid())?;

        let value = serde_json::to_value(&envelope)
            .map_err(|error| lifecycle_internal(format!("d2d envelope json: {error}")))?;
        let canonical = canonical_json_v2_bytes(&value)
            .map_err(|error| lifecycle_internal(format!("d2d envelope canonical: {error}")))?;
        if canonical.len() > MAX_D2D_ENVELOPE_BYTES_V2 {
            return Err(FscpV2LifecycleReject::Code(
                flora_messaging_contracts::FscpV2ErrorCode::DevicesRecoverKeyEnvelopeTooLarge,
            ));
        }
        validate_d2d_envelope_limits_v2(&canonical, &transferred_refs)
            .map_err(|_| envelope_invalid())?;

        // Target: та же epoch, тот же `targetDeviceKeyId`, Pending|Active (§10.4).
        let target_records = self
            .store
            .device_records(user_uuid, target_device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let target = target_records
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id)
            .ok_or_else(|| {
                FscpV2LifecycleReject::NotFound(format!(
                    "Device {target_device_uuid} not found for epoch {key_epoch_id}."
                ))
            })?;
        if target.status == DeviceKeyStatusV2::Revoked {
            return Err(FscpV2LifecycleReject::BadRequest(
                "Revoked device cannot receive a recovery envelope.".into(),
            ));
        }
        if target.device_key_id != envelope.target_device_key_id {
            return Err(envelope_invalid());
        }

        // Source: active в path-epoch и в каждой transferred epoch (§10.4 authority).
        let source = self
            .store
            .device_records(user_uuid, envelope.source_device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let source_record = source
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id && record.is_active())
            .ok_or_else(|| {
                FscpV2LifecycleReject::Forbidden(
                    "Source device must be active in this key epoch.".into(),
                )
            })?;
        for epoch in &envelope.transferred_key_epoch_ids {
            if *epoch == key_epoch_id {
                continue;
            }
            let active = source
                .iter()
                .any(|record| record.key_epoch_id == *epoch && record.is_active());
            if !active {
                return Err(FscpV2LifecycleReject::Forbidden(format!(
                    "Source device has no active binding for transferred epoch {epoch}."
                )));
            }
        }

        // Подпись конверта — против сохранённого hybrid signing key source (не из конверта).
        verify_source_signature(&value, &envelope, source_record)?;

        // Errata-8: source ретранслирует approval token, полученный от `approve`;
        // сервер проверяет привязку к path-epoch/target прежде чем хранить токен
        // рядом с конвертом для target-устройства.
        let approval_token = request
            .trusted_device_approval_token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty());
        if let Some(token) = approval_token {
            let claims = self
                .tokens
                .verify_device_approval_claims(token, user_uuid)
                .map_err(FscpV2LifecycleReject::Forbidden)?;
            if claims.key_epoch_id != key_epoch_id || claims.new_device_uuid != target_device_uuid {
                return Err(FscpV2LifecycleReject::Forbidden(
                    "Approval token is bound to another epoch or device.".into(),
                ));
            }
        }

        let expires_at = self
            .store
            .store_recovery_envelope_v2(FscpV2D2dEnvelopeWrite {
                user_uuid,
                key_epoch_id,
                target_device_uuid,
                source_device_uuid: envelope.source_device_uuid,
                recovery_request_id: envelope.recovery_request_id,
                transferred_key_epoch_ids: envelope.transferred_key_epoch_ids.clone(),
                envelope_canonical_json: String::from_utf8(canonical)
                    .map_err(|error| lifecycle_internal(error.to_string()))?,
                subset_index: envelope.subset_index,
                trusted_device_approval_token: approval_token.map(str::to_owned),
            })
            .await
            .map_err(|error| match error {
                FscpV2D2dStoreError::SubsetConflict => FscpV2LifecycleReject::Code(
                    flora_messaging_contracts::FscpV2ErrorCode::DevicesRecoverKeySubsetConflict,
                ),
                FscpV2D2dStoreError::Internal(detail) => lifecycle_internal(detail),
            })?;

        Ok(PostDeviceRecoveryEnvelopeResponseDto {
            recovery_request_id: envelope.recovery_request_id,
            expires_at: format_utc_millis(expires_at)
                .map_err(|error| lifecycle_internal(error.to_string()))?,
        })
    }

    /// `GET .../recover-key` v2: target забирает сохранённый v2-конверт.
    pub async fn get_envelope(
        &self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        target_device_uuid: Uuid,
    ) -> Result<DeviceRecoveryEnvelopeResponseDto, FscpV2LifecycleReject> {
        self.require_state(user_uuid).await?;
        let target_records = self
            .store
            .device_records(user_uuid, target_device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let target = target_records
            .iter()
            .find(|record| record.key_epoch_id == key_epoch_id)
            .ok_or_else(|| {
                FscpV2LifecycleReject::NotFound(format!(
                    "Device {target_device_uuid} not found for epoch {key_epoch_id}."
                ))
            })?;
        if target.status == DeviceKeyStatusV2::Revoked {
            return Err(FscpV2LifecycleReject::BadRequest(
                "Revoked device cannot receive a recovery envelope.".into(),
            ));
        }

        let stored = self
            .store
            .recovery_envelope_v2(user_uuid, key_epoch_id, target_device_uuid)
            .await
            .map_err(lifecycle_internal)?
            .ok_or_else(|| {
                FscpV2LifecycleReject::NotFound("Recovery envelope not found or expired.".into())
            })?;

        // Повторная authority-проверка закрывает окно POST → revoke → GET.
        let source = self
            .store
            .device_records(user_uuid, stored.source_device_uuid)
            .await
            .map_err(lifecycle_internal)?;
        for epoch in &stored.transferred_key_epoch_ids {
            let active = source
                .iter()
                .any(|record| record.key_epoch_id == *epoch && record.is_active());
            if !active {
                return Err(FscpV2LifecycleReject::Forbidden(format!(
                    "Source device is not active in transferred epoch {epoch}."
                )));
            }
        }

        let envelope: Value = serde_json::from_str(&stored.envelope_canonical_json)
            .map_err(|error| lifecycle_internal(format!("stored d2d envelope: {error}")))?;
        Ok(DeviceRecoveryEnvelopeResponseDto {
            envelope,
            source_device_uuid: stored.source_device_uuid,
            recovery_request_id: stored.recovery_request_id,
            created_at: format_utc_millis(stored.created_at)
                .map_err(|error| lifecycle_internal(error.to_string()))?,
            expires_at: format_utc_millis(stored.expires_at)
                .map_err(|error| lifecycle_internal(error.to_string()))?,
            trusted_device_approval_token: stored.trusted_device_approval_token,
        })
    }

    async fn require_state(&self, user_uuid: Uuid) -> Result<(), FscpV2LifecycleReject> {
        let state = self
            .store
            .account_state(user_uuid)
            .await
            .map_err(lifecycle_internal)?;
        let allowed = state.as_ref().is_some_and(|state| {
            !state.freeze
                && matches!(
                    state.state.as_str(),
                    "Active" | "ActiveNewEpoch" | "Recovering"
                )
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

fn envelope_invalid() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Code(
        flora_messaging_contracts::FscpV2ErrorCode::DevicesRecoverKeyEnvelopeInvalid,
    )
}

fn verify_source_signature(
    value: &Value,
    envelope: &DeviceToDeviceRecoveryEnvelopeV2Dto,
    source: &FscpV2DeviceRecord,
) -> Result<(), FscpV2LifecycleReject> {
    let object = value.as_object().ok_or_else(envelope_invalid)?;
    let canonical = d2d_canonical_without_signature_v2(object).map_err(|_| envelope_invalid())?;
    let preimage = d2d_signature_preimage_v2(&canonical);

    let bundle =
        registry::bundle_value(&source.bundle_canonical_json).map_err(lifecycle_internal)?;
    let (ed25519_public, ml_dsa_public) =
        registry::bundle_signing_keys(&bundle).map_err(lifecycle_internal)?;
    let ed25519_public: [u8; 32] = ed25519_public.try_into().map_err(|_| envelope_invalid())?;
    let ed25519_signature =
        decode_base64url_strict_v2(&envelope.source_device_signature.ed25519_base64_url)
            .map_err(|_| envelope_invalid())?;
    let ed25519_signature: [u8; 64] = ed25519_signature
        .try_into()
        .map_err(|_| envelope_invalid())?;
    let ml_dsa_signature =
        decode_base64url_strict_v2(&envelope.source_device_signature.ml_dsa65_base64_url)
            .map_err(|_| envelope_invalid())?;
    verify_hybrid_signature_v2(
        &ed25519_public,
        &ml_dsa_public,
        &preimage,
        &ed25519_signature,
        &ml_dsa_signature,
    )
    .map_err(|_| envelope_invalid())
}
