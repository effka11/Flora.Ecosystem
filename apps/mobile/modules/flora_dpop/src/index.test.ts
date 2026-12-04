import {
  createHash,
  generateKeyPairSync,
  sign as signDetached,
  verify,
  type KeyObject,
} from "node:crypto";
import { describe, expect, it, vi } from "vitest";

import {
  DPOP_ERROR_CODES,
  FloraDpopError,
  base64UrlDecode,
  base64UrlEncode,
  createFloraDpop,
  deleteDpopKey,
  derEcdsaToJose,
  dpopJwkThumbprint,
  ensureDpopKey,
  isDpopAvailable,
  newProofId,
  normalizeHtu,
  signDpopProof,
  type DpopProofInput,
  type FloraDpopNativeModule,
} from "./index";

// The wrapper must be importable without a React Native runtime: the native lookup is replaced
// with an absent module here, while the behaviour under test is driven by explicit fakes.
vi.mock("expo-modules-core", () => ({
  requireOptionalNativeModule: () => null,
}));

type FakeNative = {
  native: FloraDpopNativeModule;
  calls: {
    isAvailable: number;
    ensureKey: number;
    sign: number;
    accessTokenHash: number;
    sha256Base64Url: number;
    deleteKey: number;
  };
  jwk: { x: string; y: string };
};

function sha256Base64Url(value: string): string {
  return createHash("sha256").update(value, "utf8").digest("base64url");
}

function publicJwk(publicKey: KeyObject): { x: string; y: string } {
  const jwk = publicKey.export({ format: "jwk" });
  if (typeof jwk.x !== "string" || typeof jwk.y !== "string") {
    throw new Error("the generated P-256 key has no affine coordinates");
  }
  return { x: jwk.x, y: jwk.y };
}

function createSigningNative(privateKey: KeyObject, publicKey: KeyObject): FakeNative {
  const jwk = publicJwk(publicKey);
  const calls: FakeNative["calls"] = {
    isAvailable: 0,
    ensureKey: 0,
    sign: 0,
    accessTokenHash: 0,
    sha256Base64Url: 0,
    deleteKey: 0,
  };
  return {
    calls,
    jwk,
    native: {
      async isAvailable() {
        calls.isAvailable += 1;
        return true;
      },
      async ensureKey() {
        calls.ensureKey += 1;
        return { x: jwk.x, y: jwk.y };
      },
      async sign(signingInput: string) {
        calls.sign += 1;
        const der = signDetached("sha256", Buffer.from(signingInput, "utf8"), {
          key: privateKey,
          dsaEncoding: "der",
        });
        return { signatureDer: der.toString("base64url") };
      },
      async accessTokenHash(accessToken: string) {
        calls.accessTokenHash += 1;
        return { hash: sha256Base64Url(accessToken) };
      },
      async sha256Base64Url(input: string) {
        calls.sha256Base64Url += 1;
        return { hash: sha256Base64Url(input) };
      },
      async deleteKey() {
        calls.deleteKey += 1;
        return true;
      },
    },
  };
}

function decodeJsonPart(part: string): Record<string, unknown> {
  return JSON.parse(Buffer.from(part, "base64url").toString("utf8")) as Record<
    string,
    unknown
  >;
}

function splitProof(token: string): { header: string; payload: string; signature: string } {
  const parts = token.split(".");
  expect(parts).toHaveLength(3);
  return { header: parts[0], payload: parts[1], signature: parts[2] };
}

function expectDpopError(action: () => unknown, code: string): void {
  try {
    action();
  } catch (error) {
    expect(error).toBeInstanceOf(FloraDpopError);
    expect((error as FloraDpopError).code).toBe(code);
    return;
  }
  throw new Error("expected a FloraDpopError");
}

