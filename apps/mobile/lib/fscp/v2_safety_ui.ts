/**
 * Presentation layer for the mobile v2 safety-number modal (`FCS2-5b`, mobile slice 142d).
 *
 * Turns the service outcomes of `v2_safety_service` into one closed view state, renders the
 * 128-character number as sixteen eight-character groups and maps the derived status to the exact
 * Russian copy shown in the chat modal. The layer owns no networking, persistence, protocol or
 * component code: it trims the caller's params, guards blank input before any service call and
 * folds every failure into `error`, so the screen renders any outcome without a try/catch.
 *
 * `formatV2SafetyNumber` is pure; the two loaders only call the injected service seam.
 */

import { FSCP_V2_SAFETY_NUMBER_HEX_LENGTH } from "./v2_safety_number";
import type { createV2SafetyService } from "./v2_safety_service";

/** Modal title shared by the screen and the props-only modal. */
export const V2_SAFETY_TITLE = "Проверка шифрования";

/** Label of the action that marks the shown number verified. */
export const V2_SAFETY_VERIFY_LABEL = "Отметить проверенным";

/** The service seam the modal loaders drive; nothing else of the service leaks into the UI. */
export type V2SafetyService = Pick<
  ReturnType<typeof createV2SafetyService>,
  "derive" | "markVerified"
>;

/** Everything the modal can render: a derived number, one guard reason or a folded failure. */
export type V2SafetyViewState =
  | Readonly<{
      kind: "ready";
      safetyNumber: string;
      groups: string;
      status: "new" | "unchanged" | "changed";
      verified: boolean;
      keyChanged: boolean;
    }>
  | Readonly<{
      kind: "unavailable";
      reason: "params" | "peer-identity" | "own-identity";
    }>
  | Readonly<{ kind: "error" }>;

/** The verdict of marking the stored number verified, with every failure folded. */
export type V2SafetyVerifyViewState =
  | Readonly<{ kind: "verified" }>
  | Readonly<{ kind: "unavailable"; reason: "params" | "no-state" }>
  | Readonly<{ kind: "error" }>;

/** The string body of a valid number; the length check enforces the exact 128 characters. */
const SAFETY_NUMBER_HEX_PATTERN = /^[0-9a-f]+$/;

/** One rendered group of the number: 128 characters become sixteen groups of eight. */
const SAFETY_NUMBER_GROUP_LENGTH = 8;

/**
 * Render the number as sixteen groups of eight characters joined by a single space.
 *
 * The input is trimmed and then must be exactly 128 lowercase hex characters; uppercase, inner
 * whitespace, other lengths and non-hex text answer `null`. Nothing is lowercased or repaired.
 */
export function formatV2SafetyNumber(hex: string): string | null {
  const trimmed = hex.trim();
  if (
    trimmed.length !== FSCP_V2_SAFETY_NUMBER_HEX_LENGTH ||
    !SAFETY_NUMBER_HEX_PATTERN.test(trimmed)
  ) {
    return null;
  }

  const groups: string[] = [];
  for (let offset = 0; offset < trimmed.length; offset += SAFETY_NUMBER_GROUP_LENGTH) {
    groups.push(trimmed.slice(offset, offset + SAFETY_NUMBER_GROUP_LENGTH));
  }
  return groups.join(" ");
}

/**
 * The status line under the number. The changed warning wins over the verified flag: a changed
 * number resets verification in the service, so the user is asked to compare it again.
 */
export function v2SafetyStatusText(
  status: "new" | "unchanged" | "changed",
  verified: boolean,
): string {
  if (status === "changed") {
    return "Код изменился. Возможно, сменилось устройство собеседника.";
  }
  if (status === "unchanged") {
    return verified ? "Код проверен." : "Код совпадает с сохранённым.";
  }
  return "Код ещё не сверяли. Сверьте его по другому каналу.";
}

/**
 * Derive the number and fold the outcome for the modal.
 *
 * Blank params answer `params` without a service call; a service guard keeps its reason; a derived
 * number is formatted into ready state, and a number the formatter cannot read is `error` rather
 * than an exception. Every throw answers `error`, so the caller never needs a try/catch.
 */
export async function loadV2SafetyNumber(
  service: V2SafetyService,
  params: Readonly<{ conversationUuid: string; peerWire: string }>,
): Promise<V2SafetyViewState> {
  const conversationUuid = params.conversationUuid.trim();
  const peerWire = params.peerWire.trim();
  if (conversationUuid.length === 0 || peerWire.length === 0) {
    return { kind: "unavailable", reason: "params" };
  }

  try {
    const outcome = await service.derive({ conversationUuid, peerWire });
    if (outcome.kind === "unavailable") {
      return { kind: "unavailable", reason: outcome.reason };
    }

    const groups = formatV2SafetyNumber(outcome.safetyNumber);
    if (groups === null) {
      return { kind: "error" };
    }

    return {
      kind: "ready",
      safetyNumber: outcome.safetyNumber,
      groups,
      status: outcome.status,
      verified: outcome.verified,
      keyChanged: outcome.keyChanged,
    };
  } catch {
    return { kind: "error" };
  }
}

/**
 * Mark the stored number verified and fold the outcome for the modal.
 *
 * A blank conversation answers `params` without a service call; a service guard keeps its reason;
 * a successful mark is `verified`. Every throw answers `error`.
 */
export async function verifyV2SafetyNumber(
  service: V2SafetyService,
  conversationUuid: string,
): Promise<V2SafetyVerifyViewState> {
  const conversation = conversationUuid.trim();
  if (conversation.length === 0) {
    return { kind: "unavailable", reason: "params" };
  }

  try {
    const outcome = await service.markVerified(conversation);
    if (outcome.kind === "verified") {
      return { kind: "verified" };
    }
    return { kind: "unavailable", reason: outcome.reason };
  } catch {
    return { kind: "error" };
  }
}
