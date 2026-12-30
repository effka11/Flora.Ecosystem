/**
 * §11 v2 media DM composition (`FCS2-5a`): prepared media sources become one v2 message.
 *
 * Every source is sealed with the §11 secretstream codec, capped by kind against its encrypted
 * stream length, uploaded as an opaque asset and only then referenced from a plaintext media
 * block. The composed payload goes through the v2 DM flow with no attachment arrays: the wire
 * carries one encrypted body, and the server never sees plaintext media bytes.
 *
 * A server without the v2 media route (404/405 on upload) or without FCS-2 support
 * (`messaging.e2e.wire.unsupported_suite`) is answered with `v1Fallback`, so the caller can
 * degrade to the v1 body instead of failing the send.
 */

import { isApiRequestError } from "@flora/client-core/api";
import {
  sealFscpMediaStreamV2,
  type FscpImageBlock,
  type FscpMediaStreamEncryptionV2,
  type FscpMediaStreamSealedV2,
  type FscpMessageBlock,
  type FscpMessagePlaintext,
  type FscpVideoBlock,
  type FscpVoiceBlock,
} from "@flora/client-core/fscp";
import { ensureFscpSodium } from "@/lib/fscp/facade";
import { VOICE_MAX_UPLOAD_BYTES } from "@/app/(dashboard)/messages/voice_capture";
import { MAX_MESSAGE_IMAGE_BYTES } from "../message_images";
import type { MsgSentMessageDto } from "../messaging_api";
import {
  uploadMessageMediaV2,
  type MediaV2Kind,
  type UploadMessageMediaV2Params,
} from "../messaging_media_v2_api";
import { sendV2DmWithRetry, type SendV2DmFlowDeps } from "./v2_send_flow";

/** One prepared media file, already normalized by its capture/prepare pipeline. */
export type V2MediaSource =
  | { kind: "image"; blob: Blob; contentType: string }
  | { kind: "voice"; blob: Blob; contentType: string; durationMs: number; waveform: number[] }
  | {
      kind: "video";
      blob: Blob;
      contentType: string;
      durationMs: number;
      width: number;
      height: number;
    };

/** Everything the caller knows about the media DM before composition. */
export type SendMediaDmParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  recipientUserUuid: string;
  messageUuid: string;
  messageKeyId: string;
  createdAt: string;
  sources: readonly V2MediaSource[];
  /** Reply/decoration applied to the payload exactly once, right before send. */
  wrapPayload?: (payload: FscpMessagePlaintext) => FscpMessagePlaintext;
}>;

/** Injectable seams: the v2 flow and the two media operations. */
export type SendMediaDmDeps = Readonly<{
  flowDeps: SendV2DmFlowDeps;
  upload?: typeof uploadMessageMediaV2;
  seal?: (plain: Uint8Array) => Promise<FscpMediaStreamSealedV2>;
}>;

/** Outcome of one media DM: uploaded, kept for a later retry, refused, or not a v2 server. */
export type SendMediaDmResult =
  | { kind: "sent"; sent: MsgSentMessageDto; payload: FscpMessagePlaintext; assetUuids: string[] }
  | {
      kind: "pending";
      messageUuid: string;
      wire: string;
      createdAt: string;
      payload: FscpMessagePlaintext;
      assetUuids: string[];
    }
  | {
      kind: "rejected";
      code: string;
      status: number;
      message: string;
      payload: FscpMessagePlaintext;
      assetUuids: string[];
    }
  | { kind: "v1Fallback" };

/**
 * Video cap on the encrypted §11 stream: `MAX_MESSAGE_VIDEO_BYTES` of the `flora_messaging`
 * asset service (36 MiB, `documents/security/fscp_v2.md` §11 revision 20). `apps/web` has no
 * exported copy of that constant, so the value is kept here next to the other two caps.
 */
const MAX_V2_MEDIA_VIDEO_BYTES = 36 * 1024 * 1024;

/** §11 per-kind cap of the encrypted stream length. */
function streamCapBytes(kind: MediaV2Kind): number {
  switch (kind) {
    case "image":
      return MAX_MESSAGE_IMAGE_BYTES;
    case "voice":
      return VOICE_MAX_UPLOAD_BYTES;
    case "video":
      return MAX_V2_MEDIA_VIDEO_BYTES;
  }
}

/** Russian noun of a kind, for a user-facing refusal. */
function kindNoun(kind: MediaV2Kind): string {
  switch (kind) {
    case "image":
      return "Изображение";
    case "voice":
      return "Голосовое";
    case "video":
      return "Видео";
  }
}

/** The server runs the v1 body only: this v2 message can never be accepted here (§7). */
const WIRE_CODE_UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

/** The v2 media upload route is absent (`404`) or not allowed (`405`) on this server. */
function isMissingMediaRoute(error: unknown): boolean {
  return isApiRequestError(error) && (error.status === 404 || error.status === 405);
}

/** What an uploaded source contributes to its plaintext block. */
type PreparedMedia = Readonly<{
  assetUuid: string;
  encryption: FscpMediaStreamEncryptionV2;
}>;

