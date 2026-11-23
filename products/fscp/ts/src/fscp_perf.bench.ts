/**
 * FSCP performance baseline (TypeScript SoT) — the relative reference for
 * `documents/plan/fscp_perf_protocol.md`.
 *
 * Run: `npx vitest bench --config products/fscp/ts/vitest.config.ts` (repo root).
 *
 * This file is NOT the Rust contract; it exists only to give the Rust harness a
 * same-machine TS baseline for the `p95 ≤ TS baseline × 1.10` gate. It uses the
 * same protocol — warmup 5 / measure 30, p50/p95/p99 — and the same fixtures as
 * `products/flora_client/crates/flora_client_fscp/benches/fscp_perf.rs`, through
 * the public `@flora/fscp` surface. The percentiles are computed here (tinybench,
 * which `vitest bench` uses, does not report p95); the single `bench()` call keeps
 * `vitest bench` happy and is not the measurement.
 *
 * FSCP v1 has no Double Ratchet (`documents/known/security.md` `fscp-no-ratchet`):
 * as in the Rust harness, the "ratchet step" is the per-message RKE derivation
 * (X25519 scalarmult + HKDF-SHA-256), chained over a fixed 1000-step transcript.
 */

import { createRequire } from "node:module";
import { beforeAll, bench } from "vitest";
import { expand, extract } from "@noble/hashes/hkdf.js";
import { sha256 } from "@noble/hashes/sha2.js";
import {
  configureSodiumLoader,
  scalarmult,
  scalarmultBase,
  type SodiumModule,
} from "./sodium.js";
import { utf8Bytes } from "./base64url.js";
import { buildFscpGroupWireEnvelope, decryptFscpGroupWireEnvelope } from "./group.js";
import {
  buildFscpOrganizerWireEnvelope,
  decryptFscpOrganizerWireEnvelope,
  type FscpOrganizerEntity,
  type FscpOrganizerStatePlaintext,
} from "./chat_organizer.js";
import {
  createKeyBackup,
  decryptKeyBackup,
  type KeyBackupPlaintext,
} from "./key_backup.js";
import {
  buildDeviceRecoveryEnvelope,
  openDeviceRecoveryEnvelope,
  type FscpDeviceRecoveryEpoch,
  type FscpDeviceRecoveryPayload,
} from "./device_recovery.js";

const require = createRequire(import.meta.url);
// sumo build: the only libsodium flavour with Argon2id (`crypto_pwhash`); also a
// superset for the group/organizer/device scenarios. Mirrors `key_backup.test.ts`.
const sodium = require("libsodium-wrappers-sumo") as SodiumModule;

// Protocol constants — identical to the Rust harness.
const WARMUP = 5;
const MEASURE = 30;
const CRYPTO_OPS = 1000;
const RATCHET_STEPS = 1000;
const GROUP_MEMBERS = 128;
const DEVICE_RECOVERY_EPOCHS = 64;
const ORGANIZER_ENTITIES = 64;

const CREATED_AT = "2026-08-02T00:00:00.000Z";
const UPDATED_AT = "2026-08-02T10:00:00.000Z";

// ── Fixtures ──────────────────────────────────────────────────────────────────

function fixedBytes(length: number, start: number): Uint8Array {
  const out = new Uint8Array(length);
  for (let i = 0; i < length; i += 1) out[i] = (start + i) & 0xff;
  return out;
}

function uuidFor(index: number): string {
  const tail = index.toString(16).padStart(12, "0");
  return `d00d0000-0000-4000-8000-${tail}`;
}

function signSeedKeypair(seed: Uint8Array): { publicKey: Uint8Array; privateKey: Uint8Array } {
  const derive = sodium.crypto_sign_seed_keypair;
  if (typeof derive !== "function") {
    throw new Error("libsodium crypto_sign_seed_keypair is required for deterministic keys");
  }
  return derive(seed);
}

function at(values: number[], index: number): number {
  const value = values[index];
  if (value === undefined) throw new Error(`sample index ${index} out of range`);
  return value;
}

// ── Measurement harness ───────────────────────────────────────────────────────

type Stats = {
  count: number;
  minMs: number;
  p50Ms: number;
  p95Ms: number;
  p99Ms: number;
  maxMs: number;
  meanMs: number;
};

const NS_PER_MS = 1_000_000;

