import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it, vi } from "vitest";

import {
  FSCP_DECRYPT_ERROR_CODES,
  FSCP_DECRYPT_ERROR_TEXT,
  FSCP_FACADE_ABI_VERSION,
  FSCP_FACADE_ERROR_CODES,
  FSCP_REPLAY_VERDICTS,
  FSCP_WASM_MODULE_PATH,
  FscpFacadeError,
  fscpDecryptErrorText,
  initFscpFacade,
  type FscpFacade,
  type FscpKeyBackupPayload,
  type FscpOpenedPlaintext,
  type FscpProfileRef,
  type FscpRecoveryBackupPayload,
  type FscpReplayIdentity,
  type FscpReviewFrankingDisclosureParams,
  type FscpSessionState,
  type FscpTransportHandler,
  type FscpTransportRequest,
  type FscpTransportResponse,
  type FscpWasmGlue,
  type FscpWasmReplayGate,
} from "./wasm.js";
import { FRANKING_REVIEW_MAX_BLOCKS } from "../contracts/franking.js";

/**
 * Frozen v1 DM wire produced by the Rust facade builder
 * (`flora_client_web/src/web/fscp_facade.rs`, test `the_builder_produces_the_frozen_v1_wire`:
 * counter RNG, sender/receiver ids above, body `golden`). The wrapper must never rewrite a wire.
 */
const FSCP_GOLDEN_DM_WIRE_V1 = "fscp1:eyJ2ZXJzaW9uIjoxLCJtZXNzYWdlVXVpZCI6IjQ0NDQ0NDQ0LTQ0NDQtNDQ0NC04NDQ0LTQ0NDQ0NDQ0NDQ0NCIsImNvbnZlcnNhdGlvblV1aWQiOiI1MmFiZmYyYy0wMDY0LTU3NDAtODA2Mi1lNGQ3MmE3ZjZjNWYiLCJrZXlFcG9jaElkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIiwic2VuZGVyVXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJzZW5kZXJEZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwibWVzc2FnZUtleUlkIjoiNTU1NTU1NTUtNTU1NS00NTU1LTg1NTUtNTU1NTU1NTU1NTU1IiwiY3JlYXRlZEF0IjoiMjAyNi0xMS0yOVQxMjowMDowMC4wMDBaIiwiY2lwaGVydGV4dEJhc2U2NFVybCI6IldKY1BEVFRQbEJiR25FN3dlbmZaa04wRFRrNVk0WVItOG4wQTBabFo3UEtjWm1qZ3hhMDI0VVd1YldISlVBRExGNDFlX1YyLWhVQmZUMkRlUlRuWkduYUJHSkkxYTdVaDdNUVNGdk40d3VkLTBRcGtFREljalNvcTdlWmxOZlQ2LW1WclFfZE13cUNidkNiaWNQWE9BVVVFd0o5N3hHU0RMSnFHZmhPRXlfMVNISWR1TU5RV0ctaUlUZnBpMUJFcWxDcGxaTGpwSDN5YjVLVHU5RDVGbjhNQWQ3U3l3UzdMVjdvTTItWUoyQ1c5TmI0V2xMOVVJTjFmTGlyQmVJTlB5YXJ1ck1lRjdGREZlSlBSdlYzX2FMc1J5ODEzWGJkVVdZN0piQjR3N2tKWlVZQkNjOVJ2bFVNOGlPWEFIb3NUTVViN2ZSbXgwUG83bEROOWhMYlVMRS1LSTBzeDYyWmg0eWViNm5lZ3hFcyIsImFlYWQiOnsibmFtZSI6InhjaGFjaGEyMC1wb2x5MTMwNSIsIm5vbmNlQmFzZTY0VXJsIjoicGdzZEV4bGI1R2g5bHlBaUxPaGdvRkpLZEY0TkhGckwifSwicmVjaXBpZW50cyI6W3sidXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJJN0NNbWtlQlFUa2hNLTZGNGNwQjZtTGN6c2FmdFJGdG9IRTRBYlJiaEhVIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiI0NDYxODg0MC0zMWMzLTU0YWItOWRhMS1iMmYwMDFhYjEwZDAiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6ImJpQkJ3ZmdWQXlFR3JlNWNKY2d6a0F5d2R2ZGFwNWFhX0VXMXNLblNuLXciLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IkhwV3VVblN0QXlBVnBRVXh2ZUFYRVl6VkxyVEdvY1hzIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJFQXM5SWEtSFo3T1VlRkE2cTdkT2ZhZW5oY0llaEoydmg0dnNBcy1sRGd2SklUVlduNmhsdU5pOHN5NWRKNi1wIn19LHsidXNlclV1aWQiOiIyMjIyMjIyMi0yMjIyLTQyMjItODIyMi0yMjIyMjIyMjIyMjIiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJyOHZwSENZcUlGTTdtRzVxWVo5ejQ3aG5RdnVyMVFqM2dySmNScUFrY1RZIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiIzNmE1MzlmNy00NTA3LTVmYWMtOTZjNy1kODJhNmQ5OTY4MjYiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6InJ3TzlvVjFDV0FaajdCMWZ3SGFsWEVPNzgxZzIxeUVqTlBqdDNnTDlKamMiLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IjU2NEtIcUo4NEhvUkVhb2w5Nkh4UjFsVE9WcEl4RENyIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJBSFNOVno5eEctSVZsSVFpQ2stMUlYUF80ajkwb2d4XzQ4VGpBLXB4aGd1blVRck9lSUtSVTU4ZWlaLVV1empzIn19XSwic2VuZGVyU2lnbmluZ1B1YmxpY0tleUJhc2U2NFVybCI6Inp6Vkhmck55SEI4Ylp4Z1k2WDdmUDVya1dDeVllcVFBVjdIQ2pBUUNLeVEiLCJzZW5kZXJTaWduYXR1cmVCYXNlNjRVcmwiOiJpU0JtVUktTzNuUzNwYU1KR09CVURJYXBxeGRicXV0TWJKZ2VKTUlkQ25ocHcxMjd0ZkdFdkN5N2M4ZXBqaEVnNzQzVXctTEtsZGYxTnlpWWtoU1lCdyJ9";

const PLAINTEXT_FIXTURE = '{"type":"blocks","version":1,"blocks":[]}';

const IDENTITY: FscpReplayIdentity = {
  senderDeviceUuid: "00000000-0000-4000-8000-000000000002",
  messageUuid: "44444444-4444-4444-8444-444444444444",
  sessionId: "66666666-6666-4666-8666-666666666666",
  dhPublicBase64Url: "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIc",
  ratchetN: 0,
};

/** Store-backed entries carry the account and the origin namespace. */
const PROFILE_REF: FscpProfileRef = {
  ownerUserUuid: "11111111-1111-4111-8111-111111111111",
  profileId: "messaging.chat.flora-s.net.v1",
};

const EPOCH_ID = "00000000-0000-4000-8000-000000000001";
const CREATED_AT_FIXTURE = "2026-11-29T12:00:00.000Z";

/** Sealed password backup as the Rust facade returns it (ciphertext and a header only). */
const KEY_BACKUP_PAYLOAD: FscpKeyBackupPayload = {
  version: 1,
  backupRevision: 1,
  backupKeyId: "88888888-8888-4888-8888-888888888888",
  userUuid: PROFILE_REF.ownerUserUuid,
  primaryKeyEpochId: EPOCH_ID,
  epochSetRevision: 1,
  epochSetHashBase64Url: "epoch-set-hash",
  kdf: {
    name: "argon2id",
    memoryKiB: 65536,
    iterations: 3,
    parallelism: 1,
    saltBase64Url: "salt",
  },
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  ciphertextBase64Url: "ciphertext",
};

/** Sealed recovery backup as the Rust facade returns it. */
const RECOVERY_BACKUP_PAYLOAD: FscpRecoveryBackupPayload = {
  version: 1,
  recoveryRevision: 1,
  recoveryKeyId: "99999999-9999-4999-8999-999999999999",
  userUuid: PROFILE_REF.ownerUserUuid,
  primaryKeyEpochId: EPOCH_ID,
  epochSetRevision: 1,
  epochSetHashBase64Url: "epoch-set-hash",
  wordlist: { id: "flora-recovery-en-v1", wordsCount: 12 },
  kdf: {
    name: "argon2id",
    memoryKiB: 65536,
    iterations: 4,
    parallelism: 1,
    saltBase64Url: "salt",
  },
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  ciphertextBase64Url: "ciphertext",
};

/** Restore result: the public profile summary plus the revision the sealed store wrote. */
const RESTORE_RESULT = JSON.stringify({
  ownerUserUuid: PROFILE_REF.ownerUserUuid,
  deviceKeyId: null,
  keyEpochId: EPOCH_ID,
  agreementPublicKeyBase64Url: "agreement-public",
  deviceAgreementPublicKeyBase64Url: "device-agreement-public",
  signingPublicKeyBase64Url: "signing-public",
  deviceSigningPublicKeyBase64Url: "device-signing-public",
  hasDeviceHalves: false,
  revision: 1,
});

/** Public projection of the bootstrap backup plaintext. */
const BOOTSTRAP_SUMMARY = JSON.stringify({
  primaryKeyEpochId: EPOCH_ID,
  keyEpochs: [
    {
      keyEpochId: EPOCH_ID,
      status: "active",
      epochAccountIdentityPublicKeyBase64Url: "signing-public",
      conversationKeyBackupCount: 0,
    },
  ],
});

/** Public fields of an opened DM envelope. */
const DM_ENVELOPE = JSON.stringify({
  version: 1,
  messageUuid: "44444444-4444-4444-8444-444444444444",
  conversationUuid: "52abff2c-0064-5740-8062-e4d72a7f6c5f",
  keyEpochId: EPOCH_ID,
  senderUserUuid: "11111111-1111-4111-8111-111111111111",
  senderDeviceUuid: "00000000-0000-4000-8000-000000000002",
  messageKeyId: "55555555-5555-4555-8555-555555555555",
  createdAt: CREATED_AT_FIXTURE,
  ciphertextBase64Url: "ciphertext",
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  recipients: [],
});

