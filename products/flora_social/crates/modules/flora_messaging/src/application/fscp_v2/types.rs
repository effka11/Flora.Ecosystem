//! FCS-2: доменные типы и порт хранилища (`fscp_v2.md` §3.2–§10).
//!
//! Слой application не знает SQL: порт реализуют `infrastructure::fscp_v2`
//! (PostgreSQL) и in-memory fake в тестах. `fscp_core` остаётся единственным
//! структурным/крипто-валидатором wire; здесь — только серверное состояние:
//! send/lease, epochs + identity index, backup/recovery watermark, approvals,
//! D2D-транспорт.

use std::future::Future;
use std::pin::Pin;

use flora_messaging_contracts::{DeviceKeyStatusV2, EpochStatusV2, PreKeyStateV2};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::InsertFrankReceipt;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Запись registry `UserDeviceKey` v2 одного устройства (`user_device_keys_v2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2DeviceRecord {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
    pub status: DeviceKeyStatusV2,
    pub bundle_revision: u64,
    /// Подписанный published bundle (для активного — с полным пулом OPK).
    pub bundle_canonical_json: String,
    pub account_identity_ed25519_public_key_base64_url: Option<String>,
    pub account_identity_ml_dsa65_public_key_base64_url: Option<String>,
}

impl FscpV2DeviceRecord {
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.status == DeviceKeyStatusV2::Active
    }
}

/// Активное устройство в конкретной epoch (§7.8 snapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FscpV2ActiveDevice {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
}

/// Pending-устройство для cap/TTL 16/24h (§3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FscpV2PendingDevice {
    pub device_uuid: Uuid,
    pub created_at: OffsetDateTime,
}

/// `KeyEpochPublicIdentity` v2 (обе половины, D54).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2EpochIdentity {
    pub ed25519_public_key_base64_url: String,
    pub ml_dsa65_public_key_base64_url: String,
}

/// Retained previous active bundle revision (§3.2, D42/S9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2RetainedBundle {
    pub bundle_canonical_json: String,
    pub accepted_at: OffsetDateTime,
}

/// Хранимый результат первого acceptance (`(senderUserUuid, messageUuid)`, D37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredSend {
    pub wire_sha256: [u8; 32],
    pub persisted_message_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub created_at: OffsetDateTime,
    pub encrypted_for_sender: String,
}

/// Ключ lease-строки: `(userUuid, keyEpochId, deviceUuid)` получателя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FscpV2LeaseKey {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub device_uuid: Uuid,
}

/// Состояние одного OPK (`user_device_pre_key_leases_v2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2LeaseRow {
    pub pre_key_id: Uuid,
    pub recipient_device_key_id: Uuid,
    pub state: PreKeyStateV2,
    pub lease_id: Option<Uuid>,
    pub reserved_by_device_uuid: Option<Uuid>,
    pub expires_at: Option<OffsetDateTime>,
    pub consumed_sender_device_uuid: Option<Uuid>,
    pub consumed_session_id: Option<String>,
}

/// OPK, который принятый send обязан перевести `reserved → consumed` (§7.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2ConsumePreKey {
    pub key: FscpV2LeaseKey,
    pub pre_key_id: Uuid,
    pub sender_device_uuid: Uuid,
    pub session_id_base64_url: String,
}

/// Всё, что нужно для атомарной записи сообщения + расхода OPK (§7.16).
#[derive(Debug, Clone)]
pub struct FscpV2AcceptedSend {
    pub sender_user_uuid: Uuid,
    pub receiver_user_uuid: Uuid,
    pub conversation_uuid: Uuid,
    pub wire_message_uuid: Uuid,
    pub sender_device_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub wire: String,
    pub wire_sha256: [u8; 32],
    pub encrypted_for_sender: String,
    pub pre_keys: Vec<FscpV2ConsumePreKey>,
    pub frank_receipt: Option<InsertFrankReceipt>,
    pub now: OffsetDateTime,
}