function percentiles(samplesNs: number[]): Stats {
  const sorted = [...samplesNs].sort((a, b) => a - b);
  const count = sorted.length;
  const pick = (percent: number): number => {
    const rank = Math.ceil((percent / 100) * count);
    const index = Math.min(Math.max(rank - 1, 0), count - 1);
    return at(sorted, index);
  };
  const mean = sorted.reduce((acc, value) => acc + value, 0) / count;
  const round = (value: number): number => Math.round((value / NS_PER_MS) * 10_000) / 10_000;
  return {
    count,
    minMs: round(at(sorted, 0)),
    p50Ms: round(pick(50)),
    p95Ms: round(pick(95)),
    p99Ms: round(pick(99)),
    maxMs: round(at(sorted, count - 1)),
    meanMs: round(mean),
  };
}

type ScenarioResult = {
  scenario: string;
  iteration: Stats;
  perOp?: Stats;
  opsPerIteration?: number;
};

async function runScenario(
  name: string,
  body: () => Promise<number[]>,
  opsPerIteration?: number,
): Promise<ScenarioResult> {
  for (let i = 0; i < WARMUP; i += 1) await body();
  const iterationNs: number[] = [];
  const perOpNs: number[] = [];
  for (let i = 0; i < MEASURE; i += 1) {
    const started = process.hrtime.bigint();
    const inner = await body();
    iterationNs.push(Number(process.hrtime.bigint() - started));
    perOpNs.push(...inner);
  }
  const result: ScenarioResult = { scenario: name, iteration: percentiles(iterationNs) };
  if (perOpNs.length > 0) result.perOp = percentiles(perOpNs);
  if (opsPerIteration !== undefined) result.opsPerIteration = opsPerIteration;
  return result;
}

async function computeScenarios(): Promise<ScenarioResult[]> {
  // Sequential: Argon2id is blocking on the single JS thread, so running the
  // scenarios concurrently would inflate every timing with the KDF delay.
  const builders: Array<() => Promise<ScenarioResult>> = [
    () =>
      cryptoScenario("crypto.x25519_scalarmult", (s) => {
        const secret = fixedBytes(32, 1);
        const peer = scalarmultBase(s, fixedBytes(32, 40));
        return () => {
          scalarmult(s, secret, peer);
        };
      }),
    () =>
      cryptoScenario("crypto.ed25519_sign", (s) => {
        const keypair = signSeedKeypair(fixedBytes(32, 7));
        const message = utf8Bytes("flora.fscp.perf.crypto-op");
        return () => {
          s.crypto_sign_detached(message, keypair.privateKey);
        };
      }),
    () =>
      cryptoScenario("crypto.ed25519_verify", (s) => {
        const keypair = signSeedKeypair(fixedBytes(32, 7));
        const message = utf8Bytes("flora.fscp.perf.crypto-op");
        const signature = s.crypto_sign_detached(message, keypair.privateKey);
        return () => {
          s.crypto_sign_verify_detached(signature, message, keypair.publicKey);
        };
      }),
    () =>
      cryptoScenario("crypto.xchacha20poly1305_seal", (s) => {
        const key = fixedBytes(32, 3);
        const nonce = fixedBytes(24, 5);
        const aad = "flora.messaging.message.v1 | perf";
        const plaintext = new Uint8Array(256).fill(0x42);
        return () => {
          s.crypto_aead_xchacha20poly1305_ietf_encrypt(plaintext, aad, null, nonce, key);
        };
      }),
    () =>
      cryptoScenario("crypto.xchacha20poly1305_open", (s) => {
        const key = fixedBytes(32, 3);
        const nonce = fixedBytes(24, 5);
        const aad = "flora.messaging.message.v1 | perf";
        const plaintext = new Uint8Array(256).fill(0x42);
        const ciphertext = s.crypto_aead_xchacha20poly1305_ietf_encrypt(
          plaintext,
          aad,
          null,
          nonce,
          key,
        );
        return () => {
          s.crypto_aead_xchacha20poly1305_ietf_decrypt(null, ciphertext, aad, nonce, key);
        };
      }),
    () =>
      cryptoScenario("crypto.hkdf_derive", (s) => {
        const shared = scalarmult(s, fixedBytes(32, 1), scalarmultBase(s, fixedBytes(32, 40)));
        const salt = fixedBytes(32, 0x5a);
        const info = utf8Bytes("flora.messaging.key-envelope.v1 | perf");
        return () => {
          expand(sha256, extract(sha256, shared, salt), info, 32);
        };
      }),
    ratchetScenario,
    groupScenario,
    keyBackupCreateScenario,
    keyBackupRestoreScenario,
    keyBackupKdfScenario,
    deviceRecoveryBuildScenario,
    deviceRecoveryOpenScenario,
    organizerBuildScenario,
    organizerDecryptScenario,
  ];

  const results: ScenarioResult[] = [];
  for (const build of builders) {
    results.push(await build());
  }
  return results;
}

