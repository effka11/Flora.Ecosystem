/**
 * Upload side of the FCS-2 persisted outbox (`FCS2-5a`, web slice 14a).
 *
 * One call composes a v2 DM ({@link sendV2Dm}), hands the exact `fscp2:` wire to an injected
 * transport and reports every attempt outcome to the kernel retry policy behind
 * `FscpV2Facade.retryPendingSend` (`products/fscp/crates/fscp_client/src/v2/outbound.rs`).
 *
 * No protocol decision lives here: the kernel says whether the stored wire is resent
 * byte-for-byte, whether the envelope is rebuilt under a fresh `messageUuid`, or whether the send
 * stops. This module only keeps its own budgets, honours the action and finishes the store
 * (`persist`) after every decision.
 *
 * Invariants (`fscp_v2.md` §7.16a, D37/D59):
 * - one `messageUuid` never carries two wires: a transport retry resends the stored bytes and
 *   never re-signs;
 * - a stale recipient set is answered with a new `messageUuid`, never with the old wire;
 * - `clearStored`/`rebuild` leave no record behind, `fail` keeps it, so a failure the caller sees
 *   as `pending` stays retryable after a reload; an unsupported suite is cleared like an ack
 *   because the caller degrades to v1 and the v2 record can never be retried.
 *
 * A store failure in `retryPendingSendV2` (or in `persist`) propagates as a rejection: it is not a
 * server verdict and must not be reported as one.
 */

import { isApiRequestError, isNetworkError, type ApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2SendAttemptOutcome,
} from "@flora/client-core/fscp/v2";
import { floraNewUuid } from "../flora_uuid";
import type { MsgSentMessageDto } from "../messaging_api";
import { retryPendingSendV2 } from "./v2_facade";
import { sendV2Dm, type SendV2DmDeps, type SendV2DmParams } from "./v2_send_message";

/** Transport retries of one stored wire after the first upload attempt. */
export const SEND_V2_MAX_TRANSPORT_RETRIES = 2;

/** Fresh compositions allowed after a stale recipient set, the first one included. */
export const SEND_V2_MAX_REBUILDS = 2;

/** First backoff step of a transport retry; it doubles per attempt. */
const SEND_V2_TRANSPORT_BACKOFF_MS = 300;

/** The persisted recipient set is stale: re-read devices and send a new `messageUuid` (§7.8). */
const WIRE_CODE_RECIPIENTS_INCOMPLETE = "messaging.e2e.wire.recipients_incomplete";

/** The one-time pre-key lease the wire names expired: same rebuild as an incomplete set (§7 step 10). */
const WIRE_CODE_PREKEY_LEASE_EXPIRED = "messaging.e2e.wire.prekey_lease_expired";

/** The server already stored this `messageUuid` with different bytes (§7.7). */
const WIRE_CODE_MESSAGE_UUID_CONFLICT = "messaging.e2e.wire.message_uuid_conflict";

/**
 * The server runs the v1 body only: this v2 wire can never be accepted, so its record is moot.
 *
 * The caller falls back to a v1 wire; clearing the record like an ack keeps the outbox from
 * collecting entries a resume could only resend into another rejection.
 */
const WIRE_CODE_UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

/** Reverse of {@link FSCP_V2_FACADE_ERROR_CODES}: numeric handle code to its stable name. */
const FACADE_ERROR_NAMES: ReadonlyMap<number, string> = new Map(
  Object.entries(FSCP_V2_FACADE_ERROR_CODES).map(([name, code]) => [code, name] as const),
);

/** Upload one exact wire and return what the server answered. */
export type SendV2DmTransport = (wire: string) => Promise<MsgSentMessageDto>;

/** Composition seams plus the transport and the clock/id sources the flow needs. */
export type SendV2DmFlowDeps = SendV2DmDeps & {
  sendWire: SendV2DmTransport;
  /** Delay between transport retries; defaults to a `setTimeout` promise. */
  sleep?: (ms: number) => Promise<void>;
  /** `createdAt` source of a rebuilt composition; defaults to the current instant. */
  nowIso?: () => string;
  /** `messageUuid`/`messageKeyId` source of a rebuild; defaults to {@link floraNewUuid}. */
  newUuid?: () => string;
  /** Record the acked plaintext into the encrypted account history; best-effort. */
  captureHistory?: (ownerUserUuid: string, wire: string, plaintext: unknown) => void;
};

/** Outcome of one send: uploaded, kept for a later retry, or refused. */
export type SendV2DmFlowResult =
  | { kind: "sent"; sent: MsgSentMessageDto }
  | { kind: "pending"; messageUuid: string; wire: string; createdAt: string }
  | { kind: "rejected"; code: string; status: number; message: string };

/** A private decision of one upload loop; `rebuild` restarts the outer composition. */
type UploadDecision = SendV2DmFlowResult | { kind: "rebuild"; newMessageUuid: string };