const GROUP_OPENED = JSON.stringify({
  plaintext: JSON.parse(PLAINTEXT_FIXTURE),
  conversationUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  messageUuid: "44444444-4444-4444-8444-444444444444",
  senderUserUuid: "11111111-1111-4111-8111-111111111111",
  createdAt: CREATED_AT_FIXTURE,
});

const ORGANIZER_OPENED = JSON.stringify({
  state: {
    type: "chat-organizer",
    version: 1,
    entities: [],
    archivedByPeer: {},
    mutedByPeer: {},
    archivedByConversation: {},
    mutedByConversation: {},
    clientUpdatedAt: CREATED_AT_FIXTURE,
  },
  revision: 1,
  updatedAt: CREATED_AT_FIXTURE,
});

/** Public projection the resolve entry returns: status, ids and public halves only. */
const RESOLVE_PROJECTION = JSON.stringify({
  status: "ready",
  hasLocalMaterial: true,
  deviceKeyId: "77777777-7777-4777-8777-777777777777",
  keyEpochId: EPOCH_ID,
  agreementPublicKeyBase64Url: "agreement-public",
  signingPublicKeyBase64Url: "signing-public",
  backupRevision: 3,
  read: { e2eState: true, backup: true },
});

/** Result of the login sync: the bootstrap projection plus the upload outcome. */
const SYNC_RESULT = JSON.stringify({
  bootstrap: {
    status: "ready",
    hasLocalMaterial: true,
    deviceKeyId: null,
    keyEpochId: EPOCH_ID,
    agreementPublicKeyBase64Url: "agreement-public",
    signingPublicKeyBase64Url: "signing-public",
  },
  backupUploaded: true,
});

/** Reviewer result as the Rust entry returns it: blocks next to the verdict object. */
const FRANKING_REVIEW_RESULT = JSON.stringify({
  blocks: [{ kind: "text", body: "сообщение для ревьюера" }],
  verified: { ok: true },
});

type StateCalls = {
  open: unknown[][];
  build: unknown[][];
  persist: unknown[][];
  gated: unknown[][];
};

type StateOverrides = {
  open?: (wire: string) => string;
  build?: () => string;
  persist?: () => Promise<number>;
  gated?: () => string;
};

function fakeState(overrides: StateOverrides = {}): {
  state: FscpSessionState;
  calls: StateCalls;
} {
  const calls: StateCalls = { open: [], build: [], persist: [], gated: [] };
  const state = {
    free: () => undefined,
    openDmEnvelope: (...args: unknown[]) => {
      calls.open.push(args);
      return (overrides.open ?? (() => PLAINTEXT_FIXTURE))(args[0] as string);
    },
    buildDmEnvelope: (...args: unknown[]) => {
      calls.build.push(args);
      return (overrides.build ?? (() => FSCP_GOLDEN_DM_WIRE_V1))();
    },
    persistSessionState: (...args: unknown[]) => {
      calls.persist.push(args);
      return (overrides.persist ?? (async () => 1))();
    },
    openDmEnvelopeGated: (...args: unknown[]) => {
      calls.gated.push(args);
      return (
        overrides.gated ??
        (() => JSON.stringify({ verdict: "fresh", verdictCode: 0, plaintext: JSON.parse(PLAINTEXT_FIXTURE) }))
      )();
    },
  } as unknown as FscpSessionState;
  return { state, calls };
}

type GateCalls = {
  check: unknown[];
  stored: unknown[];
  record: unknown[];
};

function fakeGate(
  options: { check?: number; stored?: string | null; version?: number } = {},
): { gate: FscpWasmReplayGate; calls: GateCalls } {
  const calls: GateCalls = { check: [], stored: [], record: [] };
  const gate: FscpWasmReplayGate = {
    free: () => undefined,
    checkReplay: (replayIdentityJson: string) => {
      calls.check.push(replayIdentityJson);
      return options.check ?? FSCP_REPLAY_VERDICTS.fresh;
    },
    storedPlaintext: (replayIdentityJson: string) => {
      calls.stored.push(replayIdentityJson);
      return options.stored === undefined ? null : options.stored;
    },
    recordRatchetPosition: (replayIdentityJson: string) => {
      calls.record.push(replayIdentityJson);
    },
    version: () => options.version ?? 0,
  };
  return { gate, calls };
}

function glue(overrides: Partial<FscpWasmGlue> = {}): FscpWasmGlue {
  return {
    default: async () => undefined,
    fscp_abi_version: () => 6,
    fscp_import_session_state: () => fakeState().state,
    fscp_open_dm_envelope: () => PLAINTEXT_FIXTURE,
    fscp_safety_number: () => "hex",
    fscp_safety_number_v2: () => "hex",
    fscp_replay_gate_new: () => fakeGate().gate,
    fscp_profile_load: async () =>
      JSON.stringify({
        ownerUserUuid: PROFILE_REF.ownerUserUuid,
        deviceKeyId: null,
        keyEpochId: EPOCH_ID,
        agreementPublicKeyBase64Url: "agreement-public",
        deviceAgreementPublicKeyBase64Url: "device-agreement-public",
        signingPublicKeyBase64Url: "signing-public",
        deviceSigningPublicKeyBase64Url: "device-signing-public",
        hasDeviceHalves: false,
      }),
    fscp_profile_persist: async () => JSON.stringify({ revision: 1 }),
    fscp_profile_clear: async () => undefined,
    fscp_profile_clear_all: async () => undefined,
    fscp_v2_store_clear: async () => undefined,
    fscp_create_key_backup: async () => JSON.stringify(KEY_BACKUP_PAYLOAD),
    fscp_restore_key_backup: async () => RESTORE_RESULT,
    fscp_bootstrap_key_backup_plaintext: async () => BOOTSTRAP_SUMMARY,
    fscp_create_recovery_backup: async () => JSON.stringify(RECOVERY_BACKUP_PAYLOAD),
    fscp_restore_recovery_backup: async () => RESTORE_RESULT,
    fscp_recovery_phrase_generate: () => "abandon ability able about above absent",
    fscp_recovery_phrase_normalize: (input: string) => input.trim().toLowerCase(),
    fscp_recovery_phrase_validate: () => null,
    fscp_build_dm_envelope: async () => FSCP_GOLDEN_DM_WIRE_V1,
    fscp_open_dm_envelope_unpinned: async () =>
      JSON.stringify({ plaintextJson: PLAINTEXT_FIXTURE, envelopeJson: DM_ENVELOPE }),
    fscp_build_group_envelope: async () => "fscpg1:group",
    fscp_open_group_envelope: async () => GROUP_OPENED,
    fscp_is_group_wire: (payload?: string | null) =>
      typeof payload === "string" && payload.startsWith("fscpg1:"),
    fscp_build_organizer_envelope: async () => "fscporg1:organizer",
    fscp_open_organizer_envelope: async () => ORGANIZER_OPENED,
    fscp_is_organizer_wire: (payload?: string | null) =>
      typeof payload === "string" && payload.startsWith("fscporg1:"),
    fscp_plaintext_preview: () => "preview text",
    fscp_dm_conversation_uuid: () => "52abff2c-0064-5740-8062-e4d72a7f6c5f",
    fscp_is_dm_wire: (payload?: string | null) =>
      typeof payload === "string" && payload.startsWith("fscp1:"),
    fscp_transport_set: () => undefined,
    fscp_resolve_material: async () => RESOLVE_PROJECTION,
    fscp_sync_on_login: async () => SYNC_RESULT,
    fscp_ensure_key_backup: async () => JSON.stringify({ uploaded: true }),
    fscp_check_epoch: async () =>
      JSON.stringify({ ok: true, body: { currentEpoch: 2, currentSequence: 5 } }),
    fscp_review_franking_disclosure: async () => FRANKING_REVIEW_RESULT,
    FscpSessionState: function FscpSessionState() {},
    FscpReplayGate: function FscpReplayGate() {},
    ...overrides,
  };
}

describe("initFscpFacade", () => {
  it("loads the fscp artifact path and checks ABI v6", async () => {
    const loadModule = vi.fn(async () => glue());
    const facade = await initFscpFacade({ loadModule });

    expect(loadModule).toHaveBeenCalledWith(FSCP_WASM_MODULE_PATH);
    expect(FSCP_WASM_MODULE_PATH).toBe("/flora-client/fscp/flora_client_web.js");
    expect(FSCP_FACADE_ABI_VERSION).toBe(6);
    expect(facade.fscpAbiVersion()).toBe(6);
  });

  it("rejects an artifact that is not the fscp profile", async () => {
    await expect(
      initFscpFacade({
        loadModule: async () => ({ default: async () => undefined }) as unknown as FscpWasmGlue,
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });

  it("rejects an artifact without the replay gate export", async () => {
    const withoutGate = glue();
    const candidate = { ...withoutGate } as Record<string, unknown>;
    delete candidate.fscp_replay_gate_new;

    await expect(
      initFscpFacade({ loadModule: async () => candidate as unknown as FscpWasmGlue }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });

  it("rejects a fscp artifact built without the fcs2 feature", async () => {
    const withoutV2 = glue();
    const candidate = { ...withoutV2 } as Record<string, unknown>;
    delete candidate.fscp_safety_number_v2;

    await expect(
      initFscpFacade({ loadModule: async () => candidate as unknown as FscpWasmGlue }),
    ).rejects.toThrowError(/fcs2/);
  });

  it("rejects an unsupported ABI", async () => {
    await expect(
      initFscpFacade({ loadModule: async () => glue({ fscp_abi_version: () => 4 }) }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });
});

describe("session state", () => {
  it("imports the opaque state and exposes the v2 surface", async () => {
    const { state } = fakeState();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_import_session_state: () => state }),
    });

    expect(facade.importSessionState("profile-record")).toBe(state);
    expect(Object.keys(facade).sort()).toEqual([
      "bootstrapKeyBackupPlaintext",
      "buildDmEnvelope",
      "buildDmWire",
      "buildGroupWire",
      "buildOrganizerWire",
      "checkEpoch",
      "createKeyBackup",
      "createRecoveryBackup",
      "createReplayGate",
      "dmConversationUuid",
      "ensureKeyBackup",
      "fscpAbiVersion",
      "importSessionState",
      "isDmWire",
      "isGroupWire",
      "isOrganizerWire",
      "openDmEnvelope",
      "openDmEnvelopeUnpinned",
      "openGroupWire",
      "openOrganizerWire",
      "persistSessionState",
      "plaintextPreview",
      "profileClear",
      "profileClearAll",
      "profileLoad",
      "profilePersist",
      "recoveryPhraseGenerate",
      "recoveryPhraseNormalize",
      "recoveryPhraseValidate",
      "resolveMaterial",
      "restoreKeyBackup",
      "restoreRecoveryBackup",
      "reviewFrankingDisclosure",
      "safetyNumber",
      "safetyNumberV2",
      "setTransport",
      "syncOnLogin",
    ]);
    expect(Object.keys(state).sort()).toEqual([
      "buildDmEnvelope",
      "free",
      "openDmEnvelope",
      "openDmEnvelopeGated",
      "persistSessionState",
    ]);
    expect("exportSessionState" in facade).toBe(false);
    expect("exportSessionState" in state).toBe(false);
  });

  it("maps a numeric wasm throw onto the stable code", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_import_session_state: () => {
            throw FSCP_FACADE_ERROR_CODES.invalidSessionState;
          },
        }),
    });

    expect(() => facade.importSessionState("{}")).toThrowError(FscpFacadeError);
    try {
      facade.importSessionState("{}");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.invalidSessionState,
      );
    }
  });
});