function cryptoScenario(
  name: string,
  makeOp: (s: SodiumModule) => () => void,
): Promise<ScenarioResult> {
  return runScenario(
    name,
    () => {
      const op = makeOp(sodium);
      const inner: number[] = [];
      for (let i = 0; i < CRYPTO_OPS; i += 1) {
        const started = process.hrtime.bigint();
        op();
        inner.push(Number(process.hrtime.bigint() - started));
      }
      return Promise.resolve(inner);
    },
    CRYPTO_OPS,
  );
}

function ratchetScenario(): Promise<ScenarioResult> {
  const peer = scalarmultBase(sodium, fixedBytes(32, 0x44));
  const salt = fixedBytes(32, 0x55);
  const info = utf8Bytes("flora.messaging.ratchet-step.v1");
  return runScenario(
    "ratchet.step",
    () => {
      let state = fixedBytes(32, 0x33);
      const inner: number[] = [];
      for (let i = 0; i < RATCHET_STEPS; i += 1) {
        const started = process.hrtime.bigint();
        const shared = scalarmult(sodium, state, peer);
        state = expand(sha256, extract(sha256, shared, salt), info, 32);
        inner.push(Number(process.hrtime.bigint() - started));
      }
      return Promise.resolve(inner);
    },
    RATCHET_STEPS,
  );
}

function groupScenario(): Promise<ScenarioResult> {
  const senderUuid = uuidFor(0);
  const senderAgreement = fixedBytes(32, 1);
  const senderSigning = signSeedKeypair(fixedBytes(32, 2)).privateKey;
  const recipients = Array.from({ length: GROUP_MEMBERS - 1 }, (_, i) => ({
    userUuid: uuidFor(i + 1),
    agreementPublicKey: scalarmultBase(sodium, fixedBytes(32, 60 + i)),
  }));
  return runScenario("group.fan_out_128", async () => {
    const wire = await buildFscpGroupWireEnvelope({
      conversationUuid: "11111111-2222-4333-8444-555555555555",
      senderUserUuid: senderUuid,
      senderAgreementPrivateKey: senderAgreement,
      senderSigningPrivateKey: senderSigning,
      recipients,
      messageBody: "fscp perf fan-out",
    });
    await decryptFscpGroupWireEnvelope({
      wire,
      viewerUserUuid: senderUuid,
      agreementPrivateKey: senderAgreement,
    });
    return [];
  });
}

function backupPlaintext(): KeyBackupPlaintext {
  const b64 = (bytes: Uint8Array): string =>
    sodium.to_base64(bytes, sodium.base64_variants.URLSAFE_NO_PADDING);
  return {
    primaryKeyEpochId: "11111111-1111-4111-8111-111111111111",
    keyEpochs: [
      {
        keyEpochId: "11111111-1111-4111-8111-111111111111",
        status: "active",
        rootKeyBase64Url: b64(fixedBytes(32, 0x11)),
        epochAccountIdentityPrivateKeyBase64Url: b64(fixedBytes(64, 0x22)),
        epochAccountIdentityPublicKeyBase64Url: b64(fixedBytes(32, 0x33)),
        conversationKeyBackups: [
          {
            conversationUuid: "22222222-2222-4222-8222-222222222222",
            conversationKeyBase64Url: b64(fixedBytes(32, 0x44)),
            ratchetStateBase64Url: b64(fixedBytes(16, 0x55)),
          },
        ],
      },
    ],
  };
}

const BACKUP_USER = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const BACKUP_PASSWORD = "correct horse battery staple";

