import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@flora/client-core/api";
import type {
  FscpMediaStreamEncryptionV2,
  FscpMediaStreamSealedV2,
  FscpMessageBlock,
  FscpMessagePlaintext,
} from "@flora/client-core/fscp";
import type { FscpV2SendRetryAction } from "@flora/client-core/fscp/v2";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import { VOICE_MAX_UPLOAD_BYTES } from "@/app/(dashboard)/messages/voice_capture";
import { MAX_MESSAGE_IMAGE_BYTES } from "../message_images";
import type { MsgSentMessageDto } from "../messaging_api";
import type { E2eV2Fetch, UserDevicesV2 } from "../messaging_e2e_v2_api";
import type {
  UploadMessageMediaV2Params,
  UploadedMessageMediaV2,
} from "../messaging_media_v2_api";
import { forgetV2SendSessions } from "./v2_send";
import { setFscpV2FacadeHarnessForTests } from "./v2_facade";
import type { SendV2DmFlowDeps } from "./v2_send_flow";
import {
  sendMediaDmV2,
  type SendMediaDmDeps,
  type SendMediaDmParams,
  type V2MediaSource,
} from "./v2_media_message";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OWNER_DEVICE = "33333333-3333-4333-8333-333333333333";
const OWNER_DEVICE_KEY = "44444444-4444-4444-8444-444444444444";
const OWNER_EPOCH = "00000000-0000-4000-8000-000000000001";
const PEER = "22222222-2222-4222-8222-222222222222";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";
const PEER_DEVICE_KEY = "77777777-7777-4777-8777-777777777777";
const PEER_EPOCH = "00000000-0000-4000-8000-000000000002";
const CONVERSATION = "88888888-8888-4888-8888-888888888888";
const MESSAGE = "99999999-9999-4999-8999-999999999999";
const MESSAGE_KEY = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const CREATED_AT = "2026-01-02T03:04:05.000Z";
const WIRE = "fscp2:test-wire";
const UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

/** §11 video cap of the encrypted stream (`MAX_MESSAGE_VIDEO_BYTES`, 36 MiB). */
const VIDEO_STREAM_CAP_BYTES = 36 * 1024 * 1024;

const ENVELOPE_BUNDLE = {
  userUuid: OWNER,
  deviceUuid: OWNER_DEVICE,
  deviceKeyId: OWNER_DEVICE_KEY,
  keyEpochId: OWNER_EPOCH,
  oneTimePreKeys: [],
};

const OWN_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: OWNER_EPOCH,
  devices: [{ deviceUuid: OWNER_DEVICE, deviceKeyId: OWNER_DEVICE_KEY }],
};
const PEER_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: PEER_EPOCH,
  devices: [{ deviceUuid: PEER_DEVICE, deviceKeyId: PEER_DEVICE_KEY }],
};

const SENT: MsgSentMessageDto = {
  messageUuid: MESSAGE,
  createdAt: CREATED_AT,
  encryptedForMe: "fscp2:for-me",
};

// ── fake v2 kernel behind the facade harness ────────────────────────────────

/** One `retry_pending_send` call as the flow reported it. */
type KernelCall = Readonly<{
  messageUuid: string;
  outcome: string;
  regeneratedMessageUuid: string;
}>;

type Log = {
  kernel: KernelCall[];
  sends: string[];
};

type FakeKernelOptions = Readonly<{
  /** Wire `send_dm` returns; the composition's persisted wire. */
  sendDm?: () => string;
}>;

function freshLog(): Log {
  return { kernel: [], sends: [] };
}

const CLEAR_STORED = (call: KernelCall): FscpV2SendRetryAction => ({
  action: "clearStored",
  messageUuid: call.messageUuid,
  newMessageUuid: null,
  wire: null,
  code: null,
});