describe("error codes and verdicts", () => {
  it("mirrors the frozen Rust codes 1..=38", () => {
    expect(FSCP_FACADE_ERROR_CODES).toEqual({
      invalidSessionState: 1,
      sessionStateSerialization: 2,
      notFscpWire: 3,
      malformedEnvelope: 4,
      signatureMissing: 5,
      signatureInvalid: 6,
      noRecipientEntry: 7,
      rkeUnwrapFailed: 8,
      bodyDecryptFailed: 9,
      malformedPlaintext: 10,
      senderMismatch: 11,
      invalidSafetyNumberInput: 12,
      invalidEnvelopeInput: 13,
      signingKeyUnavailable: 14,
      envelopeBuildFailed: 15,
      sealedStateUnavailable: 16,
      foreignSealedState: 17,
      replayStoreRequired: 18,
      replayIdentityConflict: 19,
      invalidReplayIdentity: 20,
      invalidOwner: 21,
      invalidSafetyNumberV2Input: 22,
      profileNotStored: 23,
      invalidBackupPayload: 24,
      backupAuthFailed: 25,
      backupMalformed: 26,
      backupKdfFailed: 27,
      backupBuildFailed: 28,
      randomUnavailable: 29,
      invalidBuildInput: 30,
      invalidParams: 31,
      backupOwnerMismatch: 32,
      transportNotConfigured: 33,
      transportResponseInvalid: 34,
      orchestrationFailed: 35,
      frankingNoDeviceWrap: 36,
      invalidFrankingInput: 37,
      frankingReviewFailed: 38,
    });
    expect(Object.values(FSCP_FACADE_ERROR_CODES).sort((a, b) => a - b)).toEqual([
      1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
      26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
    ]);
  });

  it("mirrors the frozen replay verdicts", () => {
    expect(FSCP_REPLAY_VERDICTS).toEqual({
      fresh: 0,
      exactStoredReplay: 1,
      duplicateWithoutStoredResult: 2,
    });
  });
});

describe("openDmEnvelope", () => {
  it("forwards the call and parses the plaintext", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const plaintext = facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
    });

    expect(plaintext.type).toBe("blocks");
    expect(plaintext.version).toBe(1);
    expect(calls.open).toEqual([["fscp1:wire", "viewer", "sender", undefined, false]]);
  });

  it("passes the optional device pin and archive flag", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      expectedSenderDeviceUuid: "device",
      allowUnsignedLegacy: true,
    });

    expect(calls.open[0]).toEqual([
      "fscp1:wire",
      "viewer",
      "sender",
      "device",
      true,
    ]);
  });

  it("rejects a plaintext root of an unexpected shape", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ open: () => "[]" });

    try {
      facade.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
      });
      throw new Error("expected the facade to reject the plaintext");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.malformedPlaintext,
      );
    }
  });

  it("keeps extra plaintext fields", async () => {
    const plaintext: FscpOpenedPlaintext = {
      type: "blocks",
      version: 1,
      blocks: [],
      clientCreatedAt: "2026-11-29T12:00:00.000Z",
    };
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ open: () => JSON.stringify(plaintext) });

    expect(
      facade.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
      }),
    ).toEqual(plaintext);
  });
});

describe("buildDmEnvelope", () => {
  it("forwards the ids in ABI order and returns the frozen v1 wire unchanged", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const wire = facade.buildDmEnvelope({
      state,
      senderUserUuid: "11111111-1111-4111-8111-111111111111",
      receiverUserUuid: "22222222-2222-4222-8222-222222222222",
      receiverAgreementPublicKeyBase64Url: "receiver-key",
      body: "golden",
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: "2026-11-29T12:00:00.000Z",
    });

    expect(calls.build[0]).toEqual([
      "11111111-1111-4111-8111-111111111111",
      "22222222-2222-4222-8222-222222222222",
      "receiver-key",
      "golden",
      "44444444-4444-4444-8444-444444444444",
      "55555555-5555-4555-8555-555555555555",
      "2026-11-29T12:00:00.000Z",
    ]);
    expect(wire).toBe(FSCP_GOLDEN_DM_WIRE_V1);
    expect(wire.startsWith("fscp1:")).toBe(true);
    expect(wire).toHaveLength(3002);
  });

  it("defaults the message uuid, key id and timestamp from the host", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    facade.buildDmEnvelope({
      state,
      senderUserUuid: "sender",
      receiverUserUuid: "receiver",
      receiverAgreementPublicKeyBase64Url: "receiver-key",
      body: "body",
    });

    const [sender, receiver, key, body, messageUuid, messageKeyId, createdAt] =
      calls.build[0] as string[];
    expect([sender, receiver, key, body]).toEqual([
      "sender",
      "receiver",
      "receiver-key",
      "body",
    ]);
    expect(messageUuid).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/,
    );
    expect(messageKeyId).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/,
    );
    expect(Number.isNaN(Date.parse(createdAt))).toBe(false);
  });

  it("rejects a wire that is not fscp1", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ build: () => "fscp2:future" });

    try {
      facade.buildDmEnvelope({
        state,
        senderUserUuid: "sender",
        receiverUserUuid: "receiver",
        receiverAgreementPublicKeyBase64Url: "receiver-key",
        body: "body",
      });
      throw new Error("expected the facade to reject the wire");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(FSCP_FACADE_ERROR_CODES.notFscpWire);
    }
  });

  it("maps a numeric wasm throw onto the stable build code", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({
      build: () => {
        throw FSCP_FACADE_ERROR_CODES.invalidEnvelopeInput;
      },
    });

    expect(() =>
      facade.buildDmEnvelope({
        state,
        senderUserUuid: "sender",
        receiverUserUuid: "receiver",
        receiverAgreementPublicKeyBase64Url: "receiver-key",
        body: "body",
      }),
    ).toThrowError(FscpFacadeError);
  });
});

describe("persistSessionState", () => {
  const SEALED_FIXTURE = JSON.stringify({
    version: 1,
    kind: "fscp.profile",
    revision: 2,
    keyId: "fscp-profile-dek-v1",
    aead: "aes256-gcm",
    nonce: [1, 2, 3],
    ciphertext: [4, 5, 6],
  });

  it("forwards the owner, profile and callback and resolves the revision", async () => {
    const { state, calls } = fakeState({
      persist: async () => 2,
    });
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const onSealed = vi.fn();

    const revision = await facade.persistSessionState({
      state,
      ownerUserUuid: "owner",
      profileId: "messaging.chat.flora-s.net.v1",
      onSealed,
    });

    expect(revision).toBe(2);
    expect(calls.persist[0]?.[0]).toBe("owner");
    expect(calls.persist[0]?.[1]).toBe("messaging.chat.flora-s.net.v1");
    expect(typeof calls.persist[0]?.[2]).toBe("function");
  });

  it("hands the callback the sealed payload verbatim and resolves only the revision", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const seen: string[] = [];
    // Stand in for the sealed writer: it calls the callback the wrapper forwarded, so the payload
    // the host sees is exactly the one Rust produced.
    const sealedState = {
      persistSessionState: async (
        _owner: string,
        _profile: string,
        onSealed: (sealedEnvelopeJson: string) => void,
      ) => {
        onSealed(SEALED_FIXTURE);
        return 2;
      },
    } as unknown as FscpSessionState;

    const revision = await facade.persistSessionState({
      state: sealedState,
      ownerUserUuid: "owner",
      profileId: "messaging.chat.flora-s.net.v1",
      onSealed: (sealed) => seen.push(sealed),
    });

    expect(seen).toEqual([SEALED_FIXTURE]);
    expect(revision).toBe(2);
    expect(JSON.parse(seen[0] ?? "{}")).toMatchObject({
      kind: "fscp.profile",
      revision: 2,
      keyId: "fscp-profile-dek-v1",
    });
    expect(JSON.parse(SEALED_FIXTURE)).not.toHaveProperty("agreementPrivateB64");
    expect(JSON.parse(SEALED_FIXTURE)).not.toHaveProperty("signingPrivateB64");
  });

  it("maps a rejected numeric code onto the stable code", async () => {
    const { state } = fakeState({
      persist: async () => {
        throw FSCP_FACADE_ERROR_CODES.foreignSealedState;
      },
    });
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    await expect(
      facade.persistSessionState({
        state,
        ownerUserUuid: "owner",
        profileId: "messaging.chat.flora-s.net.v1",
        onSealed: () => undefined,
      }),
    ).rejects.toMatchObject({
      name: "FscpFacadeError",
      code: FSCP_FACADE_ERROR_CODES.foreignSealedState,
    });
  });
});

