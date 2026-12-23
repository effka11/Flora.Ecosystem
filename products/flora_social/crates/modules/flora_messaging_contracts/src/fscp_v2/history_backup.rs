//! History backup v2 (`fscp_v2.md` §10.5; encrypted chat history, variant 3).
//!
//! The server stores the outer record opaquely: it never decrypts
//! `ciphertextBase64Url` and never sees the account password. Strict JSON
//! (`deny_unknown_fields`) keeps the wire shape frozen; metadata belongs to the
//! AAD built and verified on the client.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Outer record cap in canonical JSON UTF-8 bytes (server-enforced).
pub const FSCP_V2_MAX_HISTORY_BACKUP_BYTES: usize = 8 * 1024 * 1024;
/// `version` / `historyFormatVersion` of the outer record and plaintext.
pub const FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION: i32 = 2;
/// History KDF minimums (§10.5, Argon2id baseline of D72).
pub const FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB: i32 = 65_536;
pub const FSCP_V2_HISTORY_KDF_MIN_ITERATIONS: i32 = 3;
/// Upper bounds protect the client from a server-chosen memory bomb KDF.
pub const FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB: i32 = 262_144;
pub const FSCP_V2_HISTORY_KDF_MAX_ITERATIONS: i32 = 16;
/// Fixed Argon2id parallelism; salt 16 B; XChaCha20-Poly1305 nonce 24 B.
pub const FSCP_V2_HISTORY_KDF_PARALLELISM: i32 = 1;
pub const FSCP_V2_HISTORY_SALT_BYTES: usize = 16;
pub const FSCP_V2_HISTORY_NONCE_BYTES: usize = 24;

/// `kdf` block of the history backup outer record (strict field names).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupKdfParamsV2Dto {
    pub name: String,
    pub memory_ki_b: i32,
    pub iterations: i32,
    pub parallelism: i32,
    pub salt_base64_url: String,
}

/// `aead` block of the history backup outer record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupAeadParamsV2Dto {
    pub name: String,
    pub nonce_base64_url: String,
}

/// Opaque `HistoryBackupRecord` v2 stored by the server (§10.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupRecordV2Dto {
    pub version: i32,
    pub history_format_version: i32,
    pub history_revision: u64,
    pub history_backup_key_id: Uuid,
    pub user_uuid: Uuid,
    pub primary_key_epoch_id: Uuid,
    pub kdf: HistoryBackupKdfParamsV2Dto,
    pub aead: HistoryBackupAeadParamsV2Dto,
    pub ciphertext_base64_url: String,
    pub created_at: String,
    pub updated_at: String,
}

/// `GET .../history-backup` v2 response: one opaque record per account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetHistoryBackupV2ResponseDto {
    pub history_backup: HistoryBackupRecordV2Dto,
}