/** A fake `FscpV2Handle` class with the static `open` the durable facade drives. */
function makeKernelClass(log: Log, options: FakeKernelOptions): FscpWasmGlue["FscpV2Handle"] {
  class FakeV2Handle implements FscpWasmV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(_profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {}

    ensure_material(): string {
      throw new Error("ensure_material must not be called by the media send");
    }

    device_bundle(): string {
      return JSON.stringify(ENVELOPE_BUNDLE);
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle must not be called by the media send");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle must not be called by the media send");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope must not be called by the media send");
    }

    async establish_outbound(
      bundleJson: string,
      oneTimePreKeyId?: string | null,
    ): Promise<string> {
      const bundle: unknown = JSON.parse(bundleJson);
      const deviceKeyId =
        typeof bundle === "object" && bundle !== null
          ? (bundle as Record<string, unknown>).deviceKeyId
          : undefined;
      return JSON.stringify({
        sessionId: `session:${String(deviceKeyId)}`,
        handshake: {
          recipientDeviceKeyId: deviceKeyId,
          recipientSignedPreKeyId: "signed-pre-key",
          recipientOneTimePreKeyId: oneTimePreKeyId ?? null,
          ephemeralPublicKeyBase64Url: "ephemeral",
          mlKemCiphertextBase64Url: "kem",
        },
      });
    }

    async establish_inbound(): Promise<string> {
      throw new Error("establish_inbound must not be called by the media send");
    }

    async send_dm(requestJson: string): Promise<string> {
      log.sends.push(requestJson);
      return options.sendDm?.() ?? WIRE;
    }

    async receive_dm(): Promise<string> {
      throw new Error("receive_dm must not be called by the media send");
    }

    async receive_dm_checked(_requestJson: string): Promise<string> {
      return this.receive_dm();
    }

    async receive_dm_preview(_requestJson: string): Promise<string> {
      return this.receive_dm();
    }

    async retry_pending_send(
      messageUuid: string,
      outcome: string,
      regeneratedMessageUuid: string,
    ): Promise<string> {
      const call: KernelCall = { messageUuid, outcome, regeneratedMessageUuid };
      log.kernel.push(call);
      return JSON.stringify(CLEAR_STORED(call));
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch must not be called by the media send");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard must not be called by the media send");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup must not be called by the media send");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase must not be called by the media send");
    }

    async own_plaintext(): Promise<string | null> {
      throw new Error("own_plaintext must not be called by the media send");
    }

    async own_plaintext_for_wire(): Promise<string | null> {
      throw new Error("own_plaintext_for_wire must not be called by the media send");
    }

    approve_device(): string {
      throw new Error("approve_device must not be called by the media send");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof must not be called by the media send");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target must not be called by the media send");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery must not be called by the media send");
    }

    free(): void {}
  }
  return FakeV2Handle;
}

/** Fail a call into a v1 glue entry; the v2 wrapper never touches these. */
function unused(): never {
  throw new Error("a v1 glue entry was called from a v2 media test");
}

/** Minimal `FscpWasmGlue` exposing only the v2 handle class the facade reads. */
function makeGlue(handle: FscpWasmGlue["FscpV2Handle"]): FscpWasmGlue {
  return {
    default: unused,
    fscp_abi_version: unused,
    fscp_import_session_state: unused,
    fscp_open_dm_envelope: unused,
    fscp_safety_number: unused,
    fscp_safety_number_v2: unused,
    fscp_replay_gate_new: unused,
    fscp_profile_load: unused,
    fscp_profile_persist: unused,
    fscp_profile_clear: unused,
    fscp_profile_clear_all: unused,
    fscp_v2_store_clear: unused,
    fscp_create_key_backup: unused,
    fscp_restore_key_backup: unused,
    fscp_bootstrap_key_backup_plaintext: unused,
    fscp_create_recovery_backup: unused,
    fscp_restore_recovery_backup: unused,
    fscp_recovery_phrase_generate: unused,
    fscp_recovery_phrase_normalize: unused,
    fscp_recovery_phrase_validate: unused,
    fscp_build_dm_envelope: unused,
    fscp_open_dm_envelope_unpinned: unused,
    fscp_build_group_envelope: unused,
    fscp_open_group_envelope: unused,
    fscp_is_group_wire: unused,
    fscp_build_organizer_envelope: unused,
    fscp_open_organizer_envelope: unused,
    fscp_is_organizer_wire: unused,
    fscp_plaintext_preview: unused,
    fscp_dm_conversation_uuid: unused,
    fscp_is_dm_wire: unused,
    fscp_transport_set: unused,
    fscp_resolve_material: unused,
    fscp_sync_on_login: unused,
    fscp_ensure_key_backup: unused,
    fscp_check_epoch: unused,
    fscp_review_franking_disclosure: unused,
    FscpSessionState: {},
    FscpReplayGate: {},
    FscpV2Handle: handle,
  };
}

