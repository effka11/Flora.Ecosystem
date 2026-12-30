import { createRequire } from "node:module";
import { beforeAll, describe, expect, it } from "vitest";
import { configureSodiumLoader, type SodiumModule } from "./sodium.js";
import {
  buildFscpWireEnvelope,
  decryptFscpWireEnvelope,
  decryptFscpWireEnvelopeDetailed,
  isFscpWirePayload,
  peekFscpWireFrankTagBase64Url,
} from "./envelope.js";
import { FSCP_WIRE_PREFIX, FSCP_WIRE_PREFIX_V2 } from "./constants.js";
import { extractTextFromPlaintext } from "./preview.js";

const require = createRequire(import.meta.url);
const sodium = require("libsodium-wrappers") as SodiumModule;

beforeAll(async () => {
  await sodium.ready;
  configureSodiumLoader(async () => sodium);
});

describe("FSCP envelope roundtrip", () => {
  it("encrypts and decrypts a text message", async () => {
    const senderBox = sodium.crypto_box_keypair();
    const senderSign = sodium.crypto_sign_keypair();
    const receiverBox = sodium.crypto_box_keypair();
    const senderUuid = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    const receiverUuid = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
    const senderAg = senderBox.privateKey.subarray(0, 32);
    const wire = await buildFscpWireEnvelope({
      senderUserUuid: senderUuid,
      receiverUserUuid: receiverUuid,
      senderAgreementPrivateKey: senderAg,
      senderSigningPrivateKey: senderSign.privateKey,
      receiverAgreementPublicKey: receiverBox.publicKey,
      messageBody: "Hello from cross-fixture test",
    });
    const plain = await decryptFscpWireEnvelope({
      wire,
      viewerUserUuid: receiverUuid,
      agreementPrivateKey: receiverBox.privateKey.subarray(0, 32),
    });
    expect(extractTextFromPlaintext(plain)).toBe("Hello from cross-fixture test");
  });

  it("keeps AEAD plaintext bytes for franking disclosure", async () => {
    const senderBox = sodium.crypto_box_keypair();
    const senderSign = sodium.crypto_sign_keypair();
    const receiverBox = sodium.crypto_box_keypair();
    const senderUuid = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    const receiverUuid = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
    const wire = await buildFscpWireEnvelope({
      senderUserUuid: senderUuid,
      receiverUserUuid: receiverUuid,
      senderAgreementPrivateKey: senderBox.privateKey.subarray(0, 32),
      senderSigningPrivateKey: senderSign.privateKey,
      receiverAgreementPublicKey: receiverBox.publicKey,
      messageBody: "franking bytes",
    });
    const opened = await decryptFscpWireEnvelopeDetailed({
      wire,
      viewerUserUuid: receiverUuid,
      agreementPrivateKey: receiverBox.privateKey.subarray(0, 32),
    });
    expect(extractTextFromPlaintext(opened.plaintext)).toBe("franking bytes");
    expect(opened.plaintextUtf8.byteLength).toBeGreaterThan(0);
    expect(JSON.parse(new TextDecoder().decode(opened.plaintextUtf8)).pad).toEqual(expect.any(String));
    expect(opened.frankingKeyBase64Url).toBeNull();
  });
});

describe("isFscpWirePayload", () => {
  it("accepts both wire versions and rejects group/empty/non-string", () => {
    expect(isFscpWirePayload(`${FSCP_WIRE_PREFIX}AAAA`)).toBe(true);
    expect(isFscpWirePayload(`${FSCP_WIRE_PREFIX_V2}AAAA`)).toBe(true);
    expect(isFscpWirePayload("fscpg1:AAAA")).toBe(false);
    expect(isFscpWirePayload("")).toBe(false);
    expect(isFscpWirePayload(null)).toBe(false);
    expect(isFscpWirePayload(undefined)).toBe(false);
  });
});

describe("peekFscpWireFrankTagBase64Url on a v2 wire", () => {
  it("returns null because the v2 frank tag is not an envelope field", () => {
    const json = JSON.stringify({ frankTagBase64Url: "tag" });
    const wire = `${FSCP_WIRE_PREFIX_V2}${Buffer.from(json).toString("base64url")}`;
    expect(peekFscpWireFrankTagBase64Url(wire)).toBeNull();
  });
});
