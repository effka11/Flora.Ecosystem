/**
 * Visible strings shared by the FCS-2 v2 bootstrap gate dialog and its account-recovery wizard
 * (`FCS2-5a`, web slices 60b/62b).
 *
 * Both surfaces read this module so the gate copy and the recovery form cannot drift apart.
 * Credentials, tokens and passphrases never pass through here.
 */

export const GENERIC_FAILURE = "Не удалось обновить шифрование. Повторите попытку.";

export const DATA_LOSS_TEXT =
  "Старые сообщения останутся зашифрованными прежним ключом и не будут доступны в новом шифровании.";

export const PASSPHRASE_HINT =
  "Парольная фраза не сохраняется на сервере. Без неё восстановить доступ на новом устройстве нельзя.";

export const TWO_FACTOR_HINT = "Введите код из приложения-аутентификатора.";

/** Guards of the bootstrap gate form. */
export const PASSWORD_REQUIRED = "Введите пароль.";
export const PASSPHRASE_REQUIRED = "Введите парольную фразу.";
export const PASSPHRASE_MISMATCH = "Парольные фразы не совпадают.";
export const ACKNOWLEDGEMENT_REQUIRED = "Подтвердите, что понимаете последствия.";

/** Guards of the recovery wizard. */
export const EMAIL_REQUIRED = "Введите email.";
export const RECOVERY_CODE_REQUIRED = "Введите код из сообщения.";
export const RECOVERY_PASSWORD_REQUIRED = "Укажите новый пароль.";
/** Mirrors the server password-reset minimum so a short password never spends a login attempt. */
export const RECOVERY_PASSWORD_TOO_SHORT = "Новый пароль должен быть не короче 8 символов.";
export const RECOVERY_PASSWORD_MISMATCH = "Пароли не совпадают.";

/** Recovery outcomes the account state cannot satisfy. */
export const RECOVERY_STATE_UNSUPPORTED =
  "Состояние аккаунта не поддерживает восстановление. Перезагрузите страницу.";
export const RECOVERY_SESSION_INVALID =
  "Сессия восстановления недействительна. Перезагрузите страницу.";

/** Russian message of one kernel rejection; the generic text covers codes this bridge does not know. */
export function v2BootstrapRejectedMessage(code: string): string {
  switch (code) {
    case "identityConflict":
      return "Новая эпоха уже создана на другом устройстве. Нужно восстановление доступа.";
    case "revisionConflict":
    case "epochMismatch":
      return "Состояние ключей изменилось. Перезагрузите страницу.";
    case "unsupportedVersion":
      return "Клиент устарел. Обновите страницу.";
    case "notAllowed":
      return "Сейчас обновление недоступно для этого аккаунта.";
    case "kdfNotAllowed":
      return "Не удалось создать резервную копию.";
    default:
      return GENERIC_FAILURE;
  }
}
