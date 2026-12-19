import { describe, expect, it } from "vitest";

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";
import {
  v2ProvisioningBanner,
  v2ProvisioningOwnsEncryption,
  v2ThreadBlockedText,
} from "./v2_provisioning_status";

describe("v2ProvisioningOwnsEncryption", () => {
  it("accepts only server-driven lifecycle verdicts", () => {
    const owned: V2DeviceProvisioningResult[] = [
      { kind: "needs-bootstrap" },
      { kind: "pending" },
      { kind: "active" },
      { kind: "already-active" },
      { kind: "password-required", purpose: "restore" },
    ];
    for (const result of owned) {
      expect(v2ProvisioningOwnsEncryption(result)).toBe(true);
    }

    const notOwned: (V2DeviceProvisioningResult | null | undefined)[] = [
      null,
      undefined,
      { kind: "unavailable" },
      { kind: "failed", stage: "epoch", code: "not_found" },
      { kind: "failed", stage: "unexpected", code: null },
    ];
    for (const result of notOwned) {
      expect(v2ProvisioningOwnsEncryption(result)).toBe(false);
    }
  });
});

describe("v2ProvisioningBanner", () => {
  it("points to web bootstrap when the account has no v2 epoch", () => {
    expect(v2ProvisioningBanner({ kind: "needs-bootstrap" })).toEqual({
      text: "Шифрование сообщений не настроено. Откройте сообщения на веб-версии Flora, чтобы включить его.",
    });
  });

  it("offers a retry action for a pending device awaiting web approval", () => {
    expect(v2ProvisioningBanner({ kind: "pending" })).toEqual({
      text: "Устройство ожидает подтверждения на веб-версии Flora. Подтвердите его в разделе «Безопасность».",
      action: "Проверить",
    });
  });

  it("offers a password prompt verdict for a policy-off device without a stashed password", () => {
    expect(v2ProvisioningBanner({ kind: "password-required", purpose: "restore" })).toEqual({
      text: "Для доступа к истории сообщений нужен пароль аккаунта. Войдите заново, чтобы восстановить ключи.",
    });
  });

  it("shows nothing for an active device and for non-v2 verdicts", () => {
    expect(v2ProvisioningBanner({ kind: "active" })).toBeNull();
    expect(v2ProvisioningBanner({ kind: "already-active" })).toBeNull();
    expect(v2ProvisioningBanner({ kind: "failed", stage: "unexpected", code: null })).toBeNull();
    expect(v2ProvisioningBanner(null)).toBeNull();
  });
});

describe("v2ThreadBlockedText", () => {
  it("explains the web bootstrap and approval steps", () => {
    expect(v2ThreadBlockedText({ kind: "needs-bootstrap" })).toContain("веб-версии Flora");
    expect(v2ThreadBlockedText({ kind: "pending" })).toContain("ожидает подтверждения");
    expect(v2ThreadBlockedText({ kind: "password-required", purpose: "restore" })).toContain(
      "Войдите заново с паролем аккаунта",
    );
    expect(v2ThreadBlockedText(null)).toBe(
      "Расшифровка недоступна. Нажмите, чтобы ввести пароль и восстановить ключи.",
    );
  });
});
