//! Key backup v2, recovery backup v2 и unlock-complete v2 (`fscp_v2.md` §10;
//! D26/D33/D35/D44/D45/D62; e2e_security.md §PUT key-backup request body).
//!
//! Outer backup-объекты — opaque для сервера (он не расшифровывает `ciphertextBase64Url`),
//! но их метаданные, watermark и equality-поля входят в контракт. Plaintext
//! (`KeyBackupPlaintextV2Dto`) — форма AEAD-plaintext для клиента/backup-слоя; сервер
//! её не видит.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{AeadParamsDto, KdfParamsDto, UserDeviceKeyV2Dto, WordlistInfoDto};

const REDACTED: &str = "<redacted>";

/// Статус epoch в `keyEpochs[]` / `epochSetManifest` (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EpochStatusV2 {
    Active,
    Locked,
    Recovered,
    Retired,
}

/// Одна запись `conversationSessions[]` plaintext §10.1.
///
/// Ключ сессии — `(conversationUuid, ownDeviceUuid, peerUserUuid, peerDeviceUuid,
/// sessionId)`; `initiatorKeyEpochId`/`responderKeyEpochId` восстанавливают
/// направление сессии независимо от текущей epoch участника (D36).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupConversationSessionV2Dto {
    pub own_device_uuid: Uuid,
    pub conversation_uuid: Uuid,
    pub peer_user_uuid: Uuid,
    pub peer_device_uuid: Uuid,
    pub session_id_base64_url: String,
    pub initiator_device_uuid: Uuid,
    pub initiator_key_epoch_id: Uuid,
    pub responder_key_epoch_id: Uuid,
    pub ratchet_state_base64_url: String,
}

impl fmt::Debug for BackupConversationSessionV2Dto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackupConversationSessionV2Dto")
            .field("own_device_uuid", &self.own_device_uuid)
            .field("conversation_uuid", &self.conversation_uuid)
            .field("peer_user_uuid", &self.peer_user_uuid)
            .field("peer_device_uuid", &self.peer_device_uuid)
            .field("session_id_base64_url", &self.session_id_base64_url)
            .field("initiator_device_uuid", &self.initiator_device_uuid)
            .field("initiator_key_epoch_id", &self.initiator_key_epoch_id)
            .field("responder_key_epoch_id", &self.responder_key_epoch_id)
            .field("ratchet_state_base64_url", &REDACTED)
            .finish()
    }
}

/// Один элемент `keyEpochs[]` plaintext §10.1: root key, identity material и сессии.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupEpochPlaintextV2Dto {
    pub key_epoch_id: Uuid,
    pub status: EpochStatusV2,
    pub root_key_base64_url: String,
    pub account_identity_ed25519_private_key_base64_url: String,
    pub account_identity_ml_dsa65_private_key_base64_url: String,
    pub account_identity_ed25519_public_key_base64_url: String,
    pub account_identity_ml_dsa65_public_key_base64_url: String,
    pub conversation_sessions: Vec<BackupConversationSessionV2Dto>,
}

impl fmt::Debug for KeyBackupEpochPlaintextV2Dto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyBackupEpochPlaintextV2Dto")
            .field("key_epoch_id", &self.key_epoch_id)
            .field("status", &self.status)
            .field("root_key_base64_url", &REDACTED)
            .field("account_identity_ed25519_private_key_base64_url", &REDACTED)
            .field(
                "account_identity_ml_dsa65_private_key_base64_url",
                &REDACTED,
            )
            .field(
                "account_identity_ed25519_public_key_base64_url",
                &self.account_identity_ed25519_public_key_base64_url,
            )
            .field(
                "account_identity_ml_dsa65_public_key_base64_url",
                &self.account_identity_ml_dsa65_public_key_base64_url,
            )
            .field("conversation_sessions", &self.conversation_sessions)
            .finish()
    }
}

/// AEAD-plaintext v2 key/recovery backup (§10.1/§10.2): `{ primaryKeyEpochId, keyEpochs }`.
///
/// Not a server wire object: сервер не расшифровывает backup. Форма нужна
/// client/backup-слою и проверке `epochSetHash` после decrypt.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupPlaintextV2Dto {
    pub primary_key_epoch_id: Uuid,
    pub key_epochs: Vec<KeyBackupEpochPlaintextV2Dto>,
}

impl fmt::Debug for KeyBackupPlaintextV2Dto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyBackupPlaintextV2Dto")
            .field("primary_key_epoch_id", &self.primary_key_epoch_id)
            .field("key_epochs", &self.key_epochs)
            .finish()
    }
}

/// `UserE2EKeyBackup` v2 outer record (§10.1).
///
/// Outer equality fn unlock-complete (§10.3, D45/S11): `backupKeyId`,
/// `backupRevision`, `primaryKeyEpochId`, `epochSetRevision`, `epochSetHashBase64Url`
/// обязаны совпасть с полями signed payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupV2Dto {
    pub version: i32,
    pub backup_format_version: i32,
    pub backup_revision: u64,
    pub backup_key_id: Uuid,
    pub user_uuid: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub kdf: KdfParamsDto,
    pub aead: AeadParamsDto,
    pub ciphertext_base64_url: String,
    pub created_at: String,
    pub updated_at: String,
}