describe("base64url", () => {
  it("round-trips bytes without padding and stays URL-safe", () => {
    const vectors = [
      new Uint8Array([]),
      new Uint8Array([0x00]),
      new Uint8Array([0x66]),
      new Uint8Array([0xfb, 0xff, 0xfe]),
      new Uint8Array(Array.from({ length: 32 }, (_, index) => (index * 37 + 11) & 0xff)),
    ];
    for (const bytes of vectors) {
      const encoded = base64UrlEncode(bytes);
      expect(encoded).toMatch(/^[A-Za-z0-9_-]*$/);
      expect(encoded).not.toContain("=");
      expect(encoded).not.toContain("+");
      expect(encoded).not.toContain("/");
      expect(Array.from(base64UrlDecode(encoded))).toEqual(Array.from(bytes));
    }
    expect(base64UrlEncode(new Uint8Array([0xfb, 0xff, 0xfe]))).toBe("-__-");
    expect(base64UrlDecode("").length).toBe(0);
  });

  it("rejects non-canonical input", () => {
    expectDpopError(() => base64UrlDecode("a"), DPOP_ERROR_CODES.invalidInput);
    expectDpopError(() => base64UrlDecode("ab+"), DPOP_ERROR_CODES.invalidInput);
    expectDpopError(() => base64UrlDecode("ab="), DPOP_ERROR_CODES.invalidInput);
    expectDpopError(() => base64UrlDecode("ab cd"), DPOP_ERROR_CODES.invalidInput);
    // "ab" leaves non-zero trailing bits, which a canonical decoder rejects.
    expectDpopError(() => base64UrlDecode("ab"), DPOP_ERROR_CODES.invalidInput);
  });
});

