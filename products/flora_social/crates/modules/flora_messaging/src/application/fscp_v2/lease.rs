//! Single-OPK lease (`fscp_v2.md` §3.3, D27/D43/D63, feature `fcs2`).
//!
//! `available → reserved` атомарно на `GET .../devices/{deviceId}/pre-key`;
//! ровно один OPK на `leaseId`; повторный `idempotencyKey` возвращает тот же
//! lease (детерминированный `leaseId` = idempotency handle), второй OPK не
//! сжигается. `reserved` живёт `FSCP_V2_RESERVED_PREKEY_TTL_SECONDS`; истёкший
//! lease переводится в `discarded` и повторно не выдаётся. Потребление — только
//! принятым send (§7.16, `FscpV2Store::persist_accepted_send`).
//!
//! Путь `.../epochs/{keyEpochId}/devices/{deviceId}/pre-key`: `keyEpochId`/
//! `deviceId` — **запрашивающее** устройство (`reservedByDeviceUuid`), тело
//! `{ recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId,
//! idempotencyKey }` — цель. Иного источника `reservedByDeviceUuid` в контракте
//! D63 нет; это единственное чтение, согласующееся со `(preKeyId,
//! recipientDeviceKeyId, senderDeviceUuid, leaseId, expiresAt)` §3.3.

use std::sync::Arc;

use flora_messaging_contracts::{
    DeviceKeyStatusV2, FSCP_V2_RESERVED_PREKEY_TTL_SECONDS, PreKeyLeaseDescriptorV2Dto,
    PreKeyLeaseRequestV2Dto, PreKeyLeaseResponseV2Dto, UserDeviceKeyV2Dto,
};
use flora_shared::time_fmt::format_utc_millis;
use flora_users_contracts::MessagesAccess;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::fscp_v2::error::FscpV2LeaseReject;
use crate::application::fscp_v2::registry;
use crate::application::fscp_v2::types::{
    FscpV2ActiveDevice, FscpV2LeaseKey, FscpV2ReserveLease, FscpV2ReserveOutcome, FscpV2Store,
};

