import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

import {
  COMMAND_KIND,
  EVENT_KIND,
  FFI_ABI_VERSION,
  FFI_STATUS,
  createFloraClientFfiBridge,
  eventMask,
} from "./bridge";
import type {
  FloraClientFfiFrame,
  FloraClientFfiNativeModule,
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2BackupOutcomeDto,
  FscpV2BootstrapEpochRequest,
  FscpV2BootstrapEpochWithPasswordRequest,
  FscpV2BootstrapOutcomeDto,
  FscpV2D2dAppliedDto,
  FscpV2D2dEnvelopeBuiltDto,
  FscpV2D2dTargetPreparedDto,
  FscpV2DeviceBundlesRequest,
  FscpV2DeviceProofDto,
  FscpV2EstablishInboundRequest,
  FscpV2EstablishOutboundRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2PrepareD2dTargetRequest,
  FscpV2ReceiveDmRequest,
  FscpV2RestoreKeyBackupRequest,
  FscpV2RotateKeyBackupPassphraseRequest,
  FscpV2SafetyNumberRequest,
  FscpV2SendD2dRecoveryRequest,
  FscpV2SendDmRequest,
  FscpV2SendRetryRequest,
  FscpV2SignDeviceApprovalRequest,
  FscpV2SignDeviceProofRequest,
} from "./bridge";
import { FscpV2BridgeError, createFscpV2Commands } from "./v2";
import type { FscpV2Commands } from "./v2";

beforeAll(() => {
  // Pin the wall clock so freshly created bridges seed request ids at 1 for the assertions below.
  vi.spyOn(Date, "now").mockReturnValue(0);
});

afterAll(() => {
  vi.restoreAllMocks();
});

type CommandCall = { kind: number; requestId: number; payload: string | null };

type FakeNative = FloraClientFfiNativeModule & {
  emit(...frames: FloraClientFfiFrame[]): void;
  commands: CommandCall[];
  listenerCount(): number;
};

function fakeNative(): FakeNative {
  const listeners = new Set<(payload: { events: FloraClientFfiFrame[] }) => void>();
  const commands: CommandCall[] = [];
  let nextSubscription = 7;
  return {
    commands,
    isAvailable: () => true,
    abiVersion: () => FFI_ABI_VERSION,
    subscribe: (kindMask: number) => (kindMask === 0 ? 0 : (nextSubscription += 1)),
    unsubscribe: vi.fn(),
    pollEvents: () => [],
    command: (kind: number, requestId: number, payload: string | null) => {
      commands.push({ kind, requestId, payload });
      return FFI_STATUS.ok;
    },
    cancel: () => FFI_STATUS.ok,
    addListener: (
      event: "onFfiEvent",
      listener: (payload: { events: FloraClientFfiFrame[] }) => void,
    ) => {
      expect(event).toBe("onFfiEvent");
      listeners.add(listener);
      return {
        remove: () => {
          listeners.delete(listener);
        },
      };
    },
    emit: (...frames: FloraClientFfiFrame[]) => {
      for (const listener of listeners) {
        listener({ events: frames });
      }
    },
    listenerCount: () => listeners.size,
  };
}

function frame(kind: number, payload: unknown): FloraClientFfiFrame {
  return { kind, generation: 5, payloadVersion: 1, payload: JSON.stringify(payload) };
}

const MATERIAL_REQUEST: FscpV2MaterialEnsureRequest = {
  deviceUuid: "device-1",
  keyEpochId: "epoch-1",
  oneTimePreKeyIds: ["opk-1", "opk-2"],
  ownerUserUuid: "owner-1",
  signedPreKeyId: "spk-1",
};

const OUTBOUND_REQUEST: FscpV2EstablishOutboundRequest = {
  ownerUserUuid: "owner-1",
  recipientDeviceBundleJson: "{\"bundle\":true}",
  recipientOneTimePreKeyId: null,
};

const INBOUND_REQUEST: FscpV2EstablishInboundRequest = {
  handshake: {
    ephemeralPublicKeyBase64Url: "epk",
    mlKemCiphertextBase64Url: "ct",
    recipientDeviceKeyId: "recipient-device-key",
    recipientOneTimePreKeyId: null,
    recipientSignedPreKeyId: "recipient-spk",
  },
  initiatorRatchetDhPublicKeyBase64Url: "ratchet-dh",
  ownerUserUuid: "owner-1",
  receivedSessionId: "received-session",
  senderDeviceUuid: "sender-device",
  senderIdentityDhPublicKeyBase64Url: "identity-dh",
  senderKeyEpochId: "sender-epoch",
  senderUserUuid: "sender-1",
};

const SEND_REQUEST: FscpV2SendDmRequest = {
  conversationUuid: "conversation-1",
  createdAt: "2026-12-06T00:00:00Z",
  frankTagBase64Url: null,
  keyEpochId: "epoch-1",
  messageKeyId: "message-key-1",
  messageUuid: "message-1",
  ownerUserUuid: "owner-1",
  plaintext: { text: "hi" },
  receiverDevices: [],
  recipients: [],
  senderDeviceKeyBundle: null,
  senderDeviceUuid: "device-1",
  senderDevices: [],
  senderOtherEpochDevices: [],
  senderUserUuid: "owner-1",
};

const RECEIVE_REQUEST: FscpV2ReceiveDmRequest = {
  ownerUserUuid: "owner-1",
  receivedAtUnixSeconds: 1_765_000_000,
  senderBundleRevisionRetained: false,
  senderDeviceStatus: "active",
  senderDeviceUuid: "sender-device",
  senderEpochCurrent: true,
  senderUserUuid: "sender-1",
  wire: "fscp2:wire",
};

const BUNDLES_REQUEST: FscpV2DeviceBundlesRequest = { ownerUserUuid: "owner-1" };

