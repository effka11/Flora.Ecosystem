/**
 * Push token source resolution (P7-2 native modules).
 *
 * Android `flora_secure_push` records the FCM registration token in
 * `onNewToken`, so the native copy is authoritative when present: it survives
 * process restarts that happen before the JS runtime asks Firebase again.
 *
 * `expo-notifications` stays as a feature-detected fallback for iOS, dev
 * clients built before the native token bridge and devices where Firebase has
 * not delivered a token yet. The helpers take values or injected readers, so
 * both paths stay testable without native mocks.
 */

export const PUSH_TOKEN_MAX_LENGTH = 4096;

const CONTROL_CHAR_PATTERN = /[\u0000-\u001F\u007F]/;

export type PushTokenSources = {
  nativeToken?: unknown;
  fallbackToken?: unknown;
};

/** Trimmed, non-empty, bounded, control-character-free token or `null`. */
export function normalizePushToken(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || trimmed.length > PUSH_TOKEN_MAX_LENGTH) return null;
  if (CONTROL_CHAR_PATTERN.test(trimmed)) return null;
  return trimmed;
}

export function isUsablePushToken(value: unknown): value is string {
  return normalizePushToken(value) !== null;
}

/** Non-empty native token wins; otherwise the fallback is used as-is. */
export function resolvePushToken({ nativeToken, fallbackToken }: PushTokenSources): string | null {
  return normalizePushToken(nativeToken) ?? normalizePushToken(fallbackToken);
}

export type DevicePushTokenReaders = {
  readNative: () => unknown;
  readFallback: () => unknown | Promise<unknown>;
};

/**
 * Reads the native token first and calls `readFallback` only when the native
 * copy is unusable, so the common Android path never reaches the Expo token API.
 */
export async function resolveDevicePushToken({
  readNative,
  readFallback,
}: DevicePushTokenReaders): Promise<string | null> {
  const nativeToken = normalizePushToken(readNative());
  if (nativeToken) return nativeToken;
  return normalizePushToken(await readFallback());
}