describe("replay gate", () => {
  it("checks the identity JSON and returns the frozen verdict code", async () => {
    const { gate, calls } = fakeGate({ check: FSCP_REPLAY_VERDICTS.exactStoredReplay });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    const verdict = handle.checkReplay(IDENTITY);

    expect(verdict).toBe(FSCP_REPLAY_VERDICTS.exactStoredReplay);
    expect(calls.check).toEqual([JSON.stringify(IDENTITY)]);
  });

  it("rejects an unknown verdict number", async () => {
    const { gate } = fakeGate({ check: 9 });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    expect(() => handle.checkReplay(IDENTITY)).toThrowError(FscpFacadeError);
  });

  it("parses a stored plaintext and returns null when nothing is stored", async () => {
    const withStored = fakeGate({ stored: PLAINTEXT_FIXTURE });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => withStored.gate }),
    });
    const handle = facade.createReplayGate();
    expect(handle.storedPlaintext(IDENTITY)).toEqual(JSON.parse(PLAINTEXT_FIXTURE));

    const empty = fakeGate({ stored: null });
    const second = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => empty.gate }),
    });
    expect(second.createReplayGate().storedPlaintext(IDENTITY)).toBeNull();
  });

  it("records a consumed position and reports the version", async () => {
    const { gate, calls } = fakeGate({ version: 3 });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    handle.recordRatchetPosition(IDENTITY);

    expect(calls.record).toEqual([JSON.stringify(IDENTITY)]);
    expect(handle.version()).toBe(3);
  });

  it("refuses to decrypt without a replay identity", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const handle = facade.createReplayGate();
    const { state, calls } = fakeState();

    try {
      handle.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: undefined as unknown as FscpReplayIdentity,
      });
      throw new Error("expected the gate to refuse the call");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.replayStoreRequired,
      );
    }
    expect(calls.gated).toEqual([]);
  });

  it("forwards the gated open in ABI order and parses the verdict", async () => {
    const { gate } = fakeGate();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();
    const { state, calls } = fakeState();

    const result = handle.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      expectedSenderDeviceUuid: "device",
      replayIdentity: IDENTITY,
    });

    expect(calls.gated[0]?.slice(0, 6)).toEqual([
      "fscp1:wire",
      "viewer",
      "sender",
      "device",
      false,
      JSON.stringify(IDENTITY),
    ]);
    expect(calls.gated[0]?.[6]).toBe(gate);
    expect(result.verdict).toBe("fresh");
    expect(result.verdictCode).toBe(FSCP_REPLAY_VERDICTS.fresh);
    expect(result.plaintext).toEqual(JSON.parse(PLAINTEXT_FIXTURE));
  });

  it("rejects a duplicate verdict without plaintext, and a verdict/code mismatch", async () => {
    const { gate } = fakeGate();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });

    const duplicate = fakeState({
      gated: () =>
        JSON.stringify({
          verdict: "duplicate_without_stored_result",
          verdictCode: FSCP_REPLAY_VERDICTS.duplicateWithoutStoredResult,
          plaintext: null,
        }),
    });
    const source = { state: duplicate.state, wire: "fscp1:wire" } as const;
    const result = facade.createReplayGate().openDmEnvelope({
      ...source,
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      replayIdentity: IDENTITY,
    });
    expect(result.verdict).toBe("duplicate_without_stored_result");
    expect(result.plaintext).toBeNull();

    const mismatched = fakeState({
      gated: () => JSON.stringify({ verdict: "fresh", verdictCode: 1, plaintext: null }),
    });
    expect(() =>
      facade.createReplayGate().openDmEnvelope({
        state: mismatched.state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: IDENTITY,
      }),
    ).toThrowError(FscpFacadeError);
  });

  it("rejects an unknown verdict name", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({
      gated: () => JSON.stringify({ verdict: "replayed", verdictCode: 0, plaintext: null }),
    });

    expect(() =>
      facade.createReplayGate().openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: IDENTITY,
      }),
    ).toThrowError(FscpFacadeError);
  });
});

describe("safetyNumber", () => {
  it("forwards the four inputs and returns the hex", async () => {
    const safety = vi.fn(() => "00677d");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_safety_number: safety }),
    });

    const hex = facade.safetyNumber({
      keyEpochId: "epoch",
      conversationUuid: "conversation",
      identityPublicKeyA: "key-a",
      identityPublicKeyB: "key-b",
    });

    expect(hex).toBe("00677d");
    expect(safety).toHaveBeenCalledWith("epoch", "conversation", "key-a", "key-b");
  });
});

describe("safetyNumberV2", () => {
  it("forwards both identity pairs in ABI order and returns the hex", async () => {
    const safety = vi.fn(() => "7b02f9");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_safety_number_v2: safety }),
    });

    const hex = facade.safetyNumberV2({
      conversationUuid: "835f0ab8-b549-5557-8220-1624a95ea516",
      first: {
        userUuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        keyEpochId: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
        ed25519PublicKey: "ed-a",
        mlDsa65PublicKey: "ml-a",
      },
      second: {
        userUuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
        keyEpochId: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        ed25519PublicKey: "ed-b",
        mlDsa65PublicKey: "ml-b",
      },
    });

    expect(hex).toBe("7b02f9");
    expect(safety).toHaveBeenCalledWith(
      "835f0ab8-b549-5557-8220-1624a95ea516",
      "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
      "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
      "ed-a",
      "ml-a",
      "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
      "ffffffff-ffff-4fff-8fff-ffffffffffff",
      "ed-b",
      "ml-b",
    );
  });

  it("maps a rejected identity onto the v2 safety code", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_safety_number_v2: () => {
            throw FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input;
          },
        }),
    });

    try {
      facade.safetyNumberV2({
        conversationUuid: "conversation",
        first: { userUuid: "a", keyEpochId: "e", ed25519PublicKey: "k", mlDsa65PublicKey: "m" },
        second: { userUuid: "b", keyEpochId: "e", ed25519PublicKey: "k", mlDsa65PublicKey: "m" },
      });
      throw new Error("expected the facade to reject the identities");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input,
      );
    }
  });
});

describe("fscpDecryptErrorText", () => {
  const DECRYPT_CODES = [
    FSCP_FACADE_ERROR_CODES.notFscpWire,
    FSCP_FACADE_ERROR_CODES.malformedEnvelope,
    FSCP_FACADE_ERROR_CODES.signatureMissing,
    FSCP_FACADE_ERROR_CODES.signatureInvalid,
    FSCP_FACADE_ERROR_CODES.noRecipientEntry,
    FSCP_FACADE_ERROR_CODES.rkeUnwrapFailed,
    FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    FSCP_FACADE_ERROR_CODES.senderMismatch,
  ] as const;

  it("returns the exact canonical text, with no em dash, brackets or period", () => {
    expect(FSCP_DECRYPT_ERROR_TEXT).toBe("Не удалось расшифровать");
    expect(FSCP_DECRYPT_ERROR_TEXT.includes("\u2014")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.startsWith("[")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.endsWith(".")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT).toHaveLength(23);
  });

  it("maps every decrypt-class code to the canonical text", () => {
    expect(FSCP_DECRYPT_ERROR_CODES).toEqual([...DECRYPT_CODES]);
    for (const code of DECRYPT_CODES) {
      expect(fscpDecryptErrorText(code)).toBe("Не удалось расшифровать");
    }
  });

  it("leaves non-decrypt codes to their typed flows", () => {
    const typed = [
      FSCP_FACADE_ERROR_CODES.invalidSessionState,
      FSCP_FACADE_ERROR_CODES.sessionStateSerialization,
      FSCP_FACADE_ERROR_CODES.invalidSafetyNumberInput,
      FSCP_FACADE_ERROR_CODES.invalidEnvelopeInput,
      FSCP_FACADE_ERROR_CODES.signingKeyUnavailable,
      FSCP_FACADE_ERROR_CODES.envelopeBuildFailed,
      FSCP_FACADE_ERROR_CODES.sealedStateUnavailable,
      FSCP_FACADE_ERROR_CODES.foreignSealedState,
      FSCP_FACADE_ERROR_CODES.replayStoreRequired,
      FSCP_FACADE_ERROR_CODES.replayIdentityConflict,
      FSCP_FACADE_ERROR_CODES.invalidReplayIdentity,
      FSCP_FACADE_ERROR_CODES.invalidOwner,
      FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input,
    ];
    for (const code of typed) {
      expect(fscpDecryptErrorText(code)).toBeNull();
    }
    expect(fscpDecryptErrorText(null)).toBeNull();
    expect(fscpDecryptErrorText(undefined)).toBeNull();
    expect(fscpDecryptErrorText(999)).toBeNull();
  });

  it("accepts the code of a FscpFacadeError as-is", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_import_session_state: () => {
            throw FSCP_FACADE_ERROR_CODES.signatureInvalid;
          },
        }),
    });

    try {
      facade.importSessionState("{}");
      throw new Error("expected the facade to reject the state");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect(fscpDecryptErrorText((error as FscpFacadeError).code)).toBe(
        FSCP_DECRYPT_ERROR_TEXT,
      );
    }
  });
});

