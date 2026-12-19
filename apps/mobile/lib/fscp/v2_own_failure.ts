/**
 * Classifies an own v2 message this device has no recipient key for (FCS-2 DM).
 *
 * A v2 DM wire is sealed for the recipient devices and for the sender's other active devices
 * at send time (`fscp_v2.md` §6.3); the sending device is omitted. A message another own
 * device sent before this device was active therefore carries no `recipients[]` entry for the
 * current device. That row is not a decrypt failure: the content is accepted as unavailable
 * history here (`fscp_v2.md` §18). The classifier checks all four facts from the wire alone:
 * the viewer is the sender, the sender device differs from the current device, and no
 * recipient entry names `(viewer, current device)`.
 *
 * No protocol, storage or React Native import here, so the module runs in node vitest and in
 * Hermes.
 */

import {
  isFscpV2WirePayload,
  readV2WireRecipientDevices,
  readV2WireSenderFacts,
} from "./v2_wire";

/** Own-row facts available to thread and list-preview paths. */
export type V2OwnOtherDeviceInput = Readonly<{
  isFromMe: boolean;
  wire: string | null | undefined;
  viewerUserUuid: string | undefined;
  currentDeviceUuid: string | null | undefined;
}>;

function normalizeId(value: string | null | undefined): string {
  return value?.trim().toLowerCase() ?? "";
}

/**
 * True only for an own `fscp2:` wire sent by a different device without a recipient entry for
 * the current device. Non-v2 or malformed wires, missing ids and own sends from this device all
 * yield `false`, so a genuine decrypt failure keeps its error treatment.
 */
export function isV2OwnMessageFromOtherDevice(input: V2OwnOtherDeviceInput): boolean {
  if (!input.isFromMe) {
    return false;
  }
  const viewer = normalizeId(input.viewerUserUuid);
  const currentDevice = normalizeId(input.currentDeviceUuid);
  const wire = input.wire?.trim();
  if (!viewer || !currentDevice || !wire || !isFscpV2WirePayload(wire)) {
    return false;
  }

  const sender = readV2WireSenderFacts(wire);
  if (sender === null) {
    return false;
  }
  if (normalizeId(sender.senderUserUuid) !== viewer) {
    return false;
  }
  if (normalizeId(sender.senderDeviceUuid) === currentDevice) {
    return false;
  }

  const recipients = readV2WireRecipientDevices(wire);
  if (recipients === null) {
    return false;
  }
  return !recipients.some(
    (recipient) =>
      normalizeId(recipient.userUuid) === viewer &&
      normalizeId(recipient.deviceUuid) === currentDevice,
  );
}