/// Итог `persist_accepted_send`: запись, exact replay или отказ без записи.
#[derive(Debug, Clone)]
pub enum FscpV2PersistOutcome {
    Stored {
        persisted_message_uuid: Uuid,
        created_at: OffsetDateTime,
        encrypted_for_sender: String,
    },
    /// Параллельный/повторный запрос уже сохранил этот wire (D37/§7.16a).
    ExactReplay(FscpV2StoredSend),
    /// `messageUuid` занят другим wire (`409 message_uuid_conflict`).
    MessageUuidConflict,
    /// Lease истёк внутри транзакции send (`400 prekey_lease_expired`).
    LeaseExpired,
    /// OPK уже `consumed` другим sender/session или больше не `reserved`.
    LeaseConflict,
}

/// Запрос атомарного `available → reserved` (§3.3/D43).
#[derive(Debug, Clone)]
pub struct FscpV2ReserveLease {
    pub target: FscpV2LeaseKey,
    pub recipient_device_key_id: Uuid,
    pub requesting_device_uuid: Uuid,
    pub lease_id: Uuid,
    /// `preKeyId` из подписанного published bundle; state `discarded`/`consumed`
    /// повторно не выдаётся.
    pub candidate_pre_key_ids: Vec<Uuid>,
    pub now: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

/// Итог reserve: новый/тот же lease либо исчерпанный пул.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2ReserveOutcome {
    Reserved {
        pre_key_id: Uuid,
        expires_at: OffsetDateTime,
    },
    /// Тот же `idempotencyKey` (→ тот же `leaseId`) уже держит OPK.
    AlreadyReserved {
        pre_key_id: Uuid,
        expires_at: OffsetDateTime,
    },
    Exhausted,
    /// `idempotencyKey` уже связан с несовместимым/неживым lease — запрос
    /// отклоняется как invalid (клиент берёт новый `messageUuid`/ключ, §3.3).
    LeaseIdConflict,
}

// ── Lifecycle: epochs, backup/recovery, unlock ──────────────────────────────

/// Строка `user_e2e_key_epochs_v2` (`fscp_v2.md` §3.2/§10.1; D45/D48).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2EpochRecord {
    pub key_epoch_id: Uuid,
    pub status: EpochStatusV2,
    pub is_primary: bool,
    pub ed25519_public_key_base64_url: String,
    pub ml_dsa65_public_key_base64_url: String,
    pub last_backup_revision: u64,
    pub last_recovery_revision: u64,
    pub updated_at: OffsetDateTime,
}

/// FSM-снимок `user_e2e_account_states` (v1-таблица, read-only для v2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2AccountState {
    /// DB-значение: `NotInitialized|Active|Locked|ActiveNewEpoch|Recovering|Rotating|Frozen`.
    pub state: String,
    pub freeze: bool,
}

impl FscpV2AccountState {
    /// `not_initialized` — строки нет либо явный state (D32).
    #[must_use]
    pub fn is_not_initialized(&self) -> bool {
        self.state == "NotInitialized"
    }
}

/// Сохранённый `UserE2EKeyBackup` v2 (opaque ciphertext + метаданные §10.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredKeyBackup {
    pub primary_key_epoch_id: Uuid,
    pub backup_key_id: Uuid,
    pub backup_revision: u64,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub record_canonical_json: String,
}

/// Current v2 recovery record (D33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredRecoveryBackup {
    pub primary_key_epoch_id: Uuid,
    pub recovery_key_id: Uuid,
    pub recovery_revision: u64,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub record_canonical_json: String,
    pub used_at: Option<OffsetDateTime>,
    pub updated_at: OffsetDateTime,
}

/// Companion-строка `KeyEpochPublicIdentity` v2 (обе половины, D45/D54).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2EpochIdentityWrite {
    pub key_epoch_id: Uuid,
    pub status: EpochStatusV2,
    pub ed25519_public_key_base64_url: String,
    pub ml_dsa65_public_key_base64_url: String,
}

/// Атомарная запись `PUT .../key-backup` v2: identity upserts + backup + watermark.
#[derive(Debug, Clone)]
pub struct FscpV2KeyBackupWrite {
    pub user_uuid: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub backup_key_id: Uuid,
    pub backup_revision: u64,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub record_canonical_json: String,
    /// Manifest-identity companions; пишутся в `KeyEpochPublicIdentity` в той же транзакции.
    pub identities: Vec<FscpV2EpochIdentityWrite>,
    pub now: OffsetDateTime,
}

