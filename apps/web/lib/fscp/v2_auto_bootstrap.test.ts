import assert from "node:assert/strict";
import test from "node:test";
import { bootstrapV2ActiveAccount, bootstrapV2InitialAccount } from "./v2_auto_bootstrap.js";
import type {
  V2BootstrapSubmitInput,
  V2BootstrapSubmitResult,
} from "./v2_bootstrap_gate.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const CONFIRMATION = "44444444-4444-4444-8444-444444444444";
const UUID = "55555555-5555-4555-8555-555555555555";

test("bootstrapV2InitialAccount uses the sealed passphrase and generated ids", async () => {
  const inputs: V2BootstrapSubmitInput[] = [];
  const result = await bootstrapV2InitialAccount(
    { ownerUserUuid: OWNER, deviceUuid: DEVICE },
    {
      getPassphrase: async () => "vault-passphrase",
      newUuid: () => CONFIRMATION,
      submit: async (input) => {
        inputs.push(input);
        return { status: "bootstrapped", newKeyEpochId: "epoch" };
      },
    },
  );

  assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: "epoch" });
  assert.deepEqual(inputs[0], {
    state: "not_initialized",
    ownerUserUuid: OWNER,
    deviceUuid: DEVICE,
    uxConfirmationId: CONFIRMATION,
    passphrase: "vault-passphrase",
  });
});

test("bootstrapV2ActiveAccount forwards a pre-acquired step-up token instead of a password", async () => {
  const inputs: V2BootstrapSubmitInput[] = [];
  const result = await bootstrapV2ActiveAccount(
    {
      ownerUserUuid: OWNER,
      deviceUuid: DEVICE,
      uxConfirmationId: CONFIRMATION,
      stepUpToken: "stored-step-up",
    },
    {
      getPassphrase: async () => "vault-passphrase",
      submit: async (input) => {
        inputs.push(input);
        return { status: "bootstrapped", newKeyEpochId: "epoch" };
      },
    },
  );

  assert.equal(result.status, "bootstrapped");
  assert.deepEqual(inputs[0], {
    state: "active",
    ownerUserUuid: OWNER,
    deviceUuid: DEVICE,
    uxConfirmationId: CONFIRMATION,
    passphrase: "vault-passphrase",
    stepUpToken: "stored-step-up",
  });
});

test("bootstrapV2ActiveAccount forwards password and optional 2FA code verbatim", async () => {
  const inputs: V2BootstrapSubmitInput[] = [];
  await bootstrapV2ActiveAccount(
    {
      ownerUserUuid: OWNER,
      deviceUuid: DEVICE,
      uxConfirmationId: CONFIRMATION,
      password: " padded-password ",
      twoFactorCode: "123456",
    },
    {
      getPassphrase: async () => "vault-passphrase",
      submit: async (input) => {
        inputs.push(input);
        return { status: "requiresTwoFactor" };
      },
    },
  );

  assert.equal(inputs[0]?.password, " padded-password ");
  assert.equal(inputs[0]?.twoFactorCode, "123456");
  assert.equal("stepUpToken" in (inputs[0] ?? {}), false);
});

test("bootstrapV2ActiveAccount generates a device UUID when none is stored", async () => {
  const inputs: V2BootstrapSubmitInput[] = [];
  await bootstrapV2ActiveAccount(
    { ownerUserUuid: OWNER, uxConfirmationId: CONFIRMATION, stepUpToken: "token" },
    {
      deviceUuid: () => DEVICE,
      getPassphrase: async () => "pass",
      submit: async (input) => {
        inputs.push(input);
        return { status: "bootstrapped", newKeyEpochId: "epoch" };
      },
    },
  );
  assert.equal(inputs[0]?.deviceUuid, DEVICE);
  assert.equal(inputs[0]?.passphrase, "pass");
});

test("auto bootstrap returns the submit outcome unchanged", async () => {
  const rejected: V2BootstrapSubmitResult = { status: "rejected", code: "notAllowed" };
  const result = await bootstrapV2InitialAccount(
    { ownerUserUuid: ` ${OWNER} `, deviceUuid: DEVICE, uxConfirmationId: CONFIRMATION },
    {
      getPassphrase: async () => "pass",
      submit: async () => rejected,
    },
  );
  assert.deepEqual(result, rejected);
  void UUID;
});
