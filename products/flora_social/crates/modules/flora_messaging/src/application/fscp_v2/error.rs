//! FCS-2 v2 send/lease отказы и их маппинг на стабильные коды `fscp_v2.md` §16.
//!
//! `fscp_core` отдаёт структурную категорию (`EnvelopeErrorV2`), серверные шаги
//! §7 — `FscpV2ErrorCode` из contracts. HTTP-слой только сериализует пару
//! `{ code, error }`; новых кодов здесь не появляется.

use flora_messaging_contracts::FscpV2ErrorCode;
use fscp_core::v2::envelope::EnvelopeErrorV2;

/// Отказ v2 send (маппится в HTTP в `http/mod.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2SendReject {
    /// Стабильный §16-код (wire/devices).
    Wire(FscpV2ErrorCode),
    /// `MessagesAccess` запретил пару (403, без §16-кода).
    RecipientForbidden,
    /// Chat protection from untrusted devices forbids this sender device (403).
    UntrustedDeviceForbidden,
    /// Tagged send без franking-подписи (503, как v1).
    SigningUnavailable,
    /// Ошибка хранилища/внутренняя инварианта (500).
    Internal(String),
}

impl FscpV2SendReject {
    #[must_use]
    pub fn code(&self) -> Option<FscpV2ErrorCode> {
        match self {
            Self::Wire(code) => Some(*code),
            Self::RecipientForbidden
            | Self::UntrustedDeviceForbidden
            | Self::SigningUnavailable
            | Self::Internal(_) => None,
        }
    }
}

/// Отказ `GET .../pre-key` (§3.3/D63).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2LeaseReject {
    /// `400 messaging.e2e.devices.prekey_lease_request_invalid`.
    RequestInvalid,
    /// Пул OPK исчерпан: сервер не выдаёт lease; клиент принимает решение о
    /// signed-pre-key fallback (`oneTimePreKeyId = null`) по последнему известному
    /// published bundle (§3.3) — отдельного wire-кода в §16 нет.
    Exhausted,
    /// Ошибка хранилища (500).
    Internal(String),
}

impl FscpV2LeaseReject {
    #[must_use]
    pub fn code(&self) -> Option<FscpV2ErrorCode> {
        match self {
            Self::RequestInvalid | Self::Exhausted => {
                Some(FscpV2ErrorCode::DevicesPreKeyLeaseRequestInvalid)
            }
            Self::Internal(_) => None,
        }
    }
}

/// Structural validator → §16-код. Server не возвращает клиентский
/// `envelope_rejected`: подпись/bundle на сервере — `malformed_envelope` (§7.10/§7.14).
#[must_use]
pub fn reject_from_envelope(error: &EnvelopeErrorV2) -> FscpV2SendReject {
    match error {
        EnvelopeErrorV2::Malformed(_)
        | EnvelopeErrorV2::SignatureRejected(_)
        | EnvelopeErrorV2::BundleRejected(_) => {
            FscpV2SendReject::Wire(FscpV2ErrorCode::WireMalformedEnvelope)
        }
        EnvelopeErrorV2::RecipientsIncomplete(_) => {
            FscpV2SendReject::Wire(FscpV2ErrorCode::WireRecipientsIncomplete)
        }
        EnvelopeErrorV2::RecipientsLimitExceeded(_) => {
            FscpV2SendReject::Wire(FscpV2ErrorCode::WireRecipientsLimitExceeded)
        }
        EnvelopeErrorV2::EnvelopeTooLarge(_) => {
            FscpV2SendReject::Wire(FscpV2ErrorCode::WireEnvelopeTooLarge)
        }
        // `EnvelopeErrorV2` — `#[non_exhaustive]`: новая категория трактуется как
        // structural rejection, а не пропускается.
        _ => FscpV2SendReject::Wire(FscpV2ErrorCode::WireMalformedEnvelope),
    }
}

#[must_use]
pub fn malformed() -> FscpV2SendReject {
    FscpV2SendReject::Wire(FscpV2ErrorCode::WireMalformedEnvelope)
}

#[must_use]
pub fn recipients_incomplete() -> FscpV2SendReject {
    FscpV2SendReject::Wire(FscpV2ErrorCode::WireRecipientsIncomplete)
}

#[must_use]
pub fn lease_expired() -> FscpV2SendReject {
    FscpV2SendReject::Wire(FscpV2ErrorCode::WirePreKeyLeaseExpired)
}

#[must_use]
pub fn message_uuid_conflict() -> FscpV2SendReject {
    FscpV2SendReject::Wire(FscpV2ErrorCode::WireMessageUuidConflict)
}

pub(crate) fn internal(error: impl std::fmt::Display) -> FscpV2SendReject {
    FscpV2SendReject::Internal(error.to_string())
}

/// Отказ v2 lifecycle endpoints (`POST epochs`, backup GET/PUT, `unlock-complete`,
/// `PUT .../bundle`, approve v2, D2D recovery v2).
///
/// Коды — точные §16/D45; два семейства вне списка сохранены с v1-паритетом:
/// `key_backup.account_locked`/`account_frozen` (403) и v1-коды устройств
/// (`devices.not_allowed_in_current_account_state`, `devices.approval_signature_invalid`),
/// потому что §16 не вводит для этих ветвей отдельных v2-кодов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2LifecycleReject {
    /// Стабильный §16/D45-код (HTTP-статус — в паре с кодом).
    Code(FscpV2ErrorCode),
    /// Тот же §16/D45-код с деталью в `error`-строке.
    CodeWithDetail(FscpV2ErrorCode, String),
    /// v1-паритетный код вне v2-списка: `(code, status)`.
    LegacyCode { code: &'static str, status: u16 },
    /// `400` без §16-кода: в спецификации нет кода для этой ветки.
    BadRequest(String),
    /// `403` без §16-кода (чужой user, FSM v1-паритета).
    Forbidden(String),
    /// `404` без §16-кода (`recovery_backup.not_found` имеет отдельный код).
    NotFound(String),
    /// `503`: the Auth port or its store is unreachable — fail-closed, no §16 code.
    Unavailable(String),
    /// Ошибка хранилища/внутренняя инварианта.
    Internal(String),
}