describe("profile surface", () => {
  it("forwards the profile ref and parses the summary", async () => {
    const load = vi.fn(async () => glue().fscp_profile_load(JSON.stringify(PROFILE_REF)));
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_profile_load: load }),
    });

    const summary = await facade.profileLoad(PROFILE_REF);

    expect(load).toHaveBeenCalledWith(JSON.stringify(PROFILE_REF));
    expect(summary).toEqual({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      deviceKeyId: null,
      keyEpochId: EPOCH_ID,
      agreementPublicKeyBase64Url: "agreement-public",
      deviceAgreementPublicKeyBase64Url: "device-agreement-public",
      signingPublicKeyBase64Url: "signing-public",
      deviceSigningPublicKeyBase64Url: "device-signing-public",
      hasDeviceHalves: false,
    });
    // The summary is public-only: no field of it can carry a private half.
    expect(JSON.stringify(summary)).not.toMatch(/private/i);
  });

  it("returns null when the origin stored no profile", async () => {
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_profile_load: async () => null }),
    });

    await expect(facade.profileLoad(PROFILE_REF)).resolves.toBeNull();
  });

  it("rejects a summary without the hasDeviceHalves boolean", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_profile_load: async () =>
            JSON.stringify({
              ownerUserUuid: PROFILE_REF.ownerUserUuid,
              deviceKeyId: null,
              keyEpochId: EPOCH_ID,
              agreementPublicKeyBase64Url: "agreement-public",
              deviceAgreementPublicKeyBase64Url: "device-agreement-public",
              signingPublicKeyBase64Url: "signing-public",
              deviceSigningPublicKeyBase64Url: "device-signing-public",
            }),
        }),
    });

    await expect(facade.profileLoad(PROFILE_REF)).rejects.toMatchObject({
      name: "FscpFacadeError",
    });
  });

  it("persists through the facade and parses the revision", async () => {
    const persist = vi.fn(async () => JSON.stringify({ revision: 2 }));
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_profile_persist: persist }),
    });

    const result = await facade.profilePersist({ ...PROFILE_REF, recordJson: "{}" });

    expect(result).toEqual({ revision: 2 });
    expect(persist).toHaveBeenCalledWith(JSON.stringify({ ...PROFILE_REF, recordJson: "{}" }));
  });

  it("clears the profile of the account", async () => {
    const clear = vi.fn(async () => undefined);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_profile_clear: clear }),
    });

    await expect(facade.profileClear(PROFILE_REF)).resolves.toBeUndefined();
    expect(clear).toHaveBeenCalledWith(JSON.stringify(PROFILE_REF));
  });
});

describe("key backup", () => {
  it("forwards the revision fields and parses the sealed payload", async () => {
    const create = vi.fn(async () => JSON.stringify(KEY_BACKUP_PAYLOAD));
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_create_key_backup: create }),
    });
    const params = {
      ...PROFILE_REF,
      password: "correct horse",
      backupRevision: 1,
      epochSetRevision: 1,
      backupKeyId: "88888888-8888-4888-8888-888888888888",
      kdf: { memoryKiB: 65536, iterations: 3 },
    };

    const payload = await facade.createKeyBackup(params);

    expect(create).toHaveBeenCalledWith(JSON.stringify(params));
    expect(payload).toEqual(KEY_BACKUP_PAYLOAD);
  });

  it("restores a password backup into the store and returns the summary", async () => {
    const restore = vi.fn(async () => RESTORE_RESULT);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_restore_key_backup: restore }),
    });
    const params = {
      ...PROFILE_REF,
      payload: KEY_BACKUP_PAYLOAD,
      password: "correct horse",
    };

    const result = await facade.restoreKeyBackup(params);

    // Rust receives the payload as JSON inside the params object; the wrapper never opens it.
    expect(restore).toHaveBeenCalledWith(
      JSON.stringify({
        ...PROFILE_REF,
        payloadJson: JSON.stringify(KEY_BACKUP_PAYLOAD),
        password: "correct horse",
      }),
    );
    expect(result.revision).toBe(1);
    expect(result.agreementPublicKeyBase64Url).toBe("agreement-public");
    expect(result.hasDeviceHalves).toBe(false);
    // The result is the public summary only: no field of it can carry a private half.
    expect(JSON.stringify(result)).not.toMatch(/private/i);
  });

  it("parses the public projection of the bootstrap plaintext", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const summary = await facade.bootstrapKeyBackupPlaintext(PROFILE_REF);

    expect(summary.primaryKeyEpochId).toBe(EPOCH_ID);
    expect(summary.keyEpochs[0]).toEqual({
      keyEpochId: EPOCH_ID,
      status: "active",
      epochAccountIdentityPublicKeyBase64Url: "signing-public",
      conversationKeyBackupCount: 0,
    });
  });

  it("rejects a bootstrap projection without the keyEpochs array", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_bootstrap_key_backup_plaintext: async () =>
            JSON.stringify({ primaryKeyEpochId: EPOCH_ID }),
        }),
    });

    await expect(facade.bootstrapKeyBackupPlaintext(PROFILE_REF)).rejects.toMatchObject({
      name: "FscpFacadeError",
    });
  });
});

describe("recovery backup and phrase", () => {
  it("forwards the recovery revision and wordlist and parses the payload", async () => {
    const create = vi.fn(async () => JSON.stringify(RECOVERY_BACKUP_PAYLOAD));
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_create_recovery_backup: create }),
    });
    const params = {
      ...PROFILE_REF,
      recoveryPhrase: "abandon ability able",
      recoveryRevision: 1,
      epochSetRevision: 1,
      recoveryKeyId: "99999999-9999-4999-8999-999999999999",
      wordlistId: "flora-recovery-en-v1",
    };

    const payload = await facade.createRecoveryBackup(params);

    expect(create).toHaveBeenCalledWith(JSON.stringify(params));
    expect(payload.recoveryRevision).toBe(1);
    expect(payload.wordlist.wordsCount).toBe(12);
  });

  it("restores a recovery backup into the store with the phrase", async () => {
    const restore = vi.fn(async () => RESTORE_RESULT);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_restore_recovery_backup: restore }),
    });
    const params = {
      ...PROFILE_REF,
      payload: RECOVERY_BACKUP_PAYLOAD,
      recoveryPhrase: " abandon ability able ",
    };

    const result = await facade.restoreRecoveryBackup(params);

    expect(restore).toHaveBeenCalledWith(
      JSON.stringify({
        ...PROFILE_REF,
        payloadJson: JSON.stringify(RECOVERY_BACKUP_PAYLOAD),
        recoveryPhrase: " abandon ability able ",
      }),
    );
    expect(result.revision).toBe(1);
    expect(result.signingPublicKeyBase64Url).toBe("signing-public");
    expect(JSON.stringify(result)).not.toMatch(/private/i);
  });

  it("forwards the phrase helpers and keeps the verdict nullable", async () => {
    const generate = vi.fn(() => "abandon ability able");
    const normalize = vi.fn((input: string) => input.trim().toLowerCase());
    const validate = vi.fn((input: string) => (input.length === 0 ? "Введите ключ-фразу." : null));
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_recovery_phrase_generate: generate,
          fscp_recovery_phrase_normalize: normalize,
          fscp_recovery_phrase_validate: validate,
        }),
    });

    expect(facade.recoveryPhraseGenerate()).toBe("abandon ability able");
    expect(facade.recoveryPhraseNormalize("  Abandon  ABLE ")).toBe("abandon  able");
    expect(facade.recoveryPhraseValidate("abandon ability able")).toBeNull();
    expect(facade.recoveryPhraseValidate("")).toBe("Введите ключ-фразу.");
    expect(generate).toHaveBeenCalledTimes(1);

    // The wasm boundary reports an absent verdict as `undefined`; the wrapper keeps `null`.
    const partial = await initFscpFacade({
      loadModule: async () => glue({ fscp_recovery_phrase_validate: () => undefined }),
    });
    expect(partial.recoveryPhraseValidate("abandon ability able")).toBeNull();
  });
});

describe("dm builder and unpinned read", () => {
  const textParams = {
    ...PROFILE_REF,
    senderUserUuid: PROFILE_REF.ownerUserUuid,
    receiverUserUuid: "22222222-2222-4222-8222-222222222222",
    receiverAgreementPublicKeyBase64Url: "receiver-agreement-public",
    messageBody: "golden",
    messageUuid: "44444444-4444-4444-8444-444444444444",
    messageKeyId: "55555555-5555-4555-8555-555555555555",
    createdAt: CREATED_AT_FIXTURE,
  };

  it("forwards a text-only build and returns the frozen wire", async () => {
    const build = vi.fn(async () => FSCP_GOLDEN_DM_WIRE_V1);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_dm_envelope: build }),
    });

    const wire = await facade.buildDmWire(textParams);

    expect(build).toHaveBeenCalledWith(JSON.stringify(textParams));
    expect(wire).toBe(FSCP_GOLDEN_DM_WIRE_V1);
  });

  it("forwards a payload build unchanged", async () => {
    const build = vi.fn(async () => FSCP_GOLDEN_DM_WIRE_V1);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_dm_envelope: build }),
    });
    const params = {
      ...PROFILE_REF,
      senderUserUuid: PROFILE_REF.ownerUserUuid,
      receiverUserUuid: "22222222-2222-4222-8222-222222222222",
      receiverAgreementPublicKeyBase64Url: "receiver-agreement-public",
      messagePayload: JSON.parse(PLAINTEXT_FIXTURE) as Record<string, unknown>,
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: CREATED_AT_FIXTURE,
    };

    await facade.buildDmWire(params);

    expect(build).toHaveBeenCalledWith(JSON.stringify(params));
  });

  it("rejects a build that returns a wire of another family", async () => {
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_dm_envelope: async () => "fscpg1:group" }),
    });

    await expect(facade.buildDmWire(textParams)).rejects.toMatchObject({
      code: FSCP_FACADE_ERROR_CODES.notFscpWire,
    });
  });

  it("rejects a group build that returns a DM wire", async () => {
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_group_envelope: async () => "fscp1:dm" }),
    });

    await expect(
      facade.buildGroupWire({
        ...PROFILE_REF,
        conversationUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        senderUserUuid: PROFILE_REF.ownerUserUuid,
        recipients: [],
        messageBody: "group hello",
        messageUuid: "44444444-4444-4444-8444-444444444444",
        messageKeyId: "55555555-5555-4555-8555-555555555555",
        createdAt: CREATED_AT_FIXTURE,
      }),
    ).rejects.toMatchObject({ code: FSCP_FACADE_ERROR_CODES.notFscpWire });
  });

  it("rejects an organizer build that returns a group wire", async () => {
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_organizer_envelope: async () => "fscpg1:group" }),
    });

    await expect(
      facade.buildOrganizerWire({
        ...PROFILE_REF,
        revision: 1,
        state: { revision: 1 },
        updatedAt: CREATED_AT_FIXTURE,
        nowMs: 1,
      }),
    ).rejects.toMatchObject({ code: FSCP_FACADE_ERROR_CODES.notFscpWire });
  });

  it("parses the unpinned read and keeps both halves of the result", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const result = await facade.openDmEnvelopeUnpinned({
      ...PROFILE_REF,
      wire: "fscp1:wire",
      viewerUserUuid: "22222222-2222-4222-8222-222222222222",
    });

    expect(result.plaintext).toEqual(JSON.parse(PLAINTEXT_FIXTURE));
    expect(result.envelope.messageUuid).toBe("44444444-4444-4444-8444-444444444444");
    expect(result.envelope.conversationUuid).toBe("52abff2c-0064-5740-8062-e4d72a7f6c5f");
    expect(result.envelope.senderUserUuid).toBe(PROFILE_REF.ownerUserUuid);
  });

  it("rejects an opened envelope without the recipients array", async () => {
    const envelope = JSON.parse(DM_ENVELOPE) as Record<string, unknown>;
    delete envelope.recipients;
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_open_dm_envelope_unpinned: async () =>
            JSON.stringify({
              plaintextJson: PLAINTEXT_FIXTURE,
              envelopeJson: JSON.stringify(envelope),
            }),
        }),
    });

    await expect(
      facade.openDmEnvelopeUnpinned({
        ...PROFILE_REF,
        wire: "fscp1:wire",
        viewerUserUuid: "22222222-2222-4222-8222-222222222222",
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError" });
  });

  it("derives the conversation id through the facade", async () => {
    const conversation = vi.fn(() => "52abff2c-0064-5740-8062-e4d72a7f6c5f");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_dm_conversation_uuid: conversation }),
    });

    expect(facade.dmConversationUuid(PROFILE_REF.ownerUserUuid, "peer")).toBe(
      "52abff2c-0064-5740-8062-e4d72a7f6c5f",
    );
    expect(conversation).toHaveBeenCalledWith(PROFILE_REF.ownerUserUuid, "peer");
  });
});

