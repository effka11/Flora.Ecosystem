import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { V2BootstrapGateAction } from "@/lib/fscp/v2_bootstrap_gate";

type Action = Exclude<V2BootstrapGateAction, "none">;

type ModalProps = {
  open: boolean;
  action: Action;
  ownerUserUuid: string;
  onClose: () => void;
  onCompleted: () => void;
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

test("a closed modal renders nothing", async () => {
  assert.equal(await render({ open: false }), "");
});

test("bootstrap-new asks for the passphrase and states the data loss", async () => {
  const html = await render({ action: "bootstrap-new" });
  assert.match(html, /Обновление шифрования сообщений/);
  assert.match(html, /Старые сообщения останутся зашифрованными прежним ключом/);
  assert.match(html, /Парольная фраза/);
  assert.match(html, /Повторите парольную фразу/);
  assert.match(html, /Парольная фраза не сохраняется на сервере/);
  assert.equal(html.includes("Пароль аккаунта"), false);
  assert.equal(html.includes("Код из приложения"), false);
});

test("bootstrap-step-up asks for the account password before any 2FA challenge", async () => {
  const html = await render({ action: "bootstrap-step-up" });
  assert.match(html, /Пароль аккаунта/);
  assert.match(html, /Парольная фраза/);
  assert.match(html, /Повторите парольную фразу/);
  assert.equal(html.includes("Код из приложения"), false);
});

test("recovery-required explains the staged recovery without a form", async () => {
  const html = await render({ action: "recovery-required" });
  assert.match(
    html,
    /На этом устройстве нет ключей новой эпохи\. Восстановление доступа появится в следующем обновлении\./,
  );
  assert.equal(html.includes("<form"), false);
  assert.equal(html.includes("<input"), false);
  assert.equal(html.includes("Обновить шифрование"), false);
  assert.match(html, /Позже/);
});

test("wait and frozen show their status without a form", async () => {
  const wait = await render({ action: "wait" });
  assert.match(wait, /Шифрование сообщений обновляется\. Попробуйте позже\./);
  assert.equal(wait.includes("<form"), false);
  assert.equal(wait.includes("<input"), false);
  assert.equal(wait.includes("Обновить шифрование"), false);

  const frozen = await render({ action: "frozen" });
  assert.match(frozen, /Аккаунт заморожен: сообщения временно недоступны\./);
  assert.equal(frozen.includes("<form"), false);
  assert.equal(frozen.includes("<input"), false);
  assert.equal(frozen.includes("Обновить шифрование"), false);
});

test("no rendered state contains a long dash (U+2014)", async () => {
  const actions: Action[] = [
    "bootstrap-new",
    "bootstrap-step-up",
    "recovery-required",
    "wait",
    "frozen",
  ];
  for (const action of actions) {
    const html = await render({ action });
    assert.equal(html.includes("\u2014"), false, `U+2014 rendered for ${action}`);
  }
});
