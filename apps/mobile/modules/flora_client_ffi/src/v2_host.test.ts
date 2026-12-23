import { describe, expect, it } from "vitest";

import type {
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2BackupOutcomeDto,
  FscpV2BootstrapEpochRequest,
  FscpV2BootstrapEpochWithPasswordRequest,
  FscpV2BootstrapOutcomeDto,
  FscpV2D2dAppliedDto,
  FscpV2D2dEnvelopeBuiltDto,
  FscpV2D2dTargetPreparedDto,
  FscpV2DeviceApprovalDto,
  FscpV2DeviceBundlesDto,
  FscpV2DeviceBundlesRequest,
  FscpV2DeviceProofDto,
  FscpV2DeviceRefDto,
  FscpV2EstablishInboundRequest,
  FscpV2EstablishOutboundRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
  FscpV2PrepareD2dTargetRequest,
  FscpV2ReceiveDmRequest,
  FscpV2ReceivedDto,
  FscpV2RestoreKeyBackupRequest,
  FscpV2RotateKeyBackupPassphraseRequest,
  FscpV2SafetyNumberDto,
  FscpV2SafetyNumberRequest,
  FscpV2SendD2dRecoveryRequest,
  FscpV2SendDmRequest,
  FscpV2SendRetryDto,
  FscpV2SendRetryRequest,
  FscpV2SentDto,
  FscpV2SessionDto,
  FscpV2SignDeviceApprovalRequest,
  FscpV2SignDeviceProofRequest,
} from "./bridge";
import { FscpV2BridgeError } from "./v2";
import type { FscpV2Commands } from "./v2";
import {
  FscpV2HostError,
  createFscpV2Host,
  type FscpV2HostRecipientPlan,
  type FscpV2HostSendTextParams,
} from "./v2_host";

const OWNER = "owner-1";
const CREATED_AT = "2026-12-06T10:20:30.400Z";

function deviceRef(
  userUuid: string,
  deviceUuid: string,
  deviceKeyId: string,
): FscpV2DeviceRefDto {
  return { deviceKeyId, deviceUuid, userUuid };
}

function plan(
  userUuid: string,
  deviceUuid: string,
  deviceKeyId: string,
  oneTimePreKeyId: string | null = null,
): FscpV2HostRecipientPlan {
  return {
    bundleJson: JSON.stringify({ deviceKeyId, deviceUuid, userUuid }),
    deviceKeyId,
    deviceUuid,
    oneTimePreKeyId,
    userUuid,
  };
}

const PEER_DEVICE = deviceRef("peer-1", "peer-device-1", "peer-device-key-1");

const BASE_PARAMS: FscpV2HostSendTextParams = {
  clientCreatedAt: CREATED_AT,
  conversationUuid: "conversation-1",
  keyEpochId: "epoch-1",
  messageKeyId: "message-key-1",
  messageUuid: "message-1",
  ownerUserUuid: OWNER,
  receiverDevices: [PEER_DEVICE],
  recipients: [plan("peer-1", "peer-device-1", "peer-device-key-1")],
  senderDeviceUuid: "device-1",
  senderDevices: [deviceRef(OWNER, "device-1", "device-key-1")],
  text: "hello",
};

const MATERIAL_REQUEST: FscpV2MaterialEnsureRequest = {
  deviceUuid: "device-1",
  keyEpochId: "epoch-1",
  oneTimePreKeyIds: ["opk-1"],
  ownerUserUuid: OWNER,
  signedPreKeyId: "spk-1",
};

const RECEIVE_REQUEST: FscpV2ReceiveDmRequest = {
  ownerUserUuid: OWNER,
  receivedAtUnixSeconds: 1_765_000_000,
  senderBundleRevisionRetained: true,
  senderDeviceStatus: "active",
  senderDeviceUuid: "sender-device",
  senderEpochCurrent: true,
  senderUserUuid: "sender-1",
  wire: "fscp2:inbound-wire",
};

