"use client";

import { useEffect, useRef } from "react";
import {
  FSCP_BOOTSTRAP_DEVICE_UUID,
  isFscpGroupWirePayload,
  isFscpWirePayload,
  type FscpMessagePlaintext,
} from "@flora/client-core/fscp";
import { FSCP_DECRYPT_ERROR_TEXT } from "@flora/client-core/fscp/wasm";
import { parseDemoPlaintextWire } from "@/lib/dev_local_demo_data";
import { openGroupWire, openThreadEnvelope } from "@/lib/fscp/facade";
import { resolveThreadWireSender } from "@/lib/fscp/v2_thread_pins";
import {
  plaintextThreadKey,
  rememberMessagePlaintext,
  type PlaintextThreadKind,
} from "@/lib/message_plaintext_session_cache";
import {
  planThreadDecryptBatches,
  scheduleDecryptSlice,
  THREAD_DECRYPT_SLICE,
} from "@/lib/thread_plaintext_warm";
import type { MessageThreadItemDto } from "@/lib/social_api";
import {
  markMessagesOpenPlaintextDone,
  noteMessagesOpenDecryptCall,
} from "./messages_open_trace";

const DECRYPT_FAIL_LABEL = FSCP_DECRYPT_ERROR_TEXT;

type DecryptOutcome =
  | { messageUuid: string; wire: string; plain: FscpMessagePlaintext }
  | { messageUuid: string; wire: string; failed: true };

export function needsDecrypt(
  message: MessageThreadItemDto,
  decrypted: Record<string, FscpMessagePlaintext>,
  failed: Record<string, string>,
): boolean {
  if (decrypted[message.messageUuid] || failed[message.messageUuid]) return false;
  const wire = message.encryptedForMe?.trim() ?? "";
  if (!wire || parseDemoPlaintextWire(wire)) return false;
  return isFscpWirePayload(wire) || isFscpGroupWirePayload(wire);
}

async function decryptMessage(
  message: MessageThreadItemDto,
  viewerUserUuid: string,
  peerUserUuid: string,
): Promise<DecryptOutcome | null> {
  const wire = message.encryptedForMe?.trim() ?? "";
  if (!wire) return null;
  const demo = parseDemoPlaintextWire(wire);
  if (demo) return { messageUuid: message.messageUuid, wire, plain: demo };
  if (!isFscpWirePayload(wire) && !isFscpGroupWirePayload(wire)) return null;
  noteMessagesOpenDecryptCall();
  try {
    if (isFscpGroupWirePayload(wire)) {
      const plain = await openGroupWire({
        ownerUserUuid: viewerUserUuid,
        wire,
        viewerUserUuid,
      });
      return { messageUuid: message.messageUuid, wire, plain };
    }
    // The thread decides the expected sender: the peer for an inbound row, the viewer for a
    // self-copy row. A v2 wire pins the sender pair its top-level facts carry, and a pair that
    // names the other side fails closed before the facade sees the wire.
    const resolution = resolveThreadWireSender({
      wire,
      isFromMe: message.isFromMe,
      viewerUserUuid,
      peerUserUuid,
    });
    if (resolution.kind === "invalid") {
      throw new Error("FSCP wire sender does not match the thread side");
    }
    const expectedSenderUserUuid =
      resolution.kind === "v2"
        ? resolution.senderUserUuid
        : message.isFromMe
          ? viewerUserUuid
          : peerUserUuid;
    const plain = await openThreadEnvelope({
      ownerUserUuid: viewerUserUuid,
      wire,
      expectedSenderUserUuid,
      expectedSenderDeviceUuid:
        resolution.kind === "v2" ? resolution.senderDeviceUuid : FSCP_BOOTSTRAP_DEVICE_UUID,
      // Own v2 rows are read from the locally persisted plaintext: the sender is not a recipient
      // of its own send, so receive cannot open them after a reload.
      messageUuid: message.messageUuid,
    });
    return { messageUuid: message.messageUuid, wire, plain };
  } catch {
    return { messageUuid: message.messageUuid, wire, failed: true };
  }
}