/** Install a fresh harness and an empty session cache for one test. */
function install(log: Log, options: FakeKernelOptions = {}): void {
  forgetV2SendSessions();
  setFscpV2FacadeHarnessForTests({
    loadGlue: async () => makeGlue(makeKernelClass(log, options)),
  });
}

// ── fake HTTP seam (device lists and the pre-key lease) ─────────────────────

const USER_DEVICES_RE = /^\/api\/messaging\/e2e\/users\/([^/]+)\/devices$/;
const PRE_KEY_RE = /^\/api\/messaging\/e2e\/epochs\/([^/]+)\/devices\/([^/]+)\/pre-key$/;

function pathGroup(pattern: RegExp, path: string, index: number): string {
  const match = pattern.exec(path);
  const value = match?.[index];
  if (value === undefined) throw new Error(`test API: unexpected path ${path}`);
  return decodeURIComponent(value);
}

function makeApi(): E2eV2Fetch {
  const primaryEpochs = new Map<string, string | null>();
  return async (urlOrPath, init) => {
    if (USER_DEVICES_RE.test(urlOrPath)) {
      const userUuid = pathGroup(USER_DEVICES_RE, urlOrPath, 1);
      const answer = userUuid === OWNER ? OWN_DEVICES : PEER_DEVICES;
      primaryEpochs.set(userUuid, answer.primaryKeyEpochId);
      return Response.json(answer, { status: 200 });
    }

    const preKeyPath = PRE_KEY_RE.exec(urlOrPath);
    if (preKeyPath === null) throw new Error(`test API: unexpected path ${urlOrPath}`);
    const body = JSON.parse(String(init?.body ?? "")) as Record<string, unknown>;
    const recipientUserUuid = String(body.recipientUserUuid);
    return Response.json(
      {
        deviceKeyBundle: {
          userUuid: recipientUserUuid,
          deviceUuid: body.recipientDeviceUuid,
          deviceKeyId: body.recipientDeviceKeyId,
          keyEpochId: primaryEpochs.get(recipientUserUuid) ?? PEER_EPOCH,
        },
        lease: {
          leaseId: `lease-${String(body.recipientDeviceUuid)}`,
          reservedByDeviceUuid: pathGroup(PRE_KEY_RE, urlOrPath, 2),
          expiresAt: "2999-01-01T00:00:00.000Z",
          preKeyId: `otpk-${String(body.recipientDeviceUuid)}`,
        },
      },
      { status: 200 },
    );
  };
}

/** The real v2 flow with a fake transport, backed by the fake kernel. */
function flowDeps(log: Log, sendWire: SendV2DmFlowDeps["sendWire"]): SendV2DmFlowDeps {
  install(log);
  return {
    fetchImpl: makeApi(),
    sendWire,
    sleep: async () => {},
  };
}

// ── fake seal and upload seams ──────────────────────────────────────────────

function encryptionForSize(size: number): FscpMediaStreamEncryptionV2 {
  return {
    version: 2,
    algorithm: "xchacha20-poly1305-stream",
    keyBase64Url: "media-key",
    headerBase64Url: "media-header",
    chunkSize: 65536,
    size,
  };
}

/** A seal that mirrors the codec shape (`stream` of the plaintext bytes) and records its input. */
function passthroughSeal(
  calls: Uint8Array[],
): (plain: Uint8Array) => Promise<FscpMediaStreamSealedV2> {
  return async (plain) => {
    calls.push(plain);
    return { stream: plain, encryption: encryptionForSize(plain.length) };
  };
}

/** A seal that always answers a stream of `streamLength` bytes; used for the cap checks. */
function fixedSizeSeal(
  streamLength: number,
  plaintextSize = 1,
): (plain: Uint8Array) => Promise<FscpMediaStreamSealedV2> {
  return async () => ({
    stream: new Uint8Array(streamLength),
    encryption: encryptionForSize(plaintextSize),
  });
}

type UploadRecord = Readonly<{ params: UploadMessageMediaV2Params; bytes: Uint8Array }>;

/** An upload that records every call and numbers the assets in call order. */
function recordingUpload(
  records: UploadRecord[],
): (params: UploadMessageMediaV2Params) => Promise<UploadedMessageMediaV2> {
  return async (params) => {
    records.push({ params, bytes: new Uint8Array(await params.file.arrayBuffer()) });
    return {
      mediaAssetUuid: `asset-${records.length}`,
      kind: params.kind,
      size: params.file.size,
      streamLength: params.file.size,
    };
  };
}