/// Атомарная запись recovery-backup v2 (D33 rotation current record).
#[derive(Debug, Clone)]
pub struct FscpV2RecoveryBackupWrite {
    pub user_uuid: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub recovery_key_id: Uuid,
    pub recovery_revision: u64,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub record_canonical_json: String,
    pub now: OffsetDateTime,
}

/// Итог CAS-записи lifecycle (store — авторитет, service делает предпроверку).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2WriteOutcome {
    Written,
    /// `revision < watermark` → `409 revision_below_watermark`.
    RevisionBelowWatermark,
    /// не `stored + 1` → `409 revision_conflict`.
    RevisionConflict,
    /// Любая половина identity не совпала → `409 identity_conflict`.
    IdentityConflict,
    /// `primaryKeyEpochId` не current primary → `409 epoch_mismatch`.
    EpochMismatch,
}

/// Opaque encrypted-history record stored for one account (`fscp_v2.md` §10.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredHistoryBackup {
    pub history_revision: u64,
    pub record_canonical_json: String,
}

/// CAS write of the encrypted-history record.
#[derive(Debug, Clone)]
pub struct FscpV2HistoryBackupWrite {
    pub user_uuid: Uuid,
    pub history_revision: u64,
    pub history_backup_key_id: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub record_canonical_json: String,
    pub now: OffsetDateTime,
}

/// Result of the history backup CAS write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2HistoryWriteOutcome {
    Written,
    /// `historyRevision != stored + 1`.
    RevisionConflict,
}

/// FSM-переход `user_e2e_account_states`, применяемый в той же транзакции
/// (`fscp_v2.md` §3.5–§3.7; `e2e_security.md` FSM-таблица).
///
/// `from = None` — строки нет (эквивалент `NotInitialized`): insert. `from`
/// присутствует — CAS `state = from` перед сменой; чужая строка/состояние —
/// конфликт, epoch/backup/device не создаются.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StateTransition {
    pub from: Option<String>,
    pub to: &'static str,
}

/// Genesis/rotation-устройство новой v2 primary epoch (§3.5/§3.6/§3.7, D21).
#[derive(Debug, Clone)]
pub struct FscpV2GenesisDevice {
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
    pub bundle_canonical_json: String,
    pub bundle_revision: u64,
}

/// Атомарное `POST epochs` v2: новая primary epoch + genesis device + backup.
#[derive(Debug, Clone)]
pub struct FscpV2EpochWrite {
    pub user_uuid: Uuid,
    pub new_key_epoch_id: Uuid,
    pub new_identity: FscpV2EpochIdentityWrite,
    /// `Some` — normal rotation (§3.7): старая primary → `locked`, её устройства → `revoked`.
    pub previous_primary: Option<Uuid>,
    pub backup: FscpV2KeyBackupWrite,
    pub genesis_device: FscpV2GenesisDevice,
    /// FSM-переход `POST epochs` (init/recovery/rotation), `None` — без смены state.
    pub state_transition: Option<FscpV2StateTransition>,
    pub idempotency_key: Uuid,
    pub idempotency_body_hash: String,
    pub now: OffsetDateTime,
}

/// Итог `POST epochs` v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2EpochWriteOutcome {
    Created,
    /// Exact replay того же idempotency key/body — сохранённый результат.
    Idempotent,
    /// Аккаунт уже в другом состоянии/epoch существует → `409 epochs.not_allowed...`.
    NotAllowed,
    IdentityConflict,
    RevisionConflict,
}

/// Атомарный v2 `unlock-complete`: challenge + identity index + backup + watermark.
#[derive(Debug, Clone)]
pub struct FscpV2UnlockWrite {
    pub user_uuid: Uuid,
    /// Challenge, выданный `POST .../unlock-complete/challenge`; потребляется в той же транзакции.
    pub challenge_id: Uuid,
    /// `resetRequestId`, привязанный к challenge.
    pub reset_request_id: Uuid,
    pub backup: FscpV2KeyBackupWrite,
    /// `recoveredKeyEpochIds` с обеими половинами (§10.3 first-recovery rule).
    pub identities: Vec<FscpV2EpochIdentityWrite>,
    /// FSM-переход успешного rewrap (`recovering -> active`).
    pub state_transition: Option<FscpV2StateTransition>,
    pub idempotency_key: Uuid,
    pub idempotency_body_hash: String,
    pub now: OffsetDateTime,
}