describe("derEcdsaToJose", () => {
  it("converts DER signatures into verifiable 64-byte JOSE signatures", () => {
    const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
    for (let index = 0; index < 8; index += 1) {
      const message = Buffer.from(`flora dpop signing input ${index}`, "utf8");
      const der = signDetached("sha256", message, {
        key: privateKey,
        dsaEncoding: "der",
      });
      const jose = derEcdsaToJose(new Uint8Array(der));
      expect(jose).toHaveLength(64);
      expect(
        verify("sha256", message, { key: publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(jose)),
      ).toBe(true);
    }
  });

  it("rejects malformed DER", () => {
    const malformed = [
      new Uint8Array([]),
      new Uint8Array([0x30, 0x00]),
      new Uint8Array([0x31, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01]),
      new Uint8Array([0x30, 0x06, 0x02, 0x05, 0x01]),
      new Uint8Array([0x30, 0x06, 0x02, 0x01, 0x81, 0x02, 0x01, 0x01]),
      new Uint8Array([0x30, 0x06, 0x02, 0x01, 0x01, 0x02]),
    ];
    for (const der of malformed) {
      expectDpopError(() => derEcdsaToJose(der), DPOP_ERROR_CODES.invalidInput);
    }
  });
});

describe("dpopJwkThumbprint", () => {
  it("hashes the RFC 7638 canonical JSON in the required key order", async () => {
    // The key and the expected thumbprint are the vector asserted by the Rust verifier
    // (`flora_auth::dpop` thumbprint test), so both sides pin the same bytes.
    const jwk = {
      x: "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs",
      y: "Sa1iS1CMBg9w6u7ZXY0JHrMnaJjCH_bBQq3ZlL8aXaY",
    };
    const canonical =
      '{"crv":"P-256","kty":"EC","x":"NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs","y":"Sa1iS1CMBg9w6u7ZXY0JHrMnaJjCH_bBQq3ZlL8aXaY"}';

    let received = "";
    const thumbprint = await dpopJwkThumbprint(jwk, (input) => {
      received = input;
      return sha256Base64Url(input);
    });

    expect(received).toBe(canonical);
    expect(thumbprint).toBe(sha256Base64Url(canonical));
    expect(thumbprint).toBe("dibnthRjK92LVF9ALI7pjjahH2Xf-jkQ0SWk-N79vRA");
    expect(thumbprint).toMatch(/^[A-Za-z0-9_-]{43}$/);
  });

  it("rejects coordinates that are not 32-byte base64url values", async () => {
    const sha256 = (input: string) => sha256Base64Url(input);
    await expect(
      dpopJwkThumbprint({ x: "AA", y: "MKBCTNIcKUSDii11ySs3526iDZ8AiTo7Tu6KPAqv7D4" }, sha256),
    ).rejects.toMatchObject({ code: DPOP_ERROR_CODES.invalidInput });
    await expect(
      dpopJwkThumbprint({ x: "**", y: "MKBCTNIcKUSDii11ySs3526iDZ8AiTo7Tu6KPAqv7D4" }, sha256),
    ).rejects.toMatchObject({ code: DPOP_ERROR_CODES.invalidInput });
  });
});

describe("normalizeHtu", () => {
  it("mirrors the server normalizer", () => {
    expect(normalizeHtu("HTTPS://API.Flora-S.net:443/api/feed?page=2#top")).toBe(
      "https://api.flora-s.net/api/feed",
    );
    expect(normalizeHtu("http://localhost:8080/x?y=1")).toBe("http://localhost:8080/x");
    expect(normalizeHtu("https://api.flora-s.net")).toBe("https://api.flora-s.net/");
    expect(normalizeHtu("https://api.flora-s.net?x=1")).toBe("https://api.flora-s.net/");
    expect(normalizeHtu("http://api.flora-s.net:80/x#frag")).toBe("http://api.flora-s.net/x");
    expect(normalizeHtu("  https://api.flora-s.net/x  ")).toBe("https://api.flora-s.net/x");
    expect(normalizeHtu("https://[2001:DB8::1]:443/x")).toBe("https://[2001:db8::1]/x");
    expect(normalizeHtu("https://[2001:db8::1]/x")).toBe("https://[2001:db8::1]/x");
  });

  it("rejects relative, malformed, userinfo and non-http(s) values", () => {
    expect(normalizeHtu("/api/feed")).toBeNull();
    expect(normalizeHtu("not a url")).toBeNull();
    expect(normalizeHtu("https://user:pass@host/x")).toBeNull();
    expect(normalizeHtu("ftp://host/x")).toBeNull();
    expect(normalizeHtu("")).toBeNull();
    expect(normalizeHtu("#frag")).toBeNull();
    expect(normalizeHtu("https:///x")).toBeNull();
    expect(normalizeHtu("https://host:abc/x")).toBeNull();
    expect(normalizeHtu("https://host:/x")).toBeNull();
  });
});

describe("signProof", () => {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });

  it("assembles a proof the Rust verifier accepts", async () => {
    const fake = createSigningNative(privateKey, publicKey);
    const dpop = createFloraDpop(fake.native);

    const key = await dpop.ensureKey();
    expect(key.x).toBe(fake.jwk.x);
    expect(key.y).toBe(fake.jwk.y);
    expect(key.jkt).toBe(
      sha256Base64Url(`{"crv":"P-256","kty":"EC","x":"${fake.jwk.x}","y":"${fake.jwk.y}"}`),
    );

    const input: DpopProofInput = {
      htm: " get ",
      htu: "HTTPS://API.Flora-S.net:443/api/feed?page=2#top",
      accessToken: "access-token",
    };
    const token = await dpop.signProof(input);
    const parts = splitProof(token);
    expect(parts.header).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(parts.payload).toMatch(/^[A-Za-z0-9_-]+$/);
    expect(parts.signature).toMatch(/^[A-Za-z0-9_-]+$/);

    const header = decodeJsonPart(parts.header);
    expect(Object.keys(header)).toEqual(["typ", "alg", "jwk"]);
    expect(header.typ).toBe("dpop+jwt");
    expect(header.alg).toBe("ES256");
    expect(Object.keys(header.jwk as Record<string, unknown>)).toEqual([
      "kty",
      "crv",
      "x",
      "y",
    ]);
    expect(header.jwk).toEqual({
      kty: "EC",
      crv: "P-256",
      x: fake.jwk.x,
      y: fake.jwk.y,
    });

    const payload = decodeJsonPart(parts.payload);
    expect(payload.htm).toBe("GET");
    expect(payload.htu).toBe("https://api.flora-s.net/api/feed");
    expect(payload.ath).toBe(sha256Base64Url("access-token"));
    expect(typeof payload.iat).toBe("number");
    expect(Math.abs((payload.iat as number) - Math.floor(Date.now() / 1000))).toBeLessThanOrEqual(
      2,
    );
    expect(payload.jti).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
    );

    const verified = verify(
      "sha256",
      Buffer.from(`${parts.header}.${parts.payload}`, "utf8"),
      { key: publicKey, dsaEncoding: "ieee-p1363" },
      Buffer.from(parts.signature, "base64url"),
    );
    expect(verified).toBe(true);
  });

  it("omits ath when no access token is supplied and normalizes htu", async () => {
    const fake = createSigningNative(privateKey, publicKey);
    const dpop = createFloraDpop(fake.native);

    const token = await dpop.signProof({ htm: "post", htu: "http://localhost:8080/x?y=1" });
    const payload = decodeJsonPart(splitProof(token).payload);
    expect("ath" in payload).toBe(false);
    expect(payload.htm).toBe("POST");
    expect(payload.htu).toBe("http://localhost:8080/x");

    const emptyToken = await dpop.signProof({
      htm: "GET",
      htu: "https://api.flora-s.net/x",
      accessToken: "",
    });
    expect("ath" in decodeJsonPart(splitProof(emptyToken).payload)).toBe(false);
  });
});

