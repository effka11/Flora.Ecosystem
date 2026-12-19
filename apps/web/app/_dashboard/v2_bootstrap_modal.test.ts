import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { V2BootstrapGateAction } from "@/lib/fscp/v2_bootstrap_gate";
import { clearAllV2AccountPasswords, setV2AccountPassword } from "@/lib/fscp/v2_account_password_store";

type Action = Exclude<V2BootstrapGateAction, "none">;

type ModalProps = {
  open: boolean;
  action: Action;
  ownerUserUuid: string;
  requiresStepUp?: boolean;
  passwordPurpose?: "restore" | "bootstrap";
  errorMessage?: string;
  onClose: () => void;
  onCompleted: () => void;
  onRetry?: () => void;
  onRecover?: () => void;
};

// Node cannot evaluate a CSS module; the static render only needs a truthy class-name object.
const require = createRequire(import.meta.url);
const cssPath = require.resolve("./v2_bootstrap_modal.module.css");
require.cache[cssPath] = {
  id: cssPath,
  filename: cssPath,
  path: cssPath,
  loaded: true,
  exports: {},
  children: [],
  paths: [],
} as unknown as NodeModule;

async function render(overrides: Partial<ModalProps>): Promise<string> {
  const { V2BootstrapModal } = await import("./v2_bootstrap_modal");
  return renderToStaticMarkup(
    createElement(V2BootstrapModal, {
      open: true,
      action: "bootstrap-new",
      ownerUserUuid: "owner-uuid",
      onClose: () => {},
      onCompleted: () => {},
      ...overrides,
    }),
  );
}

function assertDataLossAcknowledgement(html: string): void {
  const dataLoss = html.match(/<p id="([^"]+)"[^>]*>Старые сообщения останутся/);
  assert.ok(dataLoss, "data-loss paragraph has an id");
  const dataLossId = dataLoss[1];
  assert.ok(dataLossId);

  const checkbox = html.match(/<input[^>]*type="checkbox"[^>]*>/);
  assert.ok(checkbox, "data-loss acknowledgement checkbox is rendered");
  assert.match(checkbox[0], /\brequired\b/);
  assert.ok(
    checkbox[0].includes(`aria-describedby="${dataLossId}"`),
    "checkbox is described by the data-loss paragraph",
  );
  assert.match(html, /Я понимаю, что старые сообщения будут недоступны/);
}

test("a closed modal renders nothing", async () => {
  assert.equal(await render({ open: false }), "");
});

test("bootstrap-new states the data loss and requires the account password for the backup", async () => {
  const html = await render({ action: "bootstrap-new" });
  assert.match(html, /Обновление шифрования сообщений/);
  assert.match(html, /Старые сообщения останутся зашифрованными прежним ключом/);
  assert.match(html, /Резервная копия ключей шифруется паролем аккаунта/);
  assert.match(html, /Пароль аккаунта/);
  assert.match(html, /type="password"/);
  assert.equal(html.includes("Повторите парольную фразу"), false);
  assert.equal(html.includes("Код из приложения"), false);
});

test("bootstrap-step-up asks for the account password when step-up or the backup password is missing", async () => {
  clearAllV2AccountPasswords();
  try {
    const needsPassword = await render({ action: "bootstrap-step-up", requiresStepUp: true });
    assert.match(needsPassword, /Пароль аккаунта/);
    assert.match(needsPassword, /type="password"/);
    assert.equal(needsPassword.includes("Повторите парольную фразу"), false);
    assert.equal(needsPassword.includes("Код из приложения"), false);

    const noStoredPassword = await render({ action: "bootstrap-step-up", requiresStepUp: false });
    assert.match(noStoredPassword, /Пароль аккаунта/);
    assert.match(noStoredPassword, /type="password"/);

    setV2AccountPassword("owner-uuid", "stored-account-password");
    const tokenReady = await render({ action: "bootstrap-step-up", requiresStepUp: false });
    assert.equal(tokenReady.includes("Пароль аккаунта"), false);
    assert.equal(tokenReady.includes('type="password"'), false);
    assert.match(tokenReady, /Резервная копия ключей шифруется паролем аккаунта/);
  } finally {
    clearAllV2AccountPasswords();
  }
});

test("both auto-bootstrap branches require the data-loss acknowledgement", async () => {
  for (const action of ["bootstrap-new", "bootstrap-step-up"] as const) {
    assertDataLossAcknowledgement(await render({ action }));
  }
});

