//! FCS-2 send path (`fscp_v2.md` §7, feature `fcs2`).
//!
//! Нормативный порядок §7 с errata revision 21: exact replay
//! `(senderUserUuid, messageUuid)` выполняется **до** active-device registry,
//! `keyEpochId`/freshness и OPK-state, поэтому stored результат возвращается и для
//! `pending`/`revoked` sender device, non-current epoch и после eviction retained
//! bundle window (D37/D42). Сервер не расшифровывает payload и не хранит ratchet
//! tuples: структурная/крипто-проверка — `fscp_core`, здесь только серверное
//! состояние и запись.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use flora_auth_contracts::{DeviceApprovalPolicy, TrustedDeviceVerifier};

use flora_messaging_contracts::{FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS, PreKeyStateV2};
use flora_users_contracts::MessagesAccess;
use fscp_core::v2::bundle::verify_active_device_bundle_v2;
use fscp_core::v2::envelope::{
    DeviceKeyRefV2, EnvelopeRecipientPolicyV2, FSCP_V2_CRYPTO_SUITE, FSCP_V2_MAX_INNER_BYTES,
    FSCP_V2_MAX_WIRE_CHARS, FSCP_V2_WIRE_PREFIX, MessageEnvelopeV2, parse_fscp2_wire_v2,
    validate_envelope_policy_v2, verify_envelope_signature_v2,
};
use fscp_core::v2::ids::{conversation_uuid_dm_v2, decode_base64url_strict_v2};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::application::franking::{
    FrankingService, TaggedIngest, build_insert_receipt, tagged_ingest_action,
};
use crate::application::fscp_v2::error::{
    FscpV2SendReject, internal, lease_expired, malformed, message_uuid_conflict,
    recipients_incomplete, reject_from_envelope,
};
use crate::application::fscp_v2::registry;
use crate::application::fscp_v2::types::{
    FscpV2AcceptedSend, FscpV2ActiveDevice, FscpV2ConsumePreKey, FscpV2DeviceRecord,
    FscpV2LeaseKey, FscpV2PersistOutcome, FscpV2Store, FscpV2StoredSend,
};

/// `createdAt` вне ±5 минут — `malformed_envelope`; exact replay freshness не
/// проверяет (§7.7b/D37).
pub const FSCP_V2_FRESHNESS_SECONDS: i64 = 300;

/// Успешный исход v2 send (запись или exact replay).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2Accepted {
    pub receiver_user_uuid: Uuid,
    pub wire_message_uuid: Uuid,
    pub message_uuid: Uuid,
    pub created_at: OffsetDateTime,
    pub encrypted_for_sender: String,
    /// `true` — stored result exact replay: повторный notify не выполняется.
    pub replayed: bool,
}

/// v2 send: серверные шаги §7 поверх `fscp_core` + `FscpV2Store`.
pub struct FscpV2SendService {
    store: Arc<dyn FscpV2Store>,
    messages_access: Arc<dyn MessagesAccess>,
    franking: Arc<FrankingService>,
    device_approval_policy: Option<Arc<dyn DeviceApprovalPolicy>>,
    trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
}

impl FscpV2SendService {
    pub fn new(
        store: Arc<dyn FscpV2Store>,
        messages_access: Arc<dyn MessagesAccess>,
        franking: Arc<FrankingService>,
    ) -> Self {
        Self {
            store,
            messages_access,
            franking,
            device_approval_policy: None,
            trusted_devices: None,
        }
    }

    pub fn with_device_protection(
        mut self,
        policy: Option<Arc<dyn DeviceApprovalPolicy>>,
        trusted_devices: Option<Arc<dyn TrustedDeviceVerifier>>,
    ) -> Self {
        self.device_approval_policy = policy;
        self.trusted_devices = trusted_devices;
        self
    }

