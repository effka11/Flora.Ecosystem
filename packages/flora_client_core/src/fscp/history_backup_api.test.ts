import { createRequire } from "node:module";
import { beforeAll, describe, expect, it } from "vitest";

import {
  buildHistoryBackupEntryV2,
  configureSodiumLoader,
  FSCP_V2_MAX_HISTORY_BACKUP_BYTES,
  type SodiumModule,
} from "@flora/fscp";
import { MAX_API_ERROR_CODE_CHARS } from "../api/errors.js";
import {
  createHistoryBackupKeyMaterialV2,
  fetchHistoryBackupRecordV2,
  loadHistoryBackupPlaintextWithKeyV2,
  mergeHistoryBackupEntriesV2,
  mergeHistoryBackupEntriesWithKeyV2,
  parseHistoryBackupKeyMaterialV2,
  rotateHistoryBackupPasswordV2,
  V2HistoryBackupHttpError,
  V2HistoryBackupKeyMismatchError,
  type V2HistoryBackupFetch,
} from "./history_backup_api.js";

const require = createRequire(import.meta.url);
const sodium = require("libsodium-wrappers-sumo") as SodiumModule;

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const OTHER_DEVICE = "44444444-4444-4444-8444-444444444444";
const CREATED_AT = "2026-12-18T10:00:00.000Z";

const PLAINTEXT = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hello" }],
  clientCreatedAt: CREATED_AT,
} as const;

beforeAll(async () => {
  configureSodiumLoader(async () => sodium);
  await sodium.ready;
});

type Server = {
  stored: unknown | null;
  writes: number;
  /** Force the next write to conflict once with this competing stored record. */
  conflictWith?: unknown | null;
};

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function serverFetch(server: Server): V2HistoryBackupFetch {
  return async (_path, init) => {
    const method = init?.method ?? "GET";
    if (method === "GET") {
      if (server.stored === null) return jsonResponse({ code: "not_found" }, 404);
      return jsonResponse({ historyBackup: server.stored });
    }
    server.writes += 1;
    if (server.conflictWith !== undefined && server.conflictWith !== null) {
      server.stored = server.conflictWith;
      server.conflictWith = undefined;
      return jsonResponse({ code: "messaging.e2e.history_backup.revision_conflict" }, 409);
    }
    const body = JSON.parse(String(init?.body ?? "null")) as { historyRevision?: number };
    const current = server.stored as { historyRevision?: number } | null;
    const expected = current === null ? 1 : (current.historyRevision ?? 0) + 1;
    if (body.historyRevision !== expected) {
      return jsonResponse({ code: "messaging.e2e.history_backup.revision_conflict" }, 409);
    }
    server.stored = body;
    return new Response(null, { status: 204 });
  };
}

function entry(body: string, wire: string) {
  return buildHistoryBackupEntryV2({
    wire,
    plaintext: {
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body }],
      clientCreatedAt: CREATED_AT,
    },
  });
}

