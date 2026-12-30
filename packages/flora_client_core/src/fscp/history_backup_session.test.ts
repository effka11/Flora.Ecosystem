import { createRequire } from "node:module";
import { beforeAll, describe, expect, it } from "vitest";

import {
  configureSodiumLoader,
  FSCP_V2_MAX_HISTORY_ENTRIES,
  historyWireHashV2,
  type SodiumModule,
} from "@flora/fscp";

import { createV2HistoryBackupSession, type V2HistoryBackupKeyStore } from "./history_backup_session.js";
import {
  loadHistoryBackupPlaintextV2,
  rotateHistoryBackupPasswordV2,
  type V2HistoryBackupFetch,
  type V2HistoryBackupKeyMaterial,
} from "./history_backup_api.js";

const require = createRequire(import.meta.url);
const sodium = require("libsodium-wrappers-sumo") as SodiumModule;

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE_A = "33333333-3333-4333-8333-333333333333";
const DEVICE_B = "44444444-4444-4444-8444-444444444444";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const CREATED_AT = "2026-12-18T10:00:00.000Z";
const WIRE = "fscp2:AAAA";
const PASSWORD = "account password";

const PLAINTEXT = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hello from web" }],
  clientCreatedAt: CREATED_AT,
} as const;

beforeAll(async () => {
  configureSodiumLoader(async () => sodium);
  await sodium.ready;
});

type Server = { stored: unknown | null };