const SAFETY_REQUEST: FscpV2SafetyNumberRequest = {
  conversationUuid: "conversation-1",
  first: {
    ed25519PublicKeyBase64Url: "ed-1",
    keyEpochId: "epoch-1",
    mlDsa65PublicKeyBase64Url: "ml-1",
    userUuid: OWNER,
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
  outcome: "messageUuidConflict",
  ownerUserUuid: OWNER,
  regeneratedMessageUuid: "message-2",
};

const SIGN_APPROVAL_REQUEST: FscpV2SignDeviceApprovalRequest = {
  ownerUserUuid: OWNER,
  approvingDeviceUuid: "approver-device",
  approvingDeviceStatus: "active",
  keyEpochId: "epoch-1",
  newDeviceUuid: "new-device",
  newDeviceKeyId: "new-device-key",
  newDeviceSigningEd25519PublicKeyBase64Url: "ed-public",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "ml-dsa-public",
};

const APPLY_D2D_REQUEST: FscpV2ApplyD2dEnvelopeRequest = {
  ownerUserUuid: OWNER,
  recoveryRequestId: "recovery-request-1",
  sourceDeviceUuid: "source-device-1",
  expiresAtUnixSeconds: 1_796_552_430,
  envelope: { version: 2, recoveryRequestId: "recovery-request-1" },
  sourceBundle: { bundleRevision: 2, deviceKeyId: "source-device-key" },
};

type EstablishOutboundHandler = (
  request: FscpV2EstablishOutboundRequest,
) => Promise<FscpV2SessionDto>;
type SendDmHandler = (request: FscpV2SendDmRequest) => Promise<FscpV2SentDto>;
type ReceiveDmHandler = (request: FscpV2ReceiveDmRequest) => Promise<FscpV2ReceivedDto>;

/** The `deviceKeyId` a test bundle carries, or a stable placeholder for a bad one. */
function bundleDeviceKeyId(bundleJson: string): string {
  let parsed: unknown;
  try {
    parsed = JSON.parse(bundleJson);
  } catch {
    return "unknown-device-key";
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return "unknown-device-key";
  }
  if (!("deviceKeyId" in parsed) || typeof parsed.deviceKeyId !== "string") {
    return "unknown-device-key";
  }
  return parsed.deviceKeyId;
}

/** Outbound session shaped from the request, so each recipient gets its own id and handshake. */
function defaultSession(request: FscpV2EstablishOutboundRequest): FscpV2SessionDto {
  const deviceKeyId = bundleDeviceKeyId(request.recipientDeviceBundleJson);
  return {
    handshake: {
      ephemeralPublicKeyBase64Url: `epk-${deviceKeyId}`,
      mlKemCiphertextBase64Url: `ct-${deviceKeyId}`,
      recipientDeviceKeyId: deviceKeyId,
      recipientOneTimePreKeyId: request.recipientOneTimePreKeyId,
      recipientSignedPreKeyId: `spk-${deviceKeyId}`,
    },
    requestId: 1,
    sessionId: `session-${deviceKeyId}`,
  };
}

class FakeV2Commands implements FscpV2Commands {
  readonly ensureMaterialCalls: FscpV2MaterialEnsureRequest[] = [];
  readonly establishCalls: FscpV2EstablishOutboundRequest[] = [];
  readonly sendCalls: FscpV2SendDmRequest[] = [];
  readonly receiveCalls: FscpV2ReceiveDmRequest[] = [];
  readonly receivePreviewCalls: FscpV2ReceiveDmRequest[] = [];
  readonly deviceBundlesCalls: FscpV2DeviceBundlesRequest[] = [];
  readonly safetyNumberCalls: FscpV2SafetyNumberRequest[] = [];
  readonly sendRetryCalls: FscpV2SendRetryRequest[] = [];
  readonly signDeviceApprovalCalls: FscpV2SignDeviceApprovalRequest[] = [];
  readonly signDeviceProofCalls: FscpV2SignDeviceProofRequest[] = [];
  readonly applyD2dEnvelopeCalls: FscpV2ApplyD2dEnvelopeRequest[] = [];
  readonly bootstrapEpochCalls: FscpV2BootstrapEpochRequest[] = [];
  readonly bootstrapEpochWithPasswordCalls: FscpV2BootstrapEpochWithPasswordRequest[] = [];
  readonly restoreKeyBackupCalls: FscpV2RestoreKeyBackupRequest[] = [];
  readonly rotateKeyBackupPassphraseCalls: FscpV2RotateKeyBackupPassphraseRequest[] = [];
  readonly prepareD2dTargetCalls: FscpV2PrepareD2dTargetRequest[] = [];
  readonly sendD2dRecoveryCalls: FscpV2SendD2dRecoveryRequest[] = [];

  establishHandler: EstablishOutboundHandler = (request) =>
    Promise.resolve(defaultSession(request));
  sendHandler: SendDmHandler = (request) =>
    Promise.resolve({
      messageUuid: request.messageUuid,
      requestId: 1,
      wire: `fscp2:${request.messageUuid}`,
    });
  receiveHandler: ReceiveDmHandler = () =>
    Promise.resolve({
      identityVerdict: null,
      outcome: "dropped",
      plaintextJson: null,
      rejection: null,
      requestId: 1,
      senderIdentity: null,
    });

  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto> {
    this.ensureMaterialCalls.push(request);
    return Promise.resolve({
      deviceKeyId: "device-key-1",
      deviceUuid: request.deviceUuid,
      hasMaterial: true,
      keyEpochId: request.keyEpochId,
      ownerUserUuid: request.ownerUserUuid,
      requestId: 1,
    });
  }

  establishOutbound(request: FscpV2EstablishOutboundRequest): Promise<FscpV2SessionDto> {
    this.establishCalls.push(request);
    return this.establishHandler(request);
  }

  establishInbound(request: FscpV2EstablishInboundRequest): Promise<FscpV2SessionDto> {
    return Promise.reject(new Error(`establishInbound is not used by the host: ${request.ownerUserUuid}`));
  }

  sendDm(request: FscpV2SendDmRequest): Promise<FscpV2SentDto> {
    this.sendCalls.push(request);
    return this.sendHandler(request);
  }

  receiveDm(request: FscpV2ReceiveDmRequest): Promise<FscpV2ReceivedDto> {
    this.receiveCalls.push(request);
    return this.receiveHandler(request);
  }

  receiveDmPreview(request: FscpV2ReceiveDmRequest): Promise<FscpV2ReceivedDto> {
    this.receivePreviewCalls.push(request);
    return this.receiveHandler(request);
  }

  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto> {
    this.deviceBundlesCalls.push(request);
    return Promise.resolve({
      activeBundle: { deviceKeyId: "active-device-key" },
      pendingBundle: { deviceKeyId: "pending-device-key" },
      requestId: 1,
    });
  }

  safetyNumber(request: FscpV2SafetyNumberRequest): Promise<FscpV2SafetyNumberDto> {
    this.safetyNumberCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      safetyNumber: "0123456789abcdef".repeat(8),
    });
  }

  sendRetry(request: FscpV2SendRetryRequest): Promise<FscpV2SendRetryDto> {
    this.sendRetryCalls.push(request);
    return Promise.resolve({
      action: "clearStored",
      code: null,
      messageUuid: request.messageUuid,
      newMessageUuid: null,
      requestId: 1,
      wire: null,
    });
  }

  signDeviceApproval(
    request: FscpV2SignDeviceApprovalRequest,
  ): Promise<FscpV2DeviceApprovalDto> {
    this.signDeviceApprovalCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      approvingDeviceUuid: request.approvingDeviceUuid,
      approvalSignatureBase64Url: "ed25519-signature",
      approvalMlDsa65SignatureBase64Url: "ml-dsa-65-signature",
    });
  }

  signDeviceProof(request: FscpV2SignDeviceProofRequest): Promise<FscpV2DeviceProofDto> {
    this.signDeviceProofCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      deviceUuid: "device-1",
      timestampUnixSeconds: 1_800_000_000,
      nonceBase64Url: "AAECAwQFBgcICQoLDA0ODw",
      ed25519SignatureBase64Url: "ed25519-signature",
      mlDsa65SignatureBase64Url: "ml-dsa-65-signature",
    });
  }

  applyD2dEnvelope(request: FscpV2ApplyD2dEnvelopeRequest): Promise<FscpV2D2dAppliedDto> {
    this.applyD2dEnvelopeCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      recoveryRequestId: request.recoveryRequestId,
      epochsApplied: 3,
    });
  }

  bootstrapEpoch(request: FscpV2BootstrapEpochRequest): Promise<FscpV2BootstrapOutcomeDto> {
    this.bootstrapEpochCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      ownerUserUuid: request.ownerUserUuid,
      status: "bootstrapped",
      newKeyEpochId: request.newKeyEpochId,
      code: null,
    });
  }

  bootstrapEpochWithPassword(
    request: FscpV2BootstrapEpochWithPasswordRequest,
  ): Promise<FscpV2BootstrapOutcomeDto> {
    this.bootstrapEpochWithPasswordCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      ownerUserUuid: request.ownerUserUuid,
      status: "bootstrapped",
      newKeyEpochId: request.newKeyEpochId,
      code: null,
    });
  }

  restoreKeyBackup(request: FscpV2RestoreKeyBackupRequest): Promise<FscpV2BackupOutcomeDto> {
    this.restoreKeyBackupCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      ownerUserUuid: request.ownerUserUuid,
      status: "restored",
      epochsApplied: 1,
      backupRevision: null,
      code: null,
    });
  }

  rotateKeyBackupPassphrase(
    request: FscpV2RotateKeyBackupPassphraseRequest,
  ): Promise<FscpV2BackupOutcomeDto> {
    this.rotateKeyBackupPassphraseCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      ownerUserUuid: request.ownerUserUuid,
      status: "rotated",
      epochsApplied: null,
      backupRevision: 1,
      code: null,
    });
  }

  prepareD2dTarget(
    request: FscpV2PrepareD2dTargetRequest,
  ): Promise<FscpV2D2dTargetPreparedDto> {
    this.prepareD2dTargetCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      deviceUuid: request.targetDeviceUuid,
      deviceKeyId: request.targetDeviceKeyId,
      fingerprintHex: "0123456789abcdef".repeat(4),
    });
  }

  sendD2dRecovery(
    request: FscpV2SendD2dRecoveryRequest,
  ): Promise<FscpV2D2dEnvelopeBuiltDto> {
    this.sendD2dRecoveryCalls.push(request);
    return Promise.resolve({
      requestId: 1,
      recoveryRequestId: request.recoveryRequestId,
      envelope: { version: 2, recoveryRequestId: request.recoveryRequestId },
    });
  }

  cancel(): void {}

  dispose(): void {}

  pendingCount(): number {
    return 0;
  }
}

