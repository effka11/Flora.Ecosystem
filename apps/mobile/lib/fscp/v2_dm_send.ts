/**
 * Pure UI adapter for one v2 text DM send (`FCS2-5b`, mobile slice 99b).
 *
 * Maps one plain DM intent to the existing send composition result and a UI-facing outcome. The
 * `unsupported` outcome is the legacy-fallback signal: the v2 switch is off or no sender device
 * resolves, so the caller keeps using the legacy path.
 *
 * No protocol, retry, storage or network logic lives here; the sender-device resolver and the
 * send composition are injected, so this layer runs in node vitest and in Hermes.
 */

import type { MsgSentMessageDto } from "@flora/client-core/contracts";

import type { V2TextSendFlowResult } from "./v2_send_flow";
import type { V2TextSendParams } from "./v2_send_text";

/** Everything the DM screen knows about one text message before sending. */
export type V2DmSendUiParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  recipientUserUuid: string;
  text: string;
  messageUuid: string;
  messageKeyId: string;
  clientCreatedAt: string;
  replyTo?: Readonly<{ messageUuid: string; authorDisplayName: string; preview: string }>;
}>;

/** What the DM screen renders after one send attempt. */
export type V2DmSendUiOutcome =
  | Readonly<{ kind: "unsupported" }>
  | Readonly<{ kind: "sent"; messageUuid: string; encryptedForMe: string }>
  | Readonly<{ kind: "pending"; messageUuid: string }>
  | Readonly<{ kind: "rejected"; code: string; status: number; message: string }>;

/** Injected seams: the v2 switch, the sender-device lookup and the send composition. */
export type V2DmSendDeps = Readonly<{
  enabled: () => boolean;
  resolveSenderDeviceUuid: (ownerUserUuid: string) => Promise<string | null>;
  sendMessage: (params: V2TextSendParams) => Promise<V2TextSendFlowResult<MsgSentMessageDto>>;
}>;

function isNonBlank(value: string): boolean {
  return value.trim().length > 0;
}

function paramsRejection(message: string): V2DmSendUiOutcome {
  return { kind: "rejected", code: "params", status: 0, message };
}

/**
 * Bind one UI send path.
 *
 * Validation order: the v2 switch, the text, the required ids, then the sender device. A refusal
 * before the composition never calls the resolver or the send layer; resolver and send errors
 * propagate unchanged.
 */
export function createV2DmSend(deps: V2DmSendDeps): {
  send(params: V2DmSendUiParams): Promise<V2DmSendUiOutcome>;
} {
  const send = async (params: V2DmSendUiParams): Promise<V2DmSendUiOutcome> => {
    if (!deps.enabled()) {
      return { kind: "unsupported" };
    }

    const text = params.text.trim();
    if (text.length === 0) {
      return paramsRejection("Пустой текст сообщения.");
    }

    if (
      !isNonBlank(params.ownerUserUuid) ||
      !isNonBlank(params.conversationUuid) ||
      !isNonBlank(params.recipientUserUuid) ||
      !isNonBlank(params.messageUuid) ||
      !isNonBlank(params.messageKeyId) ||
      !isNonBlank(params.clientCreatedAt)
    ) {
      return paramsRejection("Не хватает параметров сообщения.");
    }

    const resolvedDeviceUuid = await deps.resolveSenderDeviceUuid(params.ownerUserUuid);
    if (resolvedDeviceUuid === null || !isNonBlank(resolvedDeviceUuid)) {
      return { kind: "unsupported" };
    }

    const result = await deps.sendMessage({
      ownerUserUuid: params.ownerUserUuid,
      conversationUuid: params.conversationUuid,
      recipientUserUuid: params.recipientUserUuid,
      senderDeviceUuid: resolvedDeviceUuid.trim(),
      text,
      messageUuid: params.messageUuid,
      messageKeyId: params.messageKeyId,
      clientCreatedAt: params.clientCreatedAt,
      ...(params.replyTo !== undefined ? { replyTo: params.replyTo } : {}),
    });

    if (result.kind === "sent") {
      return {
        kind: "sent",
        messageUuid: result.messageUuid,
        encryptedForMe: result.sent.encryptedForMe,
      };
    }
    if (result.kind === "pending") {
      return { kind: "pending", messageUuid: result.messageUuid };
    }
    return {
      kind: "rejected",
      code: result.code,
      status: result.status,
      message: result.message,
    };
  };

  return { send };
}
