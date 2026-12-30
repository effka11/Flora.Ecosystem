//! `POST .../epochs` v2 — cutover bootstrap, initial epoch нового аккаунта и normal
//! rotation (`fscp_v2.md` §3.5–§3.7; D18/D21/D29/D32/D41/D46).

use serde::Deserialize;
use uuid::Uuid;

use crate::{KeyBackupV2Dto, UserDeviceKeyV2Dto};

/// Тело `POST .../epochs` v2 (§3.5/§3.6/§3.7).
///
/// Один DTO на три сценария; различает их server-side account state:
/// - cutover bootstrap существующего v1-аккаунта (`active`/`locked`/`active_new_epoch`
///   без v2 primary epoch; D18/D21) — из `active` обязателен `stepUpToken` (D29);
/// - initial epoch нового v2-аккаунта (`not_initialized → active`; D32) —
///   `stepUpToken`/`accountRecoverySessionId` отсутствуют;
/// - normal v2 rotation (`locked` с существующей v2 primary epoch; D41) —
///   `accountRecoverySessionId`.
///
/// Отдельных signature-полей запроса нет (D46): обязательны `deviceSignature` и
/// `accountIdentity.signature` нового active `newDeviceKeyBundle`.
///
/// `deny_unknown_fields` is required: unknown fields (the v1 identity fields
/// `newDeviceSigningPublicKeyBase64Url`/`newDeviceAgreementPublicKeyBase64Url`,
/// extra signature fields and anything else) are rejected with `400` instead of
/// being ignored (D46, `e2e_security.md` §Create epoch).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateEpochV2RequestDto {
    pub idempotency_key: Uuid,
    pub ux_confirmation_id: Uuid,
    /// Fresh recovery session (cutover from `locked`/`active_new_epoch`, normal rotation).
    #[serde(default)]
    pub account_recovery_session_id: Option<Uuid>,
    /// Opaque Auth-issued step-up proof (D29); messaging его не выпускает и не
    /// проверяет сам — порт Auth живёт в отдельной полосе. Отсутствует для
    /// new-account init и `locked`.
    #[serde(default)]
    pub step_up_token: Option<String>,
    pub new_key_epoch_id: Uuid,
    /// Ed25519-половина account identity новой epoch.
    pub new_epoch_account_identity_public_key_base64_url: String,
    /// ML-DSA-65-половина account identity новой epoch.
    pub new_epoch_account_identity_ml_dsa65_public_key_base64_url: String,
    pub new_device_key_id: Uuid,
    pub new_device_key_bundle: UserDeviceKeyV2Dto,
    pub key_backup: KeyBackupV2Dto,
}
