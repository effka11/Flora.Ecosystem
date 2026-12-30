/**
 * One-call v2 text DM send (`FCS2-5b`, mobile slice 93b).
 *
 * Joins the three send layers behind one entry point: `createV2TextSend` composes and seals the
 * `fscp2:` wire, `createV2MessageUploader` posts it to the conversation send route, and
 * `createV2TextSendFlow` owns the retry, rebuild and pending decisions. The caller passes
 * `V2TextSendParams` and gets the flow result back; protocol decisions stay in those layers.
 *
 * The sender is bound once per composed object. The flow is stateless, so every call gets a fresh
 * flow, and the uploader is conversation-bound, so it is created on the first wire of a call. The
 * lazy uploader is required: a blank `conversationUuid` then fails as a `fscp.v2.bundle` outcome
 * from the sender before any upload or network call, instead of a synchronous `TypeError` from the
 * uploader factory. Nothing is cached across calls.
 *
 * No UI, storage or logging; the host, the transport and the clock/id sources are injected, so
 * this layer runs in node vitest and in Hermes.
 */

import type { MsgSentMessageDto } from "@flora/client-core/contracts";

import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { createV2TextSendFlow, type V2TextSendFlowResult } from "./v2_send_flow";
import {
  createV2TextSend,
  type V2TextSendDeps,
  type V2TextSendHost,
  type V2TextSendParams,
} from "./v2_send_text";
import {
  createV2MessageUploader,
  type V2MessageUpload,
  type V2MessageUploadPost,
} from "./v2_send_upload";

/** Sender deps plus the flow seams and the upload POST seam. */
export type V2TextSendMessageDeps = V2TextSendDeps &
  Readonly<{
    postJson?: V2MessageUploadPost;
    sleep?: (ms: number) => Promise<void>;
    nowIso?: () => string;
    newUuid?: () => string;
    captureHistory?: (ownerUserUuid: string, wire: string, plaintext: unknown) => void;
  }>;

/** The host must satisfy the send composition and the retry report. */
export type V2TextSendMessageHost = V2TextSendHost & Pick<FscpV2Host, "sendRetry">;

/**
 * Bind one send composition: a single sender, a fresh flow per call and a lazy conversation-bound
 * uploader per call.
 *
 * `sendMessage` forwards the params unchanged; the sender, the flow and the uploader own every
 * validation, retry and verdict. The uploader is created on the first wire, so a composition
 * refusal never reaches the uploader factory.
 */
export function createV2TextSendMessage(
  host: V2TextSendMessageHost,
  deps: V2TextSendMessageDeps = {},
): { sendMessage(params: V2TextSendParams): Promise<V2TextSendFlowResult<MsgSentMessageDto>> } {
  const sender = createV2TextSend(host, deps);

  const sendMessage = async (
    params: V2TextSendParams,
  ): Promise<V2TextSendFlowResult<MsgSentMessageDto>> => {
    let uploader: V2MessageUpload | null = null;
    const uploadWire = (wire: string): Promise<MsgSentMessageDto> => {
      if (uploader === null) {
        uploader = createV2MessageUploader(params.conversationUuid, deps.postJson);
      }
      return uploader(wire);
    };

    const flow = createV2TextSendFlow<MsgSentMessageDto>(sender, host, {
      uploadWire,
      ...(deps.sleep !== undefined ? { sleep: deps.sleep } : {}),
      ...(deps.nowIso !== undefined ? { nowIso: deps.nowIso } : {}),
      ...(deps.newUuid !== undefined ? { newUuid: deps.newUuid } : {}),
      ...(deps.captureHistory !== undefined ? { captureHistory: deps.captureHistory } : {}),
    });
    return flow.sendWithRetry(params);
  };

  return { sendMessage };
}
