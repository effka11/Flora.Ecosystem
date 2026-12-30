import { describe, expect, it } from "vitest";

import {
  filterV2IdentityWarnings,
  isV2IdentityWarningForPeer,
  mergeV2IdentityWarning,
} from "./v2_chat_warnings";
import {
  V2_IDENTITY_WARNING_LIMIT,
  type V2IdentityWarning,
} from "./v2_identity_warnings";

const PEER = "11111111-1111-4111-8111-111111111111";
const OTHER_PEER = "22222222-2222-4222-8222-222222222222";
const DEVICE = "99999999-9999-4999-8999-999999999999";
const OTHER_DEVICE = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

function warning(
  peerUserUuid: string = PEER,
  senderDeviceUuid: string = DEVICE,
  kind: V2IdentityWarning["kind"] = "firstContact",
): V2IdentityWarning {
  return { peerUserUuid, senderDeviceUuid, kind };
}

function peerAt(index: number): string {
  return `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`;
}

describe("isV2IdentityWarningForPeer", () => {
  it("compares the peer case-insensitively and ignores surrounding whitespace", () => {
    const recorded = warning(` ${PEER.toUpperCase()} `);

    expect(isV2IdentityWarningForPeer(recorded, `\n${PEER}\t`)).toBe(true);
    expect(isV2IdentityWarningForPeer(warning(PEER), ` ${PEER.toUpperCase()} `)).toBe(true);
  });

  it("rejects a warning of another peer", () => {
    expect(isV2IdentityWarningForPeer(warning(OTHER_PEER), PEER)).toBe(false);
  });

  it("never matches a blank peer", () => {
    expect(isV2IdentityWarningForPeer(warning(PEER), "   ")).toBe(false);
    expect(isV2IdentityWarningForPeer(warning(PEER), "")).toBe(false);
  });
});

describe("mergeV2IdentityWarning", () => {
  it("appends new warnings in order", () => {
    const first = warning(PEER, DEVICE, "firstContact");
    const second = warning(PEER, DEVICE, "rebind");

    const merged = mergeV2IdentityWarning(mergeV2IdentityWarning([], first), second);

    expect(merged).toEqual([first, second]);
  });

  it("returns the same array reference for a duplicate after normalization", () => {
    const first = warning(PEER, DEVICE, "firstContact");
    const second = warning(PEER, DEVICE, "rebind");
    const current: readonly V2IdentityWarning[] = [first, second];

    const merged = mergeV2IdentityWarning(
      current,
      warning(` ${PEER.toUpperCase()} `, `\t${DEVICE.toUpperCase()} `, "firstContact"),
    );

    expect(merged).toBe(current);
    expect(merged).toEqual([first, second]);
  });

  it("keeps different sender devices and kinds of one peer apart", () => {
    const merged = mergeV2IdentityWarning(
      mergeV2IdentityWarning([], warning(PEER, DEVICE, "firstContact")),
      warning(PEER, OTHER_DEVICE, "firstContact"),
    );
    const withRebind = mergeV2IdentityWarning(merged, warning(PEER, DEVICE, "rebind"));

    expect(withRebind).toHaveLength(3);
  });

  it("caps the list and drops the oldest warnings first", () => {
    let merged: readonly V2IdentityWarning[] = [];
    for (let index = 1; index <= V2_IDENTITY_WARNING_LIMIT + 1; index += 1) {
      merged = mergeV2IdentityWarning(merged, warning(peerAt(index)));
    }

    expect(merged).toHaveLength(V2_IDENTITY_WARNING_LIMIT);
    expect(merged[0].peerUserUuid).toBe(peerAt(2));
    expect(merged[merged.length - 1].peerUserUuid).toBe(peerAt(V2_IDENTITY_WARNING_LIMIT + 1));
  });

  it("does not mutate the current array", () => {
    const current: readonly V2IdentityWarning[] = Object.freeze([
      warning(PEER, DEVICE, "firstContact"),
    ]);

    const merged = mergeV2IdentityWarning(current, warning(PEER, DEVICE, "rebind"));

    expect(merged).toHaveLength(2);
    expect(current).toEqual([warning(PEER, DEVICE, "firstContact")]);
  });
});

describe("filterV2IdentityWarnings", () => {
  it("keeps only the peer's warnings in their original order", () => {
    const first = warning(PEER, DEVICE, "firstContact");
    const foreign = warning(OTHER_PEER);
    const second = warning(PEER, DEVICE, "rebind");
    const blank = warning("   ");

    const filtered = filterV2IdentityWarnings(
      [first, foreign, second, blank],
      ` ${PEER.toUpperCase()} `,
    );

    expect(filtered).toEqual([first, second]);
  });

  it("returns the same array reference when nothing is filtered out", () => {
    const warnings: readonly V2IdentityWarning[] = [
      warning(PEER, DEVICE, "firstContact"),
      warning(PEER, DEVICE, "rebind"),
    ];

    expect(filterV2IdentityWarnings(warnings, PEER)).toBe(warnings);
    expect(filterV2IdentityWarnings([], PEER)).toEqual([]);
  });

  it("answers an empty list for a blank peer", () => {
    const warnings: readonly V2IdentityWarning[] = [warning(PEER)];

    expect(filterV2IdentityWarnings(warnings, "   ")).toEqual([]);
    expect(filterV2IdentityWarnings(warnings, "")).toEqual([]);
  });
});