// ── fixtures ────────────────────────────────────────────────────────────────

function bytesOf(values: readonly number[]): Uint8Array<ArrayBuffer> {
  return new Uint8Array(values);
}

function blobOf(values: readonly number[], contentType: string): Blob {
  return new Blob([bytesOf(values)], { type: contentType });
}

function mediaParams(
  sources: readonly V2MediaSource[],
  overrides: Partial<SendMediaDmParams> = {},
): SendMediaDmParams {
  return {
    ownerUserUuid: OWNER,
    conversationUuid: CONVERSATION,
    recipientUserUuid: PEER,
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    createdAt: CREATED_AT,
    sources,
    ...overrides,
  };
}

function sourceOfKind(kind: V2MediaSource["kind"]): V2MediaSource {
  switch (kind) {
    case "image":
      return { kind, blob: blobOf([1], "image/png"), contentType: "image/png" };
    case "voice":
      return {
        kind,
        blob: blobOf([1], "audio/mp4"),
        contentType: "audio/mp4",
        durationMs: 1000,
        waveform: [1],
      };
    case "video":
      return {
        kind,
        blob: blobOf([1], "video/webm"),
        contentType: "video/webm",
        durationMs: 1000,
        width: 2,
        height: 2,
      };
  }
}

/** The §6.2 strict wire form of one chat block (display metadata never reaches the wire). */
function wireBlock(block: FscpMessageBlock): unknown {
  if (block.kind === "text") return { kind: "text", body: block.body };
  if (block.kind === "image" || block.kind === "voice" || block.kind === "video") {
    return { kind: block.kind, assetUuid: block.assetUuid, encryption: block.encryption };
  }
  return block;
}

function lastSendRequest(log: Log): Record<string, unknown> {
  const raw = log.sends.at(-1);
  assert.ok(raw !== undefined, "expected one send_dm request");
  return JSON.parse(raw) as Record<string, unknown>;
}

/** The wire must carry plaintext blocks only; attachment arrays are a v1 shape. */
function assertNoAttachmentFields(request: Record<string, unknown>): void {
  for (const key of Object.keys(request)) {
    assert.equal(
      /attachment|images?$|voice$|video$|media$/i.test(key),
      false,
      `the v2 send request must not carry ${key}`,
    );
  }
}

// ── composition ─────────────────────────────────────────────────────────────

test("builds per-kind §11 blocks in source order and uploads every stream", async () => {
  const log = freshLog();
  const seals: Uint8Array[] = [];
  const uploads: UploadRecord[] = [];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: passthroughSeal(seals),
    upload: recordingUpload(uploads),
  };
  const sources: V2MediaSource[] = [
    { kind: "image", blob: blobOf([1, 2, 3], "image/png"), contentType: "image/png" },
    {
      kind: "voice",
      blob: blobOf([4, 5], "audio/mp4"),
      contentType: "audio/mp4",
      durationMs: 1500,
      waveform: [10, 20, 30],
    },
    {
      kind: "video",
      blob: blobOf([6, 7, 8, 9], "video/webm"),
      contentType: "video/webm",
      durationMs: 4000,
      width: 640,
      height: 360,
    },
  ];

  const result = await sendMediaDmV2(mediaParams(sources), deps);

  assert.ok(result.kind === "sent");
  assert.deepEqual(result.sent, SENT);
  assert.deepEqual(result.assetUuids, ["asset-1", "asset-2", "asset-3"]);

  const expectedPayload: FscpMessagePlaintext = {
    type: "blocks",
    version: 1,
    clientCreatedAt: CREATED_AT,
    blocks: [
      {
        kind: "image",
        assetUuid: "asset-1",
        contentType: "image/png",
        encryption: encryptionForSize(3),
      },
      {
        kind: "voice",
        assetUuid: "asset-2",
        contentType: "audio/mp4",
        durationMs: 1500,
        waveform: [10, 20, 30],
        encryption: encryptionForSize(2),
      },
      {
        kind: "video",
        assetUuid: "asset-3",
        contentType: "video/webm",
        durationMs: 4000,
        width: 640,
        height: 360,
        encryption: encryptionForSize(4),
      },
    ],
  };
  assert.deepEqual(result.payload, expectedPayload);

  assert.deepEqual(uploads.map((record) => record.params.kind), ["image", "voice", "video"]);
  for (const record of uploads) {
    assert.equal(record.params.toUserUuid, PEER);
    assert.equal(record.params.file.type, record.params.contentType);
  }
  assert.equal("durationMs" in uploads[0]!.params, false);
  assert.equal(uploads[1]!.params.durationMs, 1500);
  assert.equal(uploads[2]!.params.durationMs, 4000);
  assert.deepEqual(uploads[0]!.bytes, bytesOf([1, 2, 3]));
  assert.deepEqual(uploads[1]!.bytes, bytesOf([4, 5]));
  assert.deepEqual(uploads[2]!.bytes, bytesOf([6, 7, 8, 9]));

  const request = lastSendRequest(log);
  assert.deepEqual(request.plaintext, {
    type: "blocks",
    version: 2,
    clientCreatedAt: CREATED_AT,
    blocks: expectedPayload.blocks.map(wireBlock),
    frankingKeyBase64Url: null,
  });
  assertNoAttachmentFields(request);
});

