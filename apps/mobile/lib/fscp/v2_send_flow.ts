/**
 * Upload side of the FCS-2 persisted outbox (`FCS2-5b`, mobile slice 89a).
 *
 * One call composes a v2 text DM through an injected {@link V2TextSendFlowSender}, hands the exact
 * `fscp2:` wire to an injected transport and reports every attempt outcome to the native kernel
 * retry policy behind `FscpV2Host.sendRetry` (`products/fscp/crates/fscp_client/src/v2/outbound.rs`,
 * `fscp_v2.md` §7.16a).
 *
 * No protocol decision lives here: the kernel says whether the stored wire is resent
 * byte-for-byte, whether the envelope is rebuilt under a fresh `messageUuid`, or whether the send
 * stops. This module only keeps its own budgets, honours the action and maps the final state to
 * `sent` / `pending` / `rejected`.
 *
 * Invariants:
 * - one `messageUuid` never carries two wires: a transport retry resends the kernel's stored bytes
 *   and never re-signs;
 * - a stale recipient set is answered with a new `messageUuid`, never with the old wire;
 * - every report carries a fresh `regeneratedMessageUuid`, so a rebuild cannot reuse the id it
 *   replaces;
 * - a `sendRetry` failure is not a server verdict: it propagates and rejects the call.
 *
 * A completed send also records its text in the process-local own-plaintext cache, so the thread
 * can read the own row back without the host (§6.3).
 *
 * No UI, no HTTP adapter, no persistence; the sender, the transport and the clock/id sources are
 * injected, so the layer runs in node vitest and in Hermes.
 */