function keyBackupCreateScenario(): Promise<ScenarioResult> {
  const plaintext = backupPlaintext();
  return runScenario("key_backup.create", async () => {
    await createKeyBackup({
      userUuid: BACKUP_USER,
      password: BACKUP_PASSWORD,
      plaintext,
      backupRevision: 1,
      epochSetRevision: 1,
      backupKeyId: "ffffffff-ffff-4fff-8fff-ffffffffffff",
    });
    return [];
  });
}

function keyBackupRestoreScenario(): Promise<ScenarioResult> {
  const plaintext = backupPlaintext();
  const ready = createKeyBackup({
    userUuid: BACKUP_USER,
    password: BACKUP_PASSWORD,
    plaintext,
    backupRevision: 1,
    epochSetRevision: 1,
    backupKeyId: "ffffffff-ffff-4fff-8fff-ffffffffffff",
  });
  return runScenario("key_backup.restore", async () => {
    const payload = await ready;
    await decryptKeyBackup(payload, BACKUP_PASSWORD);
    return [];
  });
}

function keyBackupKdfScenario(): Promise<ScenarioResult> {
  const password = utf8Bytes(BACKUP_PASSWORD);
  const salt = fixedBytes(sodium.crypto_pwhash_SALTBYTES, 0xab);
  return runScenario("key_backup.kdf_argon2id", () => {
    sodium.crypto_pwhash(32, password, salt, 3, 65536 * 1024, sodium.crypto_pwhash_ALG_ARGON2ID13);
    return Promise.resolve([]);
  });
}

const DEVICE_USER = "11111111-1111-4111-8111-111111111111";
const SOURCE_DEVICE = "22222222-2222-4222-8222-222222222222";
const TARGET_DEVICE = "33333333-3333-4333-8333-333333333333";
const RECOVERY_REQUEST = "44444444-4444-4444-8444-444444444444";

function deviceRecoveryPayload(): FscpDeviceRecoveryPayload {
  const b64 = (bytes: Uint8Array): string =>
    sodium.to_base64(bytes, sodium.base64_variants.URLSAFE_NO_PADDING);
  const keyEpochs: FscpDeviceRecoveryEpoch[] = Array.from(
    { length: DEVICE_RECOVERY_EPOCHS },
    (_, i) => ({
      keyEpochId: uuidFor(i),
      rootKeyBase64Url: b64(fixedBytes(32, i & 0xff)),
      epochAccountIdentityPrivateKeyBase64Url: b64(fixedBytes(64, i & 0xff)),
      epochAccountIdentityPublicKeyBase64Url: b64(fixedBytes(32, i & 0xff)),
      conversationKeyBackups: [],
    }),
  );
  return { keyEpochs };
}

function deviceRecoveryBuildScenario(): Promise<ScenarioResult> {
  const sourceSigning = signSeedKeypair(fixedBytes(32, 0x11));
  const targetAgreement = fixedBytes(32, 0x22);
  const targetAgreementPublic = scalarmultBase(sodium, targetAgreement);
  const payload = deviceRecoveryPayload();
  return runScenario("device_recovery.build", async () => {
    await buildDeviceRecoveryEnvelope({
      recoveryRequestId: RECOVERY_REQUEST,
      userUuid: DEVICE_USER,
      sourceDeviceUuid: SOURCE_DEVICE,
      targetDeviceUuid: TARGET_DEVICE,
      targetDeviceAgreementPublicKey: targetAgreementPublic,
      sourceDeviceSigningPrivateKey: sourceSigning.privateKey,
      payload,
    });
    return [];
  });
}

function deviceRecoveryOpenScenario(): Promise<ScenarioResult> {
  const sourceSigning = signSeedKeypair(fixedBytes(32, 0x11));
  const targetAgreement = fixedBytes(32, 0x22);
  const targetAgreementPublic = scalarmultBase(sodium, targetAgreement);
  const payload = deviceRecoveryPayload();
  const ready = buildDeviceRecoveryEnvelope({
    recoveryRequestId: RECOVERY_REQUEST,
    userUuid: DEVICE_USER,
    sourceDeviceUuid: SOURCE_DEVICE,
    targetDeviceUuid: TARGET_DEVICE,
    targetDeviceAgreementPublicKey: targetAgreementPublic,
    sourceDeviceSigningPrivateKey: sourceSigning.privateKey,
    payload,
  });
  return runScenario("device_recovery.open", async () => {
    const envelope = await ready;
    await openDeviceRecoveryEnvelope({
      envelope,
      expected: {
        recoveryRequestId: RECOVERY_REQUEST,
        userUuid: DEVICE_USER,
        targetDeviceUuid: TARGET_DEVICE,
        sourceDeviceUuid: SOURCE_DEVICE,
      },
      sourceDeviceSigningPublicKey: sourceSigning.publicKey,
      targetDeviceAgreementPrivateKey: targetAgreement,
    });
    return [];
  });
}