describe("group and organizer wires", () => {
  it("forwards the roster and returns the group wire", async () => {
    const build = vi.fn(async () => "fscpg1:group");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_group_envelope: build }),
    });
    const params = {
      ...PROFILE_REF,
      conversationUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      senderUserUuid: PROFILE_REF.ownerUserUuid,
      recipients: [
        {
          userUuid: "22222222-2222-4222-8222-222222222222",
          agreementPublicKeyBase64Url: "receiver-agreement-public",
        },
      ],
      messageBody: "group hello",
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: CREATED_AT_FIXTURE,
    };

    await expect(facade.buildGroupWire(params)).resolves.toBe("fscpg1:group");
    expect(build).toHaveBeenCalledWith(JSON.stringify(params));
  });

  it("opens a group wire and keeps the signed metadata", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const opened = await facade.openGroupWire({
      ...PROFILE_REF,
      wire: "fscpg1:group",
      viewerUserUuid: "22222222-2222-4222-8222-222222222222",
    });

    expect(opened.conversationUuid).toBe("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
    expect(opened.senderUserUuid).toBe(PROFILE_REF.ownerUserUuid);
    expect(opened.plaintext).toEqual(JSON.parse(PLAINTEXT_FIXTURE));
  });

  it("classifies the group wire without touching the store", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    expect(facade.isGroupWire("fscpg1:group")).toBe(true);
    expect(facade.isGroupWire("fscp1:dm")).toBe(false);
    expect(facade.isGroupWire(null)).toBe(false);
    expect(facade.isGroupWire(undefined)).toBe(false);
  });

  it("forwards the organizer revision and parses the opened state", async () => {
    const build = vi.fn(async () => "fscporg1:organizer");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_build_organizer_envelope: build }),
    });
    const params = {
      ...PROFILE_REF,
      revision: 2,
      state: {
        type: "chat-organizer",
        version: 1,
        entities: [],
        archivedByPeer: {},
        mutedByPeer: {},
        archivedByConversation: {},
        mutedByConversation: {},
        clientUpdatedAt: CREATED_AT_FIXTURE,
      },
      updatedAt: CREATED_AT_FIXTURE,
      nowMs: 1_700_000_000_000,
    };

    await expect(facade.buildOrganizerWire(params)).resolves.toBe("fscporg1:organizer");
    expect(build).toHaveBeenCalledWith(JSON.stringify(params));

    const opened = await facade.openOrganizerWire({
      ...PROFILE_REF,
      wire: "fscporg1:organizer",
      createdAtMs: 0,
      clientUpdatedAt: CREATED_AT_FIXTURE,
    });
    expect(opened.revision).toBe(1);
    expect(opened.state.type).toBe("chat-organizer");
    expect(opened.updatedAt).toBe(CREATED_AT_FIXTURE);
  });

  it("rejects an organizer state without its normalized fields", async () => {
    const state = JSON.parse(ORGANIZER_OPENED) as { state: Record<string, unknown> };
    delete state.state.entities;
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({ fscp_open_organizer_envelope: async () => JSON.stringify(state) }),
    });

    await expect(
      facade.openOrganizerWire({
        ...PROFILE_REF,
        wire: "fscporg1:wire",
        createdAtMs: 1,
        clientUpdatedAt: CREATED_AT_FIXTURE,
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError" });
  });

  it("classifies the organizer wire without touching the store", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    expect(facade.isOrganizerWire("fscporg1:organizer")).toBe(true);
    expect(facade.isOrganizerWire("fscpg1:group")).toBe(false);
    expect(facade.isOrganizerWire(null)).toBe(false);
    expect(facade.isOrganizerWire(undefined)).toBe(false);
  });

  it("classifies the dm wire without touching the store", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    expect(facade.isDmWire("fscp1:dm")).toBe(true);
    expect(facade.isDmWire("fscpg1:group")).toBe(false);
    expect(facade.isDmWire("")).toBe(false);
    expect(facade.isDmWire(null)).toBe(false);
    expect(facade.isDmWire(undefined)).toBe(false);
  });

  it("forwards the preview text", async () => {
    const preview = vi.fn(() => "hello · world");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_plaintext_preview: preview }),
    });
    const plaintext = JSON.parse(PLAINTEXT_FIXTURE) as FscpOpenedPlaintext;

    expect(facade.plaintextPreview(plaintext)).toBe("hello · world");
    expect(preview).toHaveBeenCalledWith(PLAINTEXT_FIXTURE);
  });
});

describe("transport-free error codes", () => {
  type NewCodeCase = Readonly<{
    name: keyof typeof FSCP_FACADE_ERROR_CODES;
    patch: Partial<FscpWasmGlue>;
    invoke: (facade: FscpFacade) => unknown;
  }>;

  const NEW_CODE_CASES: readonly NewCodeCase[] = [
    {
      name: "profileNotStored",
      patch: {
        fscp_profile_load: async () => {
          throw FSCP_FACADE_ERROR_CODES.profileNotStored;
        },
      },
      invoke: (facade) => facade.profileLoad(PROFILE_REF),
    },
    {
      name: "invalidBackupPayload",
      patch: {
        fscp_restore_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.invalidBackupPayload;
        },
      },
      invoke: (facade) =>
        facade.restoreKeyBackup({ ...PROFILE_REF, payload: KEY_BACKUP_PAYLOAD, password: "password" }),
    },
    {
      name: "backupAuthFailed",
      patch: {
        fscp_restore_recovery_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.backupAuthFailed;
        },
      },
      invoke: (facade) =>
        facade.restoreRecoveryBackup({
          ...PROFILE_REF,
          payload: RECOVERY_BACKUP_PAYLOAD,
          recoveryPhrase: "abandon ability able",
        }),
    },
    {
      name: "backupMalformed",
      patch: {
        fscp_restore_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.backupMalformed;
        },
      },
      invoke: (facade) =>
        facade.restoreKeyBackup({ ...PROFILE_REF, payload: KEY_BACKUP_PAYLOAD, password: "password" }),
    },
    {
      name: "backupKdfFailed",
      patch: {
        fscp_restore_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.backupKdfFailed;
        },
      },
      invoke: (facade) =>
        facade.restoreKeyBackup({ ...PROFILE_REF, payload: KEY_BACKUP_PAYLOAD, password: "password" }),
    },
    {
      name: "backupBuildFailed",
      patch: {
        fscp_create_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.backupBuildFailed;
        },
      },
      invoke: (facade) =>
        facade.createKeyBackup({
          ...PROFILE_REF,
          password: "password",
          backupRevision: 1,
          epochSetRevision: 1,
          backupKeyId: "88888888-8888-4888-8888-888888888888",
        }),
    },
    {
      name: "randomUnavailable",
      patch: {
        fscp_recovery_phrase_generate: () => {
          throw FSCP_FACADE_ERROR_CODES.randomUnavailable;
        },
      },
      invoke: (facade) => facade.recoveryPhraseGenerate(),
    },
    {
      name: "invalidBuildInput",
      patch: {
        fscp_build_group_envelope: async () => {
          throw FSCP_FACADE_ERROR_CODES.invalidBuildInput;
        },
      },
      invoke: (facade) =>
        facade.buildGroupWire({
          ...PROFILE_REF,
          conversationUuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
          senderUserUuid: PROFILE_REF.ownerUserUuid,
          recipients: [],
          messageBody: "group hello",
          messageUuid: "44444444-4444-4444-8444-444444444444",
          messageKeyId: "55555555-5555-4555-8555-555555555555",
          createdAt: CREATED_AT_FIXTURE,
        }),
    },
    {
      name: "invalidParams",
      patch: {
        fscp_profile_persist: async () => {
          throw FSCP_FACADE_ERROR_CODES.invalidParams;
        },
      },
      invoke: (facade) => facade.profilePersist({ ...PROFILE_REF, recordJson: "{}" }),
    },
    {
      name: "backupOwnerMismatch",
      patch: {
        fscp_restore_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.backupOwnerMismatch;
        },
      },
      invoke: (facade) =>
        facade.restoreKeyBackup({ ...PROFILE_REF, payloadJson: "{}", password: "pw" }),
    },
    {
      name: "orchestrationFailed",
      patch: {
        fscp_ensure_key_backup: async () => {
          throw FSCP_FACADE_ERROR_CODES.orchestrationFailed;
        },
      },
      invoke: (facade) =>
        facade.ensureKeyBackup({ ...PROFILE_REF, accountPassword: "pw" }),
    },
  ];

  it.each(NEW_CODE_CASES)("maps $name onto its typed code", async ({ name, patch, invoke }) => {
    const facade = await initFscpFacade({ loadModule: async () => glue(patch) });

    await expect((async () => invoke(facade))()).rejects.toMatchObject({
      name: "FscpFacadeError",
      code: FSCP_FACADE_ERROR_CODES[name],
    });
  });
});