describe("history backup client API", () => {
  it("merges into the next revision and reads the opaque record back at a new device", async () => {
    const server: Server = { stored: null, writes: 0 };
    const fetchImpl = serverFetch(server);
    const first = entry("first", "fscp2:first");

    const written = await mergeHistoryBackupEntriesV2({
      ownerUserUuid: OWNER,
      password: "account password",
      deviceUuid: DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [first],
      fetchImpl,
      now: () => CREATED_AT,
    });

    expect(written.historyRevision).toBe(1);
    expect(server.writes).toBe(1);
    expect(JSON.stringify(server.stored)).toContain("ciphertextBase64Url");

    const second = entry("second", "fscp2:second");
    const merged = await mergeHistoryBackupEntriesV2({
      ownerUserUuid: OWNER,
      password: "account password",
      deviceUuid: OTHER_DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [second],
      fetchImpl,
      now: () => CREATED_AT,
    });

    expect(merged.historyRevision).toBe(2);
    expect(server.writes).toBe(2);
    const reloaded = await fetchHistoryBackupRecordV2({
      deviceUuid: DEVICE,
      fetchImpl,
    });
    expect(reloaded?.historyRevision).toBe(2);
  });

  it("retries on a 409 conflict and keeps both devices' entries", async () => {
    const server: Server = { stored: null, writes: 0 };
    const fetchImpl = serverFetch(server);

    // Another device writes the first entry while this write is in flight.
    const competing = await mergeHistoryBackupEntriesV2({
      ownerUserUuid: OWNER,
      password: "account password",
      deviceUuid: OTHER_DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [entry("from-other", "fscp2:from-other")],
      fetchImpl,
      now: () => CREATED_AT,
    });
    const conflictServer: Server = {
      stored: null,
      writes: 0,
      conflictWith: competing,
    };
    const conflictFetch = serverFetch(conflictServer);

    const result = await mergeHistoryBackupEntriesV2({
      ownerUserUuid: OWNER,
      password: "account password",
      deviceUuid: DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [entry("from-this", "fscp2:from-this")],
      fetchImpl: conflictFetch,
      now: () => CREATED_AT,
    });

    expect(result.historyRevision).toBe(2);
    expect(conflictServer.writes).toBe(2);
  });

  it("re-seals the history under a new password and opens only with it", async () => {
    const server: Server = { stored: null, writes: 0 };
    const fetchImpl = serverFetch(server);
    const original = await mergeHistoryBackupEntriesV2({
      ownerUserUuid: OWNER,
      password: "old password",
      deviceUuid: DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [entry("secret", "fscp2:secret")],
      fetchImpl,
      now: () => CREATED_AT,
    });
    expect(original.historyRevision).toBe(1);

    const rotated = await rotateHistoryBackupPasswordV2({
      ownerUserUuid: OWNER,
      oldPassword: "old password",
      newPassword: "new password",
      deviceUuid: DEVICE,
      fetchImpl,
      now: () => CREATED_AT,
    });
    expect(rotated.status).toBe("rotated");
    if (rotated.status === "rotated") {
      expect(rotated.record.historyRevision).toBe(2);
      expect(rotated.record.historyBackupKeyId).toBe(original.historyBackupKeyId);
      expect(rotated.record.kdf.saltBase64Url).not.toBe(original.kdf.saltBase64Url);
    }
    expect(server.writes).toBe(2);

    const missingServer: Server = { stored: null, writes: 0 };
    await expect(
      rotateHistoryBackupPasswordV2({
        ownerUserUuid: OWNER,
        oldPassword: "old password",
        newPassword: "new password",
        deviceUuid: DEVICE,
        fetchImpl: serverFetch(missingServer),
      }),
    ).resolves.toEqual({ status: "missing" });
  });

  it("merges and opens with cached key material and refuses a mismatched KDF", async () => {
    const server: Server = { stored: null, writes: 0 };
    const fetchImpl = serverFetch(server);
    const material = await createHistoryBackupKeyMaterialV2({
      password: "account password",
      ownerUserUuid: OWNER,
    });
    expect(parseHistoryBackupKeyMaterialV2(material)).toEqual(material);
    expect(
      parseHistoryBackupKeyMaterialV2({
        ...material,
        kdf: { ...material.kdf, saltBase64Url: "c2hvcnQ" },
      }),
    ).toBeNull();

    // An independent device of the same account derives the same default key before any record
    // exists, so either can open the record the other one creates.
    const otherDevice = await createHistoryBackupKeyMaterialV2({
      password: "account password",
      ownerUserUuid: ` ${OWNER.toUpperCase()} `,
    });
    expect(otherDevice).toEqual(material);

    const written = await mergeHistoryBackupEntriesWithKeyV2({
      ownerUserUuid: OWNER,
      keyMaterial: material,
      deviceUuid: DEVICE,
      primaryKeyEpochId: EPOCH,
      entries: [entry("first", "fscp2:first")],
      fetchImpl,
      now: () => CREATED_AT,
    });
    expect(written.historyRevision).toBe(1);

    const opened = await loadHistoryBackupPlaintextWithKeyV2({
      ownerUserUuid: OWNER,
      deviceUuid: OTHER_DEVICE,
      keyMaterial: material,
      fetchImpl,
    });
    expect(opened?.plaintext.entries).toHaveLength(1);

    const foreign = await createHistoryBackupKeyMaterialV2({ password: "account password" });
    expect(foreign.kdf.saltBase64Url).not.toBe(material.kdf.saltBase64Url);
    await expect(
      mergeHistoryBackupEntriesWithKeyV2({
        ownerUserUuid: OWNER,
        keyMaterial: foreign,
        deviceUuid: DEVICE,
        primaryKeyEpochId: EPOCH,
        entries: [entry("second", "fscp2:second")],
        fetchImpl,
        now: () => CREATED_AT,
      }),
    ).rejects.toBeInstanceOf(V2HistoryBackupKeyMismatchError);
    expect(server.writes).toBe(1);
  });

  it("surfaces a protected-device refusal as a typed HTTP error", async () => {
    const denied: V2HistoryBackupFetch = async () =>
      jsonResponse({ error: "device is not trusted for history access." }, 403);
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: denied }),
    ).rejects.toMatchObject({
      name: "V2HistoryBackupHttpError",
      status: 403,
      code: null,
    });
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: denied }),
    ).rejects.toBeInstanceOf(V2HistoryBackupHttpError);
  });

  it("rejects a success body over the history-backup response bound without parsing it", async () => {
    const oversized: V2HistoryBackupFetch = async () =>
      new Response("x".repeat(FSCP_V2_MAX_HISTORY_BACKUP_BYTES + 64 * 1024 + 1), { status: 200 });
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: oversized }),
    ).rejects.toThrow("history-backup: response body exceeds the size limit.");
  });

  it("bounds server error bodies and drops an oversized error code", async () => {
    const small: V2HistoryBackupFetch = async () =>
      jsonResponse({ code: "messaging.e2e.history_backup.revision_conflict" }, 409);
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: small }),
    ).rejects.toMatchObject({
      name: "V2HistoryBackupHttpError",
      status: 409,
      code: "messaging.e2e.history_backup.revision_conflict",
    });

    const longCode: V2HistoryBackupFetch = async () =>
      jsonResponse({ code: "c".repeat(MAX_API_ERROR_CODE_CHARS + 1) }, 409);
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: longCode }),
    ).rejects.toMatchObject({
      name: "V2HistoryBackupHttpError",
      status: 409,
      code: null,
      message: "history-backup failed: 409",
    });

    const huge: V2HistoryBackupFetch = async () =>
      new Response(JSON.stringify({ code: "x", pad: "p".repeat(20_000) }), { status: 500 });
    await expect(
      fetchHistoryBackupRecordV2({ deviceUuid: DEVICE, fetchImpl: huge }),
    ).rejects.toMatchObject({
      name: "V2HistoryBackupHttpError",
      status: 500,
      code: null,
      message: "history-backup failed: 500",
    });
  });
});