test("provision-password asks for the account password with restore or bootstrap context", async () => {
  const restore = await render({ action: "provision-password", passwordPurpose: "restore" });
  assert.match(restore, /Введите пароль аккаунта, чтобы открыть резервную копию ключей/);
  assert.match(restore, /type="password"/);
  assert.match(restore, /Продолжить/);
  assert.equal(restore.includes("Я понимаю, что старые сообщения"), false);

  const bootstrap = await render({ action: "provision-password", passwordPurpose: "bootstrap" });
  assert.match(bootstrap, /Введите пароль аккаунта, чтобы создать резервную копию ключей/);
  assert.match(bootstrap, /type="password"/);
});

test("recovery-required renders the recovery wizard on its email step", async () => {
  const html = await render({ action: "recovery-required" });
  assert.match(html, /<form/);
  assert.match(html, /Подтвердите доступ к аккаунту/);
  assert.match(html, /type="email"/);
  assert.match(html, /Получить код/);
  assert.equal(
    html.includes("Восстановление доступа появится в следующем обновлении"),
    false,
  );
  assert.equal(html.includes("Обновить шифрование"), false);
  assert.match(html, /Позже/);
});

test("enroll-step-up asks for the password and supports a 2FA code step", async () => {
  const html = await render({ action: "enroll-step-up" });
  assert.match(html, /Введите пароль аккаунта, чтобы автоматически подтвердить это устройство/);
  assert.match(html, /Пароль аккаунта/);
  assert.match(html, /type="password"/);
  assert.equal(html.includes("Парольная фраза"), false);
  assert.equal(html.includes("Код из приложения"), false);
  assert.match(html, /Подтвердить устройство/);
});

test("awaiting-device, provisioning and error states render status without credential fields", async () => {
  const awaiting = await render({ action: "awaiting-device", onRetry: () => {} });
  assert.match(awaiting, /Ожидаем подтверждения с другого устройства/);
  assert.match(awaiting, /Проверить/);
  assert.equal(awaiting.includes("<input"), false);
  assert.equal(awaiting.includes("<form"), false);

  const provisioning = await render({ action: "provisioning" });
  assert.match(provisioning, /Настраиваем шифрование сообщений/);
  assert.equal(provisioning.includes("<input"), false);

  const failed = await render({
    action: "provisioning-error",
    errorMessage: "Не удалось подтвердить устройство. Повторите попытку.",
    onRetry: () => {},
  });
  assert.match(failed, /Не удалось подтвердить устройство/);
  assert.match(failed, /Повторить/);
  assert.equal(failed.includes("<input"), false);
});

test("wait and frozen show their status without a form", async () => {
  const wait = await render({ action: "wait" });
  assert.match(wait, /Шифрование сообщений обновляется\. Попробуйте позже\./);
  assert.equal(wait.includes("<form"), false);
  assert.equal(wait.includes("<input"), false);
  assert.equal(wait.includes('type="checkbox"'), false);
  assert.equal(wait.includes("Обновить шифрование"), false);

  const frozen = await render({ action: "frozen" });
  assert.match(frozen, /Аккаунт заморожен: сообщения временно недоступны\./);
  assert.equal(frozen.includes("<form"), false);
  assert.equal(frozen.includes("<input"), false);
  assert.equal(frozen.includes('type="checkbox"'), false);
  assert.equal(frozen.includes("Обновить шифрование"), false);
});

test("pending device offers account recovery when no second device is available", async () => {
  for (const action of ["awaiting-device", "enroll-step-up"] as const) {
    const without = await render({ action });
    assert.equal(without.includes("Восстановить доступ"), false);

    const withRecovery = await render({ action, onRecover: () => {} });
    assert.match(withRecovery, /Если другого устройства нет, восстановите доступ через email/);
    assert.match(withRecovery, /Восстановить доступ/);
    assert.equal(withRecovery.includes("\u2014"), false);
  }
});

test("no rendered state contains a long dash (U+2014)", async () => {
  const actions: Action[] = [
    "bootstrap-new",
    "bootstrap-step-up",
    "recovery-required",
    "wait",
    "frozen",
    "provisioning",
    "awaiting-device",
    "enroll-step-up",
    "provision-password",
    "provisioning-error",
  ];
  for (const action of actions) {
    const html = await render({
      action,
      errorMessage: "Не удалось подтвердить устройство. Повторите попытку.",
    });
    assert.equal(html.includes("\u2014"), false, `U+2014 rendered for ${action}`);
  }
});