describe("validation and failure modes", () => {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });

  it("rejects invalid htm and htu before touching the native signer", async () => {
    const fake = createSigningNative(privateKey, publicKey);
    const dpop = createFloraDpop(fake.native);

    const invalidInputs: DpopProofInput[] = [
      { htm: "GET", htu: "/api/feed" },
      { htm: "GET", htu: "not a url" },
      { htm: "GET", htu: "ftp://host/x" },
      { htm: "GET", htu: "https://user:pass@host/x" },
      { htm: "   ", htu: "https://api.flora-s.net/x" },
    ];
    for (const input of invalidInputs) {
      await expect(dpop.signProof(input)).rejects.toMatchObject({
        code: DPOP_ERROR_CODES.invalidInput,
      });
    }
    expect(fake.calls.sign).toBe(0);
    expect(fake.calls.ensureKey).toBe(0);
  });

  it("reports dpop_unavailable without a native module", async () => {
    const dpop = createFloraDpop(null);
    expect(await dpop.isAvailable()).toBe(false);
    expect(await dpop.deleteKey()).toBe(false);
    await expect(dpop.ensureKey()).rejects.toMatchObject({
      code: DPOP_ERROR_CODES.unavailable,
    });
    await expect(
      dpop.signProof({ htm: "GET", htu: "https://api.flora-s.net/x" }),
    ).rejects.toMatchObject({ code: DPOP_ERROR_CODES.unavailable });
  });

  it("maps native error codes without leaking native text", async () => {
    const fake = createSigningNative(privateKey, publicKey);
    fake.native.sign = async () => {
      throw Object.assign(new Error("keystore failure at /data/user/0/secret"), {
        code: "dpop_key_missing",
      });
    };
    const dpop = createFloraDpop(fake.native);

    try {
      await dpop.signProof({ htm: "GET", htu: "https://api.flora-s.net/x" });
      throw new Error("expected a FloraDpopError");
    } catch (error) {
      expect(error).toBeInstanceOf(FloraDpopError);
      const dpopError = error as FloraDpopError;
      expect(dpopError.code).toBe(DPOP_ERROR_CODES.keyMissing);
      expect(dpopError.message).not.toContain("keystore failure");
      expect(dpopError.message).not.toContain("/data/user");
    }
  });

  it("keeps the default instance inert without the native module", async () => {
    expect(await isDpopAvailable()).toBe(false);
    await expect(ensureDpopKey()).rejects.toMatchObject({
      code: DPOP_ERROR_CODES.unavailable,
    });
    await expect(
      signDpopProof({ htm: "GET", htu: "https://api.flora-s.net/x" }),
    ).rejects.toMatchObject({ code: DPOP_ERROR_CODES.unavailable });
    expect(await deleteDpopKey()).toBe(false);
  });
});

describe("newProofId", () => {
  it("returns RFC 4122 version 4 identifiers", () => {
    const pattern = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
    for (let index = 0; index < 1000; index += 1) {
      expect(newProofId()).toMatch(pattern);
    }
  });

  it("does not repeat identifiers", () => {
    const ids = new Set<string>();
    for (let index = 0; index < 1000; index += 1) {
      ids.add(newProofId());
    }
    expect(ids.size).toBe(1000);
  });
});