describe("the v2 host facade", () => {
  it("sends one DM with the exact §6.2 root and one establish per unique recipient", async () => {
    const fake = new FakeV2Commands();
    fake.sendHandler = () =>
      Promise.resolve({ messageUuid: "kernel-message-uuid", requestId: 9, wire: "fscp2:exact-wire" });
    const host = createFscpV2Host(fake);

    // Out of canonical order on purpose: peer-1 must be established first.
    const first = plan("peer-1", "device-1a", "device-key-a");
    const second = plan(" peer-2 ", "device-2b", "device-key-b", "opk-b");
    const sent = await host.sendText({ ...BASE_PARAMS, recipients: [second, first] });

    expect(sent).toEqual({ messageUuid: "kernel-message-uuid", wire: "fscp2:exact-wire" });
    expect(fake.establishCalls).toEqual([
      {
        ownerUserUuid: OWNER,
        recipientDeviceBundleJson: first.bundleJson,
        recipientOneTimePreKeyId: null,
      },
      {
        ownerUserUuid: OWNER,
        recipientDeviceBundleJson: second.bundleJson,
        recipientOneTimePreKeyId: "opk-b",
      },
    ]);

    expect(fake.sendCalls).toHaveLength(1);
    const request = fake.sendCalls[0]!;
    expect(request).toEqual({
      conversationUuid: "conversation-1",
      createdAt: CREATED_AT,
      frankTagBase64Url: null,
      keyEpochId: "epoch-1",
      messageKeyId: "message-key-1",
      messageUuid: "message-1",
      ownerUserUuid: OWNER,
      plaintext: {
        type: "blocks",
        version: 2,
        blocks: [{ kind: "text", body: "hello" }],
        clientCreatedAt: CREATED_AT,
        frankingKeyBase64Url: null,
      },
      receiverDevices: BASE_PARAMS.receiverDevices,
      recipients: [
        {
          deviceUuid: "device-1a",
          handshake: {
            ephemeralPublicKeyBase64Url: "epk-device-key-a",
            mlKemCiphertextBase64Url: "ct-device-key-a",
            recipientDeviceKeyId: "device-key-a",
            recipientOneTimePreKeyId: null,
            recipientSignedPreKeyId: "spk-device-key-a",
          },
          recipientDeviceKeyId: "device-key-a",
          sessionId: "session-device-key-a",
          userUuid: "peer-1",
        },
        {
          deviceUuid: "device-2b",
          handshake: {
            ephemeralPublicKeyBase64Url: "epk-device-key-b",
            mlKemCiphertextBase64Url: "ct-device-key-b",
            recipientDeviceKeyId: "device-key-b",
            recipientOneTimePreKeyId: "opk-b",
            recipientSignedPreKeyId: "spk-device-key-b",
          },
          recipientDeviceKeyId: "device-key-b",
          sessionId: "session-device-key-b",
          userUuid: " peer-2 ",
        },
      ],
      senderDeviceKeyBundle: null,
      senderDeviceUuid: "device-1",
      senderDevices: BASE_PARAMS.senderDevices,
      senderOtherEpochDevices: [],
      senderUserUuid: OWNER,
    });
    expect("replyTo" in request.plaintext).toBe(false);
  });

  it("allows an empty recipient plan and keeps the empty list", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    await host.sendText({ ...BASE_PARAMS, recipients: [] });

    expect(fake.establishCalls).toHaveLength(0);
    expect(fake.sendCalls[0]!.recipients).toEqual([]);
  });

  it("reuses a cached session with a null handshake on the second send", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    await host.sendText(BASE_PARAMS);
    expect(fake.establishCalls).toHaveLength(1);

    await host.sendText({ ...BASE_PARAMS, messageUuid: "message-2" });

    expect(fake.establishCalls).toHaveLength(1);
    expect(fake.sendCalls[1]!.recipients).toEqual([
      {
        deviceUuid: "peer-device-1",
        handshake: null,
        recipientDeviceKeyId: "peer-device-key-1",
        sessionId: "session-peer-device-key-1",
        userUuid: "peer-1",
      },
    ]);
    expect(fake.sendCalls[1]!.senderDeviceKeyBundle).toBeNull();
  });

  it("propagates a failed establish unchanged, caches nothing and retries it", async () => {
    const fake = new FakeV2Commands();
    const failure = new FscpV2BridgeError("rejected", "native refused the establish", {
      errorCode: 7,
    });
    fake.establishHandler = () => Promise.reject(failure);
    const host = createFscpV2Host(fake);

    await expect(host.sendText(BASE_PARAMS)).rejects.toBe(failure);
    expect(fake.sendCalls).toHaveLength(0);

    fake.establishHandler = (request) => Promise.resolve(defaultSession(request));
    await host.sendText(BASE_PARAMS);

    expect(fake.establishCalls).toHaveLength(2);
    expect(fake.sendCalls).toHaveLength(1);
    expect(fake.sendCalls[0]!.recipients[0]!.handshake).not.toBeNull();
  });

  it("keeps earlier successful sessions cached when a later recipient fails", async () => {
    const fake = new FakeV2Commands();
    const first = plan("peer-1", "device-a", "device-key-a");
    const second = plan("peer-2", "device-b", "device-key-b");
    const failure = new FscpV2BridgeError("timeout", "the second establish timed out");
    let failSecond = true;
    fake.establishHandler = (request) => {
      if (failSecond && request.recipientDeviceBundleJson === second.bundleJson) {
        return Promise.reject(failure);
      }
      return Promise.resolve(defaultSession(request));
    };
    const host = createFscpV2Host(fake);

    await expect(
      host.sendText({ ...BASE_PARAMS, recipients: [first, second] }),
    ).rejects.toBe(failure);
    expect(fake.establishCalls).toHaveLength(2);
    expect(fake.sendCalls).toHaveLength(0);

    failSecond = false;
    await host.sendText({ ...BASE_PARAMS, recipients: [first, second] });

    expect(fake.establishCalls).toHaveLength(3);
    expect(fake.establishCalls[2]!.recipientDeviceBundleJson).toBe(second.bundleJson);
    expect(fake.sendCalls).toHaveLength(1);
    expect(fake.sendCalls[0]!.recipients[0]).toMatchObject({
      handshake: null,
      sessionId: "session-device-key-a",
    });
    expect(fake.sendCalls[0]!.recipients[1]!.handshake).not.toBeNull();
  });

  it("dedupes by normalized pair first-wins, sorts canonically and normalizes the cache key", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const firstWins = plan("User-B", "Device-B", "Device-Key-B", "opk-b");
    const duplicate = plan(" user-b ", "device-b", "device-key-b");
    const other = plan("User-A", "Device-A", "Device-Key-A");
    await host.sendText({ ...BASE_PARAMS, recipients: [firstWins, duplicate, other] });

    expect(fake.establishCalls.map((call) => call.recipientDeviceBundleJson)).toEqual([
      other.bundleJson,
      firstWins.bundleJson,
    ]);
    expect(
      fake.sendCalls[0]!.recipients.map((recipient) => [
        recipient.userUuid,
        recipient.deviceUuid,
      ]),
    ).toEqual([
      ["User-A", "Device-A"],
      ["User-B", "Device-B"],
    ]);

    // A differently cased owner and device key still hit the same cache entries.
    await host.sendText({
      ...BASE_PARAMS,
      ownerUserUuid: " OWNER-1 ",
      recipients: [
        plan("user-a", "device-a", "device-key-a"),
        plan(" user-b", "device-b", "device-key-b"),
      ],
    });

    expect(fake.establishCalls).toHaveLength(2);
    expect(fake.sendCalls[1]!.recipients.map((recipient) => recipient.sessionId)).toEqual([
      "session-Device-Key-A",
      "session-Device-Key-B",
    ]);
    expect(fake.sendCalls[1]!.recipients.every((recipient) => recipient.handshake === null)).toBe(
      true,
    );
  });

  it("includes replyTo only when the caller supplies it", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    await host.sendText({
      ...BASE_PARAMS,
      replyTo: { authorDisplayName: "Ann", messageUuid: "quoted-1", preview: "earlier text" },
    });

    expect(fake.sendCalls[0]!.plaintext).toEqual({
      type: "blocks",
      version: 2,
      blocks: [{ kind: "text", body: "hello" }],
      clientCreatedAt: CREATED_AT,
      replyTo: { messageUuid: "quoted-1", authorDisplayName: "Ann", preview: "earlier text" },
      frankingKeyBase64Url: null,
    });

    await host.sendText(BASE_PARAMS);

    expect("replyTo" in fake.sendCalls[1]!.plaintext).toBe(false);
  });

  it("accepts an empty text body but rejects a non-string one", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    await host.sendText({ ...BASE_PARAMS, text: "" });
    expect(fake.sendCalls[0]!.plaintext.blocks).toEqual([{ kind: "text", body: "" }]);

    const fresh = new FakeV2Commands();
    await expect(
      createFscpV2Host(fresh).sendText({
        ...BASE_PARAMS,
        text: undefined as unknown as string,
      }),
    ).rejects.toBeInstanceOf(FscpV2HostError);
    expect(fresh.establishCalls).toHaveLength(0);
    expect(fresh.sendCalls).toHaveLength(0);
  });

  it("rejects blank ids and missing fields before any command call", async () => {
    const invalid: FscpV2HostSendTextParams[] = [
      { ...BASE_PARAMS, ownerUserUuid: "   " },
      { ...BASE_PARAMS, conversationUuid: "" },
      { ...BASE_PARAMS, keyEpochId: " " },
      { ...BASE_PARAMS, senderDeviceUuid: "" },
      { ...BASE_PARAMS, clientCreatedAt: "" },
      { ...BASE_PARAMS, messageUuid: " " },
      { ...BASE_PARAMS, messageKeyId: "" },
      { ...BASE_PARAMS, messageUuid: undefined as unknown as string },
      { ...BASE_PARAMS, recipients: [plan(" ", "device", "device-key")] },
      { ...BASE_PARAMS, recipients: [plan("user", "", "device-key")] },
      { ...BASE_PARAMS, recipients: [plan("user", "device", "")] },
      {
        ...BASE_PARAMS,
        recipients: [{ ...plan("user", "device", "device-key"), bundleJson: "" }],
      },
      {
        ...BASE_PARAMS,
        replyTo: { authorDisplayName: "Ann", messageUuid: " ", preview: "text" },
      },
      {
        ...BASE_PARAMS,
        replyTo: { authorDisplayName: "", messageUuid: "quoted-1", preview: "text" },
      },
    ];

    for (const params of invalid) {
      const fake = new FakeV2Commands();
      const host = createFscpV2Host(fake);

      const error = await host.sendText(params).catch((value: unknown) => value);

      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      expect(fake.establishCalls).toHaveLength(0);
      expect(fake.sendCalls).toHaveLength(0);
    }
  });

  it("parses opened and stored plaintext objects and forwards the request unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "opened",
        plaintextJson: JSON.stringify({ blocks: [], type: "blocks", version: 2 }),
        rejection: null,
        requestId: 3,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "opened",
      plaintext: { blocks: [], type: "blocks", version: 2 },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "stored",
        plaintextJson: "{\"key\":1}",
        rejection: null,
        requestId: 4,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "stored",
      plaintext: { key: 1 },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });

    expect(fake.receiveCalls).toEqual([RECEIVE_REQUEST, RECEIVE_REQUEST]);
  });

  it("maps dropped and rejected results", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "dropped",
        plaintextJson: null,
        rejection: null,
        requestId: 5,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "dropped",
      plaintext: null,
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "rejected",
        plaintextJson: null,
        rejection: "signature-invalid",
        requestId: 6,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "rejected",
      plaintext: null,
      rejection: "signature-invalid",
      senderIdentity: null,
      identityVerdict: null,
    });

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "rejected",
        plaintextJson: null,
        rejection: null,
        requestId: 7,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "rejected",
      plaintext: null,
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
  });

  it("forwards the verified sender identity and verdict from the kernel verdict", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);
    const senderIdentity = {
      ed25519PublicKeyBase64Url: "ed-public",
      keyEpochId: "epoch-1",
      mlDsa65PublicKeyBase64Url: "ml-dsa-public",
      userUuid: "sender-1",
    };

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: "firstContact",
        outcome: "opened",
        plaintextJson: "{\"key\":1}",
        rejection: null,
        requestId: 9,
        senderIdentity,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "opened",
      plaintext: { key: 1 },
      rejection: null,
      senderIdentity,
      identityVerdict: "firstContact",
    });

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "dropped",
        plaintextJson: null,
        rejection: null,
        requestId: 10,
        senderIdentity: null,
      });
    await expect(host.receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "dropped",
      plaintext: null,
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });
  });

  it("rejects a missing, malformed or non-object plaintext for opened/stored", async () => {
    const badPlaintexts: (string | null)[] = [null, "", "{", "[]", "null", "42", "\"text\""];

    for (const plaintextJson of badPlaintexts) {
      const fake = new FakeV2Commands();
      const host = createFscpV2Host(fake);
      fake.receiveHandler = () =>
        Promise.resolve({
          identityVerdict: null,
          outcome: "opened",
          plaintextJson,
          rejection: null,
          requestId: 8,
          senderIdentity: null,
        });

      await expect(host.receiveDm(RECEIVE_REQUEST)).rejects.toBeInstanceOf(FscpV2HostError);
    }
  });

  it("reads a preview through receiveDmPreview and maps an opened verdict", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);
    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: "firstContact",
        outcome: "opened",
        plaintextJson: JSON.stringify({ blocks: [], type: "blocks", version: 2 }),
        rejection: null,
        requestId: 6,
        senderIdentity: {
          ed25519PublicKeyBase64Url: "ed-public",
          keyEpochId: "epoch-1",
          mlDsa65PublicKeyBase64Url: "ml-dsa-public",
          userUuid: "sender-1",
        },
      });

    await expect(host.receiveDmPreview(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "opened",
      plaintext: { blocks: [], type: "blocks", version: 2 },
      rejection: null,
      senderIdentity: {
        ed25519PublicKeyBase64Url: "ed-public",
        keyEpochId: "epoch-1",
        mlDsa65PublicKeyBase64Url: "ml-dsa-public",
        userUuid: "sender-1",
      },
      identityVerdict: "firstContact",
    });
    expect(fake.receivePreviewCalls).toEqual([RECEIVE_REQUEST]);
    expect(fake.receiveCalls).toHaveLength(0);
  });

  it("maps stored and rejected preview verdicts exactly like receiveDm", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "stored",
        plaintextJson: JSON.stringify({ key: "stored" }),
        rejection: null,
        requestId: 7,
        senderIdentity: null,
      });
    await expect(host.receiveDmPreview(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "stored",
      plaintext: { key: "stored" },
      rejection: null,
      senderIdentity: null,
      identityVerdict: null,
    });

    fake.receiveHandler = () =>
      Promise.resolve({
        identityVerdict: null,
        outcome: "rejected",
        plaintextJson: null,
        rejection: "unknown-version",
        requestId: 8,
        senderIdentity: null,
      });
    await expect(host.receiveDmPreview(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "rejected",
      plaintext: null,
      rejection: "unknown-version",
      senderIdentity: null,
      identityVerdict: null,
    });

    expect(fake.receivePreviewCalls).toEqual([RECEIVE_REQUEST, RECEIVE_REQUEST]);
    expect(fake.receiveCalls).toHaveLength(0);
  });

  it("forgets one owner's sessions, all sessions when omitted, and ignores a blank owner", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);
    const ownerA = { ...BASE_PARAMS, ownerUserUuid: "owner-a" };
    const ownerB = { ...BASE_PARAMS, ownerUserUuid: "owner-b" };

    await host.sendText(ownerA);
    await host.sendText(ownerB);
    expect(fake.establishCalls).toHaveLength(2);

    await host.sendText(ownerA);
    await host.sendText(ownerB);
    expect(fake.establishCalls).toHaveLength(2);

    host.forgetSessions("owner-a");
    await host.sendText(ownerA);
    expect(fake.establishCalls).toHaveLength(3);
    await host.sendText(ownerB);
    expect(fake.establishCalls).toHaveLength(3);

    host.forgetSessions("   ");
    await host.sendText(ownerA);
    await host.sendText(ownerB);
    expect(fake.establishCalls).toHaveLength(3);

    host.forgetSessions("somebody-else");
    await host.sendText(ownerA);
    expect(fake.establishCalls).toHaveLength(3);

    host.forgetSessions();
    await host.sendText(ownerA);
    await host.sendText(ownerB);
    expect(fake.establishCalls).toHaveLength(5);
  });

  it("delegates ensureMaterial unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    await expect(host.ensureMaterial(MATERIAL_REQUEST)).resolves.toMatchObject({
      deviceUuid: "device-1",
      hasMaterial: true,
      requestId: 1,
    });
    expect(fake.ensureMaterialCalls).toEqual([MATERIAL_REQUEST]);
  });

  it("reads the device bundles and passes the owner through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const bundles = await host.deviceBundles(" owner-1 ");

    expect(bundles).toEqual({
      activeBundle: { deviceKeyId: "active-device-key" },
      pendingBundle: { deviceKeyId: "pending-device-key" },
      requestId: 1,
    });
    expect(fake.deviceBundlesCalls).toEqual([{ ownerUserUuid: " owner-1 " }]);
  });

  it("rejects a blank device-bundles owner before any command call", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    for (const ownerUserUuid of ["", "   ", "\t\n"]) {
      const error = await host.deviceBundles(ownerUserUuid).catch((value: unknown) => value);
      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
    }
    expect(fake.deviceBundlesCalls).toEqual([]);
  });

  it("passes safetyNumber through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const safety = await host.safetyNumber(SAFETY_REQUEST);

    expect(safety).toEqual({ requestId: 1, safetyNumber: "0123456789abcdef".repeat(8) });
    expect(fake.safetyNumberCalls).toEqual([SAFETY_REQUEST]);
  });

  it("passes sendRetry through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const retry = await host.sendRetry(RETRY_REQUEST);

    expect(retry).toEqual({
      action: "clearStored",
      code: null,
      messageUuid: "message-1",
      newMessageUuid: null,
      requestId: 1,
      wire: null,
    });
    expect(fake.sendRetryCalls).toEqual([RETRY_REQUEST]);
  });

  it("passes signDeviceApproval through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const approval = await host.signDeviceApproval(SIGN_APPROVAL_REQUEST);

    expect(approval).toEqual({
      requestId: 1,
      approvingDeviceUuid: "approver-device",
      approvalSignatureBase64Url: "ed25519-signature",
      approvalMlDsa65SignatureBase64Url: "ml-dsa-65-signature",
    });
    expect(fake.signDeviceApprovalCalls).toEqual([SIGN_APPROVAL_REQUEST]);
  });

  it("rejects a blank device-approval owner before any command call", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    for (const ownerUserUuid of ["", "   ", "\t\n"]) {
      const error = await host
        .signDeviceApproval({ ...SIGN_APPROVAL_REQUEST, ownerUserUuid })
        .catch((value: unknown) => value);
      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
    }
    expect(fake.signDeviceApprovalCalls).toEqual([]);
  });

  it("passes signDeviceProof through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const proof = await host.signDeviceProof({
      ownerUserUuid: OWNER,
      method: "POST",
      pathAndQuery: "/api/messaging/e2e/history-backup?deviceUuid=device-1",
    });

    expect(proof).toEqual({
      requestId: 1,
      deviceUuid: "device-1",
      timestampUnixSeconds: 1_800_000_000,
      nonceBase64Url: "AAECAwQFBgcICQoLDA0ODw",
      ed25519SignatureBase64Url: "ed25519-signature",
      mlDsa65SignatureBase64Url: "ml-dsa-65-signature",
    });
    expect(fake.signDeviceProofCalls).toHaveLength(1);
  });

  it("rejects a blank device-proof owner, method or path before any command call", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    for (const invalid of [
      { ownerUserUuid: "", method: "POST", pathAndQuery: "/api/x" },
      { ownerUserUuid: "   ", method: "POST", pathAndQuery: "/api/x" },
      { ownerUserUuid: OWNER, method: "", pathAndQuery: "/api/x" },
      { ownerUserUuid: OWNER, method: "POST", pathAndQuery: "" },
    ]) {
      const error = await host.signDeviceProof(invalid).catch((value: unknown) => value);
      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
    }
    expect(fake.signDeviceProofCalls).toEqual([]);
  });

  it("passes applyD2dEnvelope through unchanged with all six fields", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    const applied = await host.applyD2dEnvelope(APPLY_D2D_REQUEST);

    expect(applied).toEqual({
      requestId: 1,
      recoveryRequestId: "recovery-request-1",
      epochsApplied: 3,
    });
    expect(fake.applyD2dEnvelopeCalls).toEqual([APPLY_D2D_REQUEST]);
    expect(fake.applyD2dEnvelopeCalls[0]).toBe(APPLY_D2D_REQUEST);
    expect(Object.keys(fake.applyD2dEnvelopeCalls[0] ?? {})).toHaveLength(6);
  });

  it("rejects a blank d2d-envelope owner before any command call", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    for (const ownerUserUuid of ["", "   ", "\t\n"]) {
      const error = await host
        .applyD2dEnvelope({ ...APPLY_D2D_REQUEST, ownerUserUuid })
        .catch((value: unknown) => value);
      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
    }
    expect(fake.applyD2dEnvelopeCalls).toEqual([]);
  });

  it("passes key-backup restore and passphrase rotation through unchanged", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);
    const restore = {
      ownerUserUuid: OWNER,
      password: "account-password",
      primaryKeyEpochId: "epoch-1",
    };
    const rotate = {
      ownerUserUuid: OWNER,
      oldPassword: "old-password",
      newPassword: "new-password",
      updatedAt: "2026-12-17T10:00:00.000Z",
    };

    await expect(host.restoreKeyBackup(restore)).resolves.toEqual({
      requestId: 1,
      ownerUserUuid: OWNER,
      status: "restored",
      epochsApplied: 1,
      backupRevision: null,
      code: null,
    });
    expect(fake.restoreKeyBackupCalls).toEqual([restore]);

    await expect(host.rotateKeyBackupPassphrase(rotate)).resolves.toEqual({
      requestId: 1,
      ownerUserUuid: OWNER,
      status: "rotated",
      epochsApplied: null,
      backupRevision: 1,
      code: null,
    });
    expect(fake.rotateKeyBackupPassphraseCalls).toEqual([rotate]);
  });

  it("rejects a blank key-backup owner before any command call", async () => {
    const fake = new FakeV2Commands();
    const host = createFscpV2Host(fake);

    for (const ownerUserUuid of ["", "   ", "\t\n"]) {
      const restoreError = await host
        .restoreKeyBackup({ ownerUserUuid, password: "pw", primaryKeyEpochId: "epoch-1" })
        .catch((value: unknown) => value);
      expect(restoreError).toBeInstanceOf(FscpV2HostError);
      expect(restoreError).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      const rotateError = await host
        .rotateKeyBackupPassphrase({
          ownerUserUuid,
          oldPassword: "old",
          newPassword: "new",
          updatedAt: "2026-12-17T10:00:00.000Z",
        })
        .catch((value: unknown) => value);
      expect(rotateError).toBeInstanceOf(FscpV2HostError);
      expect(rotateError).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
    }
    expect(fake.restoreKeyBackupCalls).toEqual([]);
    expect(fake.rotateKeyBackupPassphraseCalls).toEqual([]);
  });
});