function organizerFixture(): {
  ownerUuid: string;
  ownerAgreement: Uint8Array;
  ownerSigning: Uint8Array;
  state: FscpOrganizerStatePlaintext;
} {
  const entities: FscpOrganizerEntity[] = Array.from({ length: ORGANIZER_ENTITIES }, (_, i) => ({
    id: `fld_${i}`,
    kind: i % 2 === 0 ? "folder" : "group",
    label: `Entity ${i}`,
    icon: "briefcase-outline",
    memberPeerUuids: [uuidFor(i)],
    memberConversationUuids: [uuidFor(1000 + i)],
    createdAtMs: 1_754_000_000_000,
  }));
  return {
    ownerUuid: uuidFor(0),
    ownerAgreement: fixedBytes(32, 1),
    ownerSigning: signSeedKeypair(fixedBytes(32, 2)).privateKey,
    state: {
      type: "chat-organizer",
      version: 1,
      entities,
      archivedByPeer: { "cccccccc-cccc-4ccc-8ccc-cccccccccccc": true },
      mutedByPeer: {},
      archivedByConversation: { "11111111-2222-4333-8444-555555555555": true },
      mutedByConversation: {},
      clientUpdatedAt: UPDATED_AT,
    },
  };
}

function organizerBuildScenario(): Promise<ScenarioResult> {
  const fixture = organizerFixture();
  return runScenario("organizer.build", async () => {
    await buildFscpOrganizerWireEnvelope({
      ownerUserUuid: fixture.ownerUuid,
      ownerAgreementPrivateKey: fixture.ownerAgreement,
      ownerSigningPrivateKey: fixture.ownerSigning,
      revision: 1,
      state: fixture.state,
    });
    return [];
  });
}

function organizerDecryptScenario(): Promise<ScenarioResult> {
  const fixture = organizerFixture();
  const ready = buildFscpOrganizerWireEnvelope({
    ownerUserUuid: fixture.ownerUuid,
    ownerAgreementPrivateKey: fixture.ownerAgreement,
    ownerSigningPrivateKey: fixture.ownerSigning,
    revision: 1,
    state: fixture.state,
  });
  return runScenario("organizer.decrypt", async () => {
    const wire = await ready;
    await decryptFscpOrganizerWireEnvelope({
      wire,
      ownerUserUuid: fixture.ownerUuid,
      agreementPrivateKey: fixture.ownerAgreement,
    });
    return [];
  });
}

// ── Entry point ───────────────────────────────────────────────────────────────

beforeAll(async () => {
  await sodium.ready;
  configureSodiumLoader(async () => sodium);
  const scenarios = await computeScenarios();
  const report = {
    meta: {
      runtime: "typescript @flora/fscp (libsodium-wrappers-sumo)",
      node: process.version,
      warmupIterations: WARMUP,
      measureIterations: MEASURE,
      unit: "ms",
      cryptoOpsPerIteration: CRYPTO_OPS,
      ratchetStepsPerIteration: RATCHET_STEPS,
      groupMembers: GROUP_MEMBERS,
      deviceRecoveryEpochs: DEVICE_RECOVERY_EPOCHS,
      organizerEntities: ORGANIZER_ENTITIES,
      note: "FSCP v1 has no ratchet; 'ratchet step' is the per-message RKE derivation (X25519 + HKDF-SHA-256), as in the Rust harness.",
      generatedAt: new Date().toISOString(),
    },
    scenarios,
  };
  console.log("== fscp_ts_bench json ==");
  console.log(JSON.stringify(report, null, 2));
}, 600_000);

// `vitest bench` requires at least one benchmark; the measurement above is the
// real one. `time: 1` keeps this placeholder to a few iterations.
bench(
  "fscp_perf (measured in beforeAll; see the JSON block)",
  () => {
    // intentionally empty
  },
  { iterations: 1, warmupIterations: 0, warmupTime: 0, time: 1 },
);
