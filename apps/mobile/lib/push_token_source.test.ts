import { describe, expect, it } from "vitest";
import {
  isUsablePushToken,
  normalizePushToken,
  PUSH_TOKEN_MAX_LENGTH,
  resolveDevicePushToken,
  resolvePushToken,
} from "./push_token_source";

const NATIVE_TOKEN = "fcm_native_token_123";
const FALLBACK_TOKEN = "expo_fallback_token_456";

describe("resolvePushToken", () => {
  it("prefers a usable native token over the fallback", () => {
    expect(resolvePushToken({ nativeToken: NATIVE_TOKEN, fallbackToken: FALLBACK_TOKEN })).toBe(
      NATIVE_TOKEN,
    );
  });

  it("returns the native token when no fallback exists", () => {
    expect(resolvePushToken({ nativeToken: NATIVE_TOKEN })).toBe(NATIVE_TOKEN);
    expect(resolvePushToken({ nativeToken: NATIVE_TOKEN, fallbackToken: null })).toBe(NATIVE_TOKEN);
  });

  it("falls back when the native token is missing, blank or malformed", () => {
    for (const nativeToken of [null, undefined, "", "   ", 42, {}]) {
      expect(resolvePushToken({ nativeToken, fallbackToken: FALLBACK_TOKEN })).toBe(
        FALLBACK_TOKEN,
      );
    }
  });

  it("falls back when the native token is oversized or contains control characters", () => {
    expect(
      resolvePushToken({
        nativeToken: "a".repeat(PUSH_TOKEN_MAX_LENGTH + 1),
        fallbackToken: FALLBACK_TOKEN,
      }),
    ).toBe(FALLBACK_TOKEN);
    expect(resolvePushToken({ nativeToken: "token\u0000", fallbackToken: FALLBACK_TOKEN })).toBe(
      FALLBACK_TOKEN,
    );
  });

  it("returns null when neither source yields a token", () => {
    expect(resolvePushToken({})).toBeNull();
    expect(resolvePushToken({ nativeToken: "", fallbackToken: "  " })).toBeNull();
    expect(resolvePushToken({ nativeToken: 7, fallbackToken: {} })).toBeNull();
  });

  it("trims the resolved token", () => {
    expect(resolvePushToken({ nativeToken: `  ${NATIVE_TOKEN}  ` })).toBe(NATIVE_TOKEN);
    expect(resolvePushToken({ fallbackToken: `\n${FALLBACK_TOKEN}\t` })).toBe(FALLBACK_TOKEN);
  });
});

describe("resolveDevicePushToken", () => {
  it("returns a usable native token without calling the fallback reader", async () => {
    let fallbackCalls = 0;
    const token = await resolveDevicePushToken({
      readNative: () => `  ${NATIVE_TOKEN}  `,
      readFallback: () => {
        fallbackCalls += 1;
        return FALLBACK_TOKEN;
      },
    });

    expect(token).toBe(NATIVE_TOKEN);
    expect(fallbackCalls).toBe(0);
  });

  it("calls the fallback reader when the native token is invalid", async () => {
    for (const nativeToken of [null, undefined, "   ", "a".repeat(PUSH_TOKEN_MAX_LENGTH + 1)]) {
      let fallbackCalls = 0;
      const token = await resolveDevicePushToken({
        readNative: () => nativeToken,
        readFallback: async () => {
          fallbackCalls += 1;
          return FALLBACK_TOKEN;
        },
      });

      expect(token).toBe(FALLBACK_TOKEN);
      expect(fallbackCalls).toBe(1);
    }
  });

  it("returns null when both readers yield no usable token", async () => {
    await expect(
      resolveDevicePushToken({
        readNative: () => "",
        readFallback: async () => "\u0000",
      }),
    ).resolves.toBeNull();
  });
});

describe("isUsablePushToken", () => {
  it("accepts a non-empty bounded token", () => {
    expect(isUsablePushToken(NATIVE_TOKEN)).toBe(true);
    expect(isUsablePushToken(`  ${NATIVE_TOKEN}  `)).toBe(true);
    expect(isUsablePushToken("a".repeat(PUSH_TOKEN_MAX_LENGTH))).toBe(true);
  });

  it("rejects blank, oversized, control-character and non-string values", () => {
    expect(isUsablePushToken("")).toBe(false);
    expect(isUsablePushToken("   ")).toBe(false);
    expect(isUsablePushToken("a".repeat(PUSH_TOKEN_MAX_LENGTH + 1))).toBe(false);
    expect(isUsablePushToken("token\u0007")).toBe(false);
    expect(isUsablePushToken("token\u007F")).toBe(false);
    expect(isUsablePushToken(null)).toBe(false);
    expect(isUsablePushToken(undefined)).toBe(false);
    expect(isUsablePushToken(123)).toBe(false);
  });
});

describe("normalizePushToken", () => {
  it("returns the trimmed token for usable input", () => {
    expect(normalizePushToken(` ${NATIVE_TOKEN} `)).toBe(NATIVE_TOKEN);
  });

  it("returns null for unusable input", () => {
    expect(normalizePushToken("")).toBeNull();
    expect(normalizePushToken("  ")).toBeNull();
    expect(normalizePushToken("a".repeat(PUSH_TOKEN_MAX_LENGTH + 1))).toBeNull();
    expect(normalizePushToken("token\u0001")).toBeNull();
    expect(normalizePushToken(false)).toBeNull();
  });
});