    async fn require_chat_sender_trusted(
        &self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> Result<(), FscpV2SendReject> {
        let Some(policy) = &self.device_approval_policy else {
            return Ok(());
        };
        let protected = policy
            .requires_chat_protection(user_uuid)
            .await
            .map_err(FscpV2SendReject::Internal)?;
        if !protected {
            return Ok(());
        }
        let trusted = match &self.trusted_devices {
            Some(verifier) => verifier
                .is_trusted_device(user_uuid, device_uuid)
                .await
                .map_err(FscpV2SendReject::Internal)?,
            None => false,
        };
        if trusted {
            Ok(())
        } else {
            Err(FscpV2SendReject::UntrustedDeviceForbidden)
        }
    }

    /// Полный §7 проход. `now` — серверное время (в тестах фиксировано).
    pub async fn send(
        &self,
        sender_user_uuid: Uuid,
        conversation_uuid: Uuid,
        encrypted_for_receiver: &str,
        encrypted_for_sender: &str,
        now: OffsetDateTime,
    ) -> Result<FscpV2Accepted, FscpV2SendReject> {
        // §7.1 dual-wire: оба API-поля — один и тот же v2 wire (Ordinal).
        if encrypted_for_receiver != encrypted_for_sender {
            return Err(malformed());
        }
        let wire = encrypted_for_receiver;

        // §7.2–§7.4 + аутентификация `senderUserUuid` + `messageUuid`: только это
        // читается до §7.7. Полный structural parse идёт после replay-проверки,
        // чтобы conflicting wire с другим `messageUuid` получал 409, а не 400.
        let replay_message_uuid = read_replay_head(wire, sender_user_uuid)?;
        let wire_sha256 = sha256(wire);

        // §7.7 exact replay — до registry/epoch/freshness/OPK (D37, revision 21).
        if let Some(stored) = self
            .store
            .stored_send(sender_user_uuid, replay_message_uuid)
            .await
            .map_err(internal)?
        {
            return replay_result(stored, wire_sha256, replay_message_uuid);
        }

        // §7.5a, §7.6-structure, §7.8-structure, §7.9–§7.12, §7.13-structure,
        // bundle copy/empty pool: единственный структурный/канонический валидатор.
        let envelope = parse_fscp2_wire_v2(wire).map_err(|error| reject_from_envelope(&error))?;
        if envelope.sender_user_uuid != sender_user_uuid {
            return Err(malformed());
        }

        // §7.5 sender registry record mandatory; server-side TOFU отсутствует.
        let sender_records = self
            .store
            .device_records(sender_user_uuid, envelope.sender_device_uuid)
            .await
            .map_err(internal)?;
        if !sender_records.iter().any(FscpV2DeviceRecord::is_active) {
            return Err(malformed());
        }
        self.require_chat_sender_trusted(sender_user_uuid, envelope.sender_device_uuid)
            .await?;

        // §7.7b freshness (non-replay).
        let skew_ms = unix_millis(now).saturating_sub(envelope.created_at_unix_millis);
        let freshness_ms = FSCP_V2_FRESHNESS_SECONDS.saturating_mul(1000);
        if skew_ms < -freshness_ms || skew_ms > freshness_ms {
            return Err(malformed());
        }

        // §7.6 receiver + conversation derivation.
        let receiver_user_uuid = derive_receiver(&envelope)?;
        if envelope.conversation_uuid
            != conversation_uuid_dm_v2(&sender_user_uuid, &receiver_user_uuid)
        {
            return Err(malformed());
        }
        if envelope.conversation_uuid != conversation_uuid {
            return Err(malformed());
        }

        // §7.7a `keyEpochId` — текущая primary epoch отправителя.
        let sender_primary = self
            .store
            .current_primary_epoch(sender_user_uuid)
            .await
            .map_err(internal)?;
        if sender_primary != Some(envelope.key_epoch_id) {
            return Err(malformed());
        }

        // §7.8 recipient policy snapshot.
        let sender_devices = self
            .store
            .active_devices(sender_user_uuid, envelope.key_epoch_id)
            .await
            .map_err(internal)?;
        let sender_other_epoch_devices = self
            .store
            .active_devices_outside_epoch(sender_user_uuid, envelope.key_epoch_id)
            .await
            .map_err(internal)?;
        let receiver_devices = if receiver_user_uuid == sender_user_uuid {
            sender_devices.clone()
        } else {
            match self
                .store
                .current_primary_epoch(receiver_user_uuid)
                .await
                .map_err(internal)?
            {
                Some(receiver_epoch) => self
                    .store
                    .active_devices(receiver_user_uuid, receiver_epoch)
                    .await
                    .map_err(internal)?,
                None => Vec::new(),
            }
        };
        let sender_refs = device_refs(&sender_devices);
        let receiver_refs = device_refs(&receiver_devices);
        let other_epoch_refs = device_refs(&sender_other_epoch_devices);
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid,
            sender_device_uuid: envelope.sender_device_uuid,
            receiver_user_uuid,
            sender_devices: &sender_refs,
            receiver_devices: &receiver_refs,
            sender_other_epoch_devices: &other_epoch_refs,
        };
        validate_envelope_policy_v2(&envelope, &policy)
            .map_err(|error| reject_from_envelope(&error))?;

        // §7.13 registry authority: запись отправителя в envelope epoch.
        let sender_record = sender_records
            .iter()
            .find(|record| record.is_active() && record.key_epoch_id == envelope.key_epoch_id)
            .ok_or_else(recipients_incomplete)?;
        if sender_record.device_uuid != envelope.sender_device_uuid {
            return Err(malformed());
        }
        let registry_bundle =
            registry::bundle_value(&sender_record.bundle_canonical_json).map_err(internal)?;
        let (registry_ed25519, registry_ml_dsa) =
            registry::bundle_signing_keys(&registry_bundle).map_err(internal)?;
        if registry_ed25519 != envelope.sender_signing_public_key.ed25519_public_key
            || registry_ml_dsa != envelope.sender_signing_public_key.ml_dsa_65_public_key
        {
            return Err(malformed());
        }

        // §7.10/§7.13 account identity binding (D54): registry bundle и envelope
        // bundle обязаны совпасть с `KeyEpochPublicIdentity` этой epoch.
        let Some(epoch_identity) = self
            .store
            .epoch_identity(sender_user_uuid, envelope.key_epoch_id)
            .await
            .map_err(internal)?
        else {
            return Err(malformed());
        };
        let registry_identity =
            registry::bundle_account_identity_keys(&registry_bundle).map_err(internal)?;
        if registry_identity
            != (
                epoch_identity.ed25519_public_key_base64_url.clone(),
                epoch_identity.ml_dsa65_public_key_base64_url.clone(),
            )
        {
            return Err(malformed());
        }

        // §7.10 top-level senderDeviceKeyBundle: обе подписи + пустой пул (§3.3).
        if let Some(bundle) = envelope.sender_device_key_bundle.as_ref() {
            let verified = verify_active_device_bundle_v2(bundle).map_err(|_| malformed())?;
            let envelope_identity =
                registry::bundle_account_identity_keys(bundle).map_err(internal)?;
            if envelope_identity
                != (
                    epoch_identity.ed25519_public_key_base64_url.clone(),
                    epoch_identity.ml_dsa65_public_key_base64_url.clone(),
                )
            {
                return Err(malformed());
            }
            if verified.user_uuid != sender_user_uuid
                || verified.device_uuid != envelope.sender_device_uuid
                || verified.key_epoch_id != envelope.key_epoch_id
            {
                return Err(malformed());
            }

            // §7.13 retained `bundleRevision` (только первое acceptance wire).
            if verified.bundle_revision == sender_record.bundle_revision {
                if !registry::security_fields_equal(bundle, &registry_bundle) {
                    return Err(malformed());
                }
            } else {
                let retained = self
                    .store
                    .retained_bundle(
                        FscpV2LeaseKey {
                            user_uuid: sender_user_uuid,
                            key_epoch_id: envelope.key_epoch_id,
                            device_uuid: envelope.sender_device_uuid,
                        },
                        verified.bundle_revision,
                    )
                    .await
                    .map_err(internal)?;
                let window = Duration::seconds(
                    i64::try_from(FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS)
                        .unwrap_or(i64::MAX),
                );
                let accepted = retained.is_some_and(|retained| {
                    retained.accepted_at + window > now
                        && registry::bundle_value(&retained.bundle_canonical_json).is_ok_and(
                            |retained| registry::security_fields_equal(bundle, &retained),
                        )
                });
                if !accepted {
                    return Err(malformed());
                }
            }
        }

        // §7.10/§7.16 OPK: handshake ссылается только на выданный lease этого
        // sender device; `consumed` — только та же сессия.
        let mut snapshot: HashMap<(Uuid, Uuid), FscpV2ActiveDevice> = HashMap::new();
        for device in sender_devices.iter().chain(receiver_devices.iter()) {
            snapshot.insert((device.user_uuid, device.device_uuid), *device);
        }
        let mut bundle_cache: HashMap<(Uuid, Uuid), Value> = HashMap::new();
        let mut pre_keys: Vec<FscpV2ConsumePreKey> = Vec::new();
        let mut seen_pre_keys: BTreeSet<(Uuid, Uuid, Uuid)> = BTreeSet::new();
        for recipient in &envelope.recipients {
            let Some(handshake) = recipient.handshake.as_ref() else {
                continue;
            };
            let Some(device) = snapshot
                .get(&(recipient.user_uuid, recipient.device_uuid))
                .copied()
            else {
                return Err(recipients_incomplete());
            };
            if device.device_key_id != recipient.recipient_device_key_id {
                return Err(recipients_incomplete());
            }
            let published =
                if let Some(cached) = bundle_cache.get(&(device.user_uuid, device.device_uuid)) {
                    cached.clone()
                } else {
                    let bundle = self.published_bundle(&device).await?;
                    bundle_cache.insert((device.user_uuid, device.device_uuid), bundle.clone());
                    bundle
                };
            let signed_pre_key_id =
                registry::bundle_signed_pre_key_id(&published).map_err(internal)?;
            if signed_pre_key_id != handshake.recipient_signed_pre_key_id {
                return Err(malformed());
            }
            let Some(pre_key_id) = handshake.recipient_one_time_pre_key_id else {
                // signed pre-key fallback: OPK не расходуется.
                continue;
            };
            let pool = registry::bundle_one_time_pre_key_ids(&published).map_err(internal)?;
            if !pool.contains(&pre_key_id) {
                return Err(malformed());
            }
            let lease_key = FscpV2LeaseKey {
                user_uuid: device.user_uuid,
                key_epoch_id: device.key_epoch_id,
                device_uuid: device.device_uuid,
            };
            let Some(lease) = self
                .store
                .lease(lease_key, pre_key_id)
                .await
                .map_err(internal)?
            else {
                return Err(malformed());
            };
            match lease.state {
                PreKeyStateV2::Reserved => {
                    if lease.reserved_by_device_uuid != Some(envelope.sender_device_uuid) {
                        return Err(malformed());
                    }
                    match lease.expires_at {
                        Some(expires_at) if expires_at > now => {}
                        Some(_) => return Err(lease_expired()),
                        None => return Err(malformed()),
                    }
                }
                PreKeyStateV2::Consumed => {
                    if lease.consumed_sender_device_uuid != Some(envelope.sender_device_uuid)
                        || lease.consumed_session_id.as_deref()
                            != Some(handshake.session_id_base64_url.as_str())
                    {
                        return Err(malformed());
                    }
                }
                PreKeyStateV2::Available | PreKeyStateV2::Discarded => {
                    return Err(malformed());
                }
            }
            if seen_pre_keys.insert((device.user_uuid, device.key_epoch_id, pre_key_id)) {
                pre_keys.push(FscpV2ConsumePreKey {
                    key: lease_key,
                    pre_key_id,
                    sender_device_uuid: envelope.sender_device_uuid,
                    session_id_base64_url: handshake.session_id_base64_url.clone(),
                });
            }
        }

        // §7.14 обе подписи конверта, без расшифровки.
        verify_envelope_signature_v2(&envelope).map_err(|_| malformed())?;

        // §7.15 franking tag (v2 wire; политика та же, что у v1-tagged send).
        let frank_tag = match envelope.frank_tag_base64_url.as_deref() {
            Some(raw) => {
                let bytes = decode_base64url_strict_v2(raw).map_err(|_| malformed())?;
                let tag: [u8; 32] = bytes.try_into().map_err(|_| malformed())?;
                Some(tag)
            }
            None => None,
        };
        if tagged_ingest_action(frank_tag.is_some(), self.franking.signer().is_some())
            == TaggedIngest::FailClosed
        {
            return Err(FscpV2SendReject::SigningUnavailable);
        }

        // Продуктовая политика Messaging (вне §7, паритет v1): получатель может
        // запретить входящие; exact replay выше этого шага.
        let can_send = self
            .messages_access
            .can_send_messages(sender_user_uuid, receiver_user_uuid)
            .await
            .map_err(internal)?;
        if !can_send {
            return Err(FscpV2SendReject::RecipientForbidden);
        }

        let frank_receipt = match (frank_tag, self.franking.signer()) {
            (Some(tag), Some(signer)) => Some(build_insert_receipt(
                signer.as_ref(),
                Uuid::nil(),
                envelope.message_uuid,
                envelope.conversation_uuid,
                sender_user_uuid,
                receiver_user_uuid,
                tag,
                now,
            )),
            _ => None,
        };

        // §7.16 запись сообщения + `reserved → consumed` в одной транзакции.
        let outcome = self
            .store
            .persist_accepted_send(FscpV2AcceptedSend {
                sender_user_uuid,
                receiver_user_uuid,
                conversation_uuid: envelope.conversation_uuid,
                wire_message_uuid: envelope.message_uuid,
                sender_device_uuid: envelope.sender_device_uuid,
                key_epoch_id: envelope.key_epoch_id,
                wire: wire.to_string(),
                wire_sha256,
                encrypted_for_sender: encrypted_for_sender.to_string(),
                pre_keys,
                frank_receipt,
                now,
            })
            .await
            .map_err(internal)?;
        match outcome {
            FscpV2PersistOutcome::Stored {
                persisted_message_uuid,
                created_at,
                encrypted_for_sender,
            } => Ok(FscpV2Accepted {
                receiver_user_uuid,
                wire_message_uuid: envelope.message_uuid,
                message_uuid: persisted_message_uuid,
                created_at,
                encrypted_for_sender,
                replayed: false,
            }),
            FscpV2PersistOutcome::ExactReplay(stored) => {
                replay_result(stored, wire_sha256, envelope.message_uuid)
            }
            FscpV2PersistOutcome::MessageUuidConflict => Err(message_uuid_conflict()),
            FscpV2PersistOutcome::LeaseExpired => Err(lease_expired()),
            FscpV2PersistOutcome::LeaseConflict => Err(malformed()),
        }
    }