const SAFETY_REQUEST: FscpV2SafetyNumberRequest = {
  conversationUuid: "conversation-1",
  first: {
    ed25519PublicKeyBase64Url: "ed-1",
    keyEpochId: "epoch-1",
    mlDsa65PublicKeyBase64Url: "ml-1",
    userUuid: "owner-1",
  },
  second: {
    ed25519PublicKeyBase64Url: "ed-2",
    keyEpochId: "epoch-2",
    mlDsa65PublicKeyBase64Url: "ml-2",
    userUuid: "peer-1",
  },
};

const RETRY_REQUEST: FscpV2SendRetryRequest = {
  messageUuid: "message-1",
  outcome: "transportFailure",
  ownerUserUuid: "owner-1",
  regeneratedMessageUuid: "message-2",
};

const SIGN_APPROVAL_REQUEST: FscpV2SignDeviceApprovalRequest = {
  ownerUserUuid: "owner-1",
  approvingDeviceUuid: "approver-device",
  approvingDeviceStatus: "active",
  keyEpochId: "epoch-1",
  newDeviceUuid: "new-device",
  newDeviceKeyId: "new-device-key",
  newDeviceSigningEd25519PublicKeyBase64Url: "ed-public",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "ml-dsa-public",
};

const SIGN_PROOF_REQUEST: FscpV2SignDeviceProofRequest = {
  ownerUserUuid: "owner-1",
  method: "POST",
  pathAndQuery: "/api/messaging/e2e/history-backup?deviceUuid=device-1",
};

const APPLY_D2D_REQUEST: FscpV2ApplyD2dEnvelopeRequest = {
  ownerUserUuid: "owner-1",
  recoveryRequestId: "recovery-request-1",
  sourceDeviceUuid: "source-device-1",
  expiresAtUnixSeconds: 1_796_552_430,
  envelope: { version: 2, recoveryRequestId: "recovery-request-1" },
  sourceBundle: { bundleRevision: 2, deviceKeyId: "source-device-key" },
};

const BOOTSTRAP_REQUEST: FscpV2BootstrapEpochRequest = {
  ownerUserUuid: "owner-1",
  deviceUuid: "device-1",
  newKeyEpochId: "epoch-new",
  idempotencyKey: "idem-1",
  uxConfirmationId: "ux-1",
  signedPreKeyId: "signed-pre-key-1",
  oneTimePreKeyIds: ["pre-key-1", "pre-key-2"],
  backupKeyId: "backup-1",
  createdAt: "2026-12-17T10:11:12.123Z",
  updatedAt: "2026-12-17T10:11:12.125Z",
};

const PREPARE_D2D_REQUEST: FscpV2PrepareD2dTargetRequest = {
  userUuid: "owner-1",
  keyEpochId: "epoch-1",
  targetDeviceUuid: "target-device",
  targetDeviceKeyId: "target-device-key",
  targetBundle: { deviceUuid: "target-device", deviceKeyId: "target-device-key" },
  targetStatus: "pending",
  approveRecord: { approvingDeviceUuid: "approver" },
  approverBundle: { deviceUuid: "approver", deviceKeyId: "approver-key" },
  approverStatus: "active",
};

const SEND_D2D_REQUEST: FscpV2SendD2dRecoveryRequest = {
  ownerUserUuid: "owner-1",
  ...PREPARE_D2D_REQUEST,
  recoveryRequestId: "recovery-request-1",
  confirmationHex: "0123456789abcdef".repeat(4),
};

function materialState(requestId: number) {
  return {
    deviceKeyId: "device-key-1",
    deviceUuid: "device-1",
    hasMaterial: true,
    keyEpochId: "epoch-1",
    ownerUserUuid: "owner-1",
    requestId,
  };
}

function sessionDto(requestId: number) {
  return { handshake: null, requestId, sessionId: `session-${requestId}` };
}

function sentDto(requestId: number) {
  return { messageUuid: `message-${requestId}`, requestId, wire: `fscp2:wire-${requestId}` };
}

function receivedDto(requestId: number) {
  return {
    identityVerdict: null,
    outcome: "opened",
    plaintextJson: "{\"text\":\"hi\"}",
    rejection: null,
    requestId,
    senderIdentity: null,
  };
}

function deviceBundlesDto(requestId: number) {
  return {
    activeBundle: { deviceKeyId: `active-device-key-${requestId}` },
    pendingBundle: { deviceKeyId: `pending-device-key-${requestId}` },
    requestId,
  };
}

function safetyNumberDto(requestId: number) {
  return { requestId, safetyNumber: "0123456789abcdef".repeat(8) };
}

function sendRetryDto(requestId: number) {
  return {
    action: "retryPersistedWire",
    code: null,
    messageUuid: `message-${requestId}`,
    newMessageUuid: null,
    requestId,
    wire: `fscp2:wire-${requestId}`,
  };
}

function deviceApprovalDto(requestId: number) {
  return {
    requestId,
    approvingDeviceUuid: "approver-device",
    approvalSignatureBase64Url: "ed25519-signature",
    approvalMlDsa65SignatureBase64Url: "ml-dsa-65-signature",
  };
}

function deviceProofDto(requestId: number): FscpV2DeviceProofDto {
  return {
    requestId,
    deviceUuid: "device-1",
    timestampUnixSeconds: 1_800_000_000,
    nonceBase64Url: "AAECAwQFBgcICQoLDA0ODw",
    ed25519SignatureBase64Url: "ed25519-signature",
    mlDsa65SignatureBase64Url: "ml-dsa-65-signature",
  };
}

function d2dAppliedDto(requestId: number): FscpV2D2dAppliedDto {
  return {
    requestId,
    recoveryRequestId: `recovery-request-${requestId}`,
    epochsApplied: 3,
  };
}

function bootstrapOutcomeDto(requestId: number): FscpV2BootstrapOutcomeDto {
  return {
    requestId,
    ownerUserUuid: "owner-1",
    status: "bootstrapped",
    newKeyEpochId: "epoch-new",
    code: null,
  };
}

