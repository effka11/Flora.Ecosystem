import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { resolveThreadWireSender } from "./v2_thread_pins";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const VIEWER_DEVICE = "33333333-3333-4333-8333-333333333333";
const PEER_DEVICE = "44444444-4444-4444-8444-444444444444";

function base64UrlOf(json: string): string {
  return btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function wireOf(value: unknown): string {
  return `fscp2:${base64UrlOf(JSON.stringify(value))}`;
}

function resolveForPeer(wire: string, isFromMe = false) {
  return resolveThreadWireSender({
    wire,
    isFromMe,
    viewerUserUuid: VIEWER,
    peerUserUuid: PEER,
  });
}

describe("resolveThreadWireSender", () => {
  it("leaves non-v2 wires to the v1 path", () => {
    assert.deepEqual(resolveForPeer("fscp1:AAECAwQFBgc"), { kind: "v1" });
    assert.deepEqual(resolveForPeer("fscpg1:AAECAwQFBgc"), { kind: "v1" });
    assert.deepEqual(resolveForPeer("not-a-wire"), { kind: "v1" });
  });

  it("fails closed on an fscp2 wire without readable sender facts", () => {
    assert.deepEqual(resolveForPeer("fscp2:"), { kind: "invalid" });
    assert.deepEqual(resolveForPeer("fscp2:!!not-base64!!"), { kind: "invalid" });
    assert.deepEqual(resolveForPeer(`fscp2:${base64UrlOf("not json")}`), { kind: "invalid" });
  });

  it("pins an inbound v2 wire to the peer and its sender device", () => {
    const wire = wireOf({ senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE });

    assert.deepEqual(resolveForPeer(wire), {
      kind: "v2",
      senderUserUuid: PEER,
      senderDeviceUuid: PEER_DEVICE,
    });
  });

  it("fails closed when an inbound v2 wire comes from the viewer", () => {
    const wire = wireOf({ senderUserUuid: VIEWER, senderDeviceUuid: VIEWER_DEVICE });

    assert.deepEqual(resolveForPeer(wire), { kind: "invalid" });
  });

  it("pins an own v2 wire to the viewer and its sender device", () => {
    const wire = wireOf({ senderUserUuid: VIEWER, senderDeviceUuid: VIEWER_DEVICE });

    assert.deepEqual(resolveForPeer(wire, true), {
      kind: "v2",
      senderUserUuid: VIEWER,
      senderDeviceUuid: VIEWER_DEVICE,
    });
  });

  it("fails closed when an own v2 wire comes from the peer", () => {
    const wire = wireOf({ senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE });

    assert.deepEqual(resolveForPeer(wire, true), { kind: "invalid" });
  });

  it("normalizes case and whitespace on both sides of the comparison", () => {
    const inbound = wireOf({
      senderUserUuid: `  ${PEER.toUpperCase()}\t`,
      senderDeviceUuid: ` ${PEER_DEVICE.toUpperCase()} `,
    });
    assert.deepEqual(
      resolveThreadWireSender({
        wire: `  ${inbound}\r\n`,
        isFromMe: false,
        viewerUserUuid: ` ${VIEWER.toUpperCase()} `,
        peerUserUuid: `\n${PEER.toUpperCase()}  `,
      }),
      {
        kind: "v2",
        senderUserUuid: PEER,
        senderDeviceUuid: PEER_DEVICE.toUpperCase(),
      },
    );

    const own = wireOf({
      senderUserUuid: `${VIEWER.toUpperCase()} `,
      senderDeviceUuid: VIEWER_DEVICE,
    });
    assert.deepEqual(
      resolveThreadWireSender({
        wire: own,
        isFromMe: true,
        viewerUserUuid: `\t${VIEWER.toUpperCase()} `,
        peerUserUuid: PEER,
      }),
      {
        kind: "v2",
        senderUserUuid: VIEWER,
        senderDeviceUuid: VIEWER_DEVICE,
      },
    );
  });

  it("fails closed when the sender device is missing or blank", () => {
    assert.deepEqual(resolveForPeer(wireOf({ senderUserUuid: PEER })), { kind: "invalid" });
    assert.deepEqual(
      resolveForPeer(wireOf({ senderUserUuid: PEER, senderDeviceUuid: "   " })),
      { kind: "invalid" },
    );
  });
});