    /// Published active bundle получателя (для signedPreKey/OPK membership §7.10).
    async fn published_bundle(
        &self,
        device: &FscpV2ActiveDevice,
    ) -> Result<Value, FscpV2SendReject> {
        let records = self
            .store
            .device_records(device.user_uuid, device.device_uuid)
            .await
            .map_err(internal)?;
        let record = records
            .iter()
            .find(|record| record.is_active() && record.key_epoch_id == device.key_epoch_id)
            .ok_or_else(recipients_incomplete)?;
        if record.device_key_id != device.device_key_id {
            return Err(recipients_incomplete());
        }
        registry::bundle_value(&record.bundle_canonical_json).map_err(internal)
    }
}

fn device_refs(devices: &[FscpV2ActiveDevice]) -> Vec<DeviceKeyRefV2> {
    devices
        .iter()
        .map(|device| DeviceKeyRefV2 {
            user_uuid: device.user_uuid,
            device_uuid: device.device_uuid,
            device_key_id: device.device_key_id,
        })
        .collect()
}

/// Receiver = единственный участник `recipients`, отличный от sender; self-DM —
/// sender. Больше одного чужого `userUuid` — structural `malformed_envelope`.
fn derive_receiver(envelope: &MessageEnvelopeV2) -> Result<Uuid, FscpV2SendReject> {
    let others: BTreeSet<Uuid> = envelope
        .recipients
        .iter()
        .map(|recipient| recipient.user_uuid)
        .filter(|user_uuid| *user_uuid != envelope.sender_user_uuid)
        .collect();
    match others.len() {
        0 => Ok(envelope.sender_user_uuid),
        1 => others.iter().next().copied().ok_or_else(malformed),
        _ => Err(malformed()),
    }
}