/// Namespace §3.2 (`FLORA_NAMESPACE_DNS_SCOPE`); `leaseId` — UUIDv5 от запроса,
/// чтобы retry с тем же `idempotencyKey` попадал в ту же строку.
const FLORA_NAMESPACE_DNS_SCOPE: Uuid = uuid::uuid!("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
const LEASE_ID_DOMAIN: &str = "flora.fscp.v2.prekey-lease";

/// Сервис `GET .../pre-key`.
pub struct PreKeyLeaseService {
    store: Arc<dyn FscpV2Store>,
    messages_access: Arc<dyn MessagesAccess>,
}

impl PreKeyLeaseService {
    pub fn new(store: Arc<dyn FscpV2Store>, messages_access: Arc<dyn MessagesAccess>) -> Self {
        Self {
            store,
            messages_access,
        }
    }

    /// Валидация запроса (§3.3/D63), атомарный reserve и published bundle snapshot.
    pub async fn lease(
        &self,
        requesting_user_uuid: Uuid,
        key_epoch_id: Uuid,
        requesting_device_uuid: Uuid,
        request: PreKeyLeaseRequestV2Dto,
        now: OffsetDateTime,
    ) -> Result<PreKeyLeaseResponseV2Dto, FscpV2LeaseReject> {
        if request.recipient_user_uuid.is_nil()
            || request.recipient_device_uuid.is_nil()
            || request.recipient_device_key_id.is_nil()
            || request.idempotency_key.is_nil()
        {
            return Err(FscpV2LeaseReject::RequestInvalid);
        }
        // Продуктовая политика Messaging: блок, приватность входящих или
        // санкция запрещают арендовать OPK адресата (паритет с send §7.15).
        let allowed = self
            .messages_access
            .can_send_messages(requesting_user_uuid, request.recipient_user_uuid)
            .await
            .map_err(FscpV2LeaseReject::Internal)?;
        if !allowed {
            return Err(FscpV2LeaseReject::RequestInvalid);
        }
        // `reservedByDeviceUuid` — active-устройство той же epoch, что в пути.
        let requesting_records = self
            .store
            .device_records(requesting_user_uuid, requesting_device_uuid)
            .await
            .map_err(FscpV2LeaseReject::Internal)?;
        let requesting_active = requesting_records
            .iter()
            .any(|record| record.is_active() && record.key_epoch_id == key_epoch_id);
        if !requesting_active {
            return Err(FscpV2LeaseReject::RequestInvalid);
        }

        // Цель: тот же active device и запрошенный `deviceKeyId` (D55/D63).
        let target_records = self
            .store
            .device_records(request.recipient_user_uuid, request.recipient_device_uuid)
            .await
            .map_err(FscpV2LeaseReject::Internal)?;
        let target = target_records
            .iter()
            .find(|record| {
                record.status == DeviceKeyStatusV2::Active
                    && record.device_key_id == request.recipient_device_key_id
            })
            .ok_or(FscpV2LeaseReject::RequestInvalid)?;
        let target_device = FscpV2ActiveDevice {
            user_uuid: target.user_uuid,
            key_epoch_id: target.key_epoch_id,
            device_uuid: target.device_uuid,
            device_key_id: target.device_key_id,
        };
        let bundle = registry::bundle_value(&target.bundle_canonical_json)
            .map_err(FscpV2LeaseReject::Internal)?;
        let candidates =
            registry::bundle_one_time_pre_key_ids(&bundle).map_err(FscpV2LeaseReject::Internal)?;

        let lease_id =
            derive_lease_id(requesting_device_uuid, &request, target_device.key_epoch_id);
        let expires_at = now
            + time::Duration::seconds(
                i64::try_from(FSCP_V2_RESERVED_PREKEY_TTL_SECONDS).unwrap_or(i64::MAX),
            );
        let outcome = self
            .store
            .reserve_lease(FscpV2ReserveLease {
                target: FscpV2LeaseKey {
                    user_uuid: target_device.user_uuid,
                    key_epoch_id: target_device.key_epoch_id,
                    device_uuid: target_device.device_uuid,
                },
                recipient_device_key_id: target_device.device_key_id,
                requesting_device_uuid,
                lease_id,
                candidate_pre_key_ids: candidates.clone(),
                now,
                expires_at,
            })
            .await
            .map_err(FscpV2LeaseReject::Internal)?;

        let (pre_key_id, expires_at) = match outcome {
            FscpV2ReserveOutcome::Reserved {
                pre_key_id,
                expires_at,
            }
            | FscpV2ReserveOutcome::AlreadyReserved {
                pre_key_id,
                expires_at,
            } => (pre_key_id, expires_at),
            FscpV2ReserveOutcome::Exhausted => return Err(FscpV2LeaseReject::Exhausted),
            FscpV2ReserveOutcome::LeaseIdConflict => {
                return Err(FscpV2LeaseReject::RequestInvalid);
            }
        };

        // Публичная половина обязана остаться в published bundle до конца окна
        // lease/decrypt (D42); иначе bundle и OPK — из разных выдач.
        if !candidates.contains(&pre_key_id) {
            return Err(FscpV2LeaseReject::RequestInvalid);
        }
        let device_key_bundle: UserDeviceKeyV2Dto = serde_json::from_value(bundle)
            .map_err(|error| FscpV2LeaseReject::Internal(error.to_string()))?;
        let expires_at = format_utc_millis(expires_at)
            .map_err(|error| FscpV2LeaseReject::Internal(error.to_string()))?;
        Ok(PreKeyLeaseResponseV2Dto {
            device_key_bundle,
            lease: PreKeyLeaseDescriptorV2Dto {
                lease_id,
                reserved_by_device_uuid: requesting_device_uuid,
                expires_at,
                pre_key_id,
            },
        })
    }

    /// TTL-переход `reserved → discarded` (§3.3/D43); вызывается при каждом
    /// reserve и доступен обслуживанию процесса.
    pub async fn discard_expired(&self, now: OffsetDateTime) -> Result<u64, String> {
        self.store.discard_expired_reserved(now).await
    }
}

/// Детерминированный idempotency handle: тот же `idempotencyKey` и та же цель —
/// тот же `leaseId`, следовательно тот же OPK (§3.3/D43).
#[must_use]
pub fn derive_lease_id(
    requesting_device_uuid: Uuid,
    request: &PreKeyLeaseRequestV2Dto,
    target_key_epoch_id: Uuid,
) -> Uuid {
    Uuid::new_v5(
        &FLORA_NAMESPACE_DNS_SCOPE,
        format!(
            "{LEASE_ID_DOMAIN}|{requesting_device_uuid}|{}|{}|{}|{target_key_epoch_id}|{}",
            request.recipient_user_uuid,
            request.recipient_device_uuid,
            request.recipient_device_key_id,
            request.idempotency_key,
        )
        .as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> PreKeyLeaseRequestV2Dto {
        PreKeyLeaseRequestV2Dto {
            recipient_user_uuid: Uuid::from_u128(1),
            recipient_device_uuid: Uuid::from_u128(2),
            recipient_device_key_id: Uuid::from_u128(3),
            idempotency_key: Uuid::from_u128(4),
        }
    }

    #[test]
    fn lease_id_is_stable_for_the_same_idempotency_key_and_target() {
        let device = Uuid::from_u128(5);
        let epoch = Uuid::from_u128(6);
        let first = derive_lease_id(device, &request(), epoch);
        assert_eq!(first, derive_lease_id(device, &request(), epoch));

        let mut other_key = request();
        other_key.idempotency_key = Uuid::from_u128(44);
        assert_ne!(first, derive_lease_id(device, &other_key, epoch));

        let mut other_target = request();
        other_target.recipient_device_uuid = Uuid::from_u128(22);
        assert_ne!(first, derive_lease_id(device, &other_target, epoch));
        assert_ne!(
            first,
            derive_lease_id(Uuid::from_u128(55), &request(), epoch)
        );
        assert_ne!(
            first,
            derive_lease_id(device, &request(), Uuid::from_u128(66))
        );
    }

    #[test]
    fn lease_id_is_a_uuid_v5() {
        let lease_id = derive_lease_id(Uuid::from_u128(5), &request(), Uuid::from_u128(6));
        assert_eq!(lease_id.get_version_num(), 5);
        assert_eq!(lease_id.to_string(), lease_id.to_string().to_lowercase());
    }
}
