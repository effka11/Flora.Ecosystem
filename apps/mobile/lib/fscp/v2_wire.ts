/**
 * Mobile re-export of the FCS-2 (`fscp2:`) wire helpers used by the thread path.
 *
 * The implementation is the TypeScript SoT in `@flora/fscp` (`products/fscp/ts/src/wire_v2.ts`),
 * surfaced through `@flora/client-core/fscp`. This module only keeps the mobile import path stable;
 * web and mobile must not drift into two readers of the same wire.
 */

export {
  isFscpV2WirePayload,
  readV2WireRecipientDevices,
  readV2WireSenderFacts,
  type V2WireRecipientDevice,
  type V2WireSenderFacts,
} from "@flora/client-core/fscp";