describe("transport seam", () => {
  /** One installed callback: what wasm calls with a request JSON string. */
  type InstalledCallback = (requestJson: string) => Promise<string>;

  async function facadeWithTransport(handler: FscpTransportHandler): Promise<{
    facade: FscpFacade;
    installed: InstalledCallback[];
  }> {
    const installed: InstalledCallback[] = [];
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_transport_set: (callback) => {
            installed.push(callback);
          },
        }),
    });
    facade.setTransport(handler);
    return { facade, installed };
  }

  it("hands the handler one typed request and answers wasm with a string", async () => {
    const handler = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: true as const,
        body: { state: "ready" },
      }),
    );
    const { installed } = await facadeWithTransport(handler);
    expect(installed).toHaveLength(1);

    const answer = await installed[0]('{"op":"getE2eState"}');

    // The wrapper hands the host exactly one argument: the parsed request, never internals.
    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler.mock.calls[0]).toHaveLength(1);
    expect(handler.mock.calls[0]).toEqual([{ op: "getE2eState" }]);
    expect(typeof answer).toBe("string");
    expect(JSON.parse(answer)).toEqual({ ok: true, body: { state: "ready" } });
  });

  it("forwards the owner of a peer-key read and the payload of a write", async () => {
    const handler = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: true as const,
        body: { stored: true },
      }),
    );
    const { installed } = await facadeWithTransport(handler);

    await installed[0]('{"op":"tryGetUserE2ePublicKey","ownerUserUuid":"4d0f"}');
    await installed[0]('{"op":"putKeyBackup","payload":{"keyBackup":{}}}');

    expect(handler.mock.calls).toEqual([
      [{ op: "tryGetUserE2ePublicKey", ownerUserUuid: "4d0f" }],
      [{ op: "putKeyBackup", payload: { keyBackup: {} } }],
    ]);
  });

  it("serializes a status answer and refuses an unknown failure name", async () => {
    const status = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: false as const,
        error: { status: 404 },
      }),
    );
    const { installed } = await facadeWithTransport(status);
    expect(JSON.parse(await installed[0]('{"op":"getKeyBackup"}'))).toEqual({
      ok: false,
      error: { status: 404 },
    });

    const unknown = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> =>
        ({ ok: false, error: "boom" }) as unknown as FscpTransportResponse,
    );
    const second = await facadeWithTransport(unknown);
    expect(JSON.parse(await second.installed[0]('{"op":"getKeyBackup"}'))).toEqual({
      ok: false,
      error: "protocol",
    });
  });

  it("answers an unclassified handler exception as protocol", async () => {
    const throwing = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => {
        throw new Error("boom");
      },
    );
    const { installed } = await facadeWithTransport(throwing);
    expect(JSON.parse(await installed[0]('{"op":"getE2eState"}'))).toEqual({
      ok: false,
      error: "protocol",
    });
  });

  it("refuses a request it cannot read without calling the handler", async () => {
    const handler = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: true as const,
        body: null,
      }),
    );
    const { installed } = await facadeWithTransport(handler);

    expect(JSON.parse(await installed[0]('{"op":"unknown"}'))).toEqual({
      ok: false,
      error: "protocol",
    });
    expect(JSON.parse(await installed[0]("not json"))).toEqual({ ok: false, error: "protocol" });
    expect(handler).not.toHaveBeenCalled();
  });

  it("accepts postEpochs with a payload and forwards it unchanged", async () => {
    const handler = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: true as const,
        body: { idempotent: true },
      }),
    );
    const { installed } = await facadeWithTransport(handler);
    const payload = { idempotencyKey: "idem", newKeyEpochId: "epoch" };

    const answer = await installed[0](JSON.stringify({ op: "postEpochs", payload }));

    expect(handler.mock.calls).toEqual([[{ op: "postEpochs", payload }]]);
    expect(JSON.parse(answer)).toEqual({ ok: true, body: { idempotent: true } });
  });

  it("refuses a postEpochs request without a payload", async () => {
    const handler = vi.fn(
      async (_request: FscpTransportRequest): Promise<FscpTransportResponse> => ({
        ok: true as const,
        body: null,
      }),
    );
    const { installed } = await facadeWithTransport(handler);

    expect(JSON.parse(await installed[0]('{"op":"postEpochs"}'))).toEqual({
      ok: false,
      error: "protocol",
    });
    expect(handler).not.toHaveBeenCalled();
  });
});

describe("orchestration entries", () => {
  it("resolveMaterial forwards the profile and parses the projection", async () => {
    const call = vi.fn(async (_paramsJson: string) => RESOLVE_PROJECTION);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_resolve_material: call }),
    });

    const projection = await facade.resolveMaterial({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      preferBackupOverLocal: true,
    });

    expect(JSON.parse(call.mock.calls[0][0])).toEqual({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      preferBackupOverLocal: true,
    });
    expect(projection).toEqual({
      status: "ready",
      hasLocalMaterial: true,
      deviceKeyId: "77777777-7777-4777-8777-777777777777",
      keyEpochId: EPOCH_ID,
      agreementPublicKeyBase64Url: "agreement-public",
      signingPublicKeyBase64Url: "signing-public",
      backupRevision: 3,
      read: { e2eState: true, backup: true },
    });
  });

  it("syncOnLogin forwards every option and parses the result", async () => {
    const call = vi.fn(async (_paramsJson: string) => SYNC_RESULT);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_sync_on_login: call }),
    });

    const result = await facade.syncOnLogin({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      autoPublishOnMismatch: false,
      skipKeyBackupUpload: true,
    });

    expect(JSON.parse(call.mock.calls[0][0])).toEqual({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      autoPublishOnMismatch: false,
      skipKeyBackupUpload: true,
    });
    expect(result).toEqual({
      backupUploaded: true,
      bootstrap: {
        status: "ready",
        hasLocalMaterial: true,
        deviceKeyId: null,
        keyEpochId: EPOCH_ID,
        agreementPublicKeyBase64Url: "agreement-public",
        signingPublicKeyBase64Url: "signing-public",
      },
    });
  });

  it("ensureKeyBackup forwards the password, the authority flag and parses the outcome", async () => {
    const call = vi.fn(async (_paramsJson: string) =>
      JSON.stringify({ uploaded: false, skipReason: "no_password" }),
    );
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_ensure_key_backup: call }),
    });

    const result = await facade.ensureKeyBackup({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      authoritativeOverwrite: true,
    });

    expect(JSON.parse(call.mock.calls[0][0])).toEqual({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      accountPassword: "correct horse",
      authoritativeOverwrite: true,
    });
    expect(result).toEqual({ uploaded: false, skipReason: "no_password" });
  });

  it("checkEpoch forwards the payload and returns the answer envelope", async () => {
    const call = vi.fn(async (_paramsJson: string) =>
      JSON.stringify({ ok: true, body: { currentEpoch: 2, currentSequence: 5 } }),
    );
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_check_epoch: call }),
    });

    const answer = await facade.checkEpoch({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      payload: { lastEpoch: 1 },
    });

    expect(JSON.parse(call.mock.calls[0][0])).toEqual({
      ownerUserUuid: PROFILE_REF.ownerUserUuid,
      profileId: PROFILE_REF.profileId,
      payload: { lastEpoch: 1 },
    });
    expect(answer).toEqual({ ok: true, body: { currentEpoch: 2, currentSequence: 5 } });
  });

  it("checkEpoch rejects an out-of-range status and a shapeless body", async () => {
    const bodies = [
      JSON.stringify({ ok: true }),
      JSON.stringify({ ok: true, body: null }),
      JSON.stringify({ ok: true, body: "text" }),
      JSON.stringify({ ok: true, body: [1, 2] }),
      JSON.stringify({ ok: false, error: { status: -1 } }),
      JSON.stringify({ ok: false, error: { status: 65_536 } }),
      JSON.stringify({ ok: false, error: { status: 1.5 } }),
      JSON.stringify({ ok: false, error: { status: "200" } }),
      JSON.stringify({ ok: false, error: ["200"] }),
    ];
    for (const body of bodies) {
      const facade = await initFscpFacade({
        loadModule: async () => glue({ fscp_check_epoch: async () => body }),
      });

      await expect(
        facade.checkEpoch({
          ownerUserUuid: PROFILE_REF.ownerUserUuid,
          profileId: PROFILE_REF.profileId,
          payload: { lastEpoch: 1 },
        }),
      ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
    }
  });

  it("checkEpoch accepts the status range boundaries and every failure name", async () => {
    const answers = [
      { ok: false, error: "network" },
      { ok: false, error: "deadline" },
      { ok: false, error: "protocol" },
      { ok: false, error: { status: 0 } },
      { ok: false, error: { status: 65_535 } },
    ] as const;
    for (const answer of answers) {
      const facade = await initFscpFacade({
        loadModule: async () => glue({ fscp_check_epoch: async () => JSON.stringify(answer) }),
      });

      await expect(
        facade.checkEpoch({
          ownerUserUuid: PROFILE_REF.ownerUserUuid,
          profileId: PROFILE_REF.profileId,
          payload: {},
        }),
      ).resolves.toEqual(answer);
    }
  });

  it("maps the transport seam codes onto FscpFacadeError", async () => {
    for (const name of ["transportNotConfigured", "transportResponseInvalid"] as const) {
      const facade = await initFscpFacade({
        loadModule: async () =>
          glue({
            fscp_resolve_material: async () => {
              throw FSCP_FACADE_ERROR_CODES[name];
            },
          }),
      });
      await expect(
        facade.resolveMaterial({
          ownerUserUuid: PROFILE_REF.ownerUserUuid,
          profileId: PROFILE_REF.profileId,
        }),
      ).rejects.toMatchObject({ name: "FscpFacadeError", code: FSCP_FACADE_ERROR_CODES[name] });
    }
  });
});