/// Итог `unlock-complete` v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2UnlockWriteOutcome {
    Written,
    Idempotent,
    IdentityConflict,
    RevisionBelowWatermark,
    RevisionConflict,
    EpochMismatch,
    /// FSM-переход не совпал с ожидаемым состоянием.
    StateConflict,
    /// Challenge не найден, истёк, уже использован или `resetRequestId` не совпал.
    ChallengeExpiredOrUsed,
}

/// Результат чтения idempotency-записи (`user_e2e_idempotency_records`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2Idempotency {
    NotSeen,
    /// Тот же пользователь/операция/тело — сохранённый результат.
    Replay,
    /// Ключ использован другим пользователем/операцией/телом.
    Conflict,
}

// ── Devices: bundle update, approve, pending cap ────────────────────────────

/// Атомарная публикация `UserDeviceKey` v2 (`PUT .../bundle`, D42).
#[derive(Debug, Clone)]
pub struct FscpV2DeviceBundleWrite {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
    pub bundle_revision: u64,
    pub bundle_canonical_json: String,
    pub account_identity: Option<FscpV2EpochIdentity>,
    /// `true` — active bundle (обе подписи проверены), `false` — pending (`deviceSignature`).
    pub active: bool,
    /// Account setting allows activating this pending row without an approve record.
    /// Activation without an approve record never grants device trust.
    pub allow_unapproved_activation: bool,
    /// Истёкшие pending, которые reaping-проверка разрешила удалить до подсчёта cap'а.
    pub reap: Vec<Uuid>,
    pub now: OffsetDateTime,
}

/// Итог `PUT .../bundle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2DeviceBundleOutcome {
    Written,
    /// lower/equal `bundleRevision`, pending re-publish, revoked device.
    RevisionConflict,
    /// pending cap 16 (`409 devices.pending_limit_exceeded`).
    PendingLimitExceeded,
    /// active bundle для устройства без pending-строки.
    EnrollmentRequired,
    /// active bundle без approve-записи (или approve не совпал с bundle).
    ApprovalMissing,
    /// Обе половины account identity не совпали с `KeyEpochPublicIdentity`.
    IdentityConflict,
}

/// Approve v2 (D30): durable approve record of an active device of the same epoch.
///
/// Both halves of the approve signature are stored for the pending-target D2D
/// wrap (§10.4/G1): the client reads them via `GET .../devices/{deviceId}/approve`.
#[derive(Debug, Clone)]
pub struct FscpV2ApproveWrite {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub device_uuid: Uuid,
    pub device_key_id: Uuid,
    pub approving_device_uuid: Uuid,
    pub new_device_signing_ed25519_public_key_base64_url: String,
    pub new_device_signing_ml_dsa65_public_key_base64_url: String,
    /// Ed25519 half of the approve signature (`ApproveDeviceV2RequestDto`).
    pub approval_signature_base64_url: String,
    /// ML-DSA-65 half of the approve signature.
    pub approval_ml_dsa65_signature_base64_url: String,
    pub now: OffsetDateTime,
}

/// Read approve record (G1): one row for a device of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredApproval {
    pub key_epoch_id: Uuid,
    pub device_key_id: Uuid,
    pub approving_device_uuid: Uuid,
    pub new_device_signing_ed25519_public_key_base64_url: String,
    pub new_device_signing_ml_dsa65_public_key_base64_url: String,
    pub approval_signature_base64_url: String,
    pub approval_ml_dsa65_signature_base64_url: String,
    pub approved_at: OffsetDateTime,
}

/// Итог approve v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpV2ApproveOutcome {
    Recorded,
    /// Устройство уже active — идемпотентный повтор.
    AlreadyActive,
    /// Approve-запись уже есть с другими ключами.
    ApprovalConflict,
}