function d2dTargetPreparedDto(requestId: number): FscpV2D2dTargetPreparedDto {
  return {
    requestId,
    deviceUuid: "5a6b7c8d-9e0f-4a1b-8c2d-3e4f5a6b7c8d",
    deviceKeyId: "6b7c8d9e-0f1a-4b2c-8d3e-4f5a6b7c8d9e",
    fingerprintHex: "0123456789abcdef".repeat(4),
  };
}

function d2dEnvelopeBuiltDto(requestId: number): FscpV2D2dEnvelopeBuiltDto {
  return {
    requestId,
    recoveryRequestId: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
    envelope: { version: 2, recoveryRequestId: "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d" },
  };
}

function backupOutcomeDto(
  requestId: number,
  status: FscpV2BackupOutcomeDto["status"],
): FscpV2BackupOutcomeDto {
  switch (status) {
    case "restored":
      return {
        requestId,
        ownerUserUuid: "owner-1",
        status,
        epochsApplied: 2,
        backupRevision: null,
        code: null,
      };
    case "rotated":
      return {
        requestId,
        ownerUserUuid: "owner-1",
        status,
        epochsApplied: null,
        backupRevision: 3,
        code: null,
      };
    case "missing":
      return {
        requestId,
        ownerUserUuid: "owner-1",
        status,
        epochsApplied: null,
        backupRevision: null,
        code: null,
      };
    case "rejected":
      return {
        requestId,
        ownerUserUuid: "owner-1",
        status,
        epochsApplied: null,
        backupRevision: null,
        code: "unreadable",
      };
  }
}

function completed(requestId: number, status: "ok" | "rejected" | "cancelled", errorCode: number | null = null, error: string | null = null) {
  return frame(EVENT_KIND.commandCompleted, { requestId, status, errorCode, error });
}