function defaultSleep(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Stable rejection code of a facade failure: `fscp.v2.<lowercased code name>`.
 *
 * A `null` code (load/ABI failure) and a code newer than this wrapper share the `fscp.v2.unknown`
 * bucket, so the caller always gets a machine-readable value.
 */
function facadeRejectionCode(code: number | null): string {
  const name = code === null ? undefined : FACADE_ERROR_NAMES.get(code);
  return name === undefined ? "fscp.v2.unknown" : `fscp.v2.${name.toLowerCase()}`;
}

/** A server refusal becomes a rejection that keeps the server's own code and text. */
function rejectedFromApiError(error: ApiRequestError): SendV2DmFlowResult {
  return {
    kind: "rejected",
    code: error.code ?? "rejected",
    status: error.status,
    message: error.message,
  };
}

/** Every failure that is not a transport verdict: no outbox record is reported on. */
function rejectionOf(error: unknown): SendV2DmFlowResult {
  if (isApiRequestError(error)) return rejectedFromApiError(error);
  if (error instanceof FscpV2FacadeError) {
    return {
      kind: "rejected",
      code: facadeRejectionCode(error.code),
      status: 0,
      message: error.message,
    };
  }
  return { kind: "rejected", code: "unknown", status: 0, message: errorMessage(error) };
}

/** The two codes that mean "the persisted recipient set must be rebuilt" (§7.8, §7 step 10). */
function isRecipientSetStale(error: ApiRequestError): boolean {
  return (
    error.code === WIRE_CODE_RECIPIENTS_INCOMPLETE || error.code === WIRE_CODE_PREKEY_LEASE_EXPIRED
  );
}

/** A fresh composition: a new `messageUuid`, a new `messageKeyId` and a new `createdAt`. */
function rebuiltParams(
  params: SendV2DmParams,
  messageUuid: string,
  messageKeyId: string,
  createdAt: string,
): SendV2DmParams {
  return { ...params, messageUuid, messageKeyId, createdAt };
}

/** The `pending` result built from what the kernel kept, or from the last wire handed out. */
function pendingResult(
  messageUuid: string,
  wire: string,
  createdAt: string,
): SendV2DmFlowResult {
  return { kind: "pending", messageUuid, wire, createdAt };
}

/**
 * Compose, upload and retry one v2 DM until it is acked, refused or kept for later.
 *
 * The composition is repeated only when the kernel answers `rebuild` (stale recipient set) and the
 * {@link SEND_V2_MAX_REBUILDS} budget is left; every other rejection ends the call. Within one
 * composition the transport is retried on network failures only, always with `action.wire` from
 * the kernel and with a doubling backoff.
 *
 * The returned `pending` carries the `messageUuid` and `wire` the kernel persisted (or the last
 * wire the transport saw) plus the `createdAt` that wire carries, so a later resume can resend the
 * same bytes.
 */
export async function sendV2DmWithRetry(
  params: SendV2DmParams,
  deps: SendV2DmFlowDeps,
): Promise<SendV2DmFlowResult> {
  const nowIso = deps.nowIso ?? (() => new Date().toISOString());
  const newUuid = deps.newUuid ?? floraNewUuid;
  const sleep = deps.sleep ?? defaultSleep;
  const owner = params.ownerUserUuid;
  const sendWire = deps.sendWire;

  let current = params;
  let rebuilds = 0;

  /**
   * Report one attempt outcome; the kernel decides, this layer persists the decision.
   *
   * `regeneratedMessageUuid` is only consumed by a `recipientsIncomplete` decision, and it is
   * always fresh, so a rebuild can never reuse the `messageUuid` it replaces.
   */
  const report = (messageUuid: string, outcome: FscpV2SendAttemptOutcome) =>
    retryPendingSendV2(owner, messageUuid, outcome, newUuid());

  /** Upload `wire` and its retries; returns a result or a request to compose again. */
  const upload = async (wire: string): Promise<UploadDecision> => {
    let retries = 0;
    let outgoing = wire;
    for (;;) {
      let sent: MsgSentMessageDto;
      try {
        sent = await sendWire(outgoing);
      } catch (error) {
        if (isNetworkError(error)) {
          const action = await report(current.messageUuid, "transportFailure");
          if (action.action !== "retryPersistedWire") {
            // The kernel stopped retrying a wire it still holds: keep what was last sent.
            return pendingResult(current.messageUuid, outgoing, current.createdAt);
          }
          if (retries >= SEND_V2_MAX_TRANSPORT_RETRIES) {
            return pendingResult(action.messageUuid, action.wire, current.createdAt);
          }
          await sleep(SEND_V2_TRANSPORT_BACKOFF_MS * 2 ** retries);
          retries += 1;
          outgoing = action.wire;
          continue;
        }
        if (isApiRequestError(error)) {
          if (isRecipientSetStale(error)) {
            const action = await report(current.messageUuid, "recipientsIncomplete");
            if (action.action === "rebuild" && rebuilds < SEND_V2_MAX_REBUILDS) {
              return { kind: "rebuild", newMessageUuid: action.newMessageUuid };
            }
            return rejectedFromApiError(error);
          }
          if (error.code === WIRE_CODE_UNSUPPORTED_SUITE) {
            await report(current.messageUuid, "acked");
            return rejectedFromApiError(error);
          }
          const outcome: FscpV2SendAttemptOutcome =
            error.code === WIRE_CODE_MESSAGE_UUID_CONFLICT ? "messageUuidConflict" : "rejected";
          await report(current.messageUuid, outcome);
          return rejectedFromApiError(error);
        }
        // Neither a transport verdict nor a server verdict: nothing the kernel can decide on.
        return rejectionOf(error);
      }

      try {
        deps.captureHistory?.(owner, outgoing, current.plaintext);
      } catch {
        // History capture must never turn a successful send into a failure.
      }
      await report(current.messageUuid, "acked");
      return { kind: "sent", sent };
    }
  };

  for (;;) {
    let wire: string;
    try {
      wire = await sendV2Dm(current, deps);
    } catch (error) {
      // Nothing is signed or persisted yet, so a stale set is rebuilt without a kernel call.
      if (
        isApiRequestError(error) &&
        isRecipientSetStale(error) &&
        rebuilds < SEND_V2_MAX_REBUILDS
      ) {
        rebuilds += 1;
        current = rebuiltParams(current, newUuid(), newUuid(), nowIso());
        continue;
      }
      return rejectionOf(error);
    }

    const decision = await upload(wire);
    if (decision.kind !== "rebuild") return decision;
    rebuilds += 1;
    current = rebuiltParams(current, decision.newMessageUuid, newUuid(), nowIso());
  }
}