/**
 * Seal one source, enforce the §11 cap and upload the opaque stream.
 *
 * The cap is checked on the encrypted stream length, not the plaintext size, because that is
 * what the server's asset limit compares against (§11 revision 20). An empty plaintext is
 * refused before any upload: the wire would carry an asset without content.
 */
async function prepareMedia(
  source: V2MediaSource,
  recipientUserUuid: string,
  seal: (plain: Uint8Array) => Promise<FscpMediaStreamSealedV2>,
  upload: (params: UploadMessageMediaV2Params) => Promise<{ mediaAssetUuid: string }>,
): Promise<PreparedMedia> {
  const plain = new Uint8Array(await source.blob.arrayBuffer());
  const sealed = await seal(plain);
  if (sealed.encryption.size === 0) {
    throw new Error("Пустой медиафайл.");
  }
  const cap = streamCapBytes(source.kind);
  if (sealed.stream.length > cap) {
    throw new Error(`${kindNoun(source.kind)} больше лимита ${cap} байт.`);
  }

  const params: UploadMessageMediaV2Params = {
    kind: source.kind,
    toUserUuid: recipientUserUuid,
    encryption: sealed.encryption,
    contentType: source.contentType,
    // A fresh view pins the Blob part to an `ArrayBuffer`; the codec's `Uint8Array` is
    // `ArrayBufferLike` and is not a `BlobPart` in the DOM types.
    file: new Blob([new Uint8Array(sealed.stream)], { type: source.contentType }),
  };
  const uploaded = await upload(
    source.kind === "image" ? params : { ...params, durationMs: source.durationMs },
  );
  return { assetUuid: uploaded.mediaAssetUuid, encryption: sealed.encryption };
}

/** The §11 plaintext media block of one source. */
function mediaBlock(
  source: V2MediaSource,
  prepared: PreparedMedia,
): FscpImageBlock | FscpVoiceBlock | FscpVideoBlock {
  const { assetUuid, encryption } = prepared;
  if (source.kind === "image") {
    return { kind: "image", assetUuid, contentType: source.contentType, encryption };
  }
  if (source.kind === "voice") {
    return {
      kind: "voice",
      assetUuid,
      contentType: source.contentType,
      durationMs: source.durationMs,
      waveform: source.waveform,
      encryption,
    };
  }
  return {
    kind: "video",
    assetUuid,
    contentType: source.contentType,
    durationMs: source.durationMs,
    width: source.width,
    height: source.height,
    encryption,
  };
}

/**
 * Seal, upload and send the media sources as one v2 DM.
 *
 * Uploads happen in source order before the flow runs, so a missing media route is reported
 * without signing or persisting anything. Every other upload failure propagates unchanged; a
 * server-side `unsupported_suite` rejection is the only send outcome that degrades to v1.
 */
export async function sendMediaDmV2(
  params: SendMediaDmParams,
  deps: SendMediaDmDeps,
): Promise<SendMediaDmResult> {
  const seal =
    deps.seal ??
    (async (plain: Uint8Array): Promise<FscpMediaStreamSealedV2> => {
      await ensureFscpSodium();
      return sealFscpMediaStreamV2(plain);
    });
  const upload = deps.upload ?? uploadMessageMediaV2;

  const blocks: FscpMessageBlock[] = [];
  const assetUuids: string[] = [];
  for (const source of params.sources) {
    let prepared: PreparedMedia;
    try {
      prepared = await prepareMedia(source, params.recipientUserUuid, seal, upload);
    } catch (error) {
      if (isMissingMediaRoute(error)) return { kind: "v1Fallback" };
      throw error;
    }
    blocks.push(mediaBlock(source, prepared));
    assetUuids.push(prepared.assetUuid);
  }

  const composed: FscpMessagePlaintext = {
    type: "blocks",
    version: 1,
    blocks,
    clientCreatedAt: params.createdAt,
  };
  const payload = params.wrapPayload === undefined ? composed : params.wrapPayload(composed);

  const flow = await sendV2DmWithRetry(
    {
      ownerUserUuid: params.ownerUserUuid,
      conversationUuid: params.conversationUuid,
      messageUuid: params.messageUuid,
      messageKeyId: params.messageKeyId,
      createdAt: params.createdAt,
      plaintext: payload,
      recipientUserUuid: params.recipientUserUuid,
    },
    deps.flowDeps,
  );

  switch (flow.kind) {
    case "sent":
      return { kind: "sent", sent: flow.sent, payload, assetUuids };
    case "pending":
      return {
        kind: "pending",
        messageUuid: flow.messageUuid,
        wire: flow.wire,
        createdAt: flow.createdAt,
        payload,
        assetUuids,
      };
    case "rejected":
      if (flow.code === WIRE_CODE_UNSUPPORTED_SUITE) return { kind: "v1Fallback" };
      return {
        kind: "rejected",
        code: flow.code,
        status: flow.status,
        message: flow.message,
        payload,
        assetUuids,
      };
  }
}