test("seals each blob's bytes exactly once", async () => {
  const log = freshLog();
  const seals: Uint8Array[] = [];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: passthroughSeal(seals),
    upload: recordingUpload([]),
  };
  const sources: V2MediaSource[] = [
    { kind: "image", blob: blobOf([9, 8, 7], "image/webp"), contentType: "image/webp" },
    {
      kind: "video",
      blob: blobOf([5, 4, 3], "video/mp4"),
      contentType: "video/mp4",
      durationMs: 2500,
      width: 1280,
      height: 720,
    },
  ];

  await sendMediaDmV2(mediaParams(sources), deps);

  assert.equal(seals.length, 2);
  assert.deepEqual(seals[0], bytesOf([9, 8, 7]));
  assert.deepEqual(seals[1], bytesOf([5, 4, 3]));
});

test("refuses an empty media file before any upload", async () => {
  const log = freshLog();
  const uploads: UploadRecord[] = [];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: fixedSizeSeal(41, 0),
    upload: recordingUpload(uploads),
  };
  const empty: V2MediaSource = { kind: "image", blob: blobOf([], "image/png"), contentType: "image/png" };

  await assert.rejects(() => sendMediaDmV2(mediaParams([empty]), deps), /Пустой медиафайл\./);

  assert.equal(uploads.length, 0);
  assert.equal(log.sends.length, 0);
  assert.equal(log.kernel.length, 0);
});

test("enforces the per-kind cap on the encrypted stream length", async () => {
  const cases: ReadonlyArray<{ kind: V2MediaSource["kind"]; cap: number }> = [
    { kind: "image", cap: MAX_MESSAGE_IMAGE_BYTES },
    { kind: "voice", cap: VOICE_MAX_UPLOAD_BYTES },
    { kind: "video", cap: VIDEO_STREAM_CAP_BYTES },
  ];

  for (const { kind, cap } of cases) {
    const log = freshLog();
    const uploads: UploadRecord[] = [];
    const deps: SendMediaDmDeps = {
      flowDeps: flowDeps(log, async () => SENT),
      seal: fixedSizeSeal(cap + 1),
      upload: recordingUpload(uploads),
    };

    await assert.rejects(
      () => sendMediaDmV2(mediaParams([sourceOfKind(kind)]), deps),
      (error: unknown) => error instanceof Error && error.message.includes(String(cap)),
      `${kind}: an over-cap stream must be refused`,
    );

    assert.equal(uploads.length, 0, `${kind}: an over-cap stream must not be uploaded`);
    assert.equal(log.sends.length, 0, `${kind}: the flow must not run`);
  }
});

// ── v1 fallback ─────────────────────────────────────────────────────────────

test("falls back to v1 when the media route is absent (404) or not allowed (405)", async () => {
  for (const status of [404, 405]) {
    const log = freshLog();
    const deps: SendMediaDmDeps = {
      flowDeps: flowDeps(log, async () => SENT),
      seal: passthroughSeal([]),
      upload: async () => {
        throw new ApiRequestError(status, "media route is missing", "not_found");
      },
    };

    const result = await sendMediaDmV2(mediaParams([sourceOfKind("image")]), deps);

    assert.deepEqual(result, { kind: "v1Fallback" }, `status ${status}`);
    assert.equal(log.sends.length, 0, `status ${status}: the flow must not run`);
  }
});

