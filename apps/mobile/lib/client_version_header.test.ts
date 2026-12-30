import { describe, expect, it } from "vitest";
import {
  floraClientHeader,
  floraClientIdentity,
  parseableClientVersion,
} from "./client_version_header";

describe("parseableClientVersion", () => {
  it("strips prerelease and build suffixes", () => {
    expect(parseableClientVersion("0.15.0-alpha")).toBe("0.15.0");
    expect(parseableClientVersion("0.15.0+build.42")).toBe("0.15.0");
    expect(parseableClientVersion("0.15.0-rc.1+45")).toBe("0.15.0");
  });

  it("keeps numeric versions with two to four components", () => {
    expect(parseableClientVersion("1.2")).toBe("1.2");
    expect(parseableClientVersion("1.2.3")).toBe("1.2.3");
    expect(parseableClientVersion("1.2.3.4")).toBe("1.2.3.4");
  });

  it("fails closed for missing or malformed versions", () => {
    expect(parseableClientVersion(undefined)).toBe("0.0.0");
    expect(parseableClientVersion("")).toBe("0.0.0");
    expect(parseableClientVersion("1")).toBe("0.0.0");
    expect(parseableClientVersion("alpha")).toBe("0.0.0");
  });
});

describe("floraClientIdentity", () => {
  it("uses the real platform and a parseable version", () => {
    expect(floraClientIdentity("ios", "1.2.3-alpha")).toEqual({
      platform: "ios",
      appVersion: "1.2.3",
    });
    expect(floraClientIdentity("android", "0.15.0-alpha")).toEqual({
      platform: "android",
      appVersion: "0.15.0",
    });
  });

  it("maps non-mobile platforms to the web identity", () => {
    expect(floraClientIdentity("windows", "1.2.3").platform).toBe("web");
  });

  it("builds the header with a parseable version", () => {
    expect(floraClientHeader("android", "0.15.0-alpha")).toBe("android/0.15.0");
    expect(floraClientHeader(undefined, "1.2.3.4")).toBe("web/1.2.3.4");
  });
});