impl FscpV2LifecycleReject {
    #[must_use]
    pub fn code(&self) -> Option<FscpV2ErrorCode> {
        match self {
            Self::Code(code) | Self::CodeWithDetail(code, _) => Some(*code),
            Self::LegacyCode { .. }
            | Self::BadRequest(_)
            | Self::Forbidden(_)
            | Self::NotFound(_)
            | Self::Unavailable(_)
            | Self::Internal(_) => None,
        }
    }

    /// Точная строка `code` (None — тело без `code`).
    #[must_use]
    pub fn code_str(&self) -> Option<&'static str> {
        match self {
            Self::Code(code) | Self::CodeWithDetail(code, _) => Some(code.as_str()),
            Self::LegacyCode { code, .. } => Some(code),
            Self::BadRequest(_)
            | Self::Forbidden(_)
            | Self::NotFound(_)
            | Self::Unavailable(_)
            | Self::Internal(_) => None,
        }
    }

    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::Code(code) | Self::CodeWithDetail(code, _) => code.http_status(),
            Self::LegacyCode { status, .. } => *status,
            Self::BadRequest(_) => 400,
            Self::Forbidden(_) => 403,
            Self::NotFound(_) => 404,
            Self::Unavailable(_) => 503,
            Self::Internal(_) => 500,
        }
    }

    /// Текст для поля `error`; для чистого `Code` — его строка (v1-паритет).
    #[must_use]
    pub fn error(&self) -> Option<String> {
        match self {
            Self::Code(code) => Some(code.as_str().to_string()),
            Self::CodeWithDetail(_, detail) => Some(detail.clone()),
            Self::LegacyCode { .. } => None,
            Self::BadRequest(detail)
            | Self::Forbidden(detail)
            | Self::NotFound(detail)
            | Self::Unavailable(detail)
            | Self::Internal(detail) => Some(detail.clone()),
        }
    }

    /// Код §16 с деталью в `error`-строке.
    #[must_use]
    pub fn with_detail(code: FscpV2ErrorCode, detail: impl Into<String>) -> Self {
        Self::CodeWithDetail(code, detail.into())
    }
}

/// Маппинг ошибок `fscp_core::v2::backup` в §10.3-коды; `key` — семейство кода
/// (key/recovery backup) в зависимости от эндпоинта.
#[must_use]
pub fn reject_from_backup(
    error: &fscp_core::v2::backup::BackupErrorV2,
    recovery: bool,
) -> FscpV2LifecycleReject {
    use fscp_core::v2::backup::BackupErrorV2;
    match error {
        BackupErrorV2::UnsupportedVersion => FscpV2LifecycleReject::Code(if recovery {
            FscpV2ErrorCode::RecoveryBackupUnsupportedVersion
        } else {
            FscpV2ErrorCode::KeyBackupUnsupportedVersion
        }),
        BackupErrorV2::KdfNotAllowed(_) => FscpV2LifecycleReject::Code(if recovery {
            FscpV2ErrorCode::RecoveryBackupKdfNotAllowed
        } else {
            FscpV2ErrorCode::KeyBackupKdfNotAllowed
        }),
        BackupErrorV2::WordlistAadMismatch(_) => FscpV2LifecycleReject::Code(if recovery {
            FscpV2ErrorCode::RecoveryBackupUnsupportedVersion
        } else {
            FscpV2ErrorCode::KeyBackupUnsupportedVersion
        }),
        BackupErrorV2::ManifestMismatch(detail) => FscpV2LifecycleReject::with_detail(
            if recovery {
                FscpV2ErrorCode::RecoveryBackupEpochMismatch
            } else {
                FscpV2ErrorCode::KeyBackupManifestMismatch
            },
            *detail,
        ),
        BackupErrorV2::TooLarge(_) => {
            FscpV2LifecycleReject::Code(FscpV2ErrorCode::KeyBackupTooLarge)
        }
        // На сервере plaintext не расшифровывается: категория достижима только в
        // клиентских тестах, но маппинг обязан быть закрытым.
        BackupErrorV2::MalformedPlaintext(_) => {
            FscpV2LifecycleReject::BadRequest((*error).to_string())
        }
        _ => FscpV2LifecycleReject::BadRequest((*error).to_string()),
    }
}

impl FscpV2LifecycleReject {
    #[must_use]
    pub fn detail(self, detail: impl Into<String>) -> Self {
        match self {
            Self::Code(code) => Self::CodeWithDetail(code, detail.into()),
            other => other,
        }
    }
}

#[must_use]
pub(crate) fn lifecycle_internal(error: impl std::fmt::Display) -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Internal(error.to_string())
}

/// Код `epochs.not_allowed_in_current_account_state` (409).
#[must_use]
pub(crate) fn epochs_not_allowed() -> FscpV2LifecycleReject {
    FscpV2LifecycleReject::Code(FscpV2ErrorCode::EpochsNotAllowedInCurrentAccountState)
}