describe("reviewFrankingDisclosure", () => {
  const params: FscpReviewFrankingDisclosureParams = {
    ownerUserUuid: PROFILE_REF.ownerUserUuid,
    profileId: PROFILE_REF.profileId,
    persistedMessageUuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
    viewerUserUuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
    disclosureCiphertext: "disclosure-ciphertext",
    wraps: [
      {
        deviceUuid: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        wrappedKey: "wrapped-report-key",
      },
    ],
    ownItems: [
      {
        deviceUuid: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        agreementPublicKeyBase64Url: "own-agreement-public",
      },
    ],
    serverFrankingPublicKeyBase64Url: "server-franking-public",
  };

  it("forwards the params and parses the blocks and the verified verdict", async () => {
    const call = vi.fn(async () => FRANKING_REVIEW_RESULT);
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_review_franking_disclosure: call }),
    });

    const result = await facade.reviewFrankingDisclosure(params);

    expect(call).toHaveBeenCalledWith(JSON.stringify(params));
    expect(result).toEqual({
      blocks: [{ kind: "text", body: "сообщение для ревьюера" }],
      verified: { ok: true },
    });
  });

  it("keeps null blocks and every failure verdict shape", async () => {
    const verdicts = [
      { ok: false, reason: "commit-mismatch" },
      { ok: false, reason: "receipt-signature-invalid" },
      { ok: false, reason: "unverifiable", missing: ["frankTagBase64Url"] },
    ] as const;
    for (const verified of verdicts) {
      const facade = await initFscpFacade({
        loadModule: async () =>
          glue({
            fscp_review_franking_disclosure: async () =>
              JSON.stringify({ blocks: null, verified }),
          }),
      });

      await expect(facade.reviewFrankingDisclosure(params)).resolves.toEqual({
        blocks: null,
        verified,
      });
    }
  });

  it("rejects an unknown verdict or a malformed result", async () => {
    const bodies = [
      JSON.stringify({ blocks: null, verified: { ok: false, reason: "other" } }),
      JSON.stringify({ verified: { ok: true } }),
      JSON.stringify({ blocks: [], verified: { ok: "yes" } }),
      JSON.stringify({ blocks: null, verified: { ok: false, reason: "unverifiable", missing: ["x"] } }),
      JSON.stringify({
        blocks: Array.from({ length: FRANKING_REVIEW_MAX_BLOCKS + 1 }, () => ({
          kind: "text",
          body: "x",
        })),
        verified: { ok: true },
      }),
      JSON.stringify({ blocks: ["text"], verified: { ok: true } }),
      JSON.stringify({ blocks: [null], verified: { ok: true } }),
      JSON.stringify({
        blocks: null,
        verified: {
          ok: false,
          reason: "unverifiable",
          missing: ["frankTagBase64Url", "frankTagBase64Url"],
        },
      }),
      JSON.stringify({
        blocks: null,
        verified: {
          ok: false,
          reason: "unverifiable",
          missing: [
            "frankingKeyBase64Url",
            "frankTagBase64Url",
            "serverFrankReceipt",
            "frankTagBase64Url",
          ],
        },
      }),
    ];
    for (const body of bodies) {
      const facade = await initFscpFacade({
        loadModule: async () =>
          glue({ fscp_review_franking_disclosure: async () => body }),
      });

      await expect(facade.reviewFrankingDisclosure(params)).rejects.toMatchObject({
        name: "FscpFacadeError",
        code: null,
      });
    }
  });

  it("accepts the maximum block count", async () => {
    const blocks = Array.from({ length: FRANKING_REVIEW_MAX_BLOCKS }, (_, index) => ({
      kind: "text",
      body: `block-${index}`,
    }));
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_review_franking_disclosure: async () =>
            JSON.stringify({ blocks, verified: { ok: true } }),
        }),
    });

    await expect(facade.reviewFrankingDisclosure(params)).resolves.toEqual({
      blocks,
      verified: { ok: true },
    });
  });

  it("maps the three review codes onto FscpFacadeError", async () => {
    const codes = [
      FSCP_FACADE_ERROR_CODES.frankingNoDeviceWrap,
      FSCP_FACADE_ERROR_CODES.invalidFrankingInput,
      FSCP_FACADE_ERROR_CODES.frankingReviewFailed,
    ];
    for (const code of codes) {
      const facade = await initFscpFacade({
        loadModule: async () =>
          glue({
            fscp_review_franking_disclosure: async () => {
              throw code;
            },
          }),
      });

      await expect(facade.reviewFrankingDisclosure(params)).rejects.toMatchObject({
        name: "FscpFacadeError",
        code,
      });
    }
  });
});

describe("the checked-in artifact matches this wrapper", () => {
  const artifactDir = resolve(
    dirname(fileURLToPath(import.meta.url)),
    "../../../../apps/web/public/flora-client/fscp",
  );
  const declarations = readFileSync(resolve(artifactDir, "flora_client_web.d.ts"), "utf8");
  const glue = readFileSync(resolve(artifactDir, "flora_client_web.js"), "utf8");
  const binary = readFileSync(resolve(artifactDir, "flora_client_web_bg.wasm"));

  const EXPORTED = [
    "fscp_abi_version",
    "fscp_bootstrap_key_backup_plaintext",
    "fscp_build_dm_envelope",
    "fscp_build_group_envelope",
    "fscp_build_organizer_envelope",
    "fscp_check_epoch",
    "fscp_create_key_backup",
    "fscp_create_recovery_backup",
    "fscp_dm_conversation_uuid",
    "fscp_ensure_key_backup",
    "fscp_import_session_state",
    "fscp_is_dm_wire",
    "fscp_is_group_wire",
    "fscp_is_organizer_wire",
    "fscp_open_dm_envelope",
    "fscp_open_dm_envelope_unpinned",
    "fscp_open_group_envelope",
    "fscp_open_organizer_envelope",
    "fscp_plaintext_preview",
    "fscp_profile_clear",
    "fscp_profile_clear_all",
    "fscp_profile_load",
    "fscp_profile_persist",
    "fscp_recovery_phrase_generate",
    "fscp_recovery_phrase_normalize",
    "fscp_recovery_phrase_validate",
    "fscp_replay_gate_new",
    "fscp_resolve_material",
    "fscp_restore_key_backup",
    "fscp_restore_recovery_backup",
    "fscp_review_franking_disclosure",
    "fscp_safety_number",
    "fscp_safety_number_v2",
    "fscp_sync_on_login",
    "fscp_transport_set",
    "fscp_v2_store_clear",
  ] as const;

  it("declares every export the wrapper calls", () => {
    for (const name of EXPORTED) {
      expect(declarations, name).toContain(name);
      expect(glue, name).toContain(name);
      expect(binary.includes(Buffer.from(name)), name).toBe(true);
    }
  });

  it("contains no export that returns backup plaintext", () => {
    for (const removed of ["fscp_decrypt_key_backup", "fscp_decrypt_recovery_backup"]) {
      expect(declarations).not.toContain(removed);
      expect(glue).not.toContain(removed);
      expect(binary.includes(Buffer.from(removed))).toBe(false);
    }
  });
});

describe("wasm boundary error normalization", () => {
  it("wraps every helper export and does not forward raw exception text", async () => {
    const secret = "/internal/path: raw wasm detail";
    const throwRaw = (): never => {
      throw new Error(secret);
    };
    const module = glue({
      fscp_recovery_phrase_normalize: throwRaw,
      fscp_recovery_phrase_validate: throwRaw,
      fscp_is_group_wire: throwRaw,
      fscp_is_organizer_wire: throwRaw,
      fscp_is_dm_wire: throwRaw,
      fscp_transport_set: throwRaw,
    });
    const facade = await initFscpFacade({ loadModule: async () => module });
    module.fscp_abi_version = throwRaw;

    const calls: Array<() => unknown> = [
      () => facade.fscpAbiVersion(),
      () => facade.recoveryPhraseNormalize("phrase"),
      () => facade.recoveryPhraseValidate("phrase"),
      () => facade.isGroupWire("fscpg1:wire"),
      () => facade.isOrganizerWire("fscporg1:wire"),
      () => facade.isDmWire("fscp1:wire"),
      () => facade.setTransport(async () => ({ ok: true, body: null })),
    ];
    for (const call of calls) {
      let failure: unknown;
      try {
        call();
      } catch (error) {
        failure = error;
      }
      expect(failure).toBeInstanceOf(FscpFacadeError);
      expect(failure).toMatchObject({ code: null, message: "FSCP facade call failed" });
      expect((failure as Error).message).not.toContain(secret);
    }

    await expect(
      initFscpFacade({
        loadModule: async () => glue({ fscp_abi_version: throwRaw }),
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null, message: "FSCP facade call failed" });
  });

  it("normalizes raw throws from the replay gate and non-Error wasm values", async () => {
    const gate = fakeGate();
    gate.gate.version = () => {
      throw new Error("raw gate detail");
    };
    gate.gate.free = () => {
      throw "raw free detail";
    };
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate.gate }),
    });
    const handle = facade.createReplayGate();

    for (const call of [() => handle.version(), () => handle.free()]) {
      let failure: unknown;
      try {
        call();
      } catch (error) {
        failure = error;
      }
      expect(failure).toBeInstanceOf(FscpFacadeError);
      expect(failure).toMatchObject({ code: null, message: "FSCP facade call failed" });
    }
  });

  it("keeps numeric wasm codes stable for the wrapped helpers", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_is_dm_wire: () => {
            throw FSCP_FACADE_ERROR_CODES.invalidParams;
          },
        }),
    });

    let failure: unknown;
    try {
      facade.isDmWire("fscp1:wire");
    } catch (error) {
      failure = error;
    }
    expect(failure).toBeInstanceOf(FscpFacadeError);
    expect(failure).toMatchObject({
      code: FSCP_FACADE_ERROR_CODES.invalidParams,
      message: `FSCP facade failed (code ${FSCP_FACADE_ERROR_CODES.invalidParams})`,
    });
  });
});
