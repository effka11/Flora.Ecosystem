/**
 * HTTP upload seam of the FCS-2 persisted outbox (`FCS2-5b`, mobile slice 92b).
 *
 * One upload posts one already sealed `fscp2:` wire to the messaging send route and returns the
 * descriptor of the stored message. The route ships the sender's own copy in the same body, so
 * both halves carry the same wire and one call is enough for a direct-message send.
 *
 * No retries, storage, persistence, push previews or UI: the persisted outbox owns retry
 * (`v2_send_flow.ts`), previews are native-only (D28/D39), and the `POST` is injected
 * (`authPostJson` by default), so this layer runs in node vitest and in Hermes.
 *
 * Fail-closed: a blank conversation is refused at creation and a blank wire before any network
 * call. HTTP and transport failures propagate unchanged, so the caller classifies them itself.
 */

import { authPostJson } from "@flora/client-core/api";
import { parseSentMessage, type MsgSentMessageDto } from "@flora/client-core/contracts";

/** JSON POST shaped seam; the session-backed `authPostJson` by default. */
export type V2MessageUploadPost = (
  path: string,
  body: Record<string, unknown>,
) => Promise<unknown>;

/** Uploads one sealed wire and returns the descriptor of the stored message. */
export type V2MessageUpload = (wire: string) => Promise<MsgSentMessageDto>;

/**
 * User-facing text of a malformed send response. `parseSentMessage` throws this text for a
 * missing `messageUuid` but keeps a whitespace-only one; the upload seam refuses that id with
 * the same text.
 */
const INVALID_SENT_RESPONSE = "Некорректный ответ сервера при отправке сообщения.";

/** The parsed DTO, with a blank `messageUuid` refused like a missing one. */
function parseUploadedMessage(raw: unknown): MsgSentMessageDto {
  const sent = parseSentMessage(raw);
  if (sent.messageUuid.trim().length === 0) throw new Error(INVALID_SENT_RESPONSE);
  return sent;
}

/**
 * Bind one conversation and return its message uploader.
 *
 * The conversation id is trimmed and encoded into the route once; every upload trims its own
 * wire. A blank conversation throws here (fail closed); a blank wire rejects the returned
 * promise before `postJson` is called.
 */
export function createV2MessageUploader(
  conversationUuid: string,
  postJson: V2MessageUploadPost = authPostJson,
): V2MessageUpload {
  const conversation = conversationUuid.trim();
  if (conversation.length === 0) throw new TypeError("conversationUuid is required");

  const path = `/api/messaging/conversations/${encodeURIComponent(conversation)}/messages`;

  return (wire: string): Promise<MsgSentMessageDto> => {
    const sealed = wire.trim();
    if (sealed.length === 0) return Promise.reject(new TypeError("wire is required"));

    // Both halves carry the same wire: the send route stores the sender's copy from the same
    // body. Push previews are native-only (D28/D39), so the body stays at these five keys.
    const body: Record<string, unknown> = {
      encryptedForReceiver: sealed,
      encryptedForSender: sealed,
      voiceAssetUuids: [],
      imageAssetUuids: [],
      videoAssetUuids: [],
    };

    return postJson(path, body).then(parseUploadedMessage);
  };
}