// ── Device-to-device recovery v2 ────────────────────────────────────────────

/// Opaque v2 D2D envelope для хранения (`user_device_recovery_envelopes`).
#[derive(Debug, Clone)]
pub struct FscpV2D2dEnvelopeWrite {
    pub user_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub target_device_uuid: Uuid,
    pub source_device_uuid: Uuid,
    pub recovery_request_id: Uuid,
    pub transferred_key_epoch_ids: Vec<Uuid>,
    pub envelope_canonical_json: String,
    /// `(recoveryRequestId, subsetIndex)` — G1/G2: `subsetIndex = 0`, single envelope.
    pub subset_index: u32,
    /// `trustedDeviceApprovalToken`, переданный source-устройством рядом с конвертом (errata-8).
    pub trusted_device_approval_token: Option<String>,
}

/// Отказ store-уровня для D2D (маппится в `recover_key_subset_conflict`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2D2dStoreError {
    /// Тот же `recoveryRequestId`/`subsetIndex` с другим телом.
    SubsetConflict,
    Internal(String),
}

/// Сохранённый v2 D2D envelope для target-устройства.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpV2StoredD2dEnvelope {
    pub source_device_uuid: Uuid,
    pub recovery_request_id: Uuid,
    pub transferred_key_epoch_ids: Vec<Uuid>,
    pub envelope_canonical_json: String,
    pub trusted_device_approval_token: Option<String>,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

/// Порт серверного состояния FCS-2 (send, lease, epochs, backup/recovery,
/// devices, D2D). PostgreSQL — `FscpV2PgStore`.
pub trait FscpV2Store: Send + Sync {
    /// `(senderUserUuid, messageUuid)` из §7.7; проверяется до registry/epoch/OPK.
    fn stored_send<'a>(
        &'a self,
        sender_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredSend>, String>>;

    /// Все epoch-записи устройства (`user_device_keys_v2`).
    fn device_records<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2DeviceRecord>, String>>;

    /// Текущая v2 primary epoch пользователя (§3.2/D45).
    fn current_primary_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<Uuid>, String>>;

    /// Активные устройства `(userUuid, keyEpochId)` (без pending/revoked).
    fn active_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>>;

    /// Активные устройства пользователя вне `key_epoch_id` (`recipients_incomplete`).
    fn active_devices_outside_epoch<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>>;

    /// `KeyEpochPublicIdentity` v2 (обе половины) для сравнения с bundle (D54).
    fn epoch_identity<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2EpochIdentity>, String>>;

