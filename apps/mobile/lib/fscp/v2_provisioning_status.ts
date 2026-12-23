/**
 * UI policy for the legacy v1 FSCP banner vs the FCS-2 device provisioning verdict.
 *
 * On an `fcs2` server the v1 key-backup route is served by the v2 handler, so a legacy password
 * restore can never succeed: a `backup_not_found` / `needs_restore` banner would send the user into
 * a dead-end unlock sheet. The v2 provisioning verdicts that come from the server
 * (`needs-bootstrap`, `pending`, `active`, `already-active`, `password-required`) prove the account is on the v2 path,
 * so the legacy banner and auto-opened password sheet must yield to the v2 guidance.
 *
 * No React Native, Expo or storage import here, so the module runs in node vitest and in Hermes.
 */

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";

/** One banner row: the text and an optional action label the screen maps to its handler. */
export type V2ProvisioningBanner = Readonly<{ text: string; action?: string }>;

/**
 * Whether the verdict proves the account's message encryption is owned by FCS-2.
 *
 * Only the server-driven lifecycle answers count: `unavailable`, `failed` and an absent verdict
 * leave the legacy v1 UI in place so a legacy (non-fcs2) server keeps its password restore.
 */
export function v2ProvisioningOwnsEncryption(
  result: V2DeviceProvisioningResult | null | undefined,
): boolean {
  if (!result) return false;
  return (
    result.kind === "needs-bootstrap" ||
    result.kind === "pending" ||
    result.kind === "active" ||
    result.kind === "already-active" ||
    result.kind === "password-required"
  );
}

/**
 * Banner for a v2-owned account, or `null` when there is nothing to warn about.
 *
 * `needs-bootstrap` means the account has no v2 primary epoch yet: per ADR-27 the first epoch is
 * created only on web, so the banner points there and offers no password action.
 * `pending` means this device waits for approval on an active web device; the action re-runs
 * provisioning once the user has approved it.
 */
export function v2ProvisioningBanner(
  result: V2DeviceProvisioningResult | null | undefined,
): V2ProvisioningBanner | null {
  if (!v2ProvisioningOwnsEncryption(result) || !result) return null;
  switch (result.kind) {
    case "needs-bootstrap":
      return {
        text: "Шифрование сообщений не настроено. Откройте сообщения на веб-версии Flora, чтобы включить его.",
      };
    case "pending":
      return {
        text: "Устройство ожидает подтверждения на веб-версии Flora. Подтвердите его в разделе «Безопасность».",
        action: "Проверить",
      };
    case "password-required":
      return {
        text: "Для доступа к истории сообщений нужен пароль аккаунта. Войдите заново, чтобы восстановить ключи.",
      };
    default:
      return null;
  }
}

/** Thread hint for a v2-owned account whose DM is still gated (no active device yet). */
export function v2ThreadBlockedText(
  result: V2DeviceProvisioningResult | null | undefined,
): string {
  if (result && result.kind === "needs-bootstrap") {
    return "Шифрование сообщений не настроено. Включите его на веб-версии Flora, затем вернитесь сюда.";
  }
  if (result && result.kind === "pending") {
    return "Устройство ожидает подтверждения на веб-версии Flora. После подтверждения вернитесь сюда.";
  }
  if (result && result.kind === "password-required") {
    return "Войдите заново с паролем аккаунта, чтобы восстановить ключи шифрования.";
  }
  return "Расшифровка недоступна. Нажмите, чтобы ввести пароль и восстановить ключи.";
}