function applyOutcomes(
  outcomes: Array<DecryptOutcome | null>,
  threadKey: string | null,
  setDecryptedById: (update: (prev: Record<string, FscpMessagePlaintext>) => Record<string, FscpMessagePlaintext>) => void,
  setDecryptFailById: (update: (prev: Record<string, string>) => Record<string, string>) => void,
): void {
  const plains: Record<string, FscpMessagePlaintext> = {};
  const fails: Record<string, string> = {};
  for (const outcome of outcomes) {
    if (!outcome) continue;
    if ("plain" in outcome) {
      plains[outcome.messageUuid] = outcome.plain;
      if (threadKey) {
        rememberMessagePlaintext(threadKey, outcome.messageUuid, outcome.wire, { text: outcome.plain });
      }
    } else {
      fails[outcome.messageUuid] = DECRYPT_FAIL_LABEL;
      if (threadKey) {
        rememberMessagePlaintext(threadKey, outcome.messageUuid, outcome.wire, { failed: true });
      }
    }
  }
  if (Object.keys(plains).length > 0) {
    setDecryptedById((prev) => ({ ...prev, ...plains }));
  }
  if (Object.keys(fails).length > 0) {
    setDecryptFailById((prev) => ({ ...prev, ...fails }));
  }
}

export function useThreadDecrypt(options: {
  viewerNorm: string;
  threadKind: PlaintextThreadKind | null;
  threadId: string | null;
  messages: MessageThreadItemDto[];
  decryptedById: Record<string, FscpMessagePlaintext>;
  decryptFailById: Record<string, string>;
  setDecryptedById: (
    update: (prev: Record<string, FscpMessagePlaintext>) => Record<string, FscpMessagePlaintext>,
  ) => void;
  setDecryptFailById: (update: (prev: Record<string, string>) => Record<string, string>) => void;
  viewerUserUuid: string;
  /** Whether local E2E keys are unlocked on this device (wasm facade readiness). */
  keysReady: boolean;
  threadFetchedForViewerNorm: string | null;
}): void {
  const decryptedRef = useRef(options.decryptedById);
  const failedRef = useRef(options.decryptFailById);
  const setDecryptedRef = useRef(options.setDecryptedById);
  const setFailedRef = useRef(options.setDecryptFailById);

  const {
    viewerNorm,
    threadKind,
    threadId,
    messages,
    decryptedById,
    decryptFailById,
    setDecryptedById,
    setDecryptFailById,
    viewerUserUuid,
    keysReady,
    threadFetchedForViewerNorm,
  } = options;

  useEffect(() => {
    decryptedRef.current = decryptedById;
    failedRef.current = decryptFailById;
    setDecryptedRef.current = setDecryptedById;
    setFailedRef.current = setDecryptFailById;
  }, [decryptedById, decryptFailById, setDecryptedById, setDecryptFailById]);

  useEffect(() => {
    if (!viewerNorm || !threadKind || !threadId || !viewerUserUuid || !keysReady) return;
    // The facade reads the sealed profile itself, so DM reads also wait for readiness: starting
    // earlier would cache a profile error as a decrypt failure.
    if (!threadFetchedForViewerNorm || threadFetchedForViewerNorm !== viewerNorm) return;
    let cancelled = false;
    const threadKey = plaintextThreadKey(viewerNorm, threadKind, threadId);
    const plan = planThreadDecryptBatches(messages, (message) =>
      needsDecrypt(message, decryptedRef.current, failedRef.current),
    );

    const resolveMany = (batch: MessageThreadItemDto[]) =>
      Promise.all(
        batch.map((message) => decryptMessage(message, viewerUserUuid, threadId)),
      );

    const apply = (outcomes: Array<DecryptOutcome | null>) => {
      if (cancelled) return;
      applyOutcomes(outcomes, threadKey, setDecryptedRef.current, setFailedRef.current);
    };

    const runRest = (batches: MessageThreadItemDto[][], index: number) => {
      if (cancelled || index >= batches.length) {
        if (!cancelled) markMessagesOpenPlaintextDone(threadId);
        return;
      }
      scheduleDecryptSlice(() => {
        if (cancelled) return;
        void resolveMany(batches[index] ?? []).then((outcomes) => {
          apply(outcomes);
          runRest(batches, index + 1);
        });
      });
    };

    void resolveMany(plan.flush).then((outcomes) => {
      apply(outcomes);
      if (plan.restBatches.length === 0) {
        if (!cancelled) markMessagesOpenPlaintextDone(threadId);
        return;
      }
      runRest(plan.restBatches, 0);
    });

    return () => {
      cancelled = true;
    };
  }, [
    keysReady,
    messages,
    threadFetchedForViewerNorm,
    threadId,
    threadKind,
    viewerNorm,
    viewerUserUuid,
  ]);
}

export { THREAD_DECRYPT_SLICE };
