export type FloraClientIdentity = {
  platform: "android" | "ios" | "web";
  appVersion: string;
};

/** `System.Version` on the server accepts 2–4 numeric components. */
const PARSEABLE_VERSION = /^\d+\.\d+(?:\.\d+){0,2}$/;

/**
 * Strips prerelease/build suffixes (`0.15.0-alpha` → `0.15.0`) so the
 * server-side min-client-version middleware can parse the header instead of
 * skipping it. An unparseable value fails closed as `0.0.0`.
 */
export function parseableClientVersion(raw: string | null | undefined): string {
  const base = (raw ?? "").trim().split(/[-+]/, 1)[0];
  return PARSEABLE_VERSION.test(base) ? base : "0.0.0";
}

/** `X-Flora-Client` identity with the real OS platform and a parseable version. */
export function floraClientIdentity(
  os: string | null | undefined,
  rawVersion: string | null | undefined,
): FloraClientIdentity {
  const platform: FloraClientIdentity["platform"] =
    os === "ios" ? "ios" : os === "android" ? "android" : "web";
  return { platform, appVersion: parseableClientVersion(rawVersion) };
}

/** `X-Flora-Client` value with the real OS platform and a parseable version. */
export function floraClientHeader(
  os: string | null | undefined,
  rawVersion: string | null | undefined,
): string {
  const identity = floraClientIdentity(os, rawVersion);
  return `${identity.platform}/${identity.appVersion}`;
}