/// `UserE2ERecoveryBackup` v2 outer record (§10.2).
///
/// v2 хранит один current record на пользователя (D33); `usedAt` присутствует и
/// может быть `null`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryBackupV2Dto {
    pub version: i32,
    pub recovery_format_version: i32,
    pub recovery_revision: u64,
    pub recovery_key_id: Uuid,
    pub user_uuid: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub wordlist: WordlistInfoDto,
    pub kdf: KdfParamsDto,
    pub aead: AeadParamsDto,
    pub ciphertext_base64_url: String,
    pub created_at: String,
    pub updated_at: String,
    pub used_at: Option<String>,
}

/// Watermark v2 primary epoch (D26/D35): хранится на `KeyEpochPublicIdentity`-строке
/// (`user_e2e_key_epochs_v2`), первая v2 revision — `1`, watermark стартует с `0`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupWatermarkV2Dto {
    pub primary_key_epoch_id: Uuid,
    pub last_backup_revision: u64,
    pub last_recovery_revision: u64,
    pub updated_at: String,
}

/// Ответ `GET .../key-backup` v2: сохранённый opaque backup + watermark.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetKeyBackupV2ResponseDto {
    pub key_backup: KeyBackupV2Dto,
    pub watermark: KeyBackupWatermarkV2Dto,
}

/// Ответ `GET .../recovery-backup/{recoveryKeyId}` v2: current record + watermark
/// + короткоживущий токен recovery-flow (если FSM `recovering`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetRecoveryBackupV2ResponseDto {
    pub recovery_backup: RecoveryBackupV2Dto,
    pub watermark: KeyBackupWatermarkV2Dto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_unlock_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_unlock_token_expires_at: Option<String>,
}

/// Один `keyEpochs[]` элемент `epochSetManifest` (§10.1 commitment-имена; D45/S10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpochSetManifestEntryV2Dto {
    pub key_epoch_id: Uuid,
    pub status: EpochStatusV2,
    pub account_identity_ed25519_public_key_base64_url: String,
    pub account_identity_ml_dsa65_public_key_base64_url: String,
}

/// `epochSetManifest` на `PUT .../key-backup` (§10.3; D45).
///
/// Покрывает все `keyEpochId` plaintext, сортируется по `keyEpochId`; сервер
/// пересчитывает `epochSetHashBase64Url` из `{ schema: "flora.epoch-set-commitment.v2",
/// primaryKeyEpochId, keyEpochs }` и требует byte-equality.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpochSetManifestV2Dto {
    pub primary_key_epoch_id: Uuid,
    pub epoch_set_revision: u64,
    pub key_epochs: Vec<EpochSetManifestEntryV2Dto>,
}

/// Тело `PUT .../key-backup` v2: `{ keyBackup, epochSetManifest }` (§10.3; D45).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PutKeyBackupV2RequestDto {
    pub key_backup: KeyBackupV2Dto,
    pub epoch_set_manifest: EpochSetManifestV2Dto,
}

/// Companion-элемент `epochIdentityPublicKeys[]` v2: обе половины identity (§10.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpochIdentityPublicKeyV2Dto {
    pub key_epoch_id: Uuid,
    pub epoch_account_identity_public_key_base64_url: String,
    pub epoch_account_identity_ml_dsa65_public_key_base64_url: String,
}

/// Элемент `epochUnlockSignatures[]` v2: обе подписи одной epoch над payload
/// `flora.messaging.unlock-complete.v2` (§10.3; v1 `signatureBase64Url` не принимается).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpochUnlockSignatureV2Dto {
    pub key_epoch_id: Uuid,
    pub ed25519_base64_url: String,
    pub ml_dsa65_base64_url: String,
}

/// Тело `POST .../unlock-complete` v2 (§10.3; R23/S14; e2e_security.md §Unlock-complete).
///
/// `newDeviceKeyId` + полный active `newDeviceKeyBundle` заменяют v1-поля
/// `newDeviceSigningPublicKeyBase64Url`/`newDeviceAgreementPublicKeyBase64Url`;
/// proof — ровно один из `recoveryUnlockToken`/`trustedDeviceApprovalToken`.
///
/// Обе подписи каждой epoch подписывают ровно эту строку (§10.3; payload уже содержит
/// домен, второй префикс не добавляется):
///
/// ```text
/// flora.messaging.unlock-complete.v2 | userUuid | resetRequestId | challengeId | backupKeyId |
/// backupRevision | primaryKeyEpochId | epochSetRevision | epochSetHashBase64Url |
/// recoveredKeyEpochIds_sorted | epochIdentityPublicKeysHashBase64Url |
/// newDeviceKeyBundleHashBase64Url
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockCompleteV2RequestDto {
    pub reset_request_id: Uuid,
    pub idempotency_key: Uuid,
    pub challenge_id: Uuid,
    pub recovered_key_epoch_ids: Vec<Uuid>,
    pub epoch_identity_public_keys: Vec<EpochIdentityPublicKeyV2Dto>,
    pub epoch_unlock_signatures: Vec<EpochUnlockSignatureV2Dto>,
    pub key_backup: KeyBackupV2Dto,
    pub new_device_key_id: Uuid,
    pub new_device_key_bundle: UserDeviceKeyV2Dto,
    #[serde(default)]
    pub recovery_unlock_token: Option<String>,
    #[serde(default)]
    pub trusted_device_approval_token: Option<String>,
}