describe("the v2 command layer", () => {
  it("subscribes once to the v2 result kinds and command completion", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const subscribe = vi.spyOn(native, "subscribe");
    const commands = createFscpV2Commands(bridge);

    const expectedMask =
      eventMask(EVENT_KIND.fscpV2MaterialState) |
      eventMask(EVENT_KIND.fscpV2Session) |
      eventMask(EVENT_KIND.fscpV2Sent) |
      eventMask(EVENT_KIND.fscpV2Received) |
      eventMask(EVENT_KIND.fscpV2Bundles) |
      eventMask(EVENT_KIND.fscpV2SafetyNumber) |
      eventMask(EVENT_KIND.fscpV2SendRetry) |
      eventMask(EVENT_KIND.fscpV2DeviceApproval) |
      eventMask(EVENT_KIND.fscpV2ReceivedPreview) |
      eventMask(EVENT_KIND.fscpV2D2dApplied) |
      eventMask(EVENT_KIND.fscpV2BootstrapOutcome) |
      eventMask(EVENT_KIND.fscpV2D2dTargetPrepared) |
      eventMask(EVENT_KIND.fscpV2D2dEnvelopeBuilt) |
      eventMask(EVENT_KIND.fscpV2BackupOutcome) |
      eventMask(EVENT_KIND.fscpV2DeviceProof) |
      eventMask(EVENT_KIND.commandCompleted);
    expect(expectedMask).toBe(0xfffe08);
    expect(subscribe).toHaveBeenCalledTimes(1);
    expect(subscribe).toHaveBeenCalledWith(expectedMask);
    expect(native.listenerCount()).toBe(1);

    commands.dispose();
  });

  it("correlates all five commands by request id and hands over the payloads", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const material = commands.ensureMaterial(MATERIAL_REQUEST);
    const outbound = commands.establishOutbound(OUTBOUND_REQUEST);
    const inbound = commands.establishInbound(INBOUND_REQUEST);
    const sent = commands.sendDm(SEND_REQUEST);
    const received = commands.receiveDm(RECEIVE_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2MaterialEnsure,
        requestId: 1,
        payload: JSON.stringify(MATERIAL_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2EstablishOutbound,
        requestId: 2,
        payload: JSON.stringify(OUTBOUND_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2EstablishInbound,
        requestId: 3,
        payload: JSON.stringify(INBOUND_REQUEST),
      },
      { kind: COMMAND_KIND.fscpV2SendDm, requestId: 4, payload: JSON.stringify(SEND_REQUEST) },
      {
        kind: COMMAND_KIND.fscpV2ReceiveDm,
        requestId: 5,
        payload: JSON.stringify(RECEIVE_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(5);

    native.emit(
      frame(EVENT_KIND.fscpV2MaterialState, materialState(1)),
      frame(EVENT_KIND.fscpV2Session, sessionDto(2)),
      frame(EVENT_KIND.fscpV2Session, sessionDto(3)),
      frame(EVENT_KIND.fscpV2Sent, sentDto(4)),
      frame(EVENT_KIND.fscpV2Received, receivedDto(5)),
    );

    await expect(material).resolves.toEqual(materialState(1));
    await expect(outbound).resolves.toEqual(sessionDto(2));
    await expect(inbound).resolves.toEqual(sessionDto(3));
    await expect(sent).resolves.toEqual(sentDto(4));
    await expect(received).resolves.toEqual(receivedDto(5));
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates receiveDmPreview by request id and round-trips the command payload", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const preview = commands.receiveDmPreview(RECEIVE_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2ReceiveDmPreview,
        requestId: 1,
        payload: JSON.stringify(RECEIVE_REQUEST),
      },
    ]);
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(RECEIVE_REQUEST);

    native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, receivedDto(1)));

    await expect(preview).resolves.toEqual(receivedDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("correlates deviceBundles by request id and hands over the owner", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const bundles = commands.deviceBundles(BUNDLES_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2DeviceBundles,
        requestId: 1,
        payload: JSON.stringify(BUNDLES_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Bundles, deviceBundlesDto(1)));

    await expect(bundles).resolves.toEqual(deviceBundlesDto(1));
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates safetyNumber and sendRetry by request id", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const safety = commands.safetyNumber(SAFETY_REQUEST);
    const retry = commands.sendRetry(RETRY_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SafetyNumber,
        requestId: 1,
        payload: JSON.stringify(SAFETY_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2SendRetry,
        requestId: 2,
        payload: JSON.stringify(RETRY_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(2);

    // Deliberately out of submission order: correlation is by request id, not by arrival.
    native.emit(frame(EVENT_KIND.fscpV2SendRetry, sendRetryDto(2)));
    await expect(retry).resolves.toEqual(sendRetryDto(2));

    native.emit(frame(EVENT_KIND.fscpV2SafetyNumber, safetyNumberDto(1)));
    await expect(safety).resolves.toEqual(safetyNumberDto(1));
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects malformed safety-number payloads without settling another pending", async () => {
    const badPayloads: readonly unknown[] = [
      { requestId: 1, safetyNumber: "a".repeat(127) },
      { requestId: 1, safetyNumber: "A".repeat(128) },
      { requestId: 1, safetyNumber: 42 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const safety = commands.safetyNumber(SAFETY_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(safety).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2SafetyNumber, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("rejects a send-retry payload with an unknown action or a non-string nullable", async () => {
    const badPayloads: readonly unknown[] = [
      {
        action: "explode",
        code: null,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: null,
      },
      {
        action: "fail",
        code: 7,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: null,
      },
      {
        action: "rebuild",
        code: null,
        messageUuid: "message-1",
        newMessageUuid: null,
        requestId: 1,
        wire: 42,
      },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.sendRetry(RETRY_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2SendRetry, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("maps a command.completed rejection for sendRetry to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendRetry(RETRY_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "retry failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
  });

  it("maps the identity-rebind completion code to the FFI status", async () => {
    expect(FFI_STATUS.identityRebind).toBe(-12);
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.identityRebind, "D54 identity rebind"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.identityRebind,
      errorCode: FFI_STATUS.identityRebind,
    });
  });

  it("tracks the pending set", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    expect(commands.pendingCount()).toBe(0);
    const first = commands.sendDm(SEND_REQUEST);
    const second = commands.receiveDm(RECEIVE_REQUEST);
    expect(commands.pendingCount()).toBe(2);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(first).resolves.toEqual(sentDto(1));
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Received, receivedDto(2)));
    await expect(second).resolves.toEqual(receivedDto(2));
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps an unsupported kind to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands.ensureMaterial(MATERIAL_REQUEST).catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps any other refusal to rejected with the FFI status", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.backpressure;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.backpressure,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps a submission throw to rejected", async () => {
    const native = fakeNative();
    native.command = () => {
      throw new Error("library is gone");
    };
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: null,
      errorCode: null,
    });
  });

  it("keeps waiting when command.completed arrives before the result event", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    let settled = false;
    void promise.then(() => {
      settled = true;
    });

    native.emit(completed(1, "ok"));
    await Promise.resolve();
    await Promise.resolve();
    expect(settled).toBe(false);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(promise).resolves.toEqual(sentDto(1));
  });

  it("rejects with the completion codes when command.completed is rejected", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "v2 store failed"));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps a command.completed rejection for deviceBundles to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.deviceBundles(BUNDLES_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "bundle read failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as cancelled when command.completed reports cancellation", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({
      code: "cancelled",
      ffiStatus: null,
      errorCode: null,
    });
    native.emit(completed(1, "cancelled"));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("ignores a late command.completed after the result resolved", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(promise).resolves.toEqual(sentDto(1));

    expect(() =>
      native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "late")),
    ).not.toThrow();
    await Promise.resolve();
    expect(commands.pendingCount()).toBe(0);
  });

  it("correlates signDeviceApproval by request id and hands over the payload", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const approval = commands.signDeviceApproval(SIGN_APPROVAL_REQUEST);

    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SignDeviceApproval,
        requestId: 1,
        payload: JSON.stringify(SIGN_APPROVAL_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2DeviceApproval, deviceApprovalDto(1)));

    await expect(approval).resolves.toEqual(deviceApprovalDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("correlates signDeviceProof by request id and hands over the payload", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const proof = commands.signDeviceProof(SIGN_PROOF_REQUEST);

    expect(COMMAND_KIND.fscpV2SignDeviceProof).toBe(29);
    expect(EVENT_KIND.fscpV2DeviceProof).toBe(24);
    expect(eventMask(EVENT_KIND.fscpV2DeviceProof)).toBe(1 << 23);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SignDeviceProof,
        requestId: 1,
        payload: JSON.stringify(SIGN_PROOF_REQUEST),
      },
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2DeviceProof, deviceProofDto(1)));

    await expect(proof).resolves.toEqual(deviceProofDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects a device-proof payload that is missing a signature or has a bad timestamp", async () => {
    const badPayloads: readonly unknown[] = [
      { ...deviceProofDto(1), deviceUuid: "" },
      { ...deviceProofDto(1), nonceBase64Url: "   " },
      { ...deviceProofDto(1), ed25519SignatureBase64Url: 42 },
      { ...deviceProofDto(1), mlDsa65SignatureBase64Url: "" },
      { ...deviceProofDto(1), timestampUnixSeconds: -1 },
      { ...deviceProofDto(1), timestampUnixSeconds: 1.5 },
      { ...deviceProofDto(1), requestId: 2 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.signDeviceProof(SIGN_PROOF_REQUEST);
      native.emit(frame(EVENT_KIND.fscpV2DeviceProof, payload));
      await expect(promise).rejects.toMatchObject({ code: "malformed" });
      commands.dispose();
    }
  });

  it("rejects a device-approval payload with a blank approver or signature", async () => {
    const badPayloads: readonly unknown[] = [
      { ...deviceApprovalDto(1), approvingDeviceUuid: "" },
      { ...deviceApprovalDto(1), approvingDeviceUuid: "   " },
      { ...deviceApprovalDto(1), approvalSignatureBase64Url: "" },
      { ...deviceApprovalDto(1), approvalMlDsa65SignatureBase64Url: 42 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const approval = commands.signDeviceApproval(SIGN_APPROVAL_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(approval).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2DeviceApproval, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("correlates applyD2dEnvelope by request id and serializes the exact request", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const applied = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);

    expect(COMMAND_KIND.fscpV2ApplyD2dEnvelope).toBe(22);
    expect(EVENT_KIND.fscpV2D2dApplied).toBe(19);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2ApplyD2dEnvelope,
        requestId: 1,
        payload: JSON.stringify(APPLY_D2D_REQUEST),
      },
    ]);
    expect(JSON.parse(String(native.commands[0].payload))).toEqual(APPLY_D2D_REQUEST);
    expect(Object.keys(JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>)).toEqual([
      "ownerUserUuid",
      "recoveryRequestId",
      "sourceDeviceUuid",
      "expiresAtUnixSeconds",
      "envelope",
      "sourceBundle",
    ]);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2D2dApplied, d2dAppliedDto(1)));

    await expect(applied).resolves.toEqual(d2dAppliedDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed d2d-applied payloads without settling other pendings", async () => {
    const badPayloads: readonly unknown[] = [
      { ...d2dAppliedDto(1), recoveryRequestId: "" },
      { ...d2dAppliedDto(1), recoveryRequestId: "   " },
      { ...d2dAppliedDto(1), recoveryRequestId: null },
      { ...d2dAppliedDto(1), recoveryRequestId: 42 },
      { ...d2dAppliedDto(1), epochsApplied: -1 },
      { ...d2dAppliedDto(1), epochsApplied: 1.5 },
      { ...d2dAppliedDto(1), epochsApplied: Number.MAX_SAFE_INTEGER + 1 },
      { ...d2dAppliedDto(1), epochsApplied: "3" },
      { ...d2dAppliedDto(1), epochsApplied: null },
      { ...d2dAppliedDto(1), requestId: 999 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const applied = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(applied).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2D2dApplied, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("maps a command.completed rejection for applyD2dEnvelope to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.applyD2dEnvelope(APPLY_D2D_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "d2d apply failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps an unsupported kind for applyD2dEnvelope to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands
      .applyD2dEnvelope(APPLY_D2D_REQUEST)
      .catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("times out applyD2dEnvelope and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.applyD2dEnvelope(APPLY_D2D_REQUEST)).rejects.toMatchObject({
      code: "timeout",
    });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as malformed when a result event carries a foreign request id", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(999)));
    await assertion;
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects as malformed when the result event kind does not match the command", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
    native.emit(frame(EVENT_KIND.fscpV2Session, sessionDto(1)));
    await assertion;
  });

  it("rejects as malformed when a result payload does not match its DTO", async () => {
    const cases: readonly {
      kind: number;
      payload: unknown;
      run: (commands: FscpV2Commands) => Promise<unknown>;
    }[] = [
      {
        kind: EVENT_KIND.fscpV2MaterialState,
        payload: {
          deviceKeyId: "d",
          deviceUuid: "d",
          hasMaterial: "yes",
          keyEpochId: "e",
          ownerUserUuid: "o",
          requestId: 1,
        },
        run: (commands) => commands.ensureMaterial(MATERIAL_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Session,
        payload: { handshake: "not-an-object", requestId: 1, sessionId: "s" },
        run: (commands) => commands.establishOutbound(OUTBOUND_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Sent,
        payload: { messageUuid: "m", requestId: 1, wire: 42 },
        run: (commands) => commands.sendDm(SEND_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Received,
        payload: { outcome: "exploded", plaintextJson: null, rejection: null, requestId: 1 },
        run: (commands) => commands.receiveDm(RECEIVE_REQUEST),
      },
      {
        kind: EVENT_KIND.fscpV2Sent,
        payload: { messageUuid: "m", wire: "fscp2:w" },
        run: (commands) => commands.sendDm(SEND_REQUEST),
      },
    ];

    for (const testCase of cases) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);
      const promise = testCase.run(commands);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(testCase.kind, testCase.payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("rejects malformed device-bundle payloads without settling other pendings", async () => {
    const badPayloads: readonly unknown[] = [
      { activeBundle: {}, pendingBundle: null, requestId: 1 },
      { activeBundle: {}, pendingBundle: [], requestId: 1 },
      { activeBundle: "bundle", pendingBundle: {}, requestId: 1 },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const bundles = commands.deviceBundles(BUNDLES_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(bundles).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2Bundles, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("does not resolve another pending with a mismatched result", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const first = commands.sendDm(SEND_REQUEST);
    const second = commands.sendDm(SEND_REQUEST);
    let firstSettled = false;
    void first.then(() => {
      firstSettled = true;
    });

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
    await expect(second).resolves.toEqual(sentDto(2));
    await Promise.resolve();
    expect(firstSettled).toBe(false);
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(1)));
    await expect(first).resolves.toEqual(sentDto(1));
  });

  it("resolves a rejected inbound verdict as a normal DTO", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: null,
      outcome: "rejected",
      plaintextJson: null,
      rejection: "unknown-version",
      requestId: 1,
      senderIdentity: null,
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
  });

  it("resolves an opened v8 inbound verdict with the verified sender identity", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: "bound",
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("accepts a null sender identity and identity verdict", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: null,
      outcome: "dropped",
      plaintextJson: null,
      rejection: null,
      requestId: 1,
      senderIdentity: null,
    };
    const promise = commands.receiveDm(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2Received, payload));

    await expect(promise).resolves.toEqual(payload);
  });

  it("rejects v8 inbound payloads with a bad identity verdict or sender identity", async () => {
    const identity = {
      ed25519PublicKeyBase64Url: "ed-public",
      keyEpochId: "epoch-1",
      mlDsa65PublicKeyBase64Url: "ml-dsa-public",
      userUuid: "sender-1",
    };
    const base = {
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
    };
    const badPayloads: readonly unknown[] = [
      { ...base, identityVerdict: "rebound", senderIdentity: identity },
      { ...base, identityVerdict: 1, senderIdentity: identity },
      { ...base, identityVerdict: "bound", senderIdentity: "identity" },
      { ...base, identityVerdict: "bound", senderIdentity: [] },
      { ...base, identityVerdict: "bound", senderIdentity: { ...identity, userUuid: 7 } },
      { ...base, identityVerdict: "bound", senderIdentity: { ...identity, keyEpochId: "" } },
      {
        ...base,
        identityVerdict: "bound",
        senderIdentity: {
          ed25519PublicKeyBase64Url: "ed-public",
          keyEpochId: "epoch-1",
          mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        },
      },
      { ...base, identityVerdict: "bound" },
      { ...base, senderIdentity: identity },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.receiveDm(RECEIVE_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2Received, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("resolves a receive-preview opened verdict with the verified sender identity", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const payload = {
      identityVerdict: "firstContact",
      outcome: "opened",
      plaintextJson: "{\"text\":\"hi\"}",
      rejection: null,
      requestId: 1,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
    };
    const promise = commands.receiveDmPreview(RECEIVE_REQUEST);
    native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, payload));

    await expect(promise).resolves.toEqual(payload);
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed receive-preview payloads with the strict received validator", async () => {
    const badPayloads: readonly unknown[] = [
      {
        identityVerdict: null,
        outcome: "exploded",
        plaintextJson: null,
        rejection: null,
        requestId: 1,
        senderIdentity: null,
      },
      {
        identityVerdict: null,
        outcome: "opened",
        plaintextJson: 7,
        rejection: null,
        requestId: 1,
        senderIdentity: null,
      },
      { outcome: "opened", plaintextJson: null, rejection: null, requestId: 1, senderIdentity: null },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.receiveDmPreview(RECEIVE_REQUEST);
      const assertion = expect(promise).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2ReceivedPreview, payload));
      await assertion;
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("correlates bootstrapEpoch by request id and serializes its exact ten public fields", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const outcome = commands.bootstrapEpoch(BOOTSTRAP_REQUEST);

    expect(COMMAND_KIND.fscpV2BootstrapEpoch).toBe(23);
    expect(EVENT_KIND.fscpV2BootstrapOutcome).toBe(20);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2BootstrapEpoch,
        requestId: 1,
        payload: JSON.stringify(BOOTSTRAP_REQUEST),
      },
    ]);
    expect(
      Object.keys(JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>),
    ).toEqual([
      "ownerUserUuid",
      "deviceUuid",
      "newKeyEpochId",
      "idempotencyKey",
      "uxConfirmationId",
      "signedPreKeyId",
      "oneTimePreKeyIds",
      "backupKeyId",
      "createdAt",
      "updatedAt",
    ]);
    expect(String(native.commands[0].payload)).not.toContain("passphrase");
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2BootstrapOutcome, bootstrapOutcomeDto(1)));

    await expect(outcome).resolves.toEqual(bootstrapOutcomeDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("resolves a rejected bootstrap outcome with its closed refusal code", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const outcome = commands.bootstrapEpoch(BOOTSTRAP_REQUEST);
    const rejected: FscpV2BootstrapOutcomeDto = {
      requestId: 1,
      ownerUserUuid: "owner-1",
      status: "rejected",
      newKeyEpochId: null,
      code: "stepUpRequired",
    };
    native.emit(frame(EVENT_KIND.fscpV2BootstrapOutcome, rejected));

    await expect(outcome).resolves.toEqual(rejected);
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed bootstrap outcomes without settling other pendings", async () => {
    const bootstrapped = bootstrapOutcomeDto(1);
    const badPayloads: readonly unknown[] = [
      { ...bootstrapped, ownerUserUuid: "" },
      { ...bootstrapped, ownerUserUuid: "   " },
      { ...bootstrapped, ownerUserUuid: null },
      { ...bootstrapped, status: "pending" },
      { ...bootstrapped, status: null },
      { ...bootstrapped, newKeyEpochId: null },
      { ...bootstrapped, newKeyEpochId: "   " },
      { ...bootstrapped, newKeyEpochId: 42 },
      { ...bootstrapped, code: "unknown" },
      { ...bootstrapped, code: "stepUpRequired" },
      { ...bootstrapped, status: "rejected", newKeyEpochId: null, code: null },
      { ...bootstrapped, status: "rejected", newKeyEpochId: null, code: "rebound" },
      { ...bootstrapped, status: "rejected", newKeyEpochId: "epoch-1", code: "unknown" },
      { ...bootstrapped, status: "rejected", code: "unknown" },
      { ...bootstrapped, requestId: 999 },
      { requestId: 1, ownerUserUuid: "owner-1", status: "bootstrapped" },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const outcome = commands.bootstrapEpoch(BOOTSTRAP_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(outcome).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2BootstrapOutcome, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("times out bootstrapEpoch and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.bootstrapEpoch(BOOTSTRAP_REQUEST)).rejects.toMatchObject({
      code: "timeout",
    });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps an unsupported kind for bootstrapEpoch to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands
      .bootstrapEpoch(BOOTSTRAP_REQUEST)
      .catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("maps a command.completed rejection for bootstrapEpoch to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.bootstrapEpoch(BOOTSTRAP_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "bootstrap transport failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("correlates prepareD2dTarget by request id and serializes the exact nine fields", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const prepared = commands.prepareD2dTarget(PREPARE_D2D_REQUEST);

    expect(COMMAND_KIND.fscpV2PrepareD2dTarget).toBe(24);
    expect(EVENT_KIND.fscpV2D2dTargetPrepared).toBe(21);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2PrepareD2dTarget,
        requestId: 1,
        payload: JSON.stringify(PREPARE_D2D_REQUEST),
      },
    ]);
    const serialized = JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>;
    expect(Object.keys(serialized)).toEqual([
      "userUuid",
      "keyEpochId",
      "targetDeviceUuid",
      "targetDeviceKeyId",
      "targetBundle",
      "targetStatus",
      "approveRecord",
      "approverBundle",
      "approverStatus",
    ]);
    expect(Object.keys(serialized)).toHaveLength(9);
    expect(String(native.commands[0].payload)).not.toContain("trustedDeviceApprovalToken");
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2D2dTargetPrepared, d2dTargetPreparedDto(1)));

    await expect(prepared).resolves.toEqual(d2dTargetPreparedDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("correlates sendD2dRecovery by request id and serializes the exact twelve fields", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const built = commands.sendD2dRecovery(SEND_D2D_REQUEST);

    expect(COMMAND_KIND.fscpV2SendD2dRecovery).toBe(25);
    expect(EVENT_KIND.fscpV2D2dEnvelopeBuilt).toBe(22);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2SendD2dRecovery,
        requestId: 1,
        payload: JSON.stringify(SEND_D2D_REQUEST),
      },
    ]);
    const serialized = JSON.parse(String(native.commands[0].payload)) as Record<string, unknown>;
    expect(Object.keys(serialized)).toHaveLength(12);
    expect(Object.keys(serialized)).toEqual([
      "ownerUserUuid",
      "userUuid",
      "keyEpochId",
      "targetDeviceUuid",
      "targetDeviceKeyId",
      "targetBundle",
      "targetStatus",
      "approveRecord",
      "approverBundle",
      "approverStatus",
      "recoveryRequestId",
      "confirmationHex",
    ]);
    expect(String(native.commands[0].payload)).not.toContain("trustedDeviceApprovalToken");
    expect(commands.pendingCount()).toBe(1);

    native.emit(frame(EVENT_KIND.fscpV2D2dEnvelopeBuilt, d2dEnvelopeBuiltDto(1)));

    await expect(built).resolves.toEqual(d2dEnvelopeBuiltDto(1));
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("rejects malformed prepared-target payloads without settling other pendings", async () => {
    const good = d2dTargetPreparedDto(1);
    const badPayloads: readonly unknown[] = [
      { ...good, requestId: 999 },
      { ...good, deviceUuid: "" },
      { ...good, deviceUuid: "   " },
      { ...good, deviceUuid: null },
      { ...good, deviceKeyId: "" },
      { ...good, deviceKeyId: 42 },
      { ...good, fingerprintHex: "" },
      { ...good, fingerprintHex: "0123456789ABCDEF".repeat(4) },
      { ...good, fingerprintHex: "0123456789abcdef".repeat(4).slice(1) },
      { ...good, fingerprintHex: null },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const prepared = commands.prepareD2dTarget(PREPARE_D2D_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(prepared).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2D2dTargetPrepared, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("rejects malformed envelope-built payloads without settling other pendings", async () => {
    const good = d2dEnvelopeBuiltDto(1);
    const badPayloads: readonly unknown[] = [
      { ...good, requestId: 999 },
      { ...good, recoveryRequestId: "" },
      { ...good, recoveryRequestId: "   " },
      { ...good, recoveryRequestId: null },
      { ...good, recoveryRequestId: 42 },
      { ...good, envelope: null },
      { ...good, envelope: "sealed" },
      { ...good, envelope: [] },
      { requestId: 1, recoveryRequestId: "recovery-request-1" },
    ];

    for (const payload of badPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const built = commands.sendD2dRecovery(SEND_D2D_REQUEST);
      const sent = commands.sendDm(SEND_REQUEST);
      let sentSettled = false;
      void sent.then(() => {
        sentSettled = true;
      });

      const assertion = expect(built).rejects.toMatchObject({ code: "malformed" });
      native.emit(frame(EVENT_KIND.fscpV2D2dEnvelopeBuilt, payload));
      await assertion;

      await Promise.resolve();
      expect(sentSettled).toBe(false);
      expect(commands.pendingCount()).toBe(1);

      native.emit(frame(EVENT_KIND.fscpV2Sent, sentDto(2)));
      await expect(sent).resolves.toEqual(sentDto(2));
      expect(commands.pendingCount()).toBe(0);
      commands.dispose();
    }
  });

  it("maps a command.completed rejection for sendD2dRecovery to FscpV2BridgeError", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendD2dRecovery(SEND_D2D_REQUEST);
    native.emit(completed(1, "rejected", FFI_STATUS.fscpError, "d2d send failed"));
    const error = await promise.catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "rejected",
      ffiStatus: FFI_STATUS.fscpError,
      errorCode: FFI_STATUS.fscpError,
    });
    expect(commands.pendingCount()).toBe(0);
    commands.dispose();
  });

  it("maps an unsupported kind for prepareD2dTarget to unsupported_kind without a pending", async () => {
    const native = fakeNative();
    native.command = () => FFI_STATUS.unsupportedKind;
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const error = await commands
      .prepareD2dTarget(PREPARE_D2D_REQUEST)
      .catch((value: unknown) => value);

    expect(error).toBeInstanceOf(FscpV2BridgeError);
    expect(error).toMatchObject({
      code: "unsupported_kind",
      ffiStatus: FFI_STATUS.unsupportedKind,
      errorCode: null,
    });
    expect(commands.pendingCount()).toBe(0);
  });

  it("times out prepareD2dTarget and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.prepareD2dTarget(PREPARE_D2D_REQUEST)).rejects.toMatchObject({
      code: "timeout",
    });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("times out and asks the core to cancel", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge, { timeoutMs: 5 });

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({ code: "timeout" });
    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);
  });

  it("cancels a pending command explicitly", async () => {
    const native = fakeNative();
    const cancel = vi.spyOn(native, "cancel");
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.sendDm(SEND_REQUEST);
    const assertion = expect(promise).rejects.toMatchObject({ code: "cancelled" });
    commands.cancel(1);
    await assertion;

    expect(cancel).toHaveBeenCalledWith(1);
    expect(commands.pendingCount()).toBe(0);

    expect(() => commands.cancel(99)).not.toThrow();
    expect(cancel).toHaveBeenCalledWith(99);
  });

  it("disposes pending commands and drops the subscription", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const first = commands.ensureMaterial(MATERIAL_REQUEST);
    const second = commands.sendDm(SEND_REQUEST);
    const firstAssertion = expect(first).rejects.toMatchObject({ code: "cancelled" });
    const secondAssertion = expect(second).rejects.toMatchObject({ code: "cancelled" });

    expect(commands.pendingCount()).toBe(2);

    commands.dispose();

    await firstAssertion;
    await secondAssertion;
    expect(commands.pendingCount()).toBe(0);
    expect(native.listenerCount()).toBe(0);
    expect(native.unsubscribe).toHaveBeenCalledWith(8);

    expect(() => commands.dispose()).not.toThrow();
    expect(commands.pendingCount()).toBe(0);
  });

  it("rejects a command issued after dispose", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    commands.dispose();

    await expect(commands.sendDm(SEND_REQUEST)).rejects.toMatchObject({ code: "cancelled" });
    expect(native.commands).toEqual([]);
  });

  it("refuses a non-positive or non-numeric timeout before subscribing", () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);

    for (const timeoutMs of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(() => createFscpV2Commands(bridge, { timeoutMs })).toThrow(RangeError);
    }
    expect(native.listenerCount()).toBe(0);
  });
});