fn replay_result(
    stored: FscpV2StoredSend,
    wire_sha256: [u8; 32],
    wire_message_uuid: Uuid,
) -> Result<FscpV2Accepted, FscpV2SendReject> {
    if stored.wire_sha256 != wire_sha256 {
        return Err(message_uuid_conflict());
    }
    Ok(FscpV2Accepted {
        receiver_user_uuid: stored.receiver_user_uuid,
        wire_message_uuid,
        message_uuid: stored.persisted_message_uuid,
        created_at: stored.created_at,
        encrypted_for_sender: stored.encrypted_for_sender,
        replayed: true,
    })
}

fn sha256(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

/// §7.2–§7.4 container checks + authenticated `senderUserUuid` + `messageUuid`
/// (UUIDv7). Возвращает только replay-ключ; всё остальное — `parse_fscp2_wire_v2`.
fn read_replay_head(wire: &str, sender_user_uuid: Uuid) -> Result<Uuid, FscpV2SendReject> {
    if wire.chars().count() > FSCP_V2_MAX_WIRE_CHARS {
        return Err(FscpV2SendReject::Wire(
            flora_messaging_contracts::FscpV2ErrorCode::WireEnvelopeTooLarge,
        ));
    }
    let payload = wire
        .strip_prefix(FSCP_V2_WIRE_PREFIX)
        .ok_or_else(malformed)?;
    let inner = decode_base64url_strict_v2(payload).map_err(|_| malformed())?;
    if inner.len() > FSCP_V2_MAX_INNER_BYTES {
        return Err(FscpV2SendReject::Wire(
            flora_messaging_contracts::FscpV2ErrorCode::WireEnvelopeTooLarge,
        ));
    }
    let text = std::str::from_utf8(&inner).map_err(|_| malformed())?;
    let value = serde_json::from_str::<StrictValue>(text)
        .map_err(|_| malformed())?
        .0;
    if !value.is_object() {
        return Err(malformed());
    }
    if value.get("version").and_then(Value::as_u64) != Some(2)
        || value.get("cryptoSuite").and_then(Value::as_str) != Some(FSCP_V2_CRYPTO_SUITE)
    {
        return Err(malformed());
    }
    let sender = value
        .get("senderUserUuid")
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let parsed_sender = Uuid::parse_str(sender).map_err(|_| malformed())?;
    if parsed_sender != sender_user_uuid || parsed_sender.to_string() != sender {
        return Err(malformed());
    }
    let message = value
        .get("messageUuid")
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let parsed_message = Uuid::parse_str(message).map_err(|_| malformed())?;
    if parsed_message.get_version_num() != 7 || parsed_message.to_string() != message {
        return Err(malformed());
    }
    Ok(parsed_message)
}

/// Strict JSON value: duplicate object keys — ошибка (§8). Нужен только
/// replay-голове: полный parse использует strict scanner `fscp_core`.
struct StrictValue(Value);

impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer
            .deserialize_any(StrictValueVisitor)
            .map(StrictValue)
    }
}

