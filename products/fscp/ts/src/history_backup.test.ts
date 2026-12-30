import { fromBase64Url } from "./base64url.js";
import { createRequire } from "node:module";
import { beforeAll, describe, expect, it } from "vitest";

import {
  FSCP_V2_MAX_HISTORY_ENTRIES,
  FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES,
  FscpHistoryBackupError,
  buildHistoryBackupAadV2,
  buildHistoryBackupEntryV2,
  defaultHistoryBackupKdfV2,
  deriveHistoryBackupKeyV2,
  findHistoryBackupEntryV2,
  historyWireHashV2,
  mergeHistoryBackupPlaintextV2,
  openHistoryBackupRecordV2,
  parseHistoryBackupRecordV2,
  sealHistoryBackupRecordV2,
  type HistoryBackupEntryV2,
  type HistoryBackupKdfParamsV2,
  type HistoryBackupPlaintextV2,
  type HistoryBackupRecordV2,
} from "./history_backup.js";
import { configureSodiumLoader, type SodiumModule } from "./sodium.js";
import { toBase64Url } from "./unlock_flow.js";

const require = createRequire(import.meta.url);
const sodium = require("libsodium-wrappers-sumo") as SodiumModule;

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const KEY_ID = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const WIRE = "fscp2:AAAA";
const CREATED_AT = "2026-12-18T10:00:00.000Z";

const KDF: HistoryBackupKdfParamsV2 = {
  name: "argon2id",
  memoryKiB: 65_536,
  iterations: 3,
  parallelism: 1,
  saltBase64Url: toBase64Url(new Uint8Array(16).fill(7)),
};

const KEY = new Uint8Array(32).fill(9);
const NONCE = new Uint8Array(24).fill(5);

function textEntry(body: string, wire = WIRE, createdAt = CREATED_AT): HistoryBackupEntryV2 {
  return buildHistoryBackupEntryV2({
    wire,
    createdAt,
    plaintext: {
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body }],
      clientCreatedAt: createdAt,
    },
  });
}

function plaintext(entries: HistoryBackupEntryV2[]): HistoryBackupPlaintextV2 {
  return { version: 2, userUuid: OWNER, primaryKeyEpochId: EPOCH, entries };
}

async function seal(
  entries: HistoryBackupEntryV2[],
  overrides: Partial<Parameters<typeof sealHistoryBackupRecordV2>[0]> = {},
): Promise<HistoryBackupRecordV2> {
  return sealHistoryBackupRecordV2({
    plaintext: plaintext(entries),
    key: KEY,
    historyRevision: 1,
    historyBackupKeyId: KEY_ID,
    createdAt: CREATED_AT,
    updatedAt: CREATED_AT,
    kdf: KDF,
    nonce: NONCE,
    ...overrides,
  });
}

beforeAll(async () => {
  configureSodiumLoader(async () => sodium);
  await sodium.ready;
});

