import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

type RecoveryFormProps = {
  ownerUserUuid: string;
  onClose: () => void;
  onCompleted: () => void;
  initialStep?: "email" | "code";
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

async function render(overrides: Partial<RecoveryFormProps> = {}): Promise<string> {
  const { V2BootstrapRecoveryForm } = await import("./v2_bootstrap_recovery_form");
  return renderToStaticMarkup(
    createElement(V2BootstrapRecoveryForm, {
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

test("the email step asks for the address and explains the code and the new password", async () => {
  const html = await render();

  assert.match(html, /Подтвердите доступ к аккаунту/);
  assert.match(html, /код на email/);
  assert.match(html, /задать новый пароль/);

  const emailInput = html.match(/<input[^>]*type="email"[^>]*>/);
  assert.ok(emailInput, "email input is rendered");
  assert.match(emailInput[0], /\brequired\b/);
  assert.match(emailInput[0], /autocomplete="email"/i);

  assert.match(html, /Получить код/);
  assert.equal(html.includes('type="password"'), false);
  assert.equal(html.includes('type="checkbox"'), false);
  assert.equal(html.includes("Восстановить доступ"), false);
});

test("the code step collects the code, both passwords and the passphrase", async () => {
  const html = await render({ initialStep: "code" });

  const codeInput = html.match(/<input[^>]*autocomplete="one-time-code"[^>]*>/i);
  assert.ok(codeInput, "one-time-code input is rendered");
  assert.match(html, /Код из сообщения/);

  assert.equal((html.match(/type="password"/g) ?? []).length, 4);
  assert.equal((html.match(/autocomplete="new-password"/gi) ?? []).length, 4);
  assert.match(html, /Новый пароль/);
  assert.match(html, /Повторите новый пароль/);
  assert.match(html, /Парольная фраза/);
  assert.match(html, /Повторите парольную фразу/);

  assertDataLossAcknowledgement(html);
  assert.match(html, /Парольная фраза не сохраняется на сервере/);
  assert.match(html, /Восстановить доступ/);
  assert.equal(html.includes("Код из приложения"), false);
});

test("both steps avoid a long dash (U+2014)", async () => {
  for (const initialStep of ["email", "code"] as const) {
    const html = await render({ initialStep });
    assert.equal(html.includes("\u2014"), false, `U+2014 rendered for ${initialStep}`);
  }
});