describe("the password-bound backup surface (bridge schema v12)", () => {
  const PASSWORD_BOOTSTRAP_REQUEST: FscpV2BootstrapEpochWithPasswordRequest = {
    ownerUserUuid: "owner-1",
    deviceUuid: "device-1",
    newKeyEpochId: "epoch-new",
    idempotencyKey: "idempotency-1",
    uxConfirmationId: "ux-1",
    signedPreKeyId: "signed-pre-key-1",
    oneTimePreKeyIds: ["opk-1"],
    backupKeyId: "backup-1",
    createdAt: "2026-12-17T10:11:12.123Z",
    updatedAt: "2026-12-17T10:11:12.123Z",
    accountState: "notInitialized",
    accountRecoverySessionId: null,
    accountPassword: "correct horse battery staple",
  };
  const RESTORE_REQUEST: FscpV2RestoreKeyBackupRequest = {
    ownerUserUuid: "owner-1",
    password: "correct horse battery staple",
    primaryKeyEpochId: "epoch-1",
  };
  const ROTATE_REQUEST: FscpV2RotateKeyBackupPassphraseRequest = {
    ownerUserUuid: "owner-1",
    oldPassword: "correct horse battery staple",
    newPassword: "new correct horse battery staple",
    updatedAt: "2026-12-17T10:11:12.123Z",
  };

  it("correlates bootstrapEpochWithPassword over the bootstrap outcome event", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const promise = commands.bootstrapEpochWithPassword(PASSWORD_BOOTSTRAP_REQUEST);

    expect(COMMAND_KIND.fscpV2BootstrapEpochWithPassword).toBe(26);
    expect(EVENT_KIND.fscpV2BootstrapOutcome).toBe(20);
    expect(native.commands[0]).toEqual({
      kind: COMMAND_KIND.fscpV2BootstrapEpochWithPassword,
      requestId: 1,
      payload: JSON.stringify(PASSWORD_BOOTSTRAP_REQUEST),
    });
    native.emit(frame(EVENT_KIND.fscpV2BootstrapOutcome, bootstrapOutcomeDto(1)));
    native.emit(completed(1, "ok"));
    await expect(promise).resolves.toEqual(bootstrapOutcomeDto(1));
    commands.dispose();
  });

  it("correlates restore and rotation over the shared backup outcome event", async () => {
    const native = fakeNative();
    const bridge = createFloraClientFfiBridge(native);
    const commands = createFscpV2Commands(bridge);

    const restore = commands.restoreKeyBackup(RESTORE_REQUEST);
    const rotate = commands.rotateKeyBackupPassphrase(ROTATE_REQUEST);

    expect(COMMAND_KIND.fscpV2RestoreKeyBackup).toBe(27);
    expect(COMMAND_KIND.fscpV2RotateKeyBackupPassphrase).toBe(28);
    expect(EVENT_KIND.fscpV2BackupOutcome).toBe(23);
    expect(eventMask(EVENT_KIND.fscpV2BackupOutcome)).toBe(1 << 22);
    expect(native.commands).toEqual([
      {
        kind: COMMAND_KIND.fscpV2RestoreKeyBackup,
        requestId: 1,
        payload: JSON.stringify(RESTORE_REQUEST),
      },
      {
        kind: COMMAND_KIND.fscpV2RotateKeyBackupPassphrase,
        requestId: 2,
        payload: JSON.stringify(ROTATE_REQUEST),
      },
    ]);

    native.emit(frame(EVENT_KIND.fscpV2BackupOutcome, backupOutcomeDto(2, "rotated")));
    native.emit(frame(EVENT_KIND.fscpV2BackupOutcome, backupOutcomeDto(1, "restored")));
    await expect(restore).resolves.toEqual(backupOutcomeDto(1, "restored"));
    await expect(rotate).resolves.toEqual(backupOutcomeDto(2, "rotated"));
    commands.dispose();
  });

  it("rejects a backup outcome that breaks the closed status/code invariant", async () => {
    const invalidPayloads = [
      { ...backupOutcomeDto(1, "restored"), epochsApplied: null },
      { ...backupOutcomeDto(1, "rotated"), backupRevision: -1 },
      { ...backupOutcomeDto(1, "missing"), epochsApplied: 1 },
      { ...backupOutcomeDto(1, "rejected"), code: "bogus" },
    ];
    for (const payload of invalidPayloads) {
      const native = fakeNative();
      const bridge = createFloraClientFfiBridge(native);
      const commands = createFscpV2Commands(bridge);

      const promise = commands.restoreKeyBackup(RESTORE_REQUEST);
      native.emit(frame(EVENT_KIND.fscpV2BackupOutcome, payload));
      await expect(promise).rejects.toMatchObject({ code: "malformed" });
      commands.dispose();
    }
  });
});