function makeFetch(server: Server, onWrite?: () => void): V2HistoryBackupFetch {
  return async (_path, init) => {
    const method = init?.method ?? "GET";
    if (method === "GET") {
      if (server.stored === null) {
        return new Response(JSON.stringify({ code: "not_found" }), { status: 404 });
      }
      return new Response(JSON.stringify({ historyBackup: server.stored }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    const body = JSON.parse(String(init?.body ?? "null")) as { historyRevision?: number };
    const current = server.stored as { historyRevision?: number } | null;
    const expected = current === null ? 1 : (current.historyRevision ?? 0) + 1;
    if (body.historyRevision !== expected) {
      return new Response(JSON.stringify({ code: "conflict" }), { status: 409 });
    }
    server.stored = body;
    onWrite?.();
    return new Response(null, { status: 204 });
  };
}

describe("createV2HistoryBackupSession", () => {
  it("captures, flushes, and lets a second device look the plaintext up after sync", async () => {
    const server: Server = { stored: null };
    const timers: Array<() => void> = [];
    let passwordA: string | null = PASSWORD;

    const sessionA = createV2HistoryBackupSession({
      getPassword: () => passwordA,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: (callback) => {
        timers.push(callback);
      },
    });

    sessionA.rememberContext(OWNER, EPOCH);
    sessionA.capture(OWNER, WIRE, PLAINTEXT);
    expect(sessionA.lookup(OWNER, WIRE)).toEqual({
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body: "hello from web" }],
      clientCreatedAt: CREATED_AT,
    });
    expect(timers).toHaveLength(1);

    timers.shift()?.();
    await sessionA.flush(OWNER);
    expect(server.stored).not.toBeNull();

    // A fresh device has no local cache, but syncs and opens the account history.
    const sessionB = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_B,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    expect(sessionB.lookup(OWNER, WIRE)).toBeNull();
    await sessionB.sync(OWNER, EPOCH);
    expect(sessionB.lookup(OWNER, WIRE)).toMatchObject({
      blocks: [{ kind: "text", body: "hello from web" }],
    });
  });

  it("answers via a throttled lookup sync when the local cache is empty", async () => {
    const server: Server = { stored: null };
    let clock = 10_000;
    const writer = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => clock,
      schedule: () => undefined,
    });
    writer.rememberContext(OWNER, EPOCH);
    writer.capture(OWNER, WIRE, PLAINTEXT);
    await writer.flush(OWNER);
    expect(server.stored).not.toBeNull();

    let requests = 0;
    const baseFetch = makeFetch(server);
    const reader = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_B,
      fetchImpl: (path, init) => {
        requests += 1;
        return baseFetch(path, init);
      },
      now: () => CREATED_AT,
      nowMs: () => clock,
      schedule: () => undefined,
    });

    await expect(reader.lookupOrSync(OWNER, WIRE)).resolves.toMatchObject({
      blocks: [{ kind: "text", body: "hello from web" }],
    });
    expect(requests).toBe(1);
    expect(reader.lookup(OWNER, WIRE)).not.toBeNull();

    // Within the throttle window a miss performs no second network read.
    expect(await reader.lookupOrSync(OWNER, "fscp2:other")).toBeNull();
    expect(requests).toBe(1);
    clock += 6_000;
    expect(await reader.lookupOrSync(OWNER, "fscp2:other")).toBeNull();
    expect(requests).toBe(2);
  });

  it("keeps working when the history endpoint refuses or the password is unavailable", async () => {
    const denied: V2HistoryBackupFetch = async () =>
      new Response(JSON.stringify({ error: "device is not trusted" }), { status: 403 });
    let password: string | null = null;
    const timers: Array<() => void> = [];
    const session = createV2HistoryBackupSession({
      getPassword: () => password,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: denied,
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: (callback) => {
        timers.push(callback);
      },
    });

    session.rememberContext(OWNER, EPOCH);
    session.capture(OWNER, WIRE, PLAINTEXT);
    expect(timers).toHaveLength(0);

    password = PASSWORD;
    session.capture(OWNER, "fscp2:BBBB", {
      ...PLAINTEXT,
      blocks: [{ kind: "text", body: "second" }],
    });
    timers.shift()?.();
    await expect(session.flush(OWNER)).resolves.toBeUndefined();
    await expect(session.lookupOrSync(OWNER, WIRE)).resolves.toMatchObject({
      blocks: [{ kind: "text", body: "hello from web" }],
    });
  });

  it("shares one in-flight sync across concurrent lookup misses", async () => {
    const server: Server = { stored: null };
    const writer = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    writer.rememberContext(OWNER, EPOCH);
    writer.capture(OWNER, WIRE, PLAINTEXT);
    writer.capture(OWNER, "fscp2:BBBB", {
      ...PLAINTEXT,
      blocks: [{ kind: "text", body: "second" }],
    });
    await writer.flush(OWNER);
    expect(server.stored).not.toBeNull();

    let requests = 0;
    const baseFetch = makeFetch(server);
    const reader = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_B,
      fetchImpl: (path, init) => {
        requests += 1;
        return baseFetch(path, init);
      },
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });

    const [first, second] = await Promise.all([
      reader.lookupOrSync(OWNER, WIRE),
      reader.lookupOrSync(OWNER, "fscp2:BBBB"),
    ]);
    expect(first).toMatchObject({ blocks: [{ kind: "text", body: "hello from web" }] });
    expect(second).toMatchObject({ blocks: [{ kind: "text", body: "second" }] });
    expect(requests).toBe(1);
  });

  it("lets a device with a speculative cached key open a record created later by another device", async () => {
    const server: Server = { stored: null };
    const keysB = new Map<string, V2HistoryBackupKeyMaterial>();
    const keyStoreB: V2HistoryBackupKeyStore = {
      async load(owner) {
        return keysB.get(owner) ?? null;
      },
      async save(owner, material) {
        keysB.set(owner, material);
      },
    };
    const sessionB = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_B,
      keyStore: keyStoreB,
      getPrimaryKeyEpochId: async () => EPOCH,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    // Device B syncs while no record exists yet and caches the derived key.
    await sessionB.sync(OWNER);
    expect(server.stored).toBeNull();
    expect(keysB.get(OWNER)).toBeDefined();

    // Device A later creates the first record with its own independent derivation.
    const sessionA = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    sessionA.rememberContext(OWNER, EPOCH);
    sessionA.capture(OWNER, WIRE, PLAINTEXT);
    await sessionA.flush(OWNER);
    expect(server.stored).not.toBeNull();

    // Device B's password handoff is gone; its cached key still opens A's record.
    const expired = createV2HistoryBackupSession({
      getPassword: () => null,
      getDeviceUuid: () => DEVICE_B,
      keyStore: keyStoreB,
      getPrimaryKeyEpochId: async () => EPOCH,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    await expect(expired.lookupOrSync(OWNER, WIRE)).resolves.toMatchObject({
      blocks: [{ kind: "text", body: "hello from web" }],
    });
  });

  it("keeps reading and uploading with a cached key after the password is gone", async () => {
    const server: Server = { stored: null };
    const stored = new Map<string, V2HistoryBackupKeyMaterial>();
    const keyStore: V2HistoryBackupKeyStore = {
      async load(owner) {
        return stored.get(owner) ?? null;
      },
      async save(owner, material) {
        stored.set(owner, material);
      },
    };
    const sessionA = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      keyStore,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    sessionA.rememberContext(OWNER, EPOCH);
    sessionA.capture(OWNER, WIRE, PLAINTEXT);
    await sessionA.flush(OWNER);
    expect(server.stored).not.toBeNull();
    expect(stored.get(OWNER)).toBeDefined();

    // A reloaded process has no password and no in-memory cache, only the sealed key store.
    const reloaded = createV2HistoryBackupSession({
      getPassword: () => null,
      getDeviceUuid: () => DEVICE_A,
      keyStore,
      getPrimaryKeyEpochId: async () => EPOCH,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    expect(reloaded.lookup(OWNER, WIRE)).toBeNull();
    await expect(reloaded.lookupOrSync(OWNER, WIRE)).resolves.toMatchObject({
      blocks: [{ kind: "text", body: "hello from web" }],
    });

    reloaded.capture(OWNER, "fscp2:CCCC", {
      ...PLAINTEXT,
      blocks: [{ kind: "text", body: "from reload" }],
    });
    await reloaded.flush(OWNER);
    expect(server.stored).toMatchObject({ historyRevision: 2 });
  });

  it("re-derives a stale cached key from the password when the record was re-sealed", async () => {
    const server: Server = { stored: null };
    const stored = new Map<string, V2HistoryBackupKeyMaterial>();
    const keyStore: V2HistoryBackupKeyStore = {
      async load(owner) {
        return stored.get(owner) ?? null;
      },
      async save(owner, material) {
        stored.set(owner, material);
      },
    };
    const sessionA = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      keyStore,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    sessionA.rememberContext(OWNER, EPOCH);
    sessionA.capture(OWNER, WIRE, PLAINTEXT);
    await sessionA.flush(OWNER);
    const staleKey = stored.get(OWNER);
    expect(staleKey).toBeDefined();

    const rotated = await rotateHistoryBackupPasswordV2({
      ownerUserUuid: OWNER,
      oldPassword: PASSWORD,
      newPassword: "new account password",
      deviceUuid: DEVICE_B,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
    });
    expect(rotated.status).toBe("rotated");

    const sessionB = createV2HistoryBackupSession({
      getPassword: () => "new account password",
      getDeviceUuid: () => DEVICE_A,
      keyStore,
      getPrimaryKeyEpochId: async () => EPOCH,
      fetchImpl: makeFetch(server),
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      schedule: () => undefined,
    });
    sessionB.capture(OWNER, "fscp2:DDDD", {
      ...PLAINTEXT,
      blocks: [{ kind: "text", body: "after rotation" }],
    });
    await sessionB.flush(OWNER);

    // The stale cached key matched no record KDF: the password re-derived and replaced it.
    expect(stored.get(OWNER)).not.toEqual(staleKey);
    expect(server.stored).toMatchObject({ historyRevision: 3 });
  });

  it("keeps the in-memory entry cache bounded to the newest entries", () => {
    const session = createV2HistoryBackupSession({
      getPassword: () => null,
      getDeviceUuid: () => "",
      maxEntries: 2,
      schedule: () => undefined,
    });
    session.capture(OWNER, "fscp2:1", PLAINTEXT);
    session.capture(OWNER, "fscp2:2", PLAINTEXT);
    session.capture(OWNER, "fscp2:3", PLAINTEXT);

    expect(session.lookup(OWNER, "fscp2:1")).toBeNull();
    expect(session.lookup(OWNER, "fscp2:2")).not.toBeNull();
    expect(session.lookup(OWNER, "fscp2:3")).not.toBeNull();
  });

  it("caps the pending upload queue and keeps the newest entries after a failed flush", async () => {
    const server: Server = { stored: null };
    const baseFetch = makeFetch(server);
    let failWrites = true;
    const session = createV2HistoryBackupSession({
      getPassword: () => PASSWORD,
      getDeviceUuid: () => DEVICE_A,
      fetchImpl: (path, init) => {
        if (failWrites && (init?.method ?? "GET") === "POST") {
          return Promise.resolve(
            new Response(JSON.stringify({ code: "unavailable" }), { status: 503 }),
          );
        }
        return baseFetch(path, init);
      },
      now: () => CREATED_AT,
      nowMs: () => 1_000,
      maxEntries: 2,
      schedule: () => undefined,
    });
    session.rememberContext(OWNER, EPOCH);
    session.capture(OWNER, "fscp2:1", PLAINTEXT);
    session.capture(OWNER, "fscp2:2", PLAINTEXT);
    session.capture(OWNER, "fscp2:3", PLAINTEXT);

    await session.flush(OWNER);
    expect(server.stored).toBeNull();

    failWrites = false;
    await session.flush(OWNER);
    const loaded = await loadHistoryBackupPlaintextV2({
      deviceUuid: DEVICE_B,
      ownerUserUuid: OWNER,
      password: PASSWORD,
      fetchImpl: makeFetch(server),
    });
    expect(loaded?.plaintext.entries.map((entry) => entry.wireHashBase64Url).sort()).toEqual(
      [historyWireHashV2("fscp2:2"), historyWireHashV2("fscp2:3")].sort(),
    );
    expect(FSCP_V2_MAX_HISTORY_ENTRIES).toBeGreaterThan(2);
  });
});
