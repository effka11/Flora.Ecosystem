import { readV2WireSenderFacts } from "@flora/client-core/fscp";
import {
  openPreviewEnvelope,
  type FscpMessagePlaintext,
} from "@/lib/fscp/facade";

const BATCH_SIZE = 3;

export type MessagesListPreviewJob = {
  peerUuid: string;
  enc: string;
  msgKey: string;
  /**
   * Sender account of the last message: the viewer for a row the viewer wrote, the peer otherwise.
   *
   * The store gate of an `fscp2:` preview needs the sender pair, and the row itself does not carry
   * it, so the caller derives it from the direction of the last message.
   */
  senderUserUuid: string;
};

type BatchOptions = {
  jobs: MessagesListPreviewJob[];
  viewerNorm: string;
  getLatestMsgKey: (peerUuid: string) => string | null;
  onSuccess: (peerUuid: string, msgKey: string, plain: FscpMessagePlaintext) => void;
  onFail: (peerUuid: string, msgKey: string) => void;
};

export function scheduleMessagesListPreviewBatch(options: BatchOptions): () => void {
  let cancelled = false;
  let queue = [...options.jobs];
  let idleId: number | null = null;
  let timeoutId: ReturnType<typeof setTimeout> | null = null;

  const processBatch = async () => {
    if (cancelled) return;
    const batch = queue.splice(0, BATCH_SIZE);
    if (batch.length === 0) return;

    await Promise.all(
      batch.map(async (job) => {
        if (cancelled) return;
        try {
          // Read-only preview: the row has no signed sender pin, so the preview names the sender
          // pair it can derive (the direction of the row, plus the sender device the wire facts
          // carry). An own `fscp2:` wire resolves through the locally persisted plaintext before
          // the preview decrypt; a peer wire decrypts without persisting replay, session or
          // identity anchor. Rendered threads use the pinned checked read, which is the single
          // durable accept.
          const v2Facts = readV2WireSenderFacts(job.enc);
          const plain = await openPreviewEnvelope({
            ownerUserUuid: options.viewerNorm,
            wire: job.enc,
            v2: {
              senderUserUuid: job.senderUserUuid,
              senderDeviceUuid: v2Facts?.senderDeviceUuid ?? "",
            },
          });
          if (cancelled) return;
          if (options.getLatestMsgKey(job.peerUuid) !== job.msgKey) return;
          options.onSuccess(job.peerUuid, job.msgKey, plain);
        } catch {
          if (cancelled) return;
          if (options.getLatestMsgKey(job.peerUuid) !== job.msgKey) return;
          options.onFail(job.peerUuid, job.msgKey);
        }
      }),
    );

    if (!cancelled && queue.length > 0) scheduleNext();
  };

  const scheduleNext = () => {
    if (cancelled) return;
    if (typeof window !== "undefined" && "requestIdleCallback" in window) {
      idleId = window.requestIdleCallback(() => void processBatch(), { timeout: 2_000 });
      return;
    }
    timeoutId = setTimeout(() => void processBatch(), 0);
  };

  scheduleNext();

  return () => {
    cancelled = true;
    if (idleId !== null && typeof window !== "undefined" && "cancelIdleCallback" in window) {
      window.cancelIdleCallback(idleId);
    }
    if (timeoutId !== null) clearTimeout(timeoutId);
    queue = [];
  };
}