import { isApiRequestError, isNetworkError, type ApiRequestError } from "@flora/client-core/api";
import type {
  FscpV2SendAttemptOutcome,
  FscpV2SendRetryDto,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { floraNewUuid } from "../flora_uuid";
import { recordV2OwnPlaintext } from "./v2_own_plaintext";
import type { V2TextSendOutcome, V2TextSendParams } from "./v2_send_text";

/** Transport retries of one stored wire after the first upload attempt. */
export const SEND_V2_MAX_TRANSPORT_RETRIES = 2;

/** Fresh compositions allowed after a stale recipient set, the first one included. */
export const SEND_V2_MAX_REBUILDS = 2;

/** First backoff step of a transport retry; it doubles per attempt. */
const SEND_V2_TRANSPORT_BACKOFF_MS = 300;

/** The persisted recipient set is stale: re-read devices and send a new `messageUuid` (§7.8). */
const WIRE_CODE_RECIPIENTS_INCOMPLETE = "messaging.e2e.wire.recipients_incomplete";

/** The one-time pre-key lease the wire names expired: same rebuild as an incomplete set. */
const WIRE_CODE_PREKEY_LEASE_EXPIRED = "messaging.e2e.wire.prekey_lease_expired";

/** The server already stored this `messageUuid` with different bytes (§7.7). */
const WIRE_CODE_MESSAGE_UUID_CONFLICT = "messaging.e2e.wire.message_uuid_conflict";

/** The server runs the v1 body only: the caller degrades to v1 after this record is cleared. */
const WIRE_CODE_UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

/** One-call composition: the caller supplies the wire and the id it was sealed under. */
export type V2TextSendFlowSender = {
  send(params: V2TextSendParams): Promise<V2TextSendOutcome>;
};

/** Upload seam plus the clock and id sources the flow needs. */
export type V2TextSendFlowDeps<T> = Readonly<{
  uploadWire: (wire: string) => Promise<T>;
  /** Delay between transport retries; defaults to a `setTimeout` promise. */
  sleep?: (ms: number) => Promise<void>;
  /** `clientCreatedAt` source of a rebuilt composition; defaults to the current instant. */
  nowIso?: () => string;
  /** `messageUuid`/`messageKeyId` source of a rebuild; defaults to {@link floraNewUuid} (v7). */
  newUuid?: () => string;
  /** Record the acked plaintext into the encrypted account history; best-effort. */
  captureHistory?: (ownerUserUuid: string, wire: string, plaintext: unknown) => void;
}>;

/** Outcome of one send: uploaded, kept for a later retry, or refused. */
export type V2TextSendFlowResult<T> =
  | Readonly<{ kind: "sent"; sent: T; messageUuid: string }>
  | Readonly<{ kind: "pending"; messageUuid: string; wire: string; createdAt: string }>
  | Readonly<{ kind: "rejected"; code: string; status: number; message: string }>;

/** A private decision of one upload loop; `rebuild` restarts the outer composition. */
type UploadDecision<T> =
  | V2TextSendFlowResult<T>
  | Readonly<{ kind: "rebuild"; newMessageUuid: string }>;

function defaultSleep(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** A server refusal becomes a rejection that keeps the server's own code and text. */
function rejectedFromApiError(error: ApiRequestError): V2TextSendFlowResult<never> {
  return {
    kind: "rejected",
    code: error.code ?? "rejected",
    status: error.status,
    message: error.message,
  };
}

/** The two codes that mean "the persisted recipient set must be rebuilt" (§7.8). */
function isRecipientSetStaleCode(code: string | null | undefined): boolean {
  return code === WIRE_CODE_RECIPIENTS_INCOMPLETE || code === WIRE_CODE_PREKEY_LEASE_EXPIRED;
}

/** A fresh composition: a new `messageUuid`, a new `messageKeyId` and a new `clientCreatedAt`. */
function rebuiltParams(
  params: V2TextSendParams,
  messageUuid: string,
  messageKeyId: string,
  clientCreatedAt: string,
): V2TextSendParams {
  return { ...params, messageUuid, messageKeyId, clientCreatedAt };
}

/** The `pending` result built from what the kernel kept, or from the last wire handed out. */
function pendingResult<T>(
  messageUuid: string,
  wire: string,
  createdAt: string,
): V2TextSendFlowResult<T> {
  return { kind: "pending", messageUuid, wire, createdAt };
}

/**
 * Compose, upload and retry one v2 text DM until it is acked, refused or kept for later.
 *
 * The composition is repeated only when the kernel answers `rebuild` (stale recipient set) and
 * the {@link SEND_V2_MAX_REBUILDS} budget is left; every other rejection ends the call. Within one
 * composition the transport is retried on network failures only, always with the `wire` the kernel
 * persisted and with a doubling backoff.
 *
 * The returned `pending` carries the `messageUuid` and `wire` the kernel persisted (or the last
 * wire the transport saw) plus the `clientCreatedAt` that wire carries, so a later resume can
 * resend the same bytes.
 */
export function createV2TextSendFlow<T>(
  sender: V2TextSendFlowSender,
  host: Pick<FscpV2Host, "sendRetry">,
  deps: V2TextSendFlowDeps<T>,
): { sendWithRetry(params: V2TextSendParams): Promise<V2TextSendFlowResult<T>> } {
  const sleep = deps.sleep ?? defaultSleep;
  const nowIso = deps.nowIso ?? (() => new Date().toISOString());
  const newUuid = deps.newUuid ?? floraNewUuid;
  const uploadWire = deps.uploadWire;

  const sendWithRetry = async (
    params: V2TextSendParams,
  ): Promise<V2TextSendFlowResult<T>> => {
    const owner = params.ownerUserUuid;

    let current = params;
    let rebuilds = 0;

    /**
     * Report one attempt outcome; the kernel decides, this layer honours the decision.
     *
     * `regeneratedMessageUuid` is consumed by a `recipientsIncomplete` decision, and it is always
     * fresh, so a rebuild can never reuse the `messageUuid` it replaces.
     */
    const report = (
      messageUuid: string,
      outcome: FscpV2SendAttemptOutcome,
    ): Promise<FscpV2SendRetryDto> =>
      host.sendRetry({
        ownerUserUuid: owner,
        messageUuid,
        outcome,
        regeneratedMessageUuid: newUuid(),
      });

    /** Upload `messageUuid`'s wire and its retries; returns a result or a request to compose again. */
    const upload = async (
      messageUuid: string,
      wire: string,
    ): Promise<UploadDecision<T>> => {
      let retries = 0;
      let outgoing = wire;
      for (;;) {
        let sent: T;
        try {
          sent = await uploadWire(outgoing);
        } catch (error) {
          if (isNetworkError(error)) {
            const action = await report(messageUuid, "transportFailure");
            if (action.action !== "retryPersistedWire" || action.wire === null) {
              // The kernel stopped retrying a wire it still holds: keep what was last sent.
              return pendingResult(action.messageUuid, outgoing, current.clientCreatedAt);
            }
            if (retries >= SEND_V2_MAX_TRANSPORT_RETRIES) {
              return pendingResult(action.messageUuid, action.wire, current.clientCreatedAt);
            }
            await sleep(SEND_V2_TRANSPORT_BACKOFF_MS * 2 ** retries);
            retries += 1;
            outgoing = action.wire;
            continue;
          }
          if (isApiRequestError(error)) {
            if (isRecipientSetStaleCode(error.code)) {
              const action = await report(messageUuid, "recipientsIncomplete");
              if (
                action.action === "rebuild" &&
                action.newMessageUuid !== null &&
                rebuilds < SEND_V2_MAX_REBUILDS
              ) {
                return { kind: "rebuild", newMessageUuid: action.newMessageUuid };
              }
              return rejectedFromApiError(error);
            }
            if (error.code === WIRE_CODE_UNSUPPORTED_SUITE) {
              // The caller falls back to v1; clearing the record like an ack keeps the outbox from
              // collecting an entry a resume could only resend into another rejection.
              await report(messageUuid, "acked");
              return rejectedFromApiError(error);
            }
            const outcome: FscpV2SendAttemptOutcome =
              error.code === WIRE_CODE_MESSAGE_UUID_CONFLICT ? "messageUuidConflict" : "rejected";
            await report(messageUuid, outcome);
            return rejectedFromApiError(error);
          }
          // Neither a transport verdict nor a server verdict: nothing the kernel can decide on.
          return { kind: "rejected", code: "unknown", status: 0, message: errorMessage(error) };
        }

        // The server accepted this wire; remember the own plaintext even if the kernel
        // report below throws, so the own row stays readable after a reload.
        recordV2OwnPlaintext(owner, {
          messageUuid,
          wire: outgoing,
          text: current.text,
          createdAt: current.clientCreatedAt,
        });
        try {
          deps.captureHistory?.(owner, outgoing, {
            type: "blocks",
            version: 1,
            blocks: [{ kind: "text", body: current.text }],
            clientCreatedAt: current.clientCreatedAt,
            ...(current.replyTo !== undefined ? { replyTo: current.replyTo } : {}),
          });
        } catch {
          // History capture must never turn a successful send into a failure.
        }
        await report(messageUuid, "acked");
        return { kind: "sent", sent, messageUuid };
      }
    };

    for (;;) {
      let outcome: V2TextSendOutcome;
      try {
        outcome = await sender.send(current);
      } catch (error) {
        // Nothing is signed or persisted yet, so there is no outbox record to report on.
        return { kind: "rejected", code: "unknown", status: 0, message: errorMessage(error) };
      }

      if (outcome.kind === "bundle") {
        return { kind: "rejected", code: "fscp.v2.bundle", status: 0, message: outcome.reason };
      }

      if (outcome.kind === "rejected") {
        if (isRecipientSetStaleCode(outcome.code) && rebuilds < SEND_V2_MAX_REBUILDS) {
          // The composition failed before a wire existed, so the rebuild needs no kernel report.
          rebuilds += 1;
          current = rebuiltParams(current, newUuid(), newUuid(), nowIso());
          continue;
        }
        return {
          kind: "rejected",
          code: outcome.code ?? `fscp.v2.${outcome.stage}`,
          status: outcome.status,
          message: outcome.stage,
        };
      }

      const decision = await upload(outcome.messageUuid, outcome.wire);
      if (decision.kind !== "rebuild") return decision;
      rebuilds += 1;
      current = rebuiltParams(current, decision.newMessageUuid, newUuid(), nowIso());
    }
  };

  return { sendWithRetry };
}