struct StrictValueVisitor;

impl<'de> Visitor<'de> for StrictValueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("strict JSON value without duplicate keys")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E>
    where
        E: de::Error,
    {
        serde_json::Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite JSON number"))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_string()))
    }

    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_some<D>(self, deserializer: D) -> Result<Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(StrictValueVisitor)
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element::<StrictValue>()? {
            values.push(value.0);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut object = serde_json::Map::new();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(de::Error::custom("duplicate JSON key"));
            }
            let value: StrictValue = map.next_value()?;
            object.insert(key, value.0);
        }
        Ok(Value::Object(object))
    }
}

fn unix_millis(value: OffsetDateTime) -> i64 {
    value
        .unix_timestamp()
        .saturating_mul(1000)
        .saturating_add(i64::from(value.millisecond()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness_window_is_five_minutes() {
        assert_eq!(FSCP_V2_FRESHNESS_SECONDS, 300);
    }

    #[test]
    fn replay_result_conflicts_on_different_wire() {
        let stored = FscpV2StoredSend {
            wire_sha256: [1_u8; 32],
            persisted_message_uuid: Uuid::from_u128(1),
            receiver_user_uuid: Uuid::from_u128(2),
            created_at: OffsetDateTime::UNIX_EPOCH,
            encrypted_for_sender: "fscp2:stored".to_string(),
        };
        let accepted =
            replay_result(stored.clone(), [1_u8; 32], Uuid::from_u128(3)).expect("replay");
        assert!(accepted.replayed);
        assert_eq!(accepted.message_uuid, stored.persisted_message_uuid);
        assert_eq!(accepted.receiver_user_uuid, Uuid::from_u128(2));
        assert_eq!(
            replay_result(stored, [2_u8; 32], Uuid::from_u128(3)),
            Err(message_uuid_conflict())
        );
    }
}