test("falls back to v1 when the server rejects the FCS-2 suite", async () => {
  const log = freshLog();
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => {
      throw new ApiRequestError(400, "unsupported suite", UNSUPPORTED_SUITE);
    }),
    seal: passthroughSeal([]),
    upload: recordingUpload([]),
  };

  const result = await sendMediaDmV2(mediaParams([sourceOfKind("image")]), deps);

  assert.deepEqual(result, { kind: "v1Fallback" });
  assert.equal(log.sends.length, 1);
});

// ── outcome mapping ─────────────────────────────────────────────────────────

test("maps a sent flow result with the payload and ordered asset uuids", async () => {
  const log = freshLog();
  const sources: V2MediaSource[] = [sourceOfKind("image"), sourceOfKind("video")];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: passthroughSeal([]),
    upload: recordingUpload([]),
  };

  const result = await sendMediaDmV2(mediaParams(sources), deps);

  assert.ok(result.kind === "sent");
  assert.deepEqual(result.sent, SENT);
  assert.deepEqual(result.assetUuids, ["asset-1", "asset-2"]);
  assert.deepEqual(result.payload.blocks.map((block) => block.kind), ["image", "video"]);
});

test("maps a pending flow result with the stored wire and the payload", async () => {
  const log = freshLog();
  const sources: V2MediaSource[] = [sourceOfKind("image"), sourceOfKind("voice")];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => {
      throw new TypeError("network down");
    }),
    seal: passthroughSeal([]),
    upload: recordingUpload([]),
  };

  const result = await sendMediaDmV2(mediaParams(sources), deps);

  assert.ok(result.kind === "pending");
  assert.equal(result.messageUuid, MESSAGE);
  assert.equal(result.wire, WIRE);
  assert.equal(result.createdAt, CREATED_AT);
  assert.deepEqual(result.assetUuids, ["asset-1", "asset-2"]);
  assert.deepEqual(result.payload.blocks.map((block) => block.kind), ["image", "voice"]);
});

test("maps a rejected flow result with the server code and the payload", async () => {
  const log = freshLog();
  const sendError = new ApiRequestError(
    403,
    "Нельзя отправить фото себе.",
    "messaging.assets.forbidden",
  );
  const sources: V2MediaSource[] = [sourceOfKind("image"), sourceOfKind("image")];
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => {
      throw sendError;
    }),
    seal: passthroughSeal([]),
    upload: recordingUpload([]),
  };

  const result = await sendMediaDmV2(mediaParams(sources), deps);

  assert.ok(result.kind === "rejected");
  assert.equal(result.code, "messaging.assets.forbidden");
  assert.equal(result.status, 403);
  assert.equal(result.message, "Нельзя отправить фото себе.");
  assert.deepEqual(result.assetUuids, ["asset-1", "asset-2"]);
  assert.equal(result.payload.blocks.length, 2);
});

test("applies wrapPayload exactly once, right before the send", async () => {
  const log = freshLog();
  const replyTo = {
    messageUuid: "reply-message-uuid",
    authorDisplayName: "Egor",
    preview: "previous message",
  };
  let calls = 0;
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: passthroughSeal([]),
    upload: recordingUpload([]),
  };

  const result = await sendMediaDmV2(
    mediaParams([sourceOfKind("image")], {
      wrapPayload: (payload) => {
        calls += 1;
        return { ...payload, replyTo };
      },
    }),
    deps,
  );

  assert.ok(result.kind === "sent");
  assert.equal(calls, 1);
  assert.deepEqual(result.payload.replyTo, replyTo);
  assert.deepEqual(lastSendRequest(log).plaintext, {
    type: "blocks",
    version: 2,
    clientCreatedAt: CREATED_AT,
    blocks: result.payload.blocks.map(wireBlock),
    frankingKeyBase64Url: null,
    replyTo,
  });
});

test("rethrows any other upload error unchanged and never runs the flow", async () => {
  const log = freshLog();
  const uploadError = new ApiRequestError(500, "storage is down", "internal");
  const deps: SendMediaDmDeps = {
    flowDeps: flowDeps(log, async () => SENT),
    seal: passthroughSeal([]),
    upload: async () => {
      throw uploadError;
    },
  };

  await assert.rejects(
    () => sendMediaDmV2(mediaParams([sourceOfKind("image")]), deps),
    (error: unknown) => error === uploadError,
  );

  assert.equal(log.sends.length, 0);
});