describe("history backup v2", () => {
  it("hashes the exact wire into a stable 32-byte base64url id", () => {
    const hash = historyWireHashV2(`  ${WIRE}  `);
    expect(hash).toBe(historyWireHashV2(WIRE));
    expect(hash).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(historyWireHashV2("fscp2:AAAB")).not.toBe(hash);
    expect(() => historyWireHashV2("   ")).toThrow(FscpHistoryBackupError);
  });

  it("seals and opens a record with bound AAD and canonical entry limits", async () => {
    const entry = textEntry("hello");
    const record = await seal([entry]);
    const opened = await openHistoryBackupRecordV2({
      record,
      key: KEY,
      expectedUserUuid: OWNER,
      expectedPrimaryKeyEpochId: EPOCH,
    });

    expect(record.version).toBe(2);
    expect(record.historyFormatVersion).toBe(2);
    expect(record.historyBackupKeyId).toBe(KEY_ID);
    expect(record.kdf).toEqual(KDF);
    expect(record.aead).toEqual({
      name: "xchacha20-poly1305",
      nonceBase64Url: toBase64Url(NONCE),
    });
    expect(opened.plaintext).toEqual(plaintext([entry]));
    expect(findHistoryBackupEntryV2(opened.plaintext.entries, entry.wireHashBase64Url)).toEqual(
      entry,
    );
    expect(buildHistoryBackupAadV2({
      userUuid: OWNER,
      historyRevision: 1,
      historyBackupKeyId: KEY_ID,
      primaryKeyEpochId: EPOCH,
      kdf: KDF,
      aeadName: "xchacha20-poly1305",
    })).toBe(
      `flora.messaging.history-backup.v2 | ${OWNER} | 1 | ${KEY_ID} | ${EPOCH} | argon2id | 65536 | 3 | 1 | ${KDF.saltBase64Url} | xchacha20-poly1305`,
    );
  });

  it("derives the key from the account password with the record KDF", async () => {
    const first = await deriveHistoryBackupKeyV2({
      password: "correct horse battery staple",
      kdf: KDF,
    });
    const second = await deriveHistoryBackupKeyV2({
      password: "correct horse battery staple",
      kdf: KDF,
    });
    const other = await deriveHistoryBackupKeyV2({
      password: "other password",
      kdf: KDF,
    });

    expect(first.byteLength).toBe(32);
    expect(Array.from(first)).toEqual(Array.from(second));
    expect(Array.from(first)).not.toEqual(Array.from(other));
  }, 20_000);

  it("rejects a wrong key and any tampered AAD or ciphertext field", async () => {
    const record = await seal([textEntry("secret")]);

    await expect(
      openHistoryBackupRecordV2({ record, key: new Uint8Array(32).fill(1) }),
    ).rejects.toMatchObject({ code: "decrypt_failed" });

    for (const tampered of [
      { historyRevision: 2 },
      { historyBackupKeyId: "44444444-4444-4444-8444-444444444444" },
      { primaryKeyEpochId: "55555555-5555-4555-8555-555555555555" },
      { userUuid: "66666666-6666-4666-8666-666666666666" },
      {
        kdf: { ...KDF, memoryKiB: 131_072 },
      },
    ]) {
      await expect(
        openHistoryBackupRecordV2({ record: { ...record, ...tampered }, key: KEY }),
      ).rejects.toMatchObject({ code: "decrypt_failed" });
    }

    const cipher = fromBase64Url(record.ciphertextBase64Url);
    const flipped = new Uint8Array(cipher);
    flipped[0] = flipped[0]! ^ 0x01;
    await expect(
      openHistoryBackupRecordV2({
        record: { ...record, ciphertextBase64Url: toBase64Url(flipped) },
        key: KEY,
      }),
    ).rejects.toMatchObject({ code: "decrypt_failed" });
  });

  it("rejects unknown record fields, versions and ids", async () => {
    const record = await seal([textEntry("hello")]);
    const cases: Array<[unknown, string]> = [
      [{ ...record, extra: true }, "malformed_record"],
      [{ ...record, version: 1 }, "unsupported_version"],
      [{ ...record, historyFormatVersion: 1 }, "unsupported_version"],
      [{ ...record, historyRevision: 0 }, "malformed_record"],
      [{ ...record, historyBackupKeyId: KEY_ID.toUpperCase() }, "malformed_record"],
      [{ ...record, createdAt: "" }, "malformed_record"],
      [{ ...record, ciphertextBase64Url: "AAAA=" }, "malformed_record"],
    ];
    for (const [candidate, code] of cases) {
      expect(() => parseHistoryBackupRecordV2(candidate)).toThrow(
        expect.objectContaining({ code }),
      );
    }
  });

  it("rejects KDF/AEAD values outside the allowed window", async () => {
    const record = await seal([textEntry("hello")]);
    const badKdf = [
      { ...KDF, name: "scrypt" },
      { ...KDF, memoryKiB: 65_535 },
      { ...KDF, memoryKiB: 262_145 },
      { ...KDF, iterations: 2 },
      { ...KDF, iterations: 17 },
      { ...KDF, parallelism: 2 },
      { ...KDF, saltBase64Url: toBase64Url(new Uint8Array(15)) },
    ];
    for (const kdf of badKdf) {
      expect(() =>
        parseHistoryBackupRecordV2({ ...record, kdf }),
      ).toThrow(expect.objectContaining({ code: "kdf_not_allowed" }));
    }
    for (const aead of [
      { name: "aes-gcm", nonceBase64Url: record.aead.nonceBase64Url },
      { name: "xchacha20-poly1305", nonceBase64Url: toBase64Url(new Uint8Array(12)) },
    ]) {
      expect(() =>
        parseHistoryBackupRecordV2({ ...record, aead }),
      ).toThrow(expect.objectContaining({ code: "kdf_not_allowed" }));
    }
  });

  it("rejects expected owner and epoch mismatches before returning data", async () => {
    const record = await seal([textEntry("hello")]);
    await expect(
      openHistoryBackupRecordV2({
        record,
        key: KEY,
        expectedUserUuid: "77777777-7777-4777-8777-777777777777",
      }),
    ).rejects.toMatchObject({ code: "owner_mismatch" });
    await expect(
      openHistoryBackupRecordV2({
        record,
        key: KEY,
        expectedPrimaryKeyEpochId: "88888888-8888-4888-8888-888888888888",
      }),
    ).rejects.toMatchObject({ code: "epoch_mismatch" });
  });

  it("merges by wire hash with existing entries winning and prunes the oldest first", () => {
    const first = textEntry("first", "fscp2:ONE", "2026-12-18T09:00:00.000Z");
    const second = textEntry("second", "fscp2:TWO", "2026-12-18T10:00:00.000Z");
    const third = textEntry("third", "fscp2:THREE", "2026-12-18T11:00:00.000Z");
    const conflicting = {
      ...first,
      plaintext: { ...first.plaintext, blocks: [{ kind: "text" as const, body: "remote" }] },
    };

    const merged = mergeHistoryBackupPlaintextV2({
      userUuid: OWNER,
      primaryKeyEpochId: EPOCH,
      existing: [first],
      incoming: [conflicting, second, third],
    });
    expect(merged.entries.map((entry) => entry.wireHashBase64Url)).toEqual([
      first,
      second,
      third,
    ].map((entry) => entry.wireHashBase64Url));

    const capped = mergeHistoryBackupPlaintextV2({
      userUuid: OWNER,
      primaryKeyEpochId: EPOCH,
      existing: [first, second],
      incoming: [third],
      maxEntries: 2,
    });
    expect(capped.entries.map((entry) => entry.createdAt)).toEqual([
      "2026-12-18T10:00:00.000Z",
      "2026-12-18T11:00:00.000Z",
    ]);

    const byteCapped = mergeHistoryBackupPlaintextV2({
      userUuid: OWNER,
      primaryKeyEpochId: EPOCH,
      existing: [first, second],
      incoming: [],
      maxPlaintextBytes: 200,
    });
    expect(byteCapped.entries.length).toBeLessThanOrEqual(1);

    expect(FSCP_V2_MAX_HISTORY_ENTRIES).toBe(4096);
    expect(FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES).toBe(4 * 1024 * 1024);
  });

  it("rejects duplicate entries and unknown plaintext fields on seal", async () => {
    const entry = textEntry("hello");
    await expect(seal([entry, entry])).rejects.toMatchObject({ code: "malformed_plaintext" });
    await expect(
      sealHistoryBackupRecordV2({
        plaintext: { ...plaintext([entry]), extra: 1 } as unknown as HistoryBackupPlaintextV2,
        key: KEY,
        historyRevision: 1,
        historyBackupKeyId: KEY_ID,
        createdAt: CREATED_AT,
        updatedAt: CREATED_AT,
        kdf: KDF,
        nonce: NONCE,
      }),
    ).rejects.toMatchObject({ code: "malformed_plaintext" });
  });

  it("derives one deterministic default KDF per owner for a brand-new record", () => {
    const first = defaultHistoryBackupKdfV2(OWNER);
    const second = defaultHistoryBackupKdfV2(` ${OWNER.toUpperCase()} `);
    const other = defaultHistoryBackupKdfV2(EPOCH);
    expect(first).toEqual(second);
    expect(first).toEqual({
      name: "argon2id",
      memoryKiB: 65_536,
      iterations: 3,
      parallelism: 1,
      saltBase64Url: first.saltBase64Url,
    });
    expect(fromBase64Url(first.saltBase64Url).byteLength).toBe(16);
    expect(other.saltBase64Url).not.toBe(first.saltBase64Url);
    expect(() => defaultHistoryBackupKdfV2("not-a-uuid")).toThrow(FscpHistoryBackupError);
  });
});
