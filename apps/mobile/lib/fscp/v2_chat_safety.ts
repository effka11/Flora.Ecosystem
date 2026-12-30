/**
 * Chat-screen selection and controller for the v2 safety-number modal (mobile slice 143a).
 *
 * The open conversation exposes a peer `fscp2:` wire only through the messages it received, so the
 * selector reads the newest inbound wire from the thread's DTO rows. The controller then binds the
 * `v2_safety_ui` loaders to one conversation: `open` derives the number for the current peer wire,
 * `verify` marks it verified and re-derives so the modal sees fresh state. Nothing is cached, so
 * every call observes the current wire. The controller never throws: the loaders fold every
 * service failure into a view state, and the controller only remaps the verify verdict.
 *
 * No React Native or Expo import here, so the module runs in node vitest and in Hermes.
 */

import type { MsgMessageDto } from "@flora/client-core/contracts";

import {
  loadV2SafetyNumber,
  verifyV2SafetyNumber,
  type V2SafetyService,
  type V2SafetyViewState,
} from "./v2_safety_ui";
import { isFscpV2WirePayload } from "./v2_wire";

/** The two modal actions the screen binds; both resolve and never reject. */
export type V2ChatSafetyController = Readonly<{
  open(): Promise<V2SafetyViewState>;
  verify(): Promise<V2SafetyViewState>;
}>;

/**
 * The newest inbound `fscp2:` wire of a thread.
 *
 * Rows are scanned newest first; own sends and payloads that are blank or not a v2 wire are
 * skipped. The match is trimmed, so the caller passes a wire the service accepts.
 */
export function selectPeerSafetyWire(
  messages: readonly Pick<MsgMessageDto, "isFromMe" | "encryptedPayload">[],
): string | null {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message.isFromMe) {
      continue;
    }
    const wire = message.encryptedPayload.trim();
    if (!isFscpV2WirePayload(wire)) {
      continue;
    }
    return wire;
  }
  return null;
}

/**
 * Bind the safety-number loaders to one conversation.
 *
 * `open` guards blank params before any service call and otherwise returns the loader's state
 * unchanged. `verify` marks the stored number verified and, on success, re-runs `open` so the
 * modal receives the current derived status; the `params` guard is kept and every other verdict
 * is folded into `error`. The peer wire is read on every call, so a rebind is observed without a
 * cache.
 */
export function createV2ChatSafetyController(
  deps: Readonly<{
    service: V2SafetyService;
    conversationUuid: string;
    peerWire: () => string | null;
  }>,
): V2ChatSafetyController {
  const open = async (): Promise<V2SafetyViewState> => {
    const conversationUuid = deps.conversationUuid.trim();
    const peerWire = (deps.peerWire() ?? "").trim();
    if (conversationUuid.length === 0 || peerWire.length === 0) {
      return { kind: "unavailable", reason: "params" };
    }
    return loadV2SafetyNumber(deps.service, { conversationUuid, peerWire });
  };

  const verify = async (): Promise<V2SafetyViewState> => {
    const conversationUuid = deps.conversationUuid.trim();
    const outcome = await verifyV2SafetyNumber(deps.service, conversationUuid);
    if (outcome.kind === "verified") {
      return open();
    }
    if (outcome.kind === "unavailable" && outcome.reason === "params") {
      return { kind: "unavailable", reason: "params" };
    }
    return { kind: "error" };
  };

  return { open, verify };
}
