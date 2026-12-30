import { describe, expect, it, vi, type Mock } from "vitest";

import type {
  FscpV2DeviceBundlesDto,
  FscpV2SafetyNumberDto,
  FscpV2SafetyNumberRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import type { V2SafetyIdentity } from "./v2_safety_number";
import { createV2SafetyService } from "./v2_safety_service";
import type { V2SafetyStateStorage, V2SafetyStoredState } from "./v2_safety_state";

const OWNER = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d";
const CONVERSATION = "f0e1d2c3-b4a5-4968-8778-695a4b3c2d1e";
const PEER = "22222222-2222-4222-8222-222222222222";
const OWN_EPOCH = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const PEER_EPOCH = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const ROTATED_PEER_EPOCH = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

/** `SHA-512` rendered as 128 lowercase hex characters. */
const SAFETY_NUMBER = "0123456789abcdef".repeat(8);
const NOW = "2026-12-11T09:30:00.000Z";
const SEEDED_AT = "2026-12-10T08:00:00.000Z";
const STORAGE_KEY = `fscp.v2.safety.v1.${OWNER}.${CONVERSATION}`;
const WIRE_PREFIX = "fscp2:";

/** Deterministic bytes for a valid Ed25519 or ML-DSA-65 public key body. */
function byteSequence(length: number, seed: number): Uint8Array {
  const bytes = new Uint8Array(length);
  for (let index = 0; index < length; index += 1) {
    bytes[index] = (seed + index * 17) % 256;
  }
  return bytes;
}

/** Strict unpadded base64url, the encoding the portable identity readers accept. */
function base64UrlOf(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

const OWN_ED25519_KEY = base64UrlOf(byteSequence(32, 1));
const OWN_ML_DSA_KEY = base64UrlOf(byteSequence(1952, 2));
const PEER_ED25519_KEY = base64UrlOf(byteSequence(32, 3));
const PEER_ML_DSA_KEY = base64UrlOf(byteSequence(1952, 4));
const ROTATED_PEER_ED25519_KEY = base64UrlOf(byteSequence(32, 5));
const ROTATED_PEER_ML_DSA_KEY = base64UrlOf(byteSequence(1952, 6));

const OWN_IDENTITY: V2SafetyIdentity = {
  userUuid: OWNER,
  keyEpochId: OWN_EPOCH,
  ed25519PublicKeyBase64Url: OWN_ED25519_KEY,
  mlDsa65PublicKeyBase64Url: OWN_ML_DSA_KEY,
};

const PEER_IDENTITY: V2SafetyIdentity = {
  userUuid: PEER,
  keyEpochId: PEER_EPOCH,
  ed25519PublicKeyBase64Url: PEER_ED25519_KEY,
  mlDsa65PublicKeyBase64Url: PEER_ML_DSA_KEY,
};

const ROTATED_PEER_IDENTITY: V2SafetyIdentity = {
  userUuid: PEER,
  keyEpochId: ROTATED_PEER_EPOCH,
  ed25519PublicKeyBase64Url: ROTATED_PEER_ED25519_KEY,
  mlDsa65PublicKeyBase64Url: ROTATED_PEER_ML_DSA_KEY,
};

function ownBundle(
  accountIdentity: Record<string, unknown> = {
    ed25519PublicKeyBase64Url: OWN_ED25519_KEY,
    mlDsa65PublicKeyBase64Url: OWN_ML_DSA_KEY,
  },
): Record<string, unknown> {
  return { userUuid: OWNER, keyEpochId: OWN_EPOCH, accountIdentity };
}

function peerBundle(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    userUuid: PEER,
    keyEpochId: PEER_EPOCH,
    accountIdentity: {
      ed25519PublicKeyBase64Url: PEER_ED25519_KEY,
      mlDsa65PublicKeyBase64Url: PEER_ML_DSA_KEY,
    },
    ...overrides,
  };
}

function peerWire(overrides: Record<string, unknown> = {}): string {
  const envelope: Record<string, unknown> = {
    senderUserUuid: PEER,
    senderDeviceKeyBundle: peerBundle(),
    ...overrides,
  };
  const json = JSON.stringify(envelope);
  const bytes = Uint8Array.from(json, (char) => char.charCodeAt(0));
  return `${WIRE_PREFIX}${base64UrlOf(bytes)}`;
}

type StorageCall =
  | Readonly<{ op: "read"; key: string }>
  | Readonly<{ op: "write"; key: string; value: string }>;

type FakeStorage = Readonly<{
  storage: V2SafetyStateStorage;
  entries: Map<string, string>;
  calls: StorageCall[];
}>;

/** In-memory storage that records keys and values; a chosen write can reject after recording. */
function fakeStorage(
  initial: readonly (readonly [string, string])[] = [],
  writeFailure?: Error,
): FakeStorage {
  const entries = new Map<string, string>(initial);
  const calls: StorageCall[] = [];
  const storage: V2SafetyStateStorage = {
    read: async (key) => {
      calls.push({ op: "read", key });
      return entries.get(key) ?? null;
    },
    write: async (key, value) => {
      calls.push({ op: "write", key, value });
      if (writeFailure !== undefined) {
        throw writeFailure;
      }
      entries.set(key, value);
    },
    remove: async (key) => {
      entries.delete(key);
    },
  };
  return { storage, entries, calls };
}

type DeviceBundlesMock = Mock<(ownerUserUuid: string) => Promise<FscpV2DeviceBundlesDto>>;
type SafetyNumberMock = Mock<(request: FscpV2SafetyNumberRequest) => Promise<FscpV2SafetyNumberDto>>;

type FakeHost = Readonly<{
  host: Pick<FscpV2Host, "deviceBundles" | "safetyNumber">;
  deviceBundles: DeviceBundlesMock;
  safetyNumber: SafetyNumberMock;
}>;

type FakeHostOptions = Readonly<{
  activeBundle?: Record<string, unknown>;
  safetyNumber?: string;
  deviceBundlesFailure?: Error;
  safetyNumberFailure?: Error;
}>;

/** A host that answers with the given bundle and number, or fails at the chosen seam. */
function fakeHost(options: FakeHostOptions = {}): FakeHost {
  const deviceBundles: DeviceBundlesMock = vi.fn(
    async (ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto> => {
      if (options.deviceBundlesFailure !== undefined) {
        throw options.deviceBundlesFailure;
      }
      return {
        requestId: 1,
        pendingBundle: {},
        activeBundle: options.activeBundle ?? ownBundle(),
      };
    },
  );
  const safetyNumber: SafetyNumberMock = vi.fn(
    async (request: FscpV2SafetyNumberRequest): Promise<FscpV2SafetyNumberDto> => {
      if (options.safetyNumberFailure !== undefined) {
        throw options.safetyNumberFailure;
      }
      return { requestId: 2, safetyNumber: options.safetyNumber ?? SAFETY_NUMBER };
    },
  );
  return { host: { deviceBundles, safetyNumber }, deviceBundles, safetyNumber };
}

type Harness = Readonly<{
  service: ReturnType<typeof createV2SafetyService>;
  host: FakeHost;
  storage: FakeStorage;
  nowIso: Mock<() => string>;
}>;

function harness(
  options: Readonly<{
    host?: FakeHostOptions;
    initial?: readonly (readonly [string, string])[];
    writeFailure?: Error;
    now?: string;
  }> = {},
): Harness {
  const host = fakeHost(options.host);
  const storage = fakeStorage(options.initial, options.writeFailure);
  const nowIso = vi.fn(() => options.now ?? NOW);
  const service = createV2SafetyService(host.host, {
    ownerUserUuid: OWNER,
    storage: storage.storage,
    nowIso,
  });
  return { service, host, storage, nowIso };
}

function storedState(
  state: Omit<V2SafetyStoredState["state"], "safetyNumber">,
): V2SafetyStoredState {
  return { state: { safetyNumber: SAFETY_NUMBER, ...state }, updatedAt: SEEDED_AT };
}

describe("createV2SafetyService", () => {
  it("exposes exactly derive, load and markVerified", () => {
    const { service } = harness();

    expect(Object.keys(service).sort()).toEqual(["derive", "load", "markVerified"]);
  });

  describe("derive", () => {
    it("derives a new number from the own active bundle and the peer wire", async () => {
      const { service, host, storage, nowIso } = harness();

      const outcome = await service.derive({
        conversationUuid: `  ${CONVERSATION}  `,
        peerWire: `  ${peerWire()}\n`,
      });

      expect(host.deviceBundles).toHaveBeenCalledTimes(1);
      expect(host.deviceBundles).toHaveBeenCalledWith(OWNER);
      expect(host.safetyNumber).toHaveBeenCalledTimes(1);
      expect(host.safetyNumber).toHaveBeenCalledWith({
        conversationUuid: CONVERSATION,
        first: OWN_IDENTITY,
        second: PEER_IDENTITY,
      });
      expect(outcome).toEqual({
        kind: "derived",
        safetyNumber: SAFETY_NUMBER,
        status: "new",
        verified: false,
        keyChanged: false,
      });
      expect(Object.keys(outcome).sort()).toEqual([
        "keyChanged",
        "kind",
        "safetyNumber",
        "status",
        "verified",
      ]);
      expect(nowIso).toHaveBeenCalledTimes(1);
      expect(storage.calls).toHaveLength(2);
      expect(storage.calls[0]).toEqual({ op: "read", key: STORAGE_KEY });
      const write = storage.calls[1];
      expect(write.op).toBe("write");
      if (write.op !== "write") {
        throw new Error("derive must save the derived state");
      }
      expect(write.key).toBe(STORAGE_KEY);
      const persisted: unknown = JSON.parse(write.value);
      expect(persisted).toEqual({
        state: {
          safetyNumber: SAFETY_NUMBER,
          first: OWN_IDENTITY,
          second: PEER_IDENTITY,
          verified: false,
        },
        updatedAt: NOW,
      });
    });

    it("keeps a verified state unchanged for the same unordered identity pair", async () => {
      const previous = storedState({
        first: PEER_IDENTITY,
        second: OWN_IDENTITY,
        verified: true,
      });
      const { service, storage } = harness({
        initial: [[STORAGE_KEY, JSON.stringify(previous)]],
      });

      const outcome = await service.derive({
        conversationUuid: ` ${CONVERSATION.toUpperCase()} `,
        peerWire: peerWire(),
      });

      expect(outcome).toEqual({
        kind: "derived",
        safetyNumber: SAFETY_NUMBER,
        status: "unchanged",
        verified: true,
        keyChanged: false,
      });
      const write = storage.calls[1];
      expect(write.op).toBe("write");
      if (write.op !== "write") {
        throw new Error("derive must save the unchanged state");
      }
      expect(write.key).toBe(STORAGE_KEY);
      const persisted: unknown = JSON.parse(write.value);
      expect(persisted).toEqual({
        state: {
          safetyNumber: SAFETY_NUMBER,
          first: OWN_IDENTITY,
          second: PEER_IDENTITY,
          verified: true,
        },
        updatedAt: NOW,
      });
    });

    it("reports changed identities with the key warning and a verified reset", async () => {
      const previous = storedState({
        first: ROTATED_PEER_IDENTITY,
        second: OWN_IDENTITY,
        verified: true,
      });
      const { service, storage } = harness({
        initial: [[STORAGE_KEY, JSON.stringify(previous)]],
      });

      const outcome = await service.derive({
        conversationUuid: CONVERSATION,
        peerWire: peerWire(),
      });

      expect(outcome).toEqual({
        kind: "derived",
        safetyNumber: SAFETY_NUMBER,
        status: "changed",
        verified: false,
        keyChanged: true,
      });
      const write = storage.calls[1];
      expect(write.op).toBe("write");
      if (write.op !== "write") {
        throw new Error("derive must save the changed state");
      }
      expect(write.key).toBe(STORAGE_KEY);
      const persisted: unknown = JSON.parse(write.value);
      expect(persisted).toEqual({
        state: {
          safetyNumber: SAFETY_NUMBER,
          first: OWN_IDENTITY,
          second: PEER_IDENTITY,
          verified: false,
        },
        updatedAt: NOW,
      });
    });

    it("answers peer-identity for a malformed peer wire without host calls or writes", async () => {
      const validWire = peerWire();
      const cases: readonly Readonly<{ label: string; wire: string }>[] = [
        { label: "missing prefix", wire: "not-a-wire" },
        { label: "fscp1 prefix", wire: `fscp1:${validWire.slice(WIRE_PREFIX.length)}` },
        { label: "invalid base64url", wire: "fscp2:!!!!" },
        {
          label: "broken sender bundle",
          wire: peerWire({
            senderDeviceKeyBundle: peerBundle({
              accountIdentity: {
                ed25519PublicKeyBase64Url: base64UrlOf(byteSequence(31, 9)),
                mlDsa65PublicKeyBase64Url: PEER_ML_DSA_KEY,
              },
            }),
          }),
        },
      ];

      for (const testCase of cases) {
        const { service, host, storage } = harness();

        const outcome = await service.derive({
          conversationUuid: CONVERSATION,
          peerWire: testCase.wire,
        });

        expect(outcome, testCase.label).toEqual({ kind: "unavailable", reason: "peer-identity" });
        expect(host.deviceBundles, testCase.label).not.toHaveBeenCalled();
        expect(host.safetyNumber, testCase.label).not.toHaveBeenCalled();
        expect(storage.calls, testCase.label).toHaveLength(0);
      }
    });

    it("answers own-identity for an unreadable active bundle without deriving or writing", async () => {
      const cases: readonly Readonly<{ label: string; bundle: Record<string, unknown> }>[] = [
        {
          label: "missing account identity",
          bundle: { userUuid: OWNER, keyEpochId: OWN_EPOCH },
        },
        {
          label: "short ed25519 key",
          bundle: ownBundle({
            ed25519PublicKeyBase64Url: base64UrlOf(byteSequence(31, 10)),
            mlDsa65PublicKeyBase64Url: OWN_ML_DSA_KEY,
          }),
        },
      ];

      for (const testCase of cases) {
        const { service, host, storage } = harness({
          host: { activeBundle: testCase.bundle },
        });

        const outcome = await service.derive({
          conversationUuid: CONVERSATION,
          peerWire: peerWire(),
        });

        expect(outcome, testCase.label).toEqual({ kind: "unavailable", reason: "own-identity" });
        expect(host.deviceBundles, testCase.label).toHaveBeenCalledTimes(1);
        expect(host.deviceBundles, testCase.label).toHaveBeenCalledWith(OWNER);
        expect(host.safetyNumber, testCase.label).not.toHaveBeenCalled();
        expect(storage.calls, testCase.label).toHaveLength(0);
      }
    });

    it("answers params for blank params before any host call or write", async () => {
      const cases: readonly Readonly<{
        label: string;
        params: Readonly<{ conversationUuid: string; peerWire: string }>;
      }>[] = [
        {
          label: "blank conversation",
          params: { conversationUuid: " \t\n ", peerWire: peerWire() },
        },
        {
          label: "blank peer wire",
          params: { conversationUuid: CONVERSATION, peerWire: "   " },
        },
        { label: "both blank", params: { conversationUuid: "", peerWire: "" } },
      ];

      for (const testCase of cases) {
        const { service, host, storage } = harness();

        const outcome = await service.derive(testCase.params);

        expect(outcome, testCase.label).toEqual({ kind: "unavailable", reason: "params" });
        expect(host.deviceBundles, testCase.label).not.toHaveBeenCalled();
        expect(host.safetyNumber, testCase.label).not.toHaveBeenCalled();
        expect(storage.calls, testCase.label).toHaveLength(0);
      }
    });

    it("propagates a deviceBundles failure unchanged", async () => {
      const failure = new Error("device bundles unavailable");
      const { service, host, storage } = harness({ host: { deviceBundlesFailure: failure } });

      await expect(
        service.derive({ conversationUuid: CONVERSATION, peerWire: peerWire() }),
      ).rejects.toBe(failure);

      expect(host.deviceBundles).toHaveBeenCalledTimes(1);
      expect(host.safetyNumber).not.toHaveBeenCalled();
      expect(storage.calls).toHaveLength(0);
    });

    it("propagates a safetyNumber failure unchanged without saving", async () => {
      const failure = new Error("kernel safety number unavailable");
      const { service, host, storage } = harness({ host: { safetyNumberFailure: failure } });

      await expect(
        service.derive({ conversationUuid: CONVERSATION, peerWire: peerWire() }),
      ).rejects.toBe(failure);

      expect(host.safetyNumber).toHaveBeenCalledTimes(1);
      expect(storage.calls).toEqual([{ op: "read", key: STORAGE_KEY }]);
    });

    it("propagates a storage write failure unchanged", async () => {
      const failure = new Error("storage write rejected");
      const { service, host, storage } = harness({ writeFailure: failure });

      await expect(
        service.derive({ conversationUuid: CONVERSATION, peerWire: peerWire() }),
      ).rejects.toBe(failure);

      expect(host.safetyNumber).toHaveBeenCalledTimes(1);
      expect(storage.calls.map((call) => call.op)).toEqual(["read", "write"]);
    });

    it("propagates a clock failure unchanged without writing", async () => {
      const failure = new Error("clock unavailable");
      const host = fakeHost();
      const storage = fakeStorage();
      const nowIso = vi.fn((): string => {
        throw failure;
      });
      const service = createV2SafetyService(host.host, {
        ownerUserUuid: OWNER,
        storage: storage.storage,
        nowIso,
      });

      await expect(
        service.derive({ conversationUuid: CONVERSATION, peerWire: peerWire() }),
      ).rejects.toBe(failure);

      expect(nowIso).toHaveBeenCalledTimes(1);
      expect(storage.calls.map((call) => call.op)).toEqual(["read"]);
    });
  });

  describe("markVerified", () => {
    it("saves the stored state with the verified flag and a fresh timestamp", async () => {
      const seeded = storedState({
        first: OWN_IDENTITY,
        second: PEER_IDENTITY,
        verified: false,
      });
      const seededJson = JSON.stringify(seeded);
      const { service, host, storage, nowIso } = harness({
        initial: [[STORAGE_KEY, seededJson]],
      });

      const outcome = await service.markVerified(`  ${CONVERSATION} `);

      expect(outcome).toEqual({
        kind: "verified",
        state: { ...seeded.state, verified: true },
      });
      expect(nowIso).toHaveBeenCalledTimes(1);
      expect(storage.calls).toHaveLength(2);
      expect(storage.calls[0]).toEqual({ op: "read", key: STORAGE_KEY });
      const write = storage.calls[1];
      expect(write.op).toBe("write");
      if (write.op !== "write") {
        throw new Error("markVerified must save the verified state");
      }
      expect(write.key).toBe(STORAGE_KEY);
      const persisted: unknown = JSON.parse(write.value);
      expect(persisted).toEqual({
        state: { ...seeded.state, verified: true },
        updatedAt: NOW,
      });
      expect(JSON.parse(seededJson)).toEqual({
        state: { ...seeded.state, verified: false },
        updatedAt: SEEDED_AT,
      });
      expect(host.deviceBundles).not.toHaveBeenCalled();
      expect(host.safetyNumber).not.toHaveBeenCalled();
    });

    it("answers no-state when nothing is stored and writes nothing", async () => {
      const { service, storage, nowIso } = harness();

      const outcome = await service.markVerified(CONVERSATION);

      expect(outcome).toEqual({ kind: "unavailable", reason: "no-state" });
      expect(storage.calls).toEqual([{ op: "read", key: STORAGE_KEY }]);
      expect(nowIso).not.toHaveBeenCalled();
    });

    it("answers params for a blank conversation without a storage call", async () => {
      const { service, storage, nowIso } = harness();

      const outcome = await service.markVerified(" \t\n ");

      expect(outcome).toEqual({ kind: "unavailable", reason: "params" });
      expect(storage.calls).toHaveLength(0);
      expect(nowIso).not.toHaveBeenCalled();
    });
  });

  describe("load", () => {
    it("delegates to the store with the normalized conversation", async () => {
      const seeded = storedState({
        first: OWN_IDENTITY,
        second: PEER_IDENTITY,
        verified: true,
      });
      const { service, storage } = harness({
        initial: [[STORAGE_KEY, JSON.stringify(seeded)]],
      });

      const loaded = await service.load(` ${CONVERSATION.toUpperCase()} `);

      expect(loaded).toEqual(seeded);
      expect(loaded).not.toBe(seeded);
      expect(storage.calls).toEqual([{ op: "read", key: STORAGE_KEY }]);
    });

    it("returns null for a blank conversation without a storage call", async () => {
      const { service, storage } = harness();

      await expect(service.load(" \t ")).resolves.toBeNull();
      expect(storage.calls).toHaveLength(0);
    });
  });
});