    /// Retained previous active bundle revision (§3.2; окно 1800 s).
    fn retained_bundle<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        bundle_revision: u64,
    ) -> BoxFuture<'a, Result<Option<FscpV2RetainedBundle>, String>>;

    /// Состояние OPK получателя.
    fn lease<'a>(
        &'a self,
        key: FscpV2LeaseKey,
        pre_key_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2LeaseRow>, String>>;

    /// Атомарный `available → reserved`; повторный `leaseId` — `AlreadyReserved`.
    fn reserve_lease<'a>(
        &'a self,
        request: FscpV2ReserveLease,
    ) -> BoxFuture<'a, Result<FscpV2ReserveOutcome, String>>;

    /// Записать принятый send и потребить OPK в одной транзакции (§7.16).
    fn persist_accepted_send<'a>(
        &'a self,
        accepted: FscpV2AcceptedSend,
    ) -> BoxFuture<'a, Result<FscpV2PersistOutcome, String>>;

    /// Атомарно перевести истёкшие `reserved` в `discarded` (§3.3/D43).
    fn discard_expired_reserved<'a>(
        &'a self,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<u64, String>>;

    // ── Lifecycle: FSM, epochs, backup/recovery, unlock ──────────────────────

    /// FSM-состояние `user_e2e_account_states` (`None` — `not_initialized`).
    fn account_state<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2AccountState>, String>>;

    /// Все v2 epoch-строки пользователя (`KeyEpochPublicIdentity` + watermark).
    fn epoch_records<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2EpochRecord>, String>>;

    /// Сохранённый v2 key backup текущей primary epoch (§10.1).
    fn key_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredKeyBackup>, String>>;

    /// Current v2 recovery record (D33).
    fn recovery_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredRecoveryBackup>, String>>;

    /// CAS-запись key backup + identity companions + watermark в одной транзакции.
    fn put_key_backup<'a>(
        &'a self,
        write: FscpV2KeyBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>>;

    /// CAS-запись current recovery record + watermark.
    fn put_recovery_backup<'a>(
        &'a self,
        write: FscpV2RecoveryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>>;

    /// Current encrypted-history record (`fscp_v2.md` §10.5).
    fn history_backup<'a>(
        &'a self,
        user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredHistoryBackup>, String>>;

    /// CAS-запись encrypted-history record (`historyRevision == stored + 1`).
    fn put_history_backup<'a>(
        &'a self,
        write: FscpV2HistoryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2HistoryWriteOutcome, String>>;

    /// `POST epochs` v2: one-time bootstrap / new-account init / normal rotation.
    fn create_epoch<'a>(
        &'a self,
        write: FscpV2EpochWrite,
    ) -> BoxFuture<'a, Result<FscpV2EpochWriteOutcome, String>>;

    /// `unlock-complete` v2: identity index + backup + watermark атомарно.
    fn unlock_complete<'a>(
        &'a self,
        write: FscpV2UnlockWrite,
    ) -> BoxFuture<'a, Result<FscpV2UnlockWriteOutcome, String>>;

    /// Idempotency-запись `(userUuid, operation, bodyHash)` (§3.6/§3.7).
    /// Записи с `expires_at <= now` считаются истёкшими (отсутствующими);
    /// повтор ключа после TTL — новый запрос, а не replay/conflict.
    fn idempotency<'a>(
        &'a self,
        user_uuid: Uuid,
        idempotency_key: Uuid,
        operation: &'a str,
        body_hash: &'a str,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<FscpV2Idempotency, String>>;

    // ── Devices: bundle update, approve, pending cap ─────────────────────────

    /// Pending-устройства `(userUuid, keyEpochId)` для cap 16 / TTL 24 h (§3.3).
    fn pending_devices<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2PendingDevice>, String>>;

    /// `PUT .../devices/{deviceId}/bundle` (D42): revision CAS + retained previous.
    fn put_device_bundle<'a>(
        &'a self,
        write: FscpV2DeviceBundleWrite,
    ) -> BoxFuture<'a, Result<FscpV2DeviceBundleOutcome, String>>;

    /// Approve v2: durable approve-запись active-устройства той же epoch (D30).
    fn approve_device<'a>(
        &'a self,
        write: FscpV2ApproveWrite,
    ) -> BoxFuture<'a, Result<FscpV2ApproveOutcome, String>>;

    /// `GET .../devices/{deviceId}/approve` (G1): the current approve record of a
    /// device of the account, owner-scoped. Prefers the primary epoch, then the
    /// latest record.
    fn device_approval<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredApproval>, String>>;

    // ── Device-to-device recovery v2 ────────────────────────────────────────

    /// Сохранить opaque v2 envelope (§10.4 replay правила).
    fn store_recovery_envelope_v2<'a>(
        &'a self,
        write: FscpV2D2dEnvelopeWrite,
    ) -> BoxFuture<'a, Result<OffsetDateTime, FscpV2D2dStoreError>>;

    /// Живой (неистёкший) v2 envelope target-устройства.
    fn recovery_envelope_v2<'a>(
        &'a self,
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        target_device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredD2dEnvelope>, String>>;

    // ── Per-request device proof nonces (§3.4) ─────────────────────────────

    /// Consume one device request proof nonce atomically.
    ///
    /// Returns `true` when the nonce was fresh and is now recorded, `false` when the
    /// same `(user_uuid, device_uuid, nonce_base64_url)` was already used (replay).
    /// Rows expired at `now` are pruned. The uniqueness check is durable.
    fn consume_device_request_nonce<'a>(
        &'a self,
        user_uuid: Uuid,
        device_uuid: Uuid,
        nonce_base64_url: &'a str,
        expires_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<bool, String>>;
}
