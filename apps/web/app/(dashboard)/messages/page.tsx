"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { fscpStatusNeedsPassword, useCurrentUser } from "@/app/_dashboard/current_user_context";
import { profileDisplayName } from "@/app/_dashboard/user_display";
import { useFloraPageTitleOverride } from "@/app/_shared/use_flora_document_title";
import { FLORA_TITLE_SEPARATOR } from "@/lib/flora_document_title";
import emptyHintStyles from "@/app/_shared/empty_page_hint.module.css";
import { PostMoreMenuRect } from "@/app/_shared/post_more_menu_rect";
import postMoreMenuStyles from "@/app/_shared/post_more_menu.module.css";
import { FloraAvatar } from "@/app/_shared/flora_avatar";
import { getViewportFrame } from "@/app/_shared/viewport_frame";
import { TabSearchInput } from "@/app/_shared/tab_search_input";
import { useProtectedPage } from "@/app/_dashboard/use_protected_page";
import { ApiRequestError, isDevLocalOfflineSession } from "@/lib/auth";
import {
  dmConversationUuid,
  FSCP_WIRE_PREFIX,
  fromBase64Flexible,
  isFscpWirePayload,
  type FscpImageBlock,
  type FscpVideoBlock,
  type FscpVoiceBlock,
  type FscpMessageBlock,
  type FscpMessagePlaintext,
} from "@flora/client-core/fscp";
import { FSCP_DECRYPT_ERROR_TEXT } from "@flora/client-core/fscp/wasm";
import {
  FscpFacadeProfileError,
  buildDmWire,
  buildGroupWire,
  hasStoredV2Material,
  openGroupWire,
  plaintextPreview,
  type SafetyNumberV2Identity,
} from "@/lib/fscp/facade";
import { getV2Facade } from "@/lib/fscp/v2_facade";
import { v2OwnIdentityFromDeviceBundle } from "@/lib/fscp/v2_safety_number_identity";
import { sendV2DmWithRetry } from "@/lib/fscp/v2_send_flow";
import { captureV2HistoryBackupPlaintext } from "@/lib/fscp/v2_history_backup";
import { sendMediaDmV2, type V2MediaSource } from "@/lib/fscp/v2_media_message";
import { fetchGroupRecipientRefs } from "@/lib/chat_fscp/group_recipient_refs";
import { requestV2BootstrapGate } from "@/lib/chat_fscp/v2_bootstrap_trigger";
import {
  apiGetUserE2ePublicKey,
  apiUploadGroupImageAsset,
  apiUploadGroupVoiceAsset,
  apiUploadMessageImageAsset,
  apiUploadMessageVideoAsset,
  apiUploadMessageVoiceAsset,
  type ConversationListItemDto,
  type MessageThreadItemDto,
} from "@/lib/social_api";
import {
  extractPastedMessageImages,
  MAX_MESSAGE_IMAGE_BYTES,
  messageImageAttachError,
} from "@/lib/message_images";
import {
  buildOutgoingMessageBlocks,
  formatMediaDuration,
  formatMediaSize,
  hasStagedSendContent,
  isStagedSendBlocked,
  stagedMediaMetaLabel,
  stagedMediaOrdinal,
  stagedMediaOverflowMessage,
  stagedMediaSummary,
  type StagedMediaKind,
} from "@/lib/message_stage";
import { encodeImageBlobToFrc } from "@/lib/frc_image_source";
import { cacheSentMessageMediaAssets } from "@/lib/message_media_cache";
import {
  markMessageImageSendFinished,
  markMessageImageSendStarted,
  scheduleMessageImagePrepare,
} from "@/lib/message_image_send_prepare";
import {
  markMessageVideoSendFinished,
  markMessageVideoSendStarted,
  scheduleMessageVideoPrepare,
} from "@/lib/message_video_send_prepare";
import { MAX_MESSAGE_VIDEOS, messageVideoAttachError, triggerVideoBlobDownload } from "@/lib/message_videos";
import { conversationsCache } from "@/lib/dashboard_preload";
import {
  getConversationThread,
  invalidateConversationThread,
} from "@/lib/conversation_threads_cache";
import { floraNewUuid } from "@/lib/flora_uuid";
import {
  msgMarkReadForUser,
  MESSAGES_POP_TO_LIST_EVENT,
  MESSAGES_UNREAD_CHANGED_EVENT,
  notifyMessagesUnreadChanged,
  type MessagesChangedDetail,
  msgSendMessageToUser,
  msgDeleteMessageForUser,
  msgDeleteConversationForUser,
  type MsgConversationDto,
  type MsgConversationsPage,
  type MsgSentMessageDto,
} from "@/lib/messaging_api";
import {
  devDemoAppendOutgoingMessage,
  devGetImageBlob,
  devGetVideoBlob,
  devGetVoiceBlob,
  devPlaintextWire,
  devRegisterImageBlob,
  devRegisterVideoBlob,
  devRegisterVoiceBlob,
  isDemoPlaintextWire,
  parseDemoPlaintextWire,
  devDemoGetThread,
  devDemoDeleteConversation,
} from "@/lib/dev_local_demo_data";
import { formatWasOnlineRu } from "@/lib/last_seen_ru";
import {
  READ_CHANGED_EVENT,
  TYPING_CHANGED_EVENT,
  type ReadChangedDetail,
  type TypingChangedDetail,
} from "@/lib/realtime_events";
import {
  apiPostTyping,
  apiPresenceHeartbeat,
  createTypingEmitter,
  PRESENCE_TYPING_PEER_TTL_MS,
  sharedPresenceStore,
  type TypingEmitter,
} from "@flora/client-core/presence";
import { ImageMessageCard } from "./image_message_card";
import { MessageImageCollage } from "./message_image_collage";
import { MessageBubbleAnchor } from "./message_bubble_more_menu";
import { MessagesDeleteConversationModal } from "./messages_delete_conversation_modal";
import { MessagesIdentityWarningsBanner } from "./messages_identity_warnings_banner";
import { MessagesSafetyNumberModal } from "./messages_safety_number_modal";
import { peerV2IdentityFromThread } from "./safety_number_source";
import { MessageBubbleReplyQuote } from "./message_bubble_reply_quote";
import { MessageBubbleText } from "./message_bubble_text";
import { MessageComposeReplyBar } from "./message_compose_reply_bar";
import { VideoMessageCard } from "./video_message_card";
import { VoiceMessageCard } from "./voice_message_card";
import styles from "./messages.module.css";
import {
  getVoiceBlockFromPayload,
  isVoiceOnlyPayload,
  messagePlaintextFromText,
  plaintextFromBlocks,
  collapsePhotoPreviewLabels,
  plaintextToPreview,
} from "./message_blocks";
import { attachReplyToPayload, replyDraftFromMessage, type MessageReplyDraft } from "./message_reply";
import { identityWarningsForPeer } from "./messages_identity_warnings";
import { MusicTrackKindIcon } from "@/app/(dashboard)/music/music_track_kind_icon";
import { useMessageComposeDraft, type DraftVoice } from "./use_message_compose_draft";
import { useV2IdentityWarnings } from "./use_v2_identity_warnings";
import { useVoiceRecorder, type RecordedVoiceDraft } from "./use_voice_recorder";
import { buildInlineComposeWaveform } from "./voice_waveform";
import {
  CHAT_INSERT_LIFT_MS,
  COMPOSE_LIST_GROWTH_MS,
  estimateMessageInsertLiftPx,
  maxTextBubbleInnerWidthFromChatInner,
  measureTrailingBubblesInsertLiftPx,
  playChatListInsertLift,
  playComposeListGrowthRelease,
  queryTrailingPeerAvatar,
  resetChatListInsertLift,
} from "./chat_list_insert_lift";
import { dropDecryptedIds } from "./optimistic_decrypt";
import {
  MESSAGES_OPEN_REVEAL_DEADLINE_MS,
  MESSAGES_REPIN_WINDOW_MS,
  isMessagesNearBottom,
  noteOptimisticUuidReplace,
  pinMessagesScrollToBottom,
} from "./messages_thread_scroll";
import {
  buildThreadRenderItems,
  shouldHoldTrailingPeerAvatar,
} from "./thread_message_groups";


import { encryptVoiceBlob } from "./voice_crypto";
import { VOICE_MAX_DURATION_MS, VOICE_MAX_UPLOAD_BYTES } from "./voice_capture";
import {
  clearPendingVoiceBlob,
  getPendingVoiceBlob,
  registerPendingVoiceBlob,
} from "./pending_voice_outgoing";

import {
  markVoiceSendFinished,
  markVoiceSendStarted,
  prefetchVoiceTranscodeEngine,
  scheduleVoiceTranscode,
  awaitPreparedVoiceWithFallback,
} from "@/lib/voice_send_prepare";
import { preloadMessageEmojiPicker } from "./message_emoji_picker";
import { MessageComposeAttachMenu, type ComposeAttachKind } from "./message_compose_attach_menu";
import {
  MessageStickerPanel,
  MessageStickerPanelAnchor,
  type StickerPanelTab,
  type StickerTabTransition,
} from "./message_sticker_panel";
import {
  CONVERSATION_MUTE_DEFAULT_DURATION_MS,
  isConversationMuteActive,
  type ConversationMuteEntry,
} from "./conversation_mute";
import { MessagesConversationMuteIndicator } from "./messages_conversation_mute_indicator";
import { CreateChatFolderDialog } from "./create_chat_folder_dialog";
import { CreateGroupDialog } from "./create_group_dialog";
import { GroupMembersPanel } from "./group_members_panel";
import {
  formatGroupMembersLabel,
  type GroupChat,
  type GroupMember,
  type MessagesListItem,
  type SelectedTarget,
} from "./group_conversation_types";
import {
  findGroupMember,
  mapGroupListItem,
  mergeGroupDetail,
  mergeGroupListRefresh,
} from "./group_api_map";
import {
  apiCreateGroup,
  apiGetGroup,
  apiLeaveGroup,
  apiListGroups,
  apiMarkGroupRead,
  apiAddGroupMember,
  apiPatchGroupTitle,
  apiRemoveGroupMember,
  apiSendGroupMessage,
} from "@flora/client-core/api";
import {
  filterMembersWithE2eKeys,
  isFscpGroupWirePayload,
  messagePlaintextFromBlocks,
} from "@flora/client-core/fscp";
import {
  getGroupConversationThread,
  invalidateGroupConversationThread,
} from "@/lib/group_threads_cache";
import { noteMessagesListScroll } from "@/lib/messages_list_scroll_activity";
import { setOpenMessagesConversation } from "@/lib/messages_open_conversation";
import { THREAD_OPEN_PLAINTEXT_TAIL } from "@/lib/thread_plaintext_warm";
import { loadGroupThreadAfterOpen } from "./group_thread_open";
import {
  markMessagesOpenClick,
  markMessagesOpenFirstRows,
  markMessagesOpenPin,
} from "./messages_open_trace";
import {
  groupApiMessagesToThread,
  threadOpenSnapshot,
  toMessageDto,
  type ThreadOpenTarget,
} from "./thread_open_snapshot";
import { useThreadDecrypt } from "./use_thread_decrypt";
import { MessagesChatFolders } from "./messages_chat_folders";
import { useMessagesListPreviewDecrypt } from "./use_messages_list_preview_decrypt";
import { usePreloadConversationThreads } from "./use_preload_conversation_threads";
import { usePreloadThreadMessageMedia } from "./use_preload_thread_message_media";
import { floraDurationMs } from "@/lib/flora_motion";
import {
  addPeerToChatListFolder,
  createChatListFolder,
  refreshChatListOverlay,
  removeChatListFolder,
  setChatListArchived,
  setChatListGroupArchived,
  setChatListKnownGroupUuids,
  setChatListMuted,
  setChatListOverlayFscpReady,
  useChatListOverlayHydrate,
  useChatListOverlayState,
} from "@/lib/chat_list_overlay_store";
import {
  canArchiveChatListPeer,
  canCreateChatListFolder,
  CHAT_LIST_ARCHIVE_FOLDER_ID,
  countArchivedForFolderIcon,
  dmConversationUuidsOfArchivedPeers,
  entitiesToFolderDefs,
  filterConversationsByFolder,
  filterGroupsByFolder,
  formatGroupListPreview,
  isConversationArchived,
  listVisibleChatFolders,
  membershipByEntityId,
  normalizeChatListFolder,
  type ChatListFolderId,
} from "@flora/client-core/messaging";

/** Converts MsgConversationDto (new /api/messaging) to the legacy ConversationListItemDto shape. */
function toConversationDto(c: MsgConversationDto): ConversationListItemDto {
  return {
    otherUserUuid: c.otherUserUuid,
    otherUsername: c.otherUsername,
    otherDisplayName: c.otherDisplayName,
    otherAvatarUuid: c.otherAvatarUuid,
    lastMessageUuid: "",
    lastMessageContent: c.lastMessageContent,
    lastMessageEncryptedForMe: c.lastMessageEncryptedForMe,
    lastMessageIsFromMe: c.lastMessageIsFromMe,
    hasEncryptedPreview:
      !!c.lastMessageEncryptedForMe && !c.lastMessageContent,
    lastMessageAt: c.lastMessageAt,
    unreadCount: c.unreadCount,
    otherUserIsOnline: c.otherUserIsOnline,
    otherUserLastSeenAt: c.otherUserLastSeenAt,
    otherAccountBlocked: c.otherAccountBlocked,
  };
}

type OutgoingListPatch = {
  peerUuid: string;
  /** Тот же шифротекст, который уйдёт в seedListPreview. */
  encryptedForMe: string;
  createdAt: string;
};

/**
 * Оптимистичный патч строки списка после своей отправки: свежий шифротекст наверх.
 * Собеседника нет в списке (новый диалог) — вход возвращается как есть, его подхватит фоновый refresh.
 */
function patchConversationListForOutgoing(
  list: ConversationListItemDto[],
  patch: OutgoingListPatch,
): ConversationListItemDto[] {
  const existing = list.find((c) => c.otherUserUuid === patch.peerUuid);
  if (!existing) return list;
  const updated: ConversationListItemDto = {
    ...existing,
    lastMessageUuid: "",
    lastMessageContent: null,
    lastMessageEncryptedForMe: patch.encryptedForMe,
    lastMessageIsFromMe: true,
    hasEncryptedPreview: true,
    lastMessageAt: patch.createdAt,
  };
  return [updated, ...list.filter((c) => c.otherUserUuid !== patch.peerUuid)];
}

/** Тот же патч для кэшированной страницы `/api/messaging` (порядок = last_message_at DESC). */
function patchConversationsPageForOutgoing(
  page: MsgConversationsPage,
  patch: OutgoingListPatch,
): MsgConversationsPage {
  const existing = page.items.find((c) => c.otherUserUuid === patch.peerUuid);
  if (!existing) return page;
  const updated: MsgConversationDto = {
    ...existing,
    lastMessageContent: null,
    lastMessageEncryptedForMe: patch.encryptedForMe,
    lastMessageIsFromMe: true,
    lastMessageAt: patch.createdAt,
  };
  return {
    ...page,
    items: [updated, ...page.items.filter((c) => c.otherUserUuid !== patch.peerUuid)],
  };
}

/** Текст пузыря при любой ошибке расшифровки FSCP (в т.ч. сообщения libsodium на англ.). */
const FSCP_DECRYPT_FAIL_LABEL = FSCP_DECRYPT_ERROR_TEXT;

const LIST_PREVIEW_MAX_LEN = 80;

/** Синхронно с `--flora-duration-6` в messages.module.css (как MUSIC_TAB_TRANSITION_CLEAR_MS). */
const MESSAGES_PANEL_TRANSITION_CLEAR_MS = 950;
const COMPOSE_MAX_EXTRA_ROWS = 3;

function composeTextLineHeightPx(): number {
  return 5 * getViewportFrame().stepFine;
}

function composeTextVerticalPaddingPx(): number {
  return 2 * getViewportFrame().stepFine;
}

/** Синхронно с `messagesStickerPanelOut` (`--flora-duration-2`). */
const STICKER_PANEL_CLOSE_MS = floraDurationMs(2) + 50;

/** Синхронно с переключением вкладок / layout панели (`--flora-duration-2`). */
const STICKER_TAB_TRANSITION_MS = floraDurationMs(2);
const DELETE_CONVERSATION_MODAL_CLOSE_MS = floraDurationMs(2);

/** Дребезг обновления списка диалогов при серии `MESSAGES_UNREAD_CHANGED_EVENT` подряд. */
const CONVERSATION_LIST_REFRESH_DEBOUNCE_MS = 250;

type MessagesPanelTransition = null | "fromLeft" | "fromRight" | "fromTop" | "fromBottom";

function messagesChatOpenAnimClassName(
  transition: MessagesPanelTransition,
  classNames: {
    fromRight: string;
    fromBottom: string;
    fromTop: string;
  },
): string {
  if (transition === "fromRight") return classNames.fromRight;
  if (transition === "fromBottom") return classNames.fromBottom;
  if (transition === "fromTop") return classNames.fromTop;
  return "";
}


// function formatRailUnreadCount(n: number): string {
//   if (n <= 0) return "";
//   if (n > 99) return "99+";
//   return String(n);
// }

function truncateListPreviewBody(text: string): string {
  const t = text.trim();
  if (!t) return "";
  return t.length > LIST_PREVIEW_MAX_LEN ? t.slice(0, LIST_PREVIEW_MAX_LEN) + "…" : t;
}

/** Превью строки в списке диалогов: серверный plaintext, клиентская расшифровка FSCP или заглушки. */
function conversationPreview(
  c: ConversationListItemDto,
  listPreviewDecryptedByPeer: Record<string, FscpMessagePlaintext>,
  listPreviewDecryptFailByPeer: Record<string, boolean>
): string {
  const fromMe = c.lastMessageIsFromMe;
  const format = (plain: string) => {
    const body = truncateListPreviewBody(collapsePhotoPreviewLabels(plain));
    if (!body) return "Нет сообщений";
    return fromMe ? `Вы: ${body}` : body;
  };

  if (c.lastMessageContent?.trim()) return format(c.lastMessageContent);

  const dec = listPreviewDecryptedByPeer[c.otherUserUuid];
  if (dec) return format(plaintextToPreview(dec));

  if (listPreviewDecryptFailByPeer[c.otherUserUuid]) return FSCP_DECRYPT_FAIL_LABEL;

  const enc = c.lastMessageEncryptedForMe?.trim();
  if (enc && isFscpWirePayload(enc)) return "Расшифровка…";

  if (c.hasEncryptedPreview || enc) {
    return "Зашифрованное сообщение (нужен клиент с ключом E2E)";
  }
  return "Нет сообщений";
}

function formatChatTime(iso: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "…";
  const now = new Date();
  if (d.toDateString() === now.toDateString()) {
    return d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  }
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  if (d.toDateString() === yesterday.toDateString()) return "вчера";
  return d.toLocaleDateString("ru-RU", { day: "numeric", month: "short" });
}

type MessageDeliveryState = "sending" | "sent" | "read";

const MESSAGE_RECEIPT_INLINE_RESERVE_PX = 28;

function messageDeliveryState(message: MessageThreadItemDto): MessageDeliveryState | null {
  if (!message.isFromMe) return null;
  if (message.sendStatus === "sending") return "sending";
  return message.isRead ? "read" : "sent";
}

function MessageReadReceipt({ state }: { state: MessageDeliveryState }) {
  const label =
    state === "sending" ? "Отправляется" : state === "read" ? "Прочитано" : "Отправлено";

  return (
    <span
      className={`${styles.messagesBubbleReceipt} ${
        state === "sending"
          ? styles.messagesBubbleReceiptSending
          : state === "read"
            ? styles.messagesBubbleReceiptRead
            : styles.messagesBubbleReceiptSent
      }`}
      title={label}
      aria-label={label}
    >
      {state === "sending" ? (
        <svg viewBox="0 0 16 16" fill="none" aria-hidden>
          <circle cx="8" cy="8" r="5.5" stroke="currentColor" strokeWidth="1.4" />
          <path d="M8 4.8V8l2.2 1.4" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      ) : state === "read" ? (
        <>
          <svg viewBox="0 0 16 12" fill="none" aria-hidden>
            <path d="M1.7 6.2 5.3 9.8 14.2 1.8" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
          <svg viewBox="0 0 16 12" fill="none" aria-hidden>
            <path d="M1.7 6.2 5.3 9.8 14.2 1.8" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
        </>
      ) : (
        <svg viewBox="0 0 16 12" fill="none" aria-hidden>
          <path d="M1.7 6.2 5.3 9.8 14.2 1.8" stroke="currentColor" strokeWidth="1.55" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      )}
    </span>
  );
}

function MessageBubbleTime({
  message,
  className,
}: {
  message: MessageThreadItemDto;
  className?: string;
}) {
  const deliveryState = messageDeliveryState(message);

  return (
    <span className={className ? `${styles.messagesBubbleTime} ${className}` : styles.messagesBubbleTime}>
      {formatChatTime(message.createdAt)}
      {deliveryState ? <MessageReadReceipt state={deliveryState} /> : null}
    </span>
  );
}

function isWellFormedUuid(s: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(s);
}

/** Outcome of one DM send attempt that the optimistic row must render.
 *
 * `wire` is the exact v1 wire the caller built; it is `null` for a v2 send because the envelope is
 * composed inside the v2 flow and the returned `encryptedForMe` is the only ciphertext available.
 */
type DmSendResult =
  | { kind: "sent"; sent: MsgSentMessageDto; wire: string | null }
  | { kind: "pending"; messageUuid: string; wire: string; createdAt: string };

/** Keep just-sent messages in the thread while the server GET lags behind. */
function mergePendingOutgoing(
  rows: MessageThreadItemDto[],
  pending: MessageThreadItemDto
): MessageThreadItemDto[] {
  if (rows.some((r) => r.messageUuid === pending.messageUuid)) return rows;
  return [...rows, pending];
}

function replaceOptimisticOutgoing(
  rows: MessageThreadItemDto[],
  optimisticMessageUuid: string,
  real: MessageThreadItemDto
): MessageThreadItemDto[] {
  const idx = rows.findIndex((r) => r.messageUuid === optimisticMessageUuid);
  if (idx === -1) return mergePendingOutgoing(rows, real);
  const next = rows.slice();
  next[idx] = real;
  return next;
}

function localVoiceBlobForAsset(assetUuid: string): Blob | undefined {
  return getPendingVoiceBlob(assetUuid) ?? devGetVoiceBlob(assetUuid);
}

function voiceBlockFor(
  voice: DraftVoice,
  assetUuid: string,
  contentType: string,
  encryption: FscpVoiceBlock["encryption"],
): FscpVoiceBlock {
  return {
    kind: "voice",
    assetUuid,
    durationMs: voice.durationMs,
    waveform: voice.waveform,
    contentType,
    encryption,
  };
}

async function prepareVoiceForSend(voice: DraftVoice) {
  markVoiceSendStarted(voice.id);
  const prepared = await awaitPreparedVoiceWithFallback(
    scheduleVoiceTranscode(voice.id, voice.blob),
    { blob: voice.blob, contentType: voice.contentType },
  );
  if (prepared.blob.size > VOICE_MAX_UPLOAD_BYTES) {
    throw new Error("Голосовое слишком большое для отправки.");
  }
  return prepared;
}

async function uploadDirectVoiceBlock(
  voice: DraftVoice,
  peerUuid: string,
  /** Already prepared by the v2 media path; a v1 fallback must not transcode the clip again. */
  preparedVoice?: Awaited<ReturnType<typeof prepareVoiceForSend>>,
): Promise<FscpVoiceBlock> {
  try {
    const prepared = preparedVoice ?? (await prepareVoiceForSend(voice));
    const encrypted = await encryptVoiceBlob(prepared.blob);
    const uploaded = await apiUploadMessageVoiceAsset({
      toUserUuid: peerUuid,
      encryptedBlob: encrypted.encryptedBlob,
      durationMs: voice.durationMs,
    });
    registerPendingVoiceBlob(uploaded.voiceAssetUuid, prepared.blob);
    return voiceBlockFor(voice, uploaded.voiceAssetUuid, prepared.contentType, {
      algorithm: "aes-gcm",
      keyBase64Url: encrypted.keyBase64Url,
      nonceBase64Url: encrypted.nonceBase64Url,
    });
  } finally {
    markVoiceSendFinished(voice.id);
  }
}

async function uploadGroupVoiceBlock(
  voice: DraftVoice,
  conversationUuid: string,
): Promise<FscpVoiceBlock> {
  try {
    const prepared = await prepareVoiceForSend(voice);
    const encrypted = await encryptVoiceBlob(prepared.blob);
    const uploaded = await apiUploadGroupVoiceAsset({
      conversationUuid,
      encryptedBlob: encrypted.encryptedBlob,
      durationMs: voice.durationMs,
    });
    registerPendingVoiceBlob(uploaded.voiceAssetUuid, prepared.blob);
    return voiceBlockFor(voice, uploaded.voiceAssetUuid, prepared.contentType, {
      algorithm: "aes-gcm",
      keyBase64Url: encrypted.keyBase64Url,
      nonceBase64Url: encrypted.nonceBase64Url,
    });
  } finally {
    markVoiceSendFinished(voice.id);
  }
}

function MessagesChatInner() {
  const { isClient, hasToken } = useProtectedPage();
  const { me, fscpReady, fscpV2Ready, fscpBootstrapLoading, fscpBootstrapError, fscpStatus, fscpFailure, openFscpUnlock } =
    useCurrentUser();
  /** Local E2E material of either suite is usable: v1 unlock or stored FCS-2 device material. */
  const localE2eReady = fscpReady || fscpV2Ready;
  const { warnings: identityWarnings, dismiss: dismissIdentityWarning } =
    useV2IdentityWarnings(me?.userUuid ?? null);
  const searchParams = useSearchParams();
  const router = useRouter();
  const [conversations, setConversations] = useState<ConversationListItemDto[]>(() => {
    const cached = conversationsCache.peek();
    return cached ? cached.items.map(toConversationDto) : [];
  });
  const [listLoading, setListLoading] = useState(() => conversationsCache.peek() === null);
  const [listError, setListError] = useState<string | null>(null);

  const [selectedTarget, setSelectedTarget] = useState<SelectedTarget | null>(null);
  const selectedOtherUuid = selectedTarget?.kind === "dm" ? selectedTarget.otherUserUuid : null;
  const selectedGroupUuid =
    selectedTarget?.kind === "groupChat" ? selectedTarget.conversationUuid : null;
  /** Снимок строки списка при открытии чата (заголовок не пропадает, если список ещё перезагружается). */
  const [selectedPeer, setSelectedPeer] = useState<ConversationListItemDto | null>(null);
  const [groupChats, setGroupChats] = useState<GroupChat[]>([]);
  const [threadMessages, setThreadMessages] = useState<MessageThreadItemDto[]>([]);
  /** Нормализованный me.userUuid на момент последней успешной загрузки ленты; без этого не расшифровываем (иначе кэш чужой ленты + новый JWT). */
  const [threadFetchedForViewerNorm, setThreadFetchedForViewerNorm] = useState<string | null>(null);
  const [threadLoading, setThreadLoading] = useState(false);
  const [threadError, setThreadError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  /* Идёт клиентское сжатие прикрепляемого видео (большие файлы перекодируются в реальном времени). */

  const [searchQuery, setSearchQuery] = useState("");
  const [sortBy, setSortBy] = useState<"recent" | "unread">("recent");
  const [pendingDeleteConversation, setPendingDeleteConversation] = useState<
    | { kind: "dm"; peerUuid: string; displayName: string }
    | { kind: "group"; conversationUuid: string; displayName: string }
    | null
  >(null);
  const [deleteConversationModalClosing, setDeleteConversationModalClosing] = useState(false);
  const [deleteConversationBusy, setDeleteConversationBusy] = useState(false);
  const [deleteConversationError, setDeleteConversationError] = useState<string | null>(null);
  const [listFolder, setListFolder] = useState<ChatListFolderId>("all");
  const [filterFrom, setFilterFrom] = useState<"all" | "people" | "communities" | "dev">("all");
  const [dropdownSortOpen, setDropdownSortOpen] = useState(false);
  const [dropdownFilterOpen, setDropdownFilterOpen] = useState(false);
  const [createMenuOpen, setCreateMenuOpen] = useState(false);
  const [createFolderOpen, setCreateFolderOpen] = useState(false);
  const [createGroupOpen, setCreateGroupOpen] = useState(false);
  const [groupMembersOpen, setGroupMembersOpen] = useState(false);
  const [groupMembersBusy, setGroupMembersBusy] = useState(false);
  const [groupMembersError, setGroupMembersError] = useState<string | null>(null);
  /** Локальный until-мут (UI countdown); forever/sync — overlay.mutedByPeer. */
  const [mutedPeers, setMutedPeers] = useState<Record<string, ConversationMuteEntry>>({});
  const overlayState = useChatListOverlayState();
  const hydrateOverlay = useChatListOverlayHydrate();
  const archivedByPeer = overlayState.archivedByPeer;
  const archivedByConversation = overlayState.archivedByConversation ?? {};
  const mutedByPeer = overlayState.mutedByPeer;
  const compose = useMessageComposeDraft();
  const [decryptedById, setDecryptedById] = useState<Record<string, FscpMessagePlaintext>>({});
  const [decryptFailById, setDecryptFailById] = useState<Record<string, string>>({});
  const conversationsRef = useRef<ConversationListItemDto[]>([]);
  /** Пока идёт POST+GET после отправки — подмешиваем в ответ листинга, если messageUuid ещё нет. */
  const pendingOutgoingRef = useRef<MessageThreadItemDto | null>(null);
  const scrollMessagesRef = useRef<HTMLDivElement | null>(null);
  /** Outer: compose-growth release. Inner: insertLift. */
  const messagesGrowthHostRef = useRef<HTMLDivElement | null>(null);
  const messagesInnerRef = useRef<HTMLDivElement | null>(null);
  const messagesChatViewRef = useRef<HTMLDivElement | null>(null);
  /** После успешной загрузки ленты — отслеживаем дифф для новых сообщений собеседника. */
  const scrollTrackingReadyRef = useRef(false);
  const prevSeenMessageIdsRef = useRef<Set<string>>(new Set());
  /** Первый optimistic append — insertLift; ACK replace не ставит флаг. */
  const pendingInsertLiftRef = useRef(false);
  /**
   * Multi-line/images send: px схлопывания chrome — play growth в layout-effect
   * после commit CSS vars (pad jump под LiftLock). Peer path не читает.
   */
  const pendingGrowthCollapsePxRef = useRef(0);
  const atBottomRef = useRef(true);
  const openRepinUntilRef = useRef(0);
  /** Пока идёт insertLift — не трогать scrollTop из ResizeObserver (иначе дергание). */
  const liftActiveUntilRef = useRef(0);
  /** Абсолютный deadline снятия `.messagesChatViewLiftLock` (performance.now). */
  const liftLockUntilRef = useRef(0);
  const liftLockUnlockTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [openRevealDeadlineElapsed, setOpenRevealDeadlineElapsed] = useState(false);
  const selectedOtherUuidRef = useRef<string | null>(null);
  selectedOtherUuidRef.current = selectedOtherUuid;
  const [peerBelowScrollCount, setPeerBelowScrollCount] = useState(0);
  /** Следующее выравнивание скролла рейла (центр / края) — только после открытия из основного списка или из URL, не при переключении в мини-списке. */
  // const alignRailScrollFromMainListRef = useRef(false);

  const [panelAnimEpoch, setPanelAnimEpoch] = useState(0);
  const [panelTransition, setPanelTransition] = useState<MessagesPanelTransition>(null);
  const panelTransitionClearRef = useRef<number | null>(null);
  /** «Stop and send»: the take is staged first, the send fires from the stage effect below. */
  const sendVoiceAfterRecordingRef = useRef(false);
  /** Draft voice created by a stop-and-send take; the send waits until it is in the stage. */
  const autoSendVoiceIdRef = useRef<string | null>(null);

  const handleRecordedVoice = useCallback(
    (recorded: RecordedVoiceDraft) => {
      const staged = compose.addVoiceFromRecording(recorded);
      if (!staged) {
        sendVoiceAfterRecordingRef.current = false;
        return;
      }
      if (sendVoiceAfterRecordingRef.current) {
        sendVoiceAfterRecordingRef.current = false;
        autoSendVoiceIdRef.current = staged.id;
      }
    },
    [compose],
  );

  const voiceRecorder = useVoiceRecorder(handleRecordedVoice);
  const composeInputRef = useRef<HTMLTextAreaElement | null>(null);
  const composeSurfaceRef = useRef<HTMLDivElement | null>(null);
  const composeAttachStripsRef = useRef<HTMLDivElement | null>(null);

  const focusAfterStagedRemoval = useCallback((removedOrdinal: number) => {
    window.requestAnimationFrame(() => {
      const stage = composeAttachStripsRef.current;
      const buttons = stage
        ? Array.from(stage.querySelectorAll<HTMLButtonElement>("[data-staged-remove]"))
        : [];
      if (buttons.length > 0) {
        buttons[Math.min(removedOrdinal, buttons.length - 1)]?.focus();
        return;
      }
      composeInputRef.current?.focus();
    });
  }, []);

  const removeStagedItem = useCallback(
    (kind: StagedMediaKind, index: number) => {
      const ordinal = stagedMediaOrdinal(
        {
          images: compose.images.length,
          videos: compose.videos.length,
          voices: compose.voices.length,
        },
        { kind, index },
      );
      if (kind === "image") compose.removeImageAt(index);
      else if (kind === "video") compose.removeVideoAt(index);
      else compose.removeVoiceAt(index);
      focusAfterStagedRemoval(ordinal);
    },
    [compose, focusAfterStagedRemoval],
  );

  const clearStagedMedia = useCallback(() => {
    compose.clearImages();
    compose.clearVideos();
    compose.clearVoices();
    composeInputRef.current?.focus();
  }, [compose]);
  const [composeExtraRows, setComposeExtraRows] = useState(0);
  /** Фактическая высота полосы вложений; 0 — полосы нет. */
  const [composeStripsHeight, setComposeStripsHeight] = useState(0);
  const [stickerPanelOpen, setStickerPanelOpen] = useState(false);
  const [stickerPanelRendered, setStickerPanelRendered] = useState(false);
  const [stickerPanelClosing, setStickerPanelClosing] = useState(false);
  const [stickerPanelTab, setStickerPanelTab] = useState<StickerPanelTab>("emoji");
  const [stickerTabTransition, setStickerTabTransition] = useState<StickerTabTransition>(null);
  const [stickerTabAnimEpoch, setStickerTabAnimEpoch] = useState(0);
  const stickerTabTransitionClearRef = useRef<number | null>(null);
  const [composeAttachMenuCloseNonce, setComposeAttachMenuCloseNonce] = useState(0);
  const [composeAttachMenuOpen, setComposeAttachMenuOpen] = useState(false);
  const [replyTo, setReplyTo] = useState<MessageReplyDraft | null>(null);

  const requestCloseStickerPanel = useCallback(() => {
    if (!stickerPanelRendered || stickerPanelClosing) return;
    if (stickerTabTransitionClearRef.current !== null) {
      window.clearTimeout(stickerTabTransitionClearRef.current);
      stickerTabTransitionClearRef.current = null;
    }
    setStickerTabTransition(null);
    if (typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setStickerPanelOpen(false);
      setStickerPanelRendered(false);
      setStickerPanelClosing(false);
      return;
    }
    setStickerPanelClosing(true);
    setStickerPanelOpen(false);
  }, [stickerPanelRendered, stickerPanelClosing]);

  const selectStickerPanelTab = useCallback(
    (tab: StickerPanelTab) => {
      if (tab === stickerPanelTab || stickerPanelClosing) return;

      if (stickerTabTransitionClearRef.current !== null) {
        window.clearTimeout(stickerTabTransitionClearRef.current);
        stickerTabTransitionClearRef.current = null;
      }

      const reduced =
        typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

      if (!reduced) {
        setStickerTabTransition(tab === "emoji" ? "toEmoji" : "toStickers");
        setStickerTabAnimEpoch((epoch) => epoch + 1);
        stickerTabTransitionClearRef.current = window.setTimeout(() => {
          setStickerTabTransition(null);
          stickerTabTransitionClearRef.current = null;
        }, STICKER_TAB_TRANSITION_MS);
      }

      setStickerPanelTab(tab);
    },
    [stickerPanelClosing, stickerPanelTab],
  );

  const requestCloseComposeAttachMenu = useCallback(() => {
    setComposeAttachMenuCloseNonce((nonce) => nonce + 1);
  }, []);

  const toggleStickerPanel = useCallback(() => {
    if (stickerPanelClosing) return;
    if (stickerPanelRendered) {
      requestCloseStickerPanel();
      return;
    }
    requestCloseComposeAttachMenu();
    setStickerPanelRendered(true);
    setStickerPanelOpen(true);
    setStickerPanelClosing(false);
  }, [
    stickerPanelClosing,
    stickerPanelRendered,
    requestCloseStickerPanel,
    requestCloseComposeAttachMenu,
  ]);

  useEffect(() => {
    if (!stickerPanelClosing) return;
    const timeoutId = window.setTimeout(() => {
      setStickerPanelRendered(false);
      setStickerPanelClosing(false);
    }, STICKER_PANEL_CLOSE_MS);
    return () => window.clearTimeout(timeoutId);
  }, [stickerPanelClosing]);

  useEffect(() => {
    if (!stickerPanelRendered || stickerPanelClosing) return;

    const handlePointerDown = (event: PointerEvent) => {
      const surface = composeSurfaceRef.current;
      if (surface && event.target instanceof Node && surface.contains(event.target)) return;
      requestCloseStickerPanel();
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      requestCloseStickerPanel();
      composeInputRef.current?.focus();
    };

    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [stickerPanelRendered, stickerPanelClosing, requestCloseStickerPanel]);

  useLayoutEffect(() => {
    if (compose.mode !== "text") {
      setComposeExtraRows(0);
      return;
    }

    const input = composeInputRef.current;
    if (!input) return;

    const computed = window.getComputedStyle(input);
    const measure = document.createElement("textarea");
    measure.value = input.value || input.placeholder;
    measure.setAttribute("aria-hidden", "true");
    measure.style.position = "fixed";
    measure.style.left = "-100vw";
    measure.style.top = "0";
    measure.style.width = `${input.clientWidth}px`;
    measure.style.minHeight = "0";
    measure.style.height = "0";
    measure.style.padding = computed.padding;
    measure.style.border = computed.border;
    measure.style.boxSizing = computed.boxSizing;
    measure.style.font = computed.font;
    measure.style.letterSpacing = computed.letterSpacing;
    measure.style.lineHeight = computed.lineHeight;
    measure.style.whiteSpace = "pre-wrap";
    measure.style.wordBreak = "break-word";
    measure.style.overflow = "hidden";
    document.body.appendChild(measure);
    const visibleRows = Math.max(
      1,
      Math.ceil((measure.scrollHeight - composeTextVerticalPaddingPx()) / composeTextLineHeightPx())
    );
    measure.remove();

    setComposeExtraRows(Math.min(COMPOSE_MAX_EXTRA_ROWS, Math.max(0, visibleRows - 1)));
  }, [compose.mode, compose.text]);

  const composeExtraHeight = composeExtraRows * composeTextLineHeightPx();
  const composeHasStagedMedia =
    compose.images.length > 0 || compose.videos.length > 0 || compose.voices.length > 0;
  const composeStageCounts = {
    images: compose.images.length,
    videos: compose.videos.length,
    voices: compose.voices.length,
  };
  const composeStripCount =
    compose.mode === "text"
      ? (replyTo ? 1 : 0) + (composeHasStagedMedia ? 1 : 0)
      : 0;
  /*
   * Полоса вложений — часть border-box поля, её высоту нельзя выводить из
   * констант: одна полоса = 1×step над карточками + 4×step карточки, две —
   * ещё gap. В поле при появлении полосы `padding-top` обнуляется (`:has`),
   * поэтому реальный рост поля меньше высоты полосы на этот отступ.
   * Меряем полосу, чтобы padding ленты, линия и compose не разъезжались.
   */
  useLayoutEffect(() => {
    const el = composeAttachStripsRef.current;
    if (!el) {
      setComposeStripsHeight((prev) => (prev === 0 ? prev : 0));
      return;
    }
    const read = () => {
      const next = Math.round(el.getBoundingClientRect().height * 100) / 100;
      setComposeStripsHeight((prev) => (Math.abs(prev - next) < 0.5 ? prev : next));
    };
    read();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(read);
    observer.observe(el);
    return () => observer.disconnect();
  }, [composeStripCount]);

  const composeImagesExtraHeight =
    composeStripCount > 0
      ? Math.max(0, composeStripsHeight - composeTextVerticalPaddingPx())
      : 0;
  const messagesChatViewStyle = useMemo(
    () =>
      ({
        "--messages-compose-extra-height": `${composeExtraHeight}px`,
        "--messages-compose-images-extra": `${composeImagesExtraHeight}px`,
      }) as CSSProperties,
    [composeExtraHeight, composeImagesExtraHeight]
  );

  const scheduleLiftLockUnlock = useCallback((holdMs: number) => {
    const until = performance.now() + holdMs;
    liftLockUntilRef.current = Math.max(liftLockUntilRef.current, until);
    if (liftLockUnlockTimerRef.current != null) {
      clearTimeout(liftLockUnlockTimerRef.current);
      liftLockUnlockTimerRef.current = null;
    }
    const delay = Math.max(0, liftLockUntilRef.current - performance.now());
    liftLockUnlockTimerRef.current = setTimeout(() => {
      liftLockUnlockTimerRef.current = null;
      liftLockUntilRef.current = 0;
      messagesChatViewRef.current?.classList.remove(styles.messagesChatViewLiftLock);
    }, delay);
  }, []);

  /**
   * Текст и chrome схлопываем сразу. При collapsePx>0 — snapshot в ref;
   * LiftLock + growth WAAPI (−E→0) стартуют в layout-effect после commit CSS vars.
   */
  const resetComposeUiAfterSend = useCallback(() => {
    const collapsePx = composeExtraHeight + composeImagesExtraHeight;
    if (collapsePx > 0) {
      pendingGrowthCollapsePxRef.current = Math.round(collapsePx);
    }
    setComposeExtraRows(0);
    compose.reset();
    setReplyTo(null);
  }, [compose, composeExtraHeight, composeImagesExtraHeight]);

  // Pad jump base+E→base под LiftLock + sync translateY(-E)→WAAPI 0 (Mobile −liveComposeGrowth).
  useLayoutEffect(() => {
    const px = pendingGrowthCollapsePxRef.current;
    if (px <= 0) return;
    if (composeExtraRows !== 0 || composeImagesExtraHeight !== 0) return;
    const host = messagesGrowthHostRef.current;
    // Host ещё нет — pending оставляем; повторим на следующем layout.
    if (!host) return;
    pendingGrowthCollapsePxRef.current = 0;
    messagesChatViewRef.current?.classList.add(styles.messagesChatViewLiftLock);
    playComposeListGrowthRelease(host, px);
    scheduleLiftLockUnlock(COMPOSE_LIST_GROWTH_MS + 64);
  }, [composeExtraRows, composeImagesExtraHeight, scheduleLiftLockUnlock]);

  conversationsRef.current = conversations;

  const applyPanelTransition = useCallback((transition: MessagesPanelTransition) => {
    if (panelTransitionClearRef.current !== null) {
      window.clearTimeout(panelTransitionClearRef.current);
      panelTransitionClearRef.current = null;
    }

    const reduced =
      typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    if (!reduced && transition !== null) {
      setPanelAnimEpoch((epoch) => epoch + 1);
      setPanelTransition(transition);
      panelTransitionClearRef.current = window.setTimeout(() => {
        setPanelTransition(null);
        panelTransitionClearRef.current = null;
      }, MESSAGES_PANEL_TRANSITION_CLEAR_MS);
    } else {
      setPanelTransition(null);
    }
  }, []);

  const mutePeerViaApi = useCallback(
    (peerUuid: string, muted: boolean) => {
      const viewer = me?.userUuid?.trim();
      if (!viewer || !peerUuid.trim()) return;
      const uuid = dmConversationUuid(viewer, peerUuid);
      void setChatListMuted(peerUuid, uuid, muted);
    },
    [me?.userUuid],
  );

  /** Сброс только локального until-индикатора; серверный mute не трогаем. */
  const clearLocalTemporaryMute = useCallback((peerUuid: string) => {
    setMutedPeers((prev) => {
      if (!(peerUuid in prev)) return prev;
      const next = { ...prev };
      delete next[peerUuid];
      return next;
    });
  }, []);

  const clearPeerMuted = useCallback(
    (peerUuid: string) => {
      clearLocalTemporaryMute(peerUuid);
      mutePeerViaApi(peerUuid, false);
    },
    [clearLocalTemporaryMute, mutePeerViaApi],
  );

  const setPeerMutedForever = useCallback(
    (peerUuid: string) => {
      clearLocalTemporaryMute(peerUuid);
      mutePeerViaApi(peerUuid, true);
    },
    [clearLocalTemporaryMute, mutePeerViaApi],
  );

  const setPeerMutedTemporary = useCallback(
    (peerUuid: string) => {
      // Overlay SoT — boolean mute (как Mobile). Countdown — только Web UI;
      // по истечении mute на сервере остаётся, пока пользователь не снимет явно.
      setMutedPeers((prev) => ({
        ...prev,
        [peerUuid]: { kind: "until", untilMs: Date.now() + CONVERSATION_MUTE_DEFAULT_DURATION_MS },
      }));
      mutePeerViaApi(peerUuid, true);
    },
    [mutePeerViaApi],
  );

  const getPeerMute = useCallback(
    (peerUuid: string): ConversationMuteEntry | null => {
      const local = mutedPeers[peerUuid];
      if (local && isConversationMuteActive(local)) return local;
      if (peerUuid in mutedByPeer) return { kind: "forever" };
      return null;
    },
    [mutedByPeer, mutedPeers],
  );

  const isPeerArchived = useCallback((peerUuid: string) => peerUuid in archivedByPeer, [archivedByPeer]);

  useEffect(() => {
    hydrateOverlay(me?.userUuid ?? null);
  }, [hydrateOverlay, me?.userUuid]);

  // FSCP-ORG sync only when bootstrap finished and identity keys are ready.
  useEffect(() => {
    setChatListOverlayFscpReady(!fscpBootstrapLoading && fscpReady);
  }, [fscpReady, fscpBootstrapLoading]);

  // Повторный GET после готовности сессии и при возврате на вкладку —
  // иначе stale localStorage выглядит как «локальные» папки без сервера.
  useEffect(() => {
    if (
      !isClient ||
      !hasToken ||
      !me?.userUuid ||
      fscpBootstrapLoading ||
      !fscpReady
    ) {
      return;
    }
    refreshChatListOverlay();
    const onVisible = () => {
      if (document.visibilityState === "visible") refreshChatListOverlay();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, [hasToken, isClient, me?.userUuid, fscpReady, fscpBootstrapLoading]);

  const customEntities = overlayState.entities;
  const customFolderDefs = useMemo(() => entitiesToFolderDefs(customEntities), [customEntities]);
  const membership = useMemo(() => membershipByEntityId(customEntities), [customEntities]);
  const knownCustomIds = useMemo(() => new Set(customEntities.map((e) => e.id)), [customEntities]);
  // Иконка Архива / лимит слотов — ORG maps (без ∩ пустого list).
  const archivedCount = useMemo(() => {
    const owner = me?.userUuid?.trim();
    const dmSet = owner
      ? dmConversationUuidsOfArchivedPeers(owner, archivedByPeer)
      : undefined;
    return countArchivedForFolderIcon(archivedByPeer, archivedByConversation, dmSet);
  }, [archivedByConversation, archivedByPeer, me?.userUuid]);
  const visibleFolders = useMemo(
    () => listVisibleChatFolders(archivedCount, customFolderDefs),
    [archivedCount, customFolderDefs],
  );
  const canCreateFolder = useMemo(
    () => canCreateChatListFolder(archivedCount, customFolderDefs.length),
    [archivedCount, customFolderDefs.length],
  );
  const canArchivePeer = useMemo(
    () => canArchiveChatListPeer(archivedCount, customFolderDefs.length),
    [archivedCount, customFolderDefs.length],
  );
  const activeFolder = normalizeChatListFolder(listFolder, archivedCount, knownCustomIds);
  const folderPickOptions = useMemo(
    () =>
      visibleFolders
        .filter((f) => f.id !== CHAT_LIST_ARCHIVE_FOLDER_ID)
        .map((f) => ({ id: f.id, label: f.label })),
    [visibleFolders],
  );

  useEffect(() => {
    if (listFolder !== activeFolder) setListFolder(activeFolder);
  }, [activeFolder, listFolder]);

  const requireOrganizerKeys = useCallback(() => {
    if (fscpReady) return true;
    // No silent no-op: unlock sheet (password) or open anyway so user sees FSCP state.
    openFscpUnlock();
    return false;
  }, [fscpReady, openFscpUnlock]);

  const archivePeer = useCallback(
    (peerUuid: string, conversationUuid?: string) => {
      const viewer = me?.userUuid?.trim();
      if (!viewer) return;
      if (!requireOrganizerKeys()) return;
      if (!canArchivePeer) {
        window.alert(
          "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
        );
        return;
      }
      const uuid = conversationUuid?.trim() || dmConversationUuid(viewer, peerUuid);
      void (async () => {
        const ok = await setChatListArchived(peerUuid, uuid, true);
        if (!ok) {
          window.alert(
            "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
          );
          return;
        }
        notifyMessagesUnreadChanged();
      })();
    },
    [canArchivePeer, me?.userUuid, requireOrganizerKeys],
  );

  const unarchivePeer = useCallback(
    (peerUuid: string, conversationUuid?: string) => {
      const viewer = me?.userUuid?.trim();
      if (!viewer) return;
      if (!requireOrganizerKeys()) return;
      const uuid = conversationUuid?.trim() || dmConversationUuid(viewer, peerUuid);
      void (async () => {
        await setChatListArchived(peerUuid, uuid, false);
        notifyMessagesUnreadChanged();
      })();
    },
    [me?.userUuid, requireOrganizerKeys],
  );

  useEffect(() => {
    const id = window.setInterval(() => {
      const nowMs = Date.now();
      setMutedPeers((prev) => {
        let changed = false;
        const next = { ...prev };
        for (const [peerUuid, entry] of Object.entries(prev)) {
          if (entry.kind === "until" && entry.untilMs <= nowMs) {
            delete next[peerUuid];
            changed = true;
          }
        }
        return changed ? next : prev;
      });
    }, 30_000);
    return () => window.clearInterval(id);
  }, []);

  const closeChat = useCallback(() => {
    if (!selectedTarget) return;
    applyPanelTransition("fromLeft");
    setSelectedTarget(null);
    setSelectedPeer(null);
  }, [applyPanelTransition, selectedTarget]);

  useEffect(() => {
    const onPopToList = () => closeChat();
    window.addEventListener(MESSAGES_POP_TO_LIST_EVENT, onPopToList);
    return () => window.removeEventListener(MESSAGES_POP_TO_LIST_EVENT, onPopToList);
  }, [closeChat]);

  const archiveGroup = useCallback(
    (conversationUuid: string) => {
      const uuid = conversationUuid.trim();
      if (!uuid) return;
      if (!requireOrganizerKeys()) return;
      if (!canArchivePeer) {
        window.alert(
          "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
        );
        return;
      }
      void (async () => {
        const ok = await setChatListGroupArchived(uuid, true);
        if (!ok) {
          window.alert(
            "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
          );
          return;
        }
        if (selectedGroupUuid === uuid) closeChat();
        notifyMessagesUnreadChanged();
      })();
    },
    [canArchivePeer, closeChat, requireOrganizerKeys, selectedGroupUuid],
  );

  const unarchiveGroup = useCallback(
    (conversationUuid: string) => {
      const uuid = conversationUuid.trim();
      if (!uuid) return;
      if (!requireOrganizerKeys()) return;
      void (async () => {
        await setChatListGroupArchived(uuid, false);
        notifyMessagesUnreadChanged();
      })();
    },
    [requireOrganizerKeys],
  );

  const applyThreadOpen = useCallback(
    (target: ThreadOpenTarget) => {
      const viewerNorm = me?.userUuid?.trim().toLowerCase() ?? "";
      const snap = threadOpenSnapshot(viewerNorm, target);
      setThreadMessages(snap.messages);
      setThreadLoading(false);
      setThreadFetchedForViewerNorm(snap.fetchedForViewerNorm);
      setDecryptedById(snap.decryptedById);
      setDecryptFailById(snap.decryptFailById);
      setThreadError(null);
      const traceId = target.kind === "dm" ? target.peerUuid : target.conversationUuid;
      markMessagesOpenClick(traceId);
      if (snap.messages.length > 0) markMessagesOpenFirstRows(traceId);
    },
    [me?.userUuid],
  );

  const switchChat = useCallback(
    (chat: ConversationListItemDto) => {
      if (
        selectedTarget?.kind === "dm" &&
        selectedTarget.otherUserUuid === chat.otherUserUuid
      ) {
        return;
      }

      if (!selectedTarget) {
        applyPanelTransition("fromRight");
      } else if (selectedTarget.kind === "dm") {
        const prevIdx = conversationsRef.current.findIndex(
          (c) => c.otherUserUuid === selectedTarget.otherUserUuid,
        );
        const nextIdx = conversationsRef.current.findIndex(
          (c) => c.otherUserUuid === chat.otherUserUuid,
        );
        if (prevIdx !== -1 && nextIdx !== -1) {
          applyPanelTransition(nextIdx > prevIdx ? "fromBottom" : "fromTop");
        } else {
          applyPanelTransition("fromRight");
        }
      } else {
        applyPanelTransition("fromRight");
      }

      setSelectedPeer(chat);
      setSelectedTarget({ kind: "dm", otherUserUuid: chat.otherUserUuid });
      applyThreadOpen({ kind: "dm", peerUuid: chat.otherUserUuid });
    },
    [applyPanelTransition, applyThreadOpen, selectedTarget],
  );

  const openGroupChat = useCallback(
    (conversationUuid: string) => {
      if (
        selectedTarget?.kind === "groupChat" &&
        selectedTarget.conversationUuid === conversationUuid
      ) {
        return;
      }
      applyPanelTransition("fromRight");
      setSelectedPeer(null);
      setSelectedTarget({ kind: "groupChat", conversationUuid });
      applyThreadOpen({ kind: "group", conversationUuid });
    },
    [applyPanelTransition, applyThreadOpen, selectedTarget],
  );

  const applyConversationPage = useCallback((page: MsgConversationsPage) => {
    conversationsCache.set(page);
    const list = page.items.map(toConversationDto);
    setConversations(list);
    setListError(null);
    setSelectedPeer((prev) => {
      if (!prev) return null;
      const updated = list.find((c) => c.otherUserUuid === prev.otherUserUuid);
      return updated ?? prev;
    });
  }, []);

  const refreshConversationList = useCallback(async () => {
    const page = await conversationsCache.get();
    applyConversationPage(page);
  }, [applyConversationPage]);

  /** Таймер debounce вне стейта: иначе он попал бы в deps эффекта и пересоздавался на каждом рендере. */
  const conversationListRefreshTimeoutRef = useRef<number | null>(null);

  const scheduleConversationListRefresh = useCallback(() => {
    if (conversationListRefreshTimeoutRef.current !== null) {
      window.clearTimeout(conversationListRefreshTimeoutRef.current);
    }
    conversationListRefreshTimeoutRef.current = window.setTimeout(() => {
      conversationListRefreshTimeoutRef.current = null;
      void refreshConversationList();
    }, CONVERSATION_LIST_REFRESH_DEBOUNCE_MS);
  }, [refreshConversationList]);

  useEffect(() => {
    return () => {
      if (conversationListRefreshTimeoutRef.current !== null) {
        window.clearTimeout(conversationListRefreshTimeoutRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!isClient) return;
    const onMessagesChanged = (event: Event) => {
      scheduleConversationListRefresh();
      void refreshGroupsRef.current?.();
      const detail = (event as CustomEvent<MessagesChangedDetail | undefined>).detail;
      const incomingConversationUuid = detail?.conversationUuid?.trim().toLowerCase();
      const signalKind = detail?.kind;
      const viewerUuid = me?.userUuid?.trim() ?? "";
      if (!incomingConversationUuid || !viewerUuid) return;

      const openGroupUuid = selectedGroupUuid?.trim().toLowerCase() ?? "";
      const openIsGroup =
        selectedTarget?.kind === "groupChat" && openGroupUuid.length > 0;
      if (
        openIsGroup &&
        incomingConversationUuid === openGroupUuid &&
        signalKind !== "dm"
      ) {
        const viewerNorm = viewerUuid.toLowerCase();
        invalidateGroupConversationThread(viewerNorm, selectedGroupUuid!);
        void (async () => {
          try {
            const page = await getGroupConversationThread(viewerNorm, selectedGroupUuid!);
            let rows = groupApiMessagesToThread(page.items);
            const pending = pendingOutgoingRef.current;
            if (pending && !rows.some((r) => r.messageUuid === pending.messageUuid)) {
              rows = mergePendingOutgoing(rows, pending);
            }
            setThreadMessages(rows);
            setThreadFetchedForViewerNorm(viewerNorm);
          } catch {
            /* keep current thread */
          }
        })();
        if (document.visibilityState !== "visible") return;
        void apiMarkGroupRead(selectedGroupUuid!)
          .then(() => {
            setGroupChats((prev) =>
              prev.map((g) =>
                g.conversationUuid === selectedGroupUuid ? { ...g, unreadCount: 0 } : g,
              ),
            );
            notifyMessagesUnreadChanged();
          })
          .catch(() => {});
        return;
      }

      if (signalKind === "groupChat") return;

      const peer = selectedOtherUuid?.trim() ?? "";
      if (!peer) return;
      const openConversationUuid = dmConversationUuid(viewerUuid, peer).toLowerCase();
      if (incomingConversationUuid !== openConversationUuid) return;

      const viewerNorm = viewerUuid.toLowerCase();
      invalidateConversationThread(viewerNorm, peer);
      void (async () => {
        try {
          const page = await getConversationThread(viewerNorm, peer);
          let rows = page.items.map(toMessageDto);
          const pending = pendingOutgoingRef.current;
          if (pending && !rows.some((r) => r.messageUuid === pending.messageUuid)) {
            rows = mergePendingOutgoing(rows, pending);
          }
          setThreadMessages(rows);
          setThreadFetchedForViewerNorm(viewerNorm);
        } catch {
          /* keep current thread */
        }
      })();

      // Parity Mobile: while the chat is open and the tab is visible, mark incoming as read
      // so the peer gets live ✓✓ without requiring re-enter.
      if (document.visibilityState !== "visible") return;
      void msgMarkReadForUser(viewerNorm, peer)
        .then(() => {
          setConversations((prev) =>
            prev.map((c) => (c.otherUserUuid === peer ? { ...c, unreadCount: 0 } : c)),
          );
          notifyMessagesUnreadChanged();
        })
        .catch(() => {
          /* не блокируем чат */
        });
    };
    window.addEventListener(MESSAGES_UNREAD_CHANGED_EVENT, onMessagesChanged);
    return () => window.removeEventListener(MESSAGES_UNREAD_CHANGED_EVENT, onMessagesChanged);
  }, [
    isClient,
    me?.userUuid,
    scheduleConversationListRefresh,
    selectedOtherUuid,
    selectedGroupUuid,
    selectedTarget?.kind,
  ]);

  useEffect(() => {
    if (!isClient) return;
    const onReadChanged = (event: Event) => {
      const detail = (event as CustomEvent<ReadChangedDetail | undefined>).detail;
      const readConversationUuid = detail?.conversationUuid?.trim().toLowerCase();
      const viewerUuid = me?.userUuid?.trim() ?? "";
      const peer = selectedOtherUuid?.trim() ?? "";
      if (!readConversationUuid || !viewerUuid || !peer) return;
      const openConversationUuid = dmConversationUuid(viewerUuid, peer).toLowerCase();
      if (readConversationUuid !== openConversationUuid) return;
      setThreadMessages((prev) =>
        prev.map((m) =>
          m.isFromMe && m.sendStatus !== "sending" ? { ...m, isRead: true } : m,
        ),
      );
    };
    window.addEventListener(READ_CHANGED_EVENT, onReadChanged);
    return () => window.removeEventListener(READ_CHANGED_EVENT, onReadChanged);
  }, [isClient, me?.userUuid, selectedOtherUuid]);

  /** Возврат во вкладку после долгого отсутствия — список должен догнать пропущенное, а не показать кэш. */
  useEffect(() => {
    if (!isClient || !hasToken) return;
    const onVisibilityChange = () => {
      if (document.visibilityState !== "visible") return;
      conversationsCache.invalidate();
      void conversationsCache.refresh().then(applyConversationPage).catch(() => {});
      const viewer = me?.userUuid?.trim() ?? "";
      const peer = selectedOtherUuid?.trim() ?? "";
      if (!viewer || !peer) return;
      void msgMarkReadForUser(viewer.toLowerCase(), peer)
        .then(() => {
          setConversations((prev) =>
            prev.map((c) => (c.otherUserUuid === peer ? { ...c, unreadCount: 0 } : c)),
          );
          notifyMessagesUnreadChanged();
        })
        .catch(() => {
          /* не блокируем чат */
        });
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => document.removeEventListener("visibilitychange", onVisibilityChange);
  }, [isClient, hasToken, applyConversationPage, me?.userUuid, selectedOtherUuid]);

  const viewerUuid = me?.userUuid?.trim() ?? "";
  const viewerNorm = viewerUuid.toLowerCase();

  useEffect(() => {
    if (selectedTarget?.kind === "groupChat" && selectedGroupUuid) {
      setOpenMessagesConversation(selectedGroupUuid);
      return () => setOpenMessagesConversation(null);
    }
    if (selectedTarget?.kind === "dm" && selectedOtherUuid && viewerUuid) {
      setOpenMessagesConversation(dmConversationUuid(viewerUuid, selectedOtherUuid));
      return () => setOpenMessagesConversation(null);
    }
    setOpenMessagesConversation(null);
    return undefined;
  }, [selectedGroupUuid, selectedOtherUuid, selectedTarget, viewerUuid]);
  const { listPreviewDecryptedByPeer, listPreviewDecryptFailByPeer, seedListPreview } =
    useMessagesListPreviewDecrypt(conversations, localE2eReady, viewerUuid);
  const { prefetchPeerThread, prefetchGroupThread, cancelPeerThreadWarm, cancelGroupThreadWarm } =
    usePreloadConversationThreads(viewerNorm, conversations, {
      viewerUuid,
      keysReady: localE2eReady,
      groups: groupChats,
    });
  usePreloadThreadMessageMedia(decryptedById);

  /**
   * Своя отправка удалась — строка списка и кэш обновляются локально, до ответа сервера.
   * `seedListPreview` обязан идти в том же синхронном блоке, что `setConversations`:
   * иначе эффект расшифровки увидит новый шифротекст без ключа засева, сочтёт превью
   * устаревшим и мигнёт «Расшифровка…».
   */
  const applyOutgoingToList = useCallback(
    (peerUuid: string, encryptedForMe: string, createdAt: string, plaintext: FscpMessagePlaintext) => {
      const patch: OutgoingListPatch = { peerUuid, encryptedForMe, createdAt };
      seedListPreview(peerUuid, encryptedForMe, plaintext);
      setConversations((prev) => patchConversationListForOutgoing(prev, patch));
      conversationsCache.patch((page) => patchConversationsPageForOutgoing(page, patch));
    },
    [seedListPreview],
  );

  useEffect(() => {
    if (!isClient || !hasToken) return;
    preloadMessageEmojiPicker();
  }, [isClient, hasToken]);

  useEffect(() => {
    if (!isClient || !hasToken) return;
    let cancelled = false;
    const cached = conversationsCache.peek();
    if (cached) {
      applyConversationPage(cached);
      setListLoading(false);
    } else {
      setListLoading(true);
    }
    setListError(null);
    (async () => {
      try {
        const page = await conversationsCache.get();
        if (cancelled) return;
        applyConversationPage(page);
      } catch (e) {
        if (!cancelled) {
          setListError(e instanceof ApiRequestError ? e.message : "Не удалось загрузить чаты");
        }
      } finally {
        if (!cancelled) setListLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [isClient, hasToken, me?.userUuid, applyConversationPage]);

  const composeResetRef = useRef(compose.reset);
  composeResetRef.current = compose.reset;

  useEffect(() => {
    scrollTrackingReadyRef.current = false;
    prevSeenMessageIdsRef.current = new Set();
    pendingInsertLiftRef.current = false;
    pendingGrowthCollapsePxRef.current = 0;
    atBottomRef.current = true;
    openRepinUntilRef.current = 0;
    liftActiveUntilRef.current = 0;
    liftLockUntilRef.current = 0;
    if (liftLockUnlockTimerRef.current != null) {
      clearTimeout(liftLockUnlockTimerRef.current);
      liftLockUnlockTimerRef.current = null;
    }
    messagesChatViewRef.current?.classList.remove(styles.messagesChatViewLiftLock);
    setOpenRevealDeadlineElapsed(false);
    resetChatListInsertLift(messagesInnerRef.current, messagesGrowthHostRef.current);
    setPeerBelowScrollCount(0);
    composeResetRef.current();
    voiceRecorder.cancel();
    const deadlineTimer = window.setTimeout(() => {
      setOpenRevealDeadlineElapsed(true);
    }, MESSAGES_OPEN_REVEAL_DEADLINE_MS);
    return () => {
      window.clearTimeout(deadlineTimer);
      pendingGrowthCollapsePxRef.current = 0;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- сброс черновика только при смене чата/зрителя
  }, [selectedOtherUuid, selectedGroupUuid, me?.userUuid]);

  const refreshGroups = useCallback(async () => {
    if (!hasToken || !me?.userUuid) {
      setGroupChats([]);
      return;
    }
    try {
      const items = await apiListGroups();
      const viewer = me.userUuid.trim();
      const mapped = await Promise.all(
        items.map(async (item) => {
          let preview: string | null = null;
          const wire = item.lastMessageEncryptedWire?.trim();
          if (wire && fscpReady) {
            try {
              const plain = await openGroupWire({
                ownerUserUuid: viewer,
                wire,
                viewerUserUuid: viewer,
              });
              preview = await plaintextPreview(plain);
            } catch {
              preview = "🔒";
            }
          } else if (wire) {
            preview = "🔒";
          }
          return mapGroupListItem(item, preview);
        }),
      );
      setGroupChats((prev) => mergeGroupListRefresh(prev, mapped));
      setChatListKnownGroupUuids(mapped.map((g) => g.conversationUuid));
    } catch {
      /* keep previous list */
    }
  }, [fscpReady, hasToken, me?.userUuid]);

  const refreshGroupsRef = useRef(refreshGroups);
  refreshGroupsRef.current = refreshGroups;

  useEffect(() => {
    if (!isClient || !hasToken) return;
    void refreshGroups();
  }, [isClient, hasToken, refreshGroups]);

  useEffect(() => {
    if (!selectedGroupUuid) {
      setGroupMembersOpen(false);
      setGroupMembersError(null);
      setGroupMembersBusy(false);
      return;
    }
    const groupViewerNorm = me?.userUuid?.trim().toLowerCase() ?? "";
    if (!groupViewerNorm) return;
    let cancelled = false;
    setThreadError(null);
    void loadGroupThreadAfterOpen({
      fetchMessages: () => getGroupConversationThread(groupViewerNorm, selectedGroupUuid),
      fetchDetail: () => apiGetGroup(selectedGroupUuid),
      markRead: async () => {
        await apiMarkGroupRead(selectedGroupUuid);
        setGroupChats((prev) =>
          prev.map((group) =>
            group.conversationUuid === selectedGroupUuid ? { ...group, unreadCount: 0 } : group,
          ),
        );
        notifyMessagesUnreadChanged();
      },
      onMessages: (page) => {
        let rows = groupApiMessagesToThread(page.items);
        const pending = pendingOutgoingRef.current;
        if (pending && !rows.some((row) => row.messageUuid === pending.messageUuid)) {
          rows = mergePendingOutgoing(rows, pending);
        }
        setThreadMessages(rows);
        setThreadFetchedForViewerNorm(groupViewerNorm);
        setThreadLoading(false);
      },
      onDetail: (detail) => {
        setGroupChats((prev) => {
          const existing = prev.find((group) => group.conversationUuid === selectedGroupUuid);
          const base =
            existing ??
            mapGroupListItem({
              conversationUuid: detail.conversationUuid,
              title: detail.title,
              createdByUserUuid: detail.createdByUserUuid,
              createdAt: detail.createdAt,
              memberCount: detail.members.length,
              lastMessageEncryptedWire: null,
              lastMessageAt: null,
              lastMessageIsFromMe: false,
              lastMessageSenderDisplayName: null,
              unreadCount: 0,
            });
          const merged = mergeGroupDetail(base, detail);
          if (existing) {
            return prev.map((group) =>
              group.conversationUuid === selectedGroupUuid ? merged : group,
            );
          }
          return [...prev, merged];
        });
      },
      afterPaint: (run) => {
        requestAnimationFrame(() => {
          if (!cancelled) run();
        });
      },
      isCancelled: () => cancelled,
    }).catch((error: unknown) => {
      if (!cancelled) {
        setThreadError(
          error instanceof ApiRequestError ? error.message : "Не удалось загрузить группу.",
        );
        setThreadLoading(false);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [selectedGroupUuid, me?.userUuid]);

  useEffect(() => {
    if (!isClient || !hasToken) return;
    const withUuid = searchParams.get("with");
    if (!withUuid || !isWellFormedUuid(withUuid)) return;
    const u = searchParams.get("u") ?? "";
    const n = (searchParams.get("n") ?? u).trim();
    // alignRailScrollFromMainListRef.current = true;
    applyPanelTransition("fromRight");
    setSelectedPeer({
      otherUserUuid: withUuid,
      otherUsername: u,
      otherDisplayName: n.length > 0 ? n : u.length > 0 ? u : "Пользователь",
      otherAvatarUuid: null,
      lastMessageUuid: "",
      lastMessageContent: null,
      lastMessageEncryptedForMe: null,
      lastMessageIsFromMe: false,
      hasEncryptedPreview: false,
      lastMessageAt: "",
      unreadCount: 0,
      otherUserIsOnline: false,
      otherUserLastSeenAt: null,
    });
    setSelectedTarget({ kind: "dm", otherUserUuid: withUuid });
    applyThreadOpen({ kind: "dm", peerUuid: withUuid });
    router.replace("/messages", { scroll: false });
  }, [isClient, hasToken, router, searchParams, applyPanelTransition, applyThreadOpen]);

  useEffect(() => {
    if (!isClient || !hasToken || !selectedOtherUuid) {
      if (selectedGroupUuid) return;
      setThreadMessages([]);
      setThreadFetchedForViewerNorm(null);
      setThreadLoading(false);
      setThreadError(null);
      return;
    }
    const dmViewerNorm = me?.userUuid?.trim().toLowerCase() ?? "";
    if (!dmViewerNorm) return;

    let cancelled = false;
    setThreadError(null);
    void (async () => {
      try {
        const page = await getConversationThread(dmViewerNorm, selectedOtherUuid);
        const rows = page.items.map(toMessageDto);
        const pending = pendingOutgoingRef.current;
        let next = rows;
        if (pending && !rows.some((row) => row.messageUuid === pending.messageUuid)) {
          next = mergePendingOutgoing(rows, pending);
        }
        if (!cancelled) {
          setThreadMessages(next);
          setThreadFetchedForViewerNorm(dmViewerNorm);
        }
        try {
          await msgMarkReadForUser(dmViewerNorm, selectedOtherUuid);
          if (!cancelled) {
            setConversations((prev) =>
              prev.map((conversation) =>
                conversation.otherUserUuid === selectedOtherUuid
                  ? { ...conversation, unreadCount: 0 }
                  : conversation,
              ),
            );
            notifyMessagesUnreadChanged();
          }
        } catch {
          /* не блокируем чат */
        }
      } catch (e) {
        if (!cancelled) {
          setThreadError(e instanceof ApiRequestError ? e.message : "Не удалось загрузить сообщения");
        }
      } finally {
        if (!cancelled) setThreadLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [isClient, hasToken, selectedOtherUuid, selectedGroupUuid, me?.userUuid]);

  const pinMessagesToBottom = useCallback((behavior: ScrollBehavior) => {
    const el = scrollMessagesRef.current;
    if (!el) return;
    pinMessagesScrollToBottom(el, behavior);
    atBottomRef.current = true;
  }, []);

  const jumpToLatestMessages = useCallback(() => {
    setPeerBelowScrollCount(0);
    pinMessagesToBottom("smooth");
  }, [pinMessagesToBottom]);

  const handleMessagesScroll = useCallback(() => {
    const el = scrollMessagesRef.current;
    if (!el) return;
    const nearBottom = isMessagesNearBottom(el);
    atBottomRef.current = nearBottom;
    if (nearBottom) setPeerBelowScrollCount(0);
  }, []);

  useThreadDecrypt({
    viewerNorm,
    threadKind: selectedGroupUuid ? "group" : selectedOtherUuid ? "dm" : null,
    threadId: selectedGroupUuid ?? selectedOtherUuid,
    messages: threadMessages,
    decryptedById,
    decryptFailById,
    setDecryptedById,
    setDecryptFailById,
    viewerUserUuid: me?.userUuid?.trim() ?? "",
    keysReady: localE2eReady,
    threadFetchedForViewerNorm,
  });

  const [presenceTick, setPresenceTick] = useState(0);
  const [peerTyping, setPeerTyping] = useState(false);
  const [presenceEpoch, setPresenceEpoch] = useState(() => sharedPresenceStore.getSessionEpoch());
  const typingEmitterRef = useRef<TypingEmitter | null>(null);
  const typingComposeSyncRef = useRef<{
    conv: string;
    text: string;
    mode: string;
  } | null>(null);

  useEffect(() => {
    return sharedPresenceStore.subscribe(() => {
      setPresenceTick((n) => n + 1);
      setPresenceEpoch(sharedPresenceStore.getSessionEpoch());
    });
  }, []);

  const conversationsWithPresence = useMemo(() => {
    return conversations.map((c) => {
      const overlay = sharedPresenceStore.overlayOnline(
        c.otherUserUuid,
        c.otherUserIsOnline,
        c.otherUserLastSeenAt,
      );
      return {
        ...c,
        otherUserIsOnline: overlay.isOnline,
        otherUserLastSeenAt: overlay.lastSeenAt,
      };
    });
  }, [conversations, presenceTick]);

  const filteredConversations = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    let list = filterConversationsByFolder(
      conversationsWithPresence,
      activeFolder,
      archivedByPeer,
      membership,
    );

    if (sortBy === "unread") {
      list = list.filter((item) => item.unreadCount > 0);
    }

    if (filterFrom === "communities") {
      list = list.filter(() => false);
    }
    if (filterFrom === "dev") {
      list = list.filter(() => false);
    }

    if (!query) return list;
    return list.filter((item) => {
      const preview = conversationPreview(item, listPreviewDecryptedByPeer, listPreviewDecryptFailByPeer).toLowerCase();
      return (
        item.otherDisplayName.toLowerCase().includes(query) ||
        item.otherUsername.toLowerCase().includes(query) ||
        preview.includes(query)
      );
    });
  }, [
    activeFolder,
    archivedByPeer,
    conversationsWithPresence,
    filterFrom,
    listPreviewDecryptFailByPeer,
    listPreviewDecryptedByPeer,
    membership,
    searchQuery,
    sortBy,
  ]);

  /** DM + FSCP-G group rows. Groups in «все» and «Архив» (not custom / people). */
  const mergedListItems = useMemo((): MessagesListItem[] => {
    const query = searchQuery.trim().toLowerCase();
    const items: MessagesListItem[] = filteredConversations.map((conversation) => ({
      kind: "dm",
      conversation,
    }));

    const showGroups =
      (activeFolder === "all" || activeFolder === "archived") && filterFrom === "all";
    if (showGroups) {
      let groups = filterGroupsByFolder(groupChats, activeFolder, archivedByConversation);
      if (sortBy === "unread") {
        groups = groups.filter((g) => g.unreadCount > 0);
      }
      if (query) {
        groups = groups.filter((g) => {
          const title = g.title.toLowerCase();
          const preview = formatGroupListPreview({
            preview: g.lastMessagePreview ?? "",
            isFromMe: g.lastMessageIsFromMe,
            senderDisplayName: g.lastMessageSenderDisplayName,
          }).toLowerCase();
          return title.includes(query) || preview.includes(query);
        });
      }
      for (const group of groups) {
        items.push({ kind: "groupChat", group });
      }
    }

    items.sort((a, b) => {
      const at =
        a.kind === "dm"
          ? Date.parse(a.conversation.lastMessageAt || "") || 0
          : Date.parse(a.group.lastMessageAt || a.group.createdAt || "") || 0;
      const bt =
        b.kind === "dm"
          ? Date.parse(b.conversation.lastMessageAt || "") || 0
          : Date.parse(b.group.lastMessageAt || b.group.createdAt || "") || 0;
      return bt - at;
    });
    return items;
  }, [
    activeFolder,
    archivedByConversation,
    filterFrom,
    filteredConversations,
    groupChats,
    searchQuery,
    sortBy,
  ]);

  const selectedGroupChat = useMemo(() => {
    if (!selectedGroupUuid) return null;
    return groupChats.find((g) => g.conversationUuid === selectedGroupUuid) ?? null;
  }, [groupChats, selectedGroupUuid]);

  const groupChatMe = useMemo((): GroupMember | null => {
    const uuid = me?.userUuid?.trim();
    if (!uuid || !me) return null;
    const username = (me.username ?? "").replace(/^@+/, "") || "me";
    const displayName = profileDisplayName(me.displayName ?? "", me.username ?? "") || username;
    return { userUuid: uuid, username, displayName };
  }, [me]);

  // const railInteractive = mergedListItems.length > 0;
  // const railScrollRef = useRef<HTMLDivElement>(null);

  const activeConversationsCount = useMemo(
    () => conversations.filter((item) => !isPeerArchived(item.otherUserUuid)).length,
    [conversations, isPeerArchived],
  );

  const archivedConversationsCount = useMemo(
    () => conversations.filter((item) => isPeerArchived(item.otherUserUuid)).length,
    [conversations, isPeerArchived],
  );

  const selectedConversationUuid = useMemo(() => {
    const viewer = me?.userUuid?.trim();
    const peer = selectedOtherUuid?.trim();
    if (!viewer || !peer) return null;
    return dmConversationUuid(viewer, peer);
  }, [me?.userUuid, selectedOtherUuid]);

  const chatHeaderPeer = useMemo((): ConversationListItemDto | null => {
    if (!selectedOtherUuid) return null;
    const fromList = conversationsWithPresence.find((c) => c.otherUserUuid === selectedOtherUuid);
    const base =
      fromList ??
      (selectedPeer?.otherUserUuid === selectedOtherUuid
        ? selectedPeer
        : {
            otherUserUuid: selectedOtherUuid,
            otherUsername: "",
            otherDisplayName: "Пользователь",
            otherAvatarUuid: null,
            lastMessageUuid: "",
            lastMessageContent: null,
            lastMessageEncryptedForMe: null,
            lastMessageIsFromMe: false,
            hasEncryptedPreview: false,
            lastMessageAt: "",
            unreadCount: 0,
            otherUserIsOnline: false,
            otherUserLastSeenAt: null,
          });
    const overlay = sharedPresenceStore.overlayOnline(
      base.otherUserUuid,
      base.otherUserIsOnline,
      base.otherUserLastSeenAt,
    );
    return {
      ...base,
      otherUserIsOnline: overlay.isOnline,
      otherUserLastSeenAt: overlay.lastSeenAt,
    };
  }, [conversationsWithPresence, selectedOtherUuid, selectedPeer, presenceTick]);

  useEffect(() => {
    const uuids = conversations.map((c) => c.otherUserUuid);
    if (selectedOtherUuid) uuids.push(selectedOtherUuid);
    if (!sharedPresenceStore.surfacesAccepted) {
      return () => sharedPresenceStore.unregisterSurface("messages");
    }
    sharedPresenceStore.registerSurface("messages", uuids);
    void sharedPresenceStore.resyncSnapshots().catch(() => {});
    return () => sharedPresenceStore.unregisterSurface("messages");
  }, [conversations, selectedOtherUuid, presenceEpoch]);

  useEffect(() => {
    if (!selectedConversationUuid || !selectedOtherUuid) {
      setPeerTyping(false);
      return undefined;
    }
    let clearTimer: number | null = null;
    const onTyping = (ev: Event) => {
      const detail = (ev as CustomEvent<TypingChangedDetail>).detail;
      if (!detail) return;
      if (detail.conversationUuid.trim().toLowerCase() !== selectedConversationUuid.trim().toLowerCase()) {
        return;
      }
      if (detail.userUuid.trim().toLowerCase() !== selectedOtherUuid.trim().toLowerCase()) return;
      if (clearTimer != null) window.clearTimeout(clearTimer);
      clearTimer = null;
      setPeerTyping(detail.isTyping);
      if (detail.isTyping) {
        clearTimer = window.setTimeout(() => {
          clearTimer = null;
          setPeerTyping(false);
        }, PRESENCE_TYPING_PEER_TTL_MS);
      }
    };
    window.addEventListener(TYPING_CHANGED_EVENT, onTyping);
    return () => {
      window.removeEventListener(TYPING_CHANGED_EVENT, onTyping);
      if (clearTimer != null) window.clearTimeout(clearTimer);
      setPeerTyping(false);
    };
  }, [selectedConversationUuid, selectedOtherUuid]);

  useEffect(() => {
    if (!selectedConversationUuid || !selectedOtherUuid) {
      typingEmitterRef.current?.dispose();
      typingEmitterRef.current = null;
      return undefined;
    }
    const conv = selectedConversationUuid;
    const other = selectedOtherUuid;
    const emitter = createTypingEmitter({
      postTyping: (isTyping) => apiPostTyping(conv, isTyping, other),
      onTrueHeartbeat: () => {
        if (typeof document !== "undefined" && document.visibilityState !== "visible") return;
        return apiPresenceHeartbeat();
      },
    });
    typingEmitterRef.current?.dispose();
    typingEmitterRef.current = emitter;
    return () => {
      emitter.dispose();
      if (typingEmitterRef.current === emitter) typingEmitterRef.current = null;
    };
  }, [selectedConversationUuid, selectedOtherUuid]);

  useEffect(() => {
    const emitter = typingEmitterRef.current;
    if (!emitter || !selectedConversationUuid) return;

    const prev = typingComposeSyncRef.current;
    const convChanged = !prev || prev.conv !== selectedConversationUuid;
    const textChanged = !!prev && prev.text !== compose.text;
    typingComposeSyncRef.current = {
      conv: selectedConversationUuid,
      text: compose.text,
      mode: compose.mode,
    };

    if (compose.mode !== "text") {
      emitter.stop();
      return;
    }
    // Leftover draft after chat switch / initial open must not claim typing.
    if (convChanged && !textChanged) return;
    emitter.onText(compose.text);
  }, [compose.text, compose.mode, selectedConversationUuid, selectedOtherUuid]);

  const messagesPageTitle = useMemo(() => {
    if (selectedGroupChat) return selectedGroupChat.title;
    if (!chatHeaderPeer) return null;
    return profileDisplayName(chatHeaderPeer.otherDisplayName, chatHeaderPeer.otherUsername);
  }, [chatHeaderPeer, selectedGroupChat]);

  useFloraPageTitleOverride(messagesPageTitle);

  const [presenceClock, setPresenceClock] = useState(0);
  useEffect(() => {
    if (!selectedOtherUuid) return undefined;
    const id = window.setInterval(() => {
      setPresenceClock((c) => c + 1);
    }, 30000);
    return () => window.clearInterval(id);
  }, [selectedOtherUuid]);

  const chatHeaderPresenceLine = useMemo(() => {
    if (!chatHeaderPeer) return null;
    if (peerTyping) {
      return { kind: "typing" as const, aria: "Собеседник печатает" as const };
    }
    if (chatHeaderPeer.otherUserIsOnline) {
      return { kind: "text" as const, text: "В сети", aria: "В сети" as const };
    }
    const was = formatWasOnlineRu(chatHeaderPeer.otherUserLastSeenAt, new Date());
    if (was) return { kind: "text" as const, text: was, aria: was };
    return { kind: "text" as const, text: "Не в сети", aria: "Не в сети" as const };
  }, [chatHeaderPeer, presenceClock, peerTyping]);

  /** Единая модель шапки открытого чата: один JSX, разные данные / ⋮. */
  const openChatHeader = useMemo(() => {
    if (selectedGroupChat) {
      const membersLabel = formatGroupMembersLabel(
        selectedGroupChat.memberCount || selectedGroupChat.members.length,
      );
      return {
        kind: "group" as const,
        title: selectedGroupChat.title,
        handle: null as string | null,
        profileHref: null as string | null,
        status: { kind: "text" as const, text: membersLabel, aria: membersLabel },
        online: false,
        avatar: {
          kind: "group" as const,
          title: selectedGroupChat.title,
          seed: selectedGroupChat.conversationUuid,
        },
        more: {
          chatMenuKind: "group" as const,
          conversationIsMuted: false,
          accessibility: {
            dialog: `Меню группы «${selectedGroupChat.title}»`,
            triggerOpen: `Действия — ${selectedGroupChat.title}`,
            triggerClose: "Закрыть меню группы",
          },
        },
      };
    }
    if (!chatHeaderPeer) return null;
    const title =
      chatHeaderPeer.otherDisplayName || chatHeaderPeer.otherUsername || "Пользователь";
    const handle = chatHeaderPeer.otherUsername.replace(/^@+/, "") || "…";
    const profileSlug =
      chatHeaderPeer.otherUsername.replace(/^@+/, "") || chatHeaderPeer.otherUserUuid;
    return {
      kind: "dm" as const,
      title,
      handle,
      profileHref: `/profile/${encodeURIComponent(profileSlug)}`,
      status: chatHeaderPresenceLine,
      online: chatHeaderPeer.otherUserIsOnline,
      avatar: {
        kind: "dm" as const,
        displayName: chatHeaderPeer.otherDisplayName || chatHeaderPeer.otherUsername || "Пользователь",
        username: chatHeaderPeer.otherUsername,
        avatarUuid: chatHeaderPeer.otherAvatarUuid,
        seed: chatHeaderPeer.otherUserUuid,
        accountBlocked: chatHeaderPeer.otherAccountBlocked,
      },
      more: {
        chatMenuKind: "dm" as const,
        conversationIsMuted: selectedOtherUuid
          ? getPeerMute(selectedOtherUuid) !== null
          : false,
        accessibility: {
          dialog: `Меню чата с ${chatHeaderPeer.otherDisplayName || chatHeaderPeer.otherUsername}`,
          triggerOpen: `Действия — ${chatHeaderPeer.otherDisplayName || chatHeaderPeer.otherUsername}`,
          triggerClose: "Закрыть меню чата",
        },
      },
    };
  }, [
    selectedGroupChat,
    chatHeaderPeer,
    chatHeaderPresenceLine,
    selectedOtherUuid,
    getPeerMute,
  ]);

  // Mini-rail (временно скрыт ниже в JSX). Источник: mergedListItems.slice(0, 16)
  // — DM + groupChat. Active: selectedTarget.kind === "dm" | "groupChat".
  // const railChatsSource = useMemo(() => mergedListItems.slice(0, 16), [mergedListItems]);

  // useLayoutEffect(() => {
  //   const scrollEl = railScrollRef.current;
  //   if (!scrollEl || !selectedTarget) return;
  //   ...
  // }, [selectedTarget, railChatsSource]);

  const displayMessageContent = useCallback(
    (m: MessageThreadItemDto): FscpMessagePlaintext | "decrypting" | "failed" => {
      if (decryptedById[m.messageUuid]) return decryptedById[m.messageUuid];
      const enc = m.encryptedForMe?.trim();
      if (enc) {
        const demoPlain = parseDemoPlaintextWire(enc);
        if (demoPlain) return demoPlain;
        if (decryptFailById[m.messageUuid]) return "failed";
        if (isFscpWirePayload(enc) || isFscpGroupWirePayload(enc)) return "decrypting";
      }
      if (m.content?.trim()) return messagePlaintextFromText(m.content);
      return messagePlaintextFromText("—");
    },
    [decryptedById, decryptFailById]
  );

  const visibleThreadMessages = useMemo(
    () =>
      threadMessages.filter(
        (m) => m.isFromMe || displayMessageContent(m) !== "decrypting",
      ),
    [threadMessages, displayMessageContent],
  );

  const threadRenderItems = useMemo(
    () =>
      buildThreadRenderItems(
        threadMessages,
        (m) => m.isFromMe || displayMessageContent(m) !== "decrypting",
      ),
    [threadMessages, displayMessageContent],
  );

  const peerThreadAvatar = useMemo(
    () => ({
      displayName:
        chatHeaderPeer?.otherDisplayName || chatHeaderPeer?.otherUsername || "Пользователь",
      username: chatHeaderPeer?.otherUsername ?? "",
      avatarUuid: chatHeaderPeer?.otherAvatarUuid ?? null,
      seed: chatHeaderPeer?.otherUserUuid ?? "Пользователь",
      accountBlocked: chatHeaderPeer?.otherAccountBlocked,
    }),
    [
      chatHeaderPeer?.otherAccountBlocked,
      chatHeaderPeer?.otherAvatarUuid,
      chatHeaderPeer?.otherDisplayName,
      chatHeaderPeer?.otherUserUuid,
      chatHeaderPeer?.otherUsername,
    ],
  );

  /**
   * Open pin + insertLift до paint (useLayoutEffect).
   * useEffect+rAF давал кадр «прыжка» до counter-lift — визуальное дергание.
   */
  useLayoutEffect(() => {
    if (!selectedOtherUuid && !selectedGroupUuid) return;
    if (threadLoading) {
      scrollTrackingReadyRef.current = false;
      return;
    }
    if (threadMessages.length === 0) {
      scrollTrackingReadyRef.current = false;
      return;
    }

    const el = scrollMessagesRef.current;
    if (!el) return;

    const tail = threadMessages.slice(-THREAD_OPEN_PLAINTEXT_TAIL);
    const hasPeerDecrypting = tail.some(
      (message) => !message.isFromMe && displayMessageContent(message) === "decrypting",
    );
    const openReady = !hasPeerDecrypting || openRevealDeadlineElapsed;

    if (!scrollTrackingReadyRef.current) {
      if (!openReady) return;
      scrollTrackingReadyRef.current = true;
      prevSeenMessageIdsRef.current = new Set(threadMessages.map((m) => m.messageUuid));
      atBottomRef.current = true;
      openRepinUntilRef.current = performance.now() + MESSAGES_REPIN_WINDOW_MS;
      pinMessagesToBottom("auto");
      markMessagesOpenPin(selectedOtherUuid ?? selectedGroupUuid ?? "");
      return;
    }

    const prev = prevSeenMessageIdsRef.current;
    const newly = visibleThreadMessages.filter((m) => !prev.has(m.messageUuid));
    for (const m of visibleThreadMessages) {
      prev.add(m.messageUuid);
    }
    if (newly.length === 0) return;

    const peerNew = newly.filter((m) => !m.isFromMe);
    const ownNew = newly.filter((m) => m.isFromMe);
    const nearBottom =
      atBottomRef.current || isMessagesNearBottom(el);

    const runInsertLift = (
      rows: MessageThreadItemDto[],
      opts?: { holdTrailingPeerAvatar?: boolean },
    ) => {
      const inner = messagesInnerRef.current;
      const liftCtx = inner
        ? { maxInnerWidthPx: maxTextBubbleInnerWidthFromChatInner(inner) }
        : undefined;
      const estimated = rows.reduce(
        (sum, m) => sum + estimateMessageInsertLiftPx(displayMessageContent(m), liftCtx),
        0,
      );
      const measured = inner
        ? measureTrailingBubblesInsertLiftPx(inner, rows.length)
        : 0;
      const heightPx = Math.max(measured, estimated);
      const now = performance.now();
      // До startLift: закрыть RO на hold+anim; onLiftStarted перезапишет от реального старта.
      liftActiveUntilRef.current = now + CHAT_INSERT_LIFT_MS + 64 + 48;
      openRepinUntilRef.current = now + MESSAGES_REPIN_WINDOW_MS;
      messagesChatViewRef.current?.classList.add(styles.messagesChatViewLiftLock);
      // Pin + WAAPI lift: лента и новый пузырь одним +H→0 (паритет Mobile).
      // Hold только trailing peer-avatar при append в группу — не new wraps.
      // Growth (−E→0) на outer host аддитивен; unlock = max(growth, lift) deadline.
      pinMessagesToBottom("auto");
      const onLiftStarted = () => {
        liftActiveUntilRef.current = performance.now() + CHAT_INSERT_LIFT_MS + 64;
        scheduleLiftLockUnlock(CHAT_INSERT_LIFT_MS + 64);
      };
      if (!inner) {
        onLiftStarted();
        return;
      }
      const holdAvatar =
        opts?.holdTrailingPeerAvatar === true ? queryTrailingPeerAvatar(inner) : null;
      playChatListInsertLift(inner, heightPx, {
        holdViewportEls: holdAvatar ? [holdAvatar] : undefined,
        onLiftStarted,
      });
    };

    if (peerNew.length > 0) {
      if (nearBottom) {
        setPeerBelowScrollCount(0);
        // Hold только если аватар уже был на экране (append в группу).
        // Новая peer-группа — аватар едет вместе с сообщением в insertLift.
        const trailing = threadRenderItems[threadRenderItems.length - 1];
        const newlyPeerUuids = new Set(peerNew.map((m) => m.messageUuid));
        const holdAvatar =
          trailing?.kind === "peerGroup" &&
          shouldHoldTrailingPeerAvatar(trailing.messages, newlyPeerUuids);
        runInsertLift(peerNew, { holdTrailingPeerAvatar: holdAvatar });
      } else {
        setPeerBelowScrollCount((c) => Math.min(99, c + peerNew.length));
      }
      return;
    }

    if (pendingInsertLiftRef.current && ownNew.length > 0) {
      pendingInsertLiftRef.current = false;
      runInsertLift(ownNew);
    }
  }, [
    threadMessages,
    visibleThreadMessages,
    threadRenderItems,
    threadLoading,
    selectedOtherUuid,
    selectedGroupUuid,
    openRevealDeadlineElapsed,
    displayMessageContent,
    pinMessagesToBottom,
    scheduleLiftLockUnlock,
  ]);

  useEffect(() => {
    if (!selectedOtherUuid && !selectedGroupUuid) return;
    const scrollEl = scrollMessagesRef.current;
    if (!scrollEl) return;

    const maybeRepin = () => {
      if (!scrollTrackingReadyRef.current) return;
      const now = performance.now();
      // Не двигаем scrollTop во время insertLift — иначе transform и pin дерутся.
      if (now < liftActiveUntilRef.current) return;
      const inWindow = now < openRepinUntilRef.current;
      if (!atBottomRef.current && !inWindow) return;
      pinMessagesToBottom("auto");
    };

    const ro = new ResizeObserver(() => {
      maybeRepin();
    });
    ro.observe(scrollEl);
    const inner = messagesInnerRef.current;
    if (inner) ro.observe(inner);
    const view = messagesChatViewRef.current;
    if (view) ro.observe(view);
    return () => ro.disconnect();
  }, [selectedOtherUuid, selectedGroupUuid, threadMessages.length, pinMessagesToBottom]);

  const copyMessageContent = useCallback(async (content: FscpMessagePlaintext | "decrypting" | "failed") => {
    if (content === "decrypting" || content === "failed") return;
    const text = plaintextToPreview(content);
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      /* clipboard unavailable */
    }
  }, []);

  const peerReplyDisplayName =
    chatHeaderPeer?.otherDisplayName || chatHeaderPeer?.otherUsername || "Пользователь";

  const beginReplyToMessage = useCallback(
    (message: MessageThreadItemDto) => {
      if (message.sendStatus === "sending") return;
      const draft = replyDraftFromMessage(message, displayMessageContent(message), peerReplyDisplayName);
      if (!draft) return;
      setReplyTo(draft);
      requestCloseStickerPanel();
      queueMicrotask(() => composeInputRef.current?.focus());
    },
    [displayMessageContent, peerReplyDisplayName, requestCloseStickerPanel],
  );

  const handleDeleteMessage = useCallback(
    async (message: MessageThreadItemDto) => {
      if (!message.isFromMe || !selectedOtherUuid || !me?.userUuid) return;
      if (!window.confirm("Удалить сообщение? Оно исчезнет у обоих участников.")) return;
      setThreadError(null);
      try {
        await msgDeleteMessageForUser(me.userUuid, selectedOtherUuid, message.messageUuid);
        setThreadMessages((prev) => prev.filter((m) => m.messageUuid !== message.messageUuid));
        setDecryptedById((prev) => {
          const next = { ...prev };
          delete next[message.messageUuid];
          return next;
        });
        invalidateConversationThread(viewerNorm, selectedOtherUuid);
        await refreshConversationList();
      } catch (e) {
        setThreadError(
          e instanceof ApiRequestError ? e.message : "Не удалось удалить сообщение.",
        );
      }
    },
    [me?.userUuid, refreshConversationList, selectedOtherUuid, viewerNorm],
  );

  const deleteConversationCloseTimerRef = useRef<number | null>(null);

  const dismissDeleteConversationModal = useCallback(() => {
    setDeleteConversationModalClosing(true);
    if (deleteConversationCloseTimerRef.current) {
      window.clearTimeout(deleteConversationCloseTimerRef.current);
    }
    deleteConversationCloseTimerRef.current = window.setTimeout(() => {
      setPendingDeleteConversation(null);
      setDeleteConversationModalClosing(false);
      setDeleteConversationError(null);
      deleteConversationCloseTimerRef.current = null;
    }, DELETE_CONVERSATION_MODAL_CLOSE_MS);
  }, []);

  useEffect(
    () => () => {
      if (deleteConversationCloseTimerRef.current) {
        window.clearTimeout(deleteConversationCloseTimerRef.current);
      }
    },
    [],
  );

  const handleDeleteConversation = useCallback(
    async (peerUuid: string) => {
      const peer = peerUuid.trim();
      const myUuid = me?.userUuid?.trim();
      if (!peer || !myUuid) return;

      const deletingOpenChat = selectedOtherUuid === peer;
      setDeleteConversationBusy(true);
      setDeleteConversationError(null);

      try {
        if (isDevLocalOfflineSession()) {
          devDemoDeleteConversation(peer);
        } else {
          await msgDeleteConversationForUser(myUuid, peer);
        }

        invalidateConversationThread(viewerNorm, peer);
        conversationsCache.invalidate();
        clearPeerMuted(peer);
        unarchivePeer(peer);
        setConversations((prev) => prev.filter((c) => c.otherUserUuid !== peer));

        if (deletingOpenChat) {
          closeChat();
        }

        notifyMessagesUnreadChanged();
        dismissDeleteConversationModal();
      } catch (e) {
        setDeleteConversationError(
          e instanceof ApiRequestError ? e.message : "Не удалось удалить чат.",
        );
      } finally {
        setDeleteConversationBusy(false);
      }
    },
    [
      clearPeerMuted,
      closeChat,
      dismissDeleteConversationModal,
      me?.userUuid,
      selectedOtherUuid,
      unarchivePeer,
      viewerNorm,
    ],
  );

  const openDeleteConversationModal = useCallback((peerUuid: string, displayName: string) => {
    if (deleteConversationCloseTimerRef.current) {
      window.clearTimeout(deleteConversationCloseTimerRef.current);
      deleteConversationCloseTimerRef.current = null;
    }
    setDeleteConversationError(null);
    setDeleteConversationModalClosing(false);
    setPendingDeleteConversation({ kind: "dm", peerUuid, displayName });
  }, []);

  const openDeleteGroupModal = useCallback((conversationUuid: string, displayName: string) => {
    if (deleteConversationCloseTimerRef.current) {
      window.clearTimeout(deleteConversationCloseTimerRef.current);
      deleteConversationCloseTimerRef.current = null;
    }
    setDeleteConversationError(null);
    setDeleteConversationModalClosing(false);
    setPendingDeleteConversation({ kind: "group", conversationUuid, displayName });
  }, []);

  const closeDeleteConversationModal = useCallback(() => {
    if (deleteConversationBusy) return;
    dismissDeleteConversationModal();
  }, [deleteConversationBusy, dismissDeleteConversationModal]);

  const handleDeleteGroup = useCallback(
    (conversationUuid: string) => {
      const uuid = conversationUuid.trim();
      if (!uuid) return;
      const deletingOpen = selectedGroupUuid === uuid;
      setDeleteConversationBusy(true);
      setDeleteConversationError(null);
      void (async () => {
        try {
          await apiLeaveGroup(uuid);
          setGroupChats((prev) => prev.filter((g) => g.conversationUuid !== uuid));
          if (deletingOpen) closeChat();
          dismissDeleteConversationModal();
          notifyMessagesUnreadChanged();
        } catch (e) {
          setDeleteConversationError(
            e instanceof ApiRequestError ? e.message : "Не удалось выйти из группы.",
          );
        } finally {
          setDeleteConversationBusy(false);
        }
      })();
    },
    [closeChat, dismissDeleteConversationModal, selectedGroupUuid],
  );

  const applyGroupDetailLocal = useCallback((detail: Awaited<ReturnType<typeof apiGetGroup>>) => {
    setGroupChats((prev) => {
      const existing = prev.find((g) => g.conversationUuid === detail.conversationUuid);
      const base =
        existing ??
        mapGroupListItem({
          conversationUuid: detail.conversationUuid,
          title: detail.title,
          createdByUserUuid: detail.createdByUserUuid,
          createdAt: detail.createdAt,
          memberCount: detail.members.length,
          lastMessageEncryptedWire: null,
          lastMessageAt: null,
          lastMessageIsFromMe: false,
          lastMessageSenderDisplayName: null,
          unreadCount: 0,
        });
      const merged = mergeGroupDetail(base, detail);
      if (existing) {
        return prev.map((g) =>
          g.conversationUuid === detail.conversationUuid ? merged : g,
        );
      }
      return [merged, ...prev];
    });
  }, []);

  const handleGroupSaveTitle = useCallback(
    async (nextTitle: string): Promise<boolean> => {
      const uuid = selectedGroupUuid?.trim();
      if (!uuid) return false;
      setGroupMembersBusy(true);
      setGroupMembersError(null);
      try {
        const detail = await apiPatchGroupTitle(uuid, nextTitle);
        applyGroupDetailLocal(detail);
        return true;
      } catch (e) {
        setGroupMembersError(
          e instanceof ApiRequestError ? e.message : "Не удалось сохранить название.",
        );
        return false;
      } finally {
        setGroupMembersBusy(false);
      }
    },
    [applyGroupDetailLocal, selectedGroupUuid],
  );

  const handleGroupRemoveMember = useCallback(
    async (userUuid: string): Promise<boolean> => {
      const uuid = selectedGroupUuid?.trim();
      const target = userUuid.trim();
      if (!uuid || !target) return false;
      setGroupMembersBusy(true);
      setGroupMembersError(null);
      try {
        await apiRemoveGroupMember(uuid, target);
        const detail = await apiGetGroup(uuid);
        applyGroupDetailLocal(detail);
        return true;
      } catch (e) {
        setGroupMembersError(
          e instanceof ApiRequestError ? e.message : "Не удалось удалить участника.",
        );
        return false;
      } finally {
        setGroupMembersBusy(false);
      }
    },
    [applyGroupDetailLocal, selectedGroupUuid],
  );

  const handleGroupAddMember = useCallback(
    async (userUuid: string): Promise<boolean> => {
      const uuid = selectedGroupUuid?.trim();
      const target = userUuid.trim();
      if (!uuid || !target) return false;
      setGroupMembersBusy(true);
      setGroupMembersError(null);
      try {
        const { ok, missing } = await filterMembersWithE2eKeys([target]);
        if (missing.length > 0 || ok.length === 0) {
          setGroupMembersError(
            "У участника нет ключа шифрования. Пусть один раз войдёт в аккаунт.",
          );
          return false;
        }
        const detail = await apiAddGroupMember(uuid, ok[0]!);
        applyGroupDetailLocal(detail);
        return true;
      } catch (e) {
        setGroupMembersError(
          e instanceof ApiRequestError ? e.message : "Не удалось добавить участника.",
        );
        return false;
      } finally {
        setGroupMembersBusy(false);
      }
    },
    [applyGroupDetailLocal, selectedGroupUuid],
  );

  const confirmDeleteConversation = useCallback(() => {
    if (!pendingDeleteConversation) return;
    if (pendingDeleteConversation.kind === "group") {
      handleDeleteGroup(pendingDeleteConversation.conversationUuid);
      return;
    }
    void handleDeleteConversation(pendingDeleteConversation.peerUuid);
  }, [handleDeleteConversation, handleDeleteGroup, pendingDeleteConversation]);

  // Safety number 1:1 (FSCP §Safety number) — модал «Проверка шифрования».
  // Паттерн pending* как у delete-модала: peer фиксируется в момент открытия,
  // поэтому смена/закрытие чата не требует сброса состояния в эффекте.
  const [pendingSafetyNumber, setPendingSafetyNumber] = useState<{
    peerUuid: string;
    displayName: string;
  } | null>(null);
  const [safetyNumberClosing, setSafetyNumberClosing] = useState(false);
  const safetyNumberCloseTimerRef = useRef<number | null>(null);

  const openSafetyNumberModal = useCallback((peerUuid: string, displayName: string) => {
    if (safetyNumberCloseTimerRef.current) {
      window.clearTimeout(safetyNumberCloseTimerRef.current);
      safetyNumberCloseTimerRef.current = null;
    }
    setSafetyNumberClosing(false);
    setPendingSafetyNumber({ peerUuid, displayName });
  }, []);

  const closeSafetyNumberModal = useCallback(() => {
    setSafetyNumberClosing(true);
    if (safetyNumberCloseTimerRef.current) {
      window.clearTimeout(safetyNumberCloseTimerRef.current);
    }
    safetyNumberCloseTimerRef.current = window.setTimeout(() => {
      setPendingSafetyNumber(null);
      setSafetyNumberClosing(false);
      safetyNumberCloseTimerRef.current = null;
    }, DELETE_CONVERSATION_MODAL_CLOSE_MS);
  }, []);

  useEffect(
    () => () => {
      if (safetyNumberCloseTimerRef.current) {
        window.clearTimeout(safetyNumberCloseTimerRef.current);
      }
    },
    [],
  );

  /**
   * Peer identity key for the safety number: `senderSigningPublicKeyBase64Url` of the last
   * successfully opened inbound wire (the facade verifies the envelope signature before the
   * plaintext is applied). Until the first inbound message this is null and the modal shows the
   * "session not ready" hint (FSCP.md §Safety number). `threadMessages` belong to
   * `selectedOtherUuid`, so the key is valid only while the peer captured by the modal matches the
   * open chat.
   */
  const peerIdentityPublicKeyB64 = useMemo(() => {
    if (!pendingSafetyNumber || pendingSafetyNumber.peerUuid !== selectedOtherUuid) return null;
    for (let i = threadMessages.length - 1; i >= 0; i -= 1) {
      const m = threadMessages[i];
      if (!m || m.isFromMe) continue;
      if (!decryptedById[m.messageUuid]) continue;
      const enc = m.encryptedForMe?.trim();
      if (!enc || !isFscpWirePayload(enc)) continue;
      try {
        const raw = fromBase64Flexible(enc.slice(FSCP_WIRE_PREFIX.length));
        const env = JSON.parse(new TextDecoder().decode(raw)) as {
          senderSigningPublicKeyBase64Url?: string;
        };
        const pk = env.senderSigningPublicKeyBase64Url?.trim();
        if (pk) return pk;
      } catch {
        /* повреждённый конверт — пробуем более ранний */
      }
    }
    return null;
  }, [decryptedById, pendingSafetyNumber, selectedOtherUuid, threadMessages]);

  /**
   * Full v2 peer identity for the safety number: the newest decrypted inbound `fscp2:` wire that
   * carries the sender device-key bundle. Null keeps the modal on the v1 Ed25519 path.
   */
  const peerV2Identity = useMemo(() => {
    if (!pendingSafetyNumber || pendingSafetyNumber.peerUuid !== selectedOtherUuid) return null;
    return peerV2IdentityFromThread(threadMessages, decryptedById);
  }, [decryptedById, pendingSafetyNumber, selectedOtherUuid, threadMessages]);

  /** Own v2 identity of the open device bundle; null when the material is absent or unreadable. */
  const loadViewerV2Identity = useCallback(async (): Promise<SafetyNumberV2Identity | null> => {
    const viewer = me?.userUuid?.trim();
    if (!viewer) return null;
    try {
      const facade = await getV2Facade(viewer);
      return v2OwnIdentityFromDeviceBundle(facade.deviceBundle());
    } catch {
      return null;
    }
  }, [me?.userUuid]);

  useEffect(() => {
    setReplyTo(null);
  }, [selectedOtherUuid, selectedGroupUuid]);

  const handleAttachPick = useCallback(
    (kind: ComposeAttachKind, files: FileList) => {
      const isGroup = selectedTarget?.kind === "groupChat";
      if (kind === "photo") {
        const result = compose.mergeImages(files);
        const err = messageImageAttachError(result);
        if (err) {
          setThreadError(err);
          return;
        }
        setThreadError(null);
        return;
      }
      if (isGroup || kind !== "video") return;
      // Video is multi-select; a pick that does not fit the remaining room is rejected as a
      // whole so the user is told why nothing was staged instead of losing files silently.
      const room = MAX_MESSAGE_VIDEOS - compose.videos.length;
      if (room <= 0 || files.length > room) {
        setThreadError(`Не более ${MAX_MESSAGE_VIDEOS} видео в одном сообщении.`);
        return;
      }
      const selected = Array.from(files);
      for (const file of selected) {
        const attachError = messageVideoAttachError(file);
        if (attachError) {
          setThreadError(attachError);
          return;
        }
      }
      setThreadError(null);
      for (const file of selected) compose.addVideoFromFile(file);
    },
    [compose, selectedTarget],
  );

  const resolveGroupMemberUuids = useCallback(async (): Promise<string[] | null> => {
    if (!selectedGroupUuid) return null;
    let memberUuids =
      selectedGroupChat?.members.map((m) => m.userUuid).filter(Boolean) ?? [];
    if (memberUuids.length >= 2) return memberUuids;
    try {
      const detail = await apiGetGroup(selectedGroupUuid);
      memberUuids = detail.members.map((m) => m.userUuid);
      setGroupChats((prev) =>
        prev.map((g) =>
          g.conversationUuid === selectedGroupUuid ? mergeGroupDetail(g, detail) : g,
        ),
      );
      return memberUuids;
    } catch (e) {
      setThreadError(
        e instanceof ApiRequestError ? e.message : "Не удалось загрузить участников группы.",
      );
      return null;
    }
  }, [selectedGroupChat?.members, selectedGroupUuid]);

  const handleSend = useCallback(async () => {
    if (selectedTarget?.kind === "groupChat" && selectedGroupUuid && groupChatMe) {
      if (!compose.canSend) return;
      if (sending || compose.mediaPreparing) return;
      const textBody = compose.text.trim();
      const pendingImages = compose.images;
      const pendingVoices = compose.voices;
      if (compose.videos.length > 0) {
        setThreadError("Видео в групповых чатах пока не поддерживается.");
        return;
      }
      if (!textBody && pendingImages.length === 0 && pendingVoices.length === 0) return;
      const myUuid = me?.userUuid?.trim();
      if (!myUuid) {
        setThreadError("Профиль не загружен. Обновите страницу.");
        return;
      }
      if (fscpBootstrapLoading) {
        setThreadError("Ключи шифрования ещё загружаются…");
        return;
      }
      if (!fscpReady) {
        setThreadError(
          fscpBootstrapError
            ? `FSCP: ${fscpBootstrapError}`
            : "Нужно разблокировать ключи шифрования, чтобы писать в группу.",
        );
        if (fscpStatusNeedsPassword(fscpStatus)) openFscpUnlock();
        return;
      }
      const memberUuids = await resolveGroupMemberUuids();
      if (!memberUuids || memberUuids.length < 2) return;

      pendingInsertLiftRef.current = true;
      setSending(true);
      setThreadError(null);
      const tempUuid = `pending-group-${Date.now()}`;
      const optimisticBlocks: FscpMessageBlock[] = [];
      if (textBody) optimisticBlocks.push({ kind: "text", body: textBody });
      for (const image of pendingImages) {
        optimisticBlocks.push({
          kind: "image",
          assetUuid: image.id,
          contentType: image.sourceFile.type || "image/jpeg",
          encryption: { algorithm: "aes-gcm", keyBase64Url: "pending", nonceBase64Url: "pending" },
        });
      }
      for (const voice of pendingVoices) {
        optimisticBlocks.push({
          kind: "voice",
          assetUuid: voice.id,
          durationMs: voice.durationMs,
          waveform: voice.waveform,
          contentType: voice.contentType,
          encryption: { algorithm: "aes-gcm", keyBase64Url: "pending", nonceBase64Url: "pending" },
        });
      }
      const optimisticPayload = plaintextFromBlocks(
        optimisticBlocks.length > 0 ? optimisticBlocks : [{ kind: "text", body: textBody }],
      );
      const pendingRow: MessageThreadItemDto = {
        messageUuid: tempUuid,
        content: textBody || null,
        encryptedForMe: null,
        createdAt: new Date().toISOString(),
        isFromMe: true,
        senderUserUuid: myUuid,
        sendStatus: "sending",
      };
      pendingOutgoingRef.current = pendingRow;
      setThreadMessages((prev) => [...prev, pendingRow]);
      setDecryptedById((prev) => ({ ...prev, [tempUuid]: optimisticPayload }));
      const imageSendIds = pendingImages.map((image) => image.id);
      resetComposeUiAfterSend();
      try {
        const blocks: FscpMessageBlock[] = [];
        const imageAssetUuids: string[] = [];
        const voiceAssetUuids: string[] = [];
        if (textBody) blocks.push({ kind: "text", body: textBody });
        if (pendingImages.length > 0) {
          for (const imageId of imageSendIds) markMessageImageSendStarted(imageId);
          try {
            const preparedImages = await Promise.all(
              pendingImages.map((image) =>
                scheduleMessageImagePrepare(image.id, image.sourceFile),
              ),
            );
            for (let index = 0; index < pendingImages.length; index += 1) {
              const prepared = preparedImages[index];
              if (!prepared) continue;
              const friBlob = await encodeImageBlobToFrc(prepared.blob, 85);
              if (friBlob.size > MAX_MESSAGE_IMAGE_BYTES) {
                throw new Error("FRC-I версия фото превышает лимит 5 МиБ.");
              }
              const encryptedFrc = await encryptVoiceBlob(friBlob);
              const frcUploaded = await apiUploadGroupImageAsset({
                conversationUuid: selectedGroupUuid,
                encryptedBlob: encryptedFrc.encryptedBlob,
                contentType: friBlob.type,
              });
              imageAssetUuids.push(frcUploaded.imageAssetUuid);
              blocks.push({
                kind: "image",
                assetUuid: frcUploaded.imageAssetUuid,
                contentType: friBlob.type,
                encryption: {
                  algorithm: "aes-gcm",
                  keyBase64Url: encryptedFrc.keyBase64Url,
                  nonceBase64Url: encryptedFrc.nonceBase64Url,
                },
              });
            }
          } finally {
            for (const imageId of imageSendIds) markMessageImageSendFinished(imageId);
          }
        }
        for (const voice of pendingVoices) {
          const voiceBlock = await uploadGroupVoiceBlock(voice, selectedGroupUuid);
          voiceAssetUuids.push(voiceBlock.assetUuid);
          blocks.push(voiceBlock);
        }
        const textOnly = blocks.length === 1 && blocks[0]?.kind === "text";
        const wire = await buildGroupWire({
          ownerUserUuid: myUuid,
          conversationUuid: selectedGroupUuid,
          recipients: await fetchGroupRecipientRefs(memberUuids, myUuid),
          ...(textOnly
            ? { messageBody: textBody }
            : { messagePayload: messagePlaintextFromBlocks(blocks) }),
          messageUuid: floraNewUuid(),
          messageKeyId: floraNewUuid(),
          createdAt: new Date().toISOString(),
        });
        const sent = await apiSendGroupMessage(selectedGroupUuid, wire, {
          imageAssetUuids: imageAssetUuids.length > 0 ? imageAssetUuids : undefined,
          voiceAssetUuids: voiceAssetUuids.length > 0 ? voiceAssetUuids : undefined,
        });
        const finalPayload = plaintextFromBlocks(blocks);
        const realRow: MessageThreadItemDto = {
          messageUuid: sent.messageUuid,
          content: null,
          encryptedForMe: sent.encryptedWire,
          createdAt: sent.createdAt,
          isFromMe: true,
          senderUserUuid: myUuid,
        };
        pendingOutgoingRef.current = realRow;
        setDecryptedById((prev) => ({ ...prev, [sent.messageUuid]: finalPayload }));
        invalidateGroupConversationThread(myUuid.toLowerCase(), selectedGroupUuid);
        const page = await getGroupConversationThread(myUuid.toLowerCase(), selectedGroupUuid);
        setThreadMessages(groupApiMessagesToThread(page.items));
        setDecryptedById((prev) => dropDecryptedIds(prev, [tempUuid]));
        pendingOutgoingRef.current = null;
        void refreshGroups();
      } catch (e) {
        setThreadMessages((prev) => prev.filter((m) => m.messageUuid !== tempUuid));
        setDecryptedById((prev) => dropDecryptedIds(prev, [tempUuid]));
        pendingOutgoingRef.current = null;
        setThreadError(
          e instanceof ApiRequestError
            ? e.message
            : e instanceof Error
              ? e.message
              : "Не удалось отправить сообщение в группу.",
        );
      } finally {
        setSending(false);
      }
      return;
    }

    if (!selectedOtherUuid || !compose.canSend) return;
    if (sending || compose.mediaPreparing) return;
    typingEmitterRef.current?.stop();

    const myUuid = me?.userUuid;
    if (!myUuid) {
      setThreadError("Профиль не загружен. Обновите страницу.");
      return;
    }

    const textBody = compose.text.trim();
    const pendingImages = compose.images;
    const pendingVideos = compose.videos;
    const pendingVoices = compose.voices;
    if (
      !textBody &&
      pendingImages.length === 0 &&
      pendingVideos.length === 0 &&
      pendingVoices.length === 0
    ) {
      return;
    }

    setSending(true);
    setThreadError(null);
    const e2ePeerHint =
      "Отправка только с end-to-end шифрованием (FSCP). У собеседника нет ключа на сервере  -  пусть он один раз войдёт в свой аккаунт.";
    const V2_MISSING_MATERIAL_REJECTION = "fscp.v2.missingdevicematerial";
    let optimisticMessageUuid: string | null = null;
    try {
      const activeReply = replyTo;
      const withReply = (payload: FscpMessagePlaintext) =>
        activeReply ? attachReplyToPayload(payload, activeReply) : payload;
      let messagePayload: FscpMessagePlaintext;
      let outgoingPayload: FscpMessagePlaintext;
      const imageAssetUuids: string[] = [];
      const videoAssetUuids: string[] = [];
      const voiceAssetUuids: string[] = [];

      const blocks: FscpMessageBlock[] = [];
      if (textBody) blocks.push({ kind: "text", body: textBody });
      if (isDevLocalOfflineSession()) {
        for (const image of pendingImages) {
          markMessageImageSendStarted(image.id);
        }
        for (const video of pendingVideos) {
          markMessageVideoSendStarted(video.id);
        }
        try {
          const preparedImages = await Promise.all(
            pendingImages.map((image) => scheduleMessageImagePrepare(image.id, image.sourceFile)),
          );
          const preparedVideos = await Promise.all(
            pendingVideos.map((video) => scheduleMessageVideoPrepare(video.id, video.sourceFile)),
          );
          for (const prepared of preparedImages) {
            const assetUuid = floraNewUuid();
            devRegisterImageBlob(assetUuid, prepared.blob);
            blocks.push({
              kind: "image",
              assetUuid,
              contentType: prepared.contentType,
              encryption: { algorithm: "aes-gcm", keyBase64Url: "demo", nonceBase64Url: "demo" },
            });
          }
          for (let index = 0; index < pendingVideos.length; index += 1) {
            const video = pendingVideos[index];
            const prepared = preparedVideos[index];
            if (!video || !prepared) continue;
            devRegisterVideoBlob(video.id, prepared.blob);
            blocks.push({
              kind: "video",
              assetUuid: video.id,
              contentType: prepared.contentType,
              durationMs: prepared.durationMs,
              width: prepared.width,
              height: prepared.height,
              encryption: { algorithm: "aes-gcm", keyBase64Url: "demo", nonceBase64Url: "demo" },
            });
          }
          for (const voice of pendingVoices) {
            devRegisterVoiceBlob(voice.id, voice.blob);
            blocks.push({
              kind: "voice",
              assetUuid: voice.id,
              durationMs: voice.durationMs,
              waveform: voice.waveform,
              contentType: voice.contentType,
              encryption: { algorithm: "aes-gcm", keyBase64Url: "demo", nonceBase64Url: "demo" },
            });
          }
        } catch (prepareError) {
          setThreadError(
            prepareError instanceof Error
              ? prepareError.message
              : "Не удалось подготовить медиа к отправке.",
          );
          return;
        } finally {
          for (const image of pendingImages) markMessageImageSendFinished(image.id);
          for (const video of pendingVideos) markMessageVideoSendFinished(video.id);
        }
        messagePayload =
          blocks.length === 1 && blocks[0]?.kind === "text"
            ? messagePlaintextFromText(textBody)
            : plaintextFromBlocks(blocks);
      } else {
        messagePayload = plaintextFromBlocks(blocks);
      }

      if (isDevLocalOfflineSession()) {
        const outgoingPayload = withReply(messagePayload);
        const sent = devDemoAppendOutgoingMessage(selectedOtherUuid, outgoingPayload);
        resetComposeUiAfterSend();
        const viewerNorm = myUuid.trim().toLowerCase();
        setDecryptedById((prev) => ({ ...prev, [sent.messageUuid]: outgoingPayload }));
        pendingInsertLiftRef.current = true;
        setThreadMessages(devDemoGetThread(selectedOtherUuid));
        setThreadFetchedForViewerNorm(viewerNorm);
        applyOutgoingToList(
          selectedOtherUuid,
          devPlaintextWire(outgoingPayload),
          sent.createdAt,
          outgoingPayload,
        );
        await refreshConversationList();
        return;
      }

      // A device with stored v2 material sends on an `fcs2` server even though the v1 facade can
      // never become ready there: the v1 key-backup route is replaced by the v2 one (FCS2 cutover).
      if (!fscpReady && !(await hasStoredV2Material(myUuid.trim()).catch(() => false))) {
        if (fscpBootstrapLoading) {
          setThreadError("Ключ шифрования ещё загружается. Подождите секунду или обновите страницу.");
          return;
        }
        if (fscpBootstrapError) {
          setThreadError(`FSCP: ${fscpBootstrapError}`);
          return;
        }
        setThreadError("Ключ шифрования недоступен. Обновите страницу.");
        return;
      }
      // A facade profile failure is retried by the build itself: the failed profile promise is not
      // cached, so a transient init/migration error must not block sending until a reload.
      // The v1 agreement key belongs to the v1 wire alone: it is fetched only when the caller
      // degrades to v1 (unsupported suite for text, `v1Fallback` for media).
      let peerPublicKeyPromise: Promise<string> | null = null;
      const resolvePeerPublicKey = (): Promise<string> => {
        peerPublicKeyPromise ??= (async () => {
          try {
            const peer = await apiGetUserE2ePublicKey(selectedOtherUuid);
            const peerPublicKey = peer.publicKeyBase64.trim();
            if (peerPublicKey.length === 0) {
              throw new Error(e2ePeerHint);
            }
            return peerPublicKey;
          } catch (err) {
            if (err instanceof ApiRequestError && err.status === 404) {
              throw new Error(e2ePeerHint);
            }
            throw err;
          }
        })();
        return peerPublicKeyPromise;
      };

      const imageSendIds = pendingImages.map((image) => image.id);
      const videoSendIds = pendingVideos.map((video) => video.id);
      const voiceSendIds = pendingVoices.map((voice) => voice.id);
      const hasPendingMedia =
        pendingImages.length > 0 || pendingVideos.length > 0 || pendingVoices.length > 0;
      for (const imageId of imageSendIds) markMessageImageSendStarted(imageId);
      for (const videoId of videoSendIds) markMessageVideoSendStarted(videoId);

      // Blobs are prepared once and reused by both sends: the v2 seal reads them, and a v1 fallback
      // encrypts and uploads the same blobs instead of re-reading the files.
      let preparedImages: Awaited<ReturnType<typeof scheduleMessageImagePrepare>>[] = [];
      let preparedVideos: Awaited<ReturnType<typeof scheduleMessageVideoPrepare>>[] = [];
      let preparedVoices: Awaited<ReturnType<typeof prepareVoiceForSend>>[] = [];
      const mediaSources: V2MediaSource[] = [];
      // FRI blobs of the images in `mediaSources` order: the v2 seal takes them as-is and a v1
      // fallback reuses the same bytes instead of encoding the prepared image a second time.
      const friImageBlobs: Blob[] = [];

      try {
        if (hasPendingMedia) {
          const [images, videos, voices] = await Promise.all([
            Promise.all(
              pendingImages.map((image) => scheduleMessageImagePrepare(image.id, image.sourceFile)),
            ),
            Promise.all(
              pendingVideos.map((video) => scheduleMessageVideoPrepare(video.id, video.sourceFile)),
            ),
            Promise.all(pendingVoices.map((voice) => prepareVoiceForSend(voice))),
          ]);
          preparedImages = images;
          preparedVideos = videos;
          preparedVoices = voices;

          for (const prepared of preparedImages) {
            const friBlob = await encodeImageBlobToFrc(prepared.blob, 85);
            friImageBlobs.push(friBlob);
            mediaSources.push({
              kind: "image",
              blob: friBlob,
              contentType: friBlob.type,
            });
          }
          for (const prepared of preparedVideos) {
            mediaSources.push({
              kind: "video",
              blob: prepared.blob,
              contentType: prepared.contentType,
              durationMs: prepared.durationMs,
              width: prepared.width,
              height: prepared.height,
            });
          }
          for (let index = 0; index < pendingVoices.length; index += 1) {
            const voice = pendingVoices[index];
            const prepared = preparedVoices[index];
            if (!voice || !prepared) continue;
            mediaSources.push({
              kind: "voice",
              blob: prepared.blob,
              contentType: prepared.contentType,
              durationMs: voice.durationMs,
              waveform: voice.waveform,
            });
          }
        }
      } catch (prepareError) {
        if (prepareError instanceof Error && prepareError.message === e2ePeerHint) {
          setThreadError(e2ePeerHint);
          return;
        }
        setThreadError(
          prepareError instanceof Error
            ? prepareError.message
            : "Не удалось подготовить медиа к отправке.",
        );
        return;
      } finally {
        for (const imageId of imageSendIds) markMessageImageSendFinished(imageId);
        for (const videoId of videoSendIds) markMessageVideoSendFinished(videoId);
        for (const voiceId of voiceSendIds) markVoiceSendFinished(voiceId);
      }

      // Staged media renders from placeholder blocks (draft ids, `pending` encryption) until the
      // send reports real asset uuids; text-only sends already know their final payload here.
      const placeholderBlocks: FscpMessageBlock[] = [...blocks];
      for (const image of pendingImages) {
        placeholderBlocks.push({
          kind: "image",
          assetUuid: image.id,
          contentType: image.sourceFile.type || "image/jpeg",
          encryption: { algorithm: "aes-gcm", keyBase64Url: "pending", nonceBase64Url: "pending" },
        });
      }
      for (const video of pendingVideos) {
        placeholderBlocks.push({
          kind: "video",
          assetUuid: video.id,
          contentType: video.contentType || "video/mp4",
          durationMs: video.durationMs,
          width: video.width,
          height: video.height,
          encryption: { algorithm: "aes-gcm", keyBase64Url: "pending", nonceBase64Url: "pending" },
        });
      }
      for (const voice of pendingVoices) {
        placeholderBlocks.push({
          kind: "voice",
          assetUuid: voice.id,
          durationMs: voice.durationMs,
          waveform: voice.waveform,
          contentType: voice.contentType,
          encryption: { algorithm: "aes-gcm", keyBase64Url: "pending", nonceBase64Url: "pending" },
        });
      }

      outgoingPayload = hasPendingMedia
        ? withReply(plaintextFromBlocks(placeholderBlocks))
        : withReply(messagePayload);
      // The optimistic row goes in before any send work: the v2 flow builds the envelope itself, so
      // the row carries no ciphertext and renders from `decryptedById` until the result arrives.
      optimisticMessageUuid = floraNewUuid();
      const optimisticUuid = optimisticMessageUuid;
      const optimisticRow: MessageThreadItemDto = {
        messageUuid: optimisticUuid,
        content: null,
        encryptedForMe: null,
        createdAt: new Date().toISOString(),
        isFromMe: true,
        sendStatus: "sending",
      };
      pendingInsertLiftRef.current = true;
      setThreadMessages((prev) => mergePendingOutgoing(prev, optimisticRow));
      setDecryptedById((prev) => ({ ...prev, [optimisticUuid]: outgoingPayload }));
      // Before await: otherwise padding-bottom animates after the lift and fights translateY.
      resetComposeUiAfterSend();
      const viewerNorm = myUuid.trim().toLowerCase();

      /** v1 wire: attachments keep their media arrays, the text-only fallback sends bare. */
      const sendViaV1 = async (): Promise<DmSendResult> => {
        const wire = await buildDmWire({
          ownerUserUuid: myUuid,
          receiverUserUuid: selectedOtherUuid,
          receiverAgreementPublicKeyBase64Url: await resolvePeerPublicKey(),
          messagePayload: outgoingPayload,
          messageUuid: floraNewUuid(),
          messageKeyId: floraNewUuid(),
          createdAt: new Date().toISOString(),
        });
        const hasAttachments =
          imageAssetUuids.length > 0 || videoAssetUuids.length > 0 || voiceAssetUuids.length > 0;
        const sent = hasAttachments
          ? await msgSendMessageToUser(myUuid, selectedOtherUuid, wire, {
              imageAssetUuids,
              videoAssetUuids,
              voiceAssetUuids: voiceAssetUuids.length > 0 ? voiceAssetUuids : undefined,
            })
          : await msgSendMessageToUser(myUuid, selectedOtherUuid, wire);
        return { kind: "sent", sent, wire };
      };

      let result: DmSendResult;
      if (hasPendingMedia) {
        // Only a `v1Fallback` pays for v1: the peer agreement key is resolved lazily inside
        // `sendViaV1`, so a v2 media send never fetches it.
        const media = await sendMediaDmV2(
          {
            ownerUserUuid: myUuid,
            conversationUuid: dmConversationUuid(myUuid, selectedOtherUuid),
            recipientUserUuid: selectedOtherUuid,
            messageUuid: floraNewUuid(),
            messageKeyId: floraNewUuid(),
            createdAt: new Date().toISOString(),
            sources: mediaSources,
            wrapPayload: withReply,
          },
          {
            flowDeps: {
              sendWire: (wire) => msgSendMessageToUser(myUuid, selectedOtherUuid, wire),
              captureHistory: captureV2HistoryBackupPlaintext,
            },
          },
        );
        if (media.kind === "v1Fallback") {
          if (!fscpReady) {
            throw new Error(
              "Сервер не поддерживает новое шифрование, а прежние ключи на этом устройстве не разблокированы.",
            );
          }
          // The server has no v2 media route (or refused the suite): upload the prepared blobs
          // through the v1 asset routes and send the v1 wire.
          const uploadedImages: FscpImageBlock[] = [];
          const uploadedVideos: FscpVideoBlock[] = [];
          const uploadedVoices: FscpVoiceBlock[] = [];
          for (let index = 0; index < pendingImages.length; index += 1) {
            const prepared = preparedImages[index];
            if (!prepared) continue;
            const friBlob = friImageBlobs[index];
            if (!friBlob) throw new Error("FRI-версия фото не подготовлена.");
            if (friBlob.size > MAX_MESSAGE_IMAGE_BYTES) {
              throw new Error("FRC-I версия фото превышает лимит 5 МиБ.");
            }
            const encryptedFrc = await encryptVoiceBlob(friBlob);
            const frcUploaded = await apiUploadMessageImageAsset({
              toUserUuid: selectedOtherUuid,
              encryptedBlob: encryptedFrc.encryptedBlob,
              contentType: friBlob.type,
            });
            imageAssetUuids.push(frcUploaded.imageAssetUuid);
            uploadedImages.push({
              kind: "image",
              assetUuid: frcUploaded.imageAssetUuid,
              contentType: friBlob.type,
              encryption: {
                algorithm: "aes-gcm",
                keyBase64Url: encryptedFrc.keyBase64Url,
                nonceBase64Url: encryptedFrc.nonceBase64Url,
              },
            });
          }
          for (let index = 0; index < pendingVideos.length; index += 1) {
            const prepared = preparedVideos[index];
            if (!prepared) continue;
            const encrypted = await encryptVoiceBlob(prepared.blob);
            const uploaded = await apiUploadMessageVideoAsset({
              toUserUuid: selectedOtherUuid,
              encryptedBlob: encrypted.encryptedBlob,
              contentType: prepared.contentType,
              durationMs: prepared.durationMs,
            });
            videoAssetUuids.push(uploaded.videoAssetUuid);
            uploadedVideos.push({
              kind: "video",
              assetUuid: uploaded.videoAssetUuid,
              contentType: prepared.contentType,
              durationMs: prepared.durationMs,
              width: prepared.width,
              height: prepared.height,
              encryption: {
                algorithm: "aes-gcm",
                keyBase64Url: encrypted.keyBase64Url,
                nonceBase64Url: encrypted.nonceBase64Url,
              },
            });
          }
          for (let index = 0; index < pendingVoices.length; index += 1) {
            const voice = pendingVoices[index];
            const prepared = preparedVoices[index];
            if (!voice || !prepared) continue;
            const voiceBlock = await uploadDirectVoiceBlock(voice, selectedOtherUuid, prepared);
            voiceAssetUuids.push(voiceBlock.assetUuid);
            uploadedVoices.push(voiceBlock);
          }
          const outgoingBlocks = buildOutgoingMessageBlocks({
            text: textBody,
            images: uploadedImages,
            videos: uploadedVideos,
            voices: uploadedVoices,
          });
          outgoingPayload = withReply(plaintextFromBlocks(outgoingBlocks));
          setDecryptedById((prev) => ({ ...prev, [optimisticUuid]: outgoingPayload }));
          result = await sendViaV1();
        } else if (media.kind === "rejected") {
          if (media.code === V2_MISSING_MATERIAL_REJECTION) requestV2BootstrapGate();
          throw new Error(media.code === "fscp.v2.bundle" ? e2ePeerHint : media.message);
        } else {
          // The v2 payload carries real asset uuids: register the already uploaded plaintext so the
          // sender's bubble renders without refetching its own assets. `assetUuids` and
          // `mediaSources` share one order (images, videos, voices).
          cacheSentMessageMediaAssets(
            media.assetUuids,
            mediaSources.map((source) => source.blob),
          );
          outgoingPayload = media.payload;
          result =
            media.kind === "sent"
              ? { kind: "sent", sent: media.sent, wire: null }
              : {
                  kind: "pending",
                  messageUuid: media.messageUuid,
                  wire: media.wire,
                  createdAt: media.createdAt,
                };
        }
      } else {
        const v2 = await sendV2DmWithRetry(
          {
            ownerUserUuid: myUuid,
            conversationUuid: dmConversationUuid(myUuid, selectedOtherUuid),
            messageUuid: floraNewUuid(),
            messageKeyId: floraNewUuid(),
            createdAt: new Date().toISOString(),
            plaintext: outgoingPayload,
            recipientUserUuid: selectedOtherUuid,
          },
          {
            sendWire: (wire) => msgSendMessageToUser(myUuid, selectedOtherUuid, wire),
            captureHistory: captureV2HistoryBackupPlaintext,
          },
        );
        if (v2.kind === "sent") {
          result = { kind: "sent", sent: v2.sent, wire: null };
        } else if (v2.kind === "pending") {
          result = v2;
        } else if (v2.code === "messaging.e2e.wire.unsupported_suite") {
          if (!fscpReady) {
            throw new Error(
              "Сервер не поддерживает новое шифрование, а прежние ключи на этом устройстве не разблокированы.",
            );
          }
          // The server still runs the v1 send path: re-send this text-only message as v1 wire.
          result = await sendViaV1();
        } else {
          if (v2.code === V2_MISSING_MATERIAL_REJECTION) requestV2BootstrapGate();
          throw new Error(v2.code === "fscp.v2.bundle" ? e2ePeerHint : v2.message);
        }
      }

      if (result.kind === "pending") {
        // Not acked yet: keep the row as "sending"; the outbox retry owns the final ack.
        const pendingRow: MessageThreadItemDto = {
          messageUuid: result.messageUuid,
          content: null,
          encryptedForMe: result.wire,
          createdAt: result.createdAt,
          isFromMe: true,
          isRead: false,
          sendStatus: "sending",
        };
        noteOptimisticUuidReplace(
          prevSeenMessageIdsRef.current,
          optimisticUuid,
          result.messageUuid,
        );
        setThreadMessages((prev) => replaceOptimisticOutgoing(prev, optimisticUuid, pendingRow));
        setDecryptedById((prev) => ({
          ...dropDecryptedIds(prev, [optimisticUuid]),
          [result.messageUuid]: outgoingPayload,
        }));
        setThreadFetchedForViewerNorm(viewerNorm);
        applyOutgoingToList(selectedOtherUuid, result.wire, result.createdAt, outgoingPayload);
        void conversationsCache
          .refresh()
          .then(applyConversationPage)
          .catch(() => {});
        return;
      }

      const sent = result.sent;
      const finalRow: MessageThreadItemDto = {
        messageUuid: sent.messageUuid,
        content: null,
        encryptedForMe: result.wire || sent.encryptedForMe,
        createdAt: sent.createdAt,
        isFromMe: true,
        isRead: false,
      };
      pendingOutgoingRef.current = finalRow;
      noteOptimisticUuidReplace(prevSeenMessageIdsRef.current, optimisticUuid, sent.messageUuid);
      setThreadMessages((prev) => replaceOptimisticOutgoing(prev, optimisticUuid, finalRow));
      setDecryptedById((prev) => ({
        ...dropDecryptedIds(prev, [optimisticUuid]),
        [sent.messageUuid]: outgoingPayload,
      }));
      applyOutgoingToList(
        selectedOtherUuid,
        finalRow.encryptedForMe ?? "",
        sent.createdAt,
        outgoingPayload,
      );

      try {
        invalidateConversationThread(viewerNorm, selectedOtherUuid);
        let rows = (await getConversationThread(viewerNorm, selectedOtherUuid)).items.map(toMessageDto);
        if (!rows.some((r) => r.messageUuid === sent.messageUuid)) {
          await new Promise((r) => setTimeout(r, 450));
          invalidateConversationThread(viewerNorm, selectedOtherUuid);
          rows = (await getConversationThread(viewerNorm, selectedOtherUuid)).items.map(toMessageDto);
        }
        setThreadMessages(mergePendingOutgoing(rows, finalRow));
        setThreadFetchedForViewerNorm(viewerNorm);
      } catch {
        setThreadMessages((prev) => mergePendingOutgoing(prev, finalRow));
        setThreadFetchedForViewerNorm(viewerNorm);
      } finally {
        pendingOutgoingRef.current = null;
      }
      void conversationsCache
        .refresh()
        .then(applyConversationPage)
        .catch(() => {});
    } catch (e) {
      const failedOptimisticUuid = optimisticMessageUuid;
      if (failedOptimisticUuid) {
        setThreadMessages((prev) => prev.filter((m) => m.messageUuid !== failedOptimisticUuid));
        setDecryptedById((prev) => {
          const next = { ...prev };
          delete next[failedOptimisticUuid];
          return next;
        });
      }
      setThreadError(
        e instanceof ApiRequestError
          ? e.message
          : e instanceof FscpFacadeProfileError
            ? e.message
            : e instanceof Error
              ? e.message
              : "Не удалось отправить зашифрованное сообщение (FSCP)."
      );
    } finally {
      setSending(false);
    }
  }, [
    applyConversationPage,
    applyOutgoingToList,
    compose,
    fscpBootstrapError,
    fscpBootstrapLoading,
    fscpReady,
    fscpStatus,
    openFscpUnlock,
    me?.userUuid,
    refreshConversationList,
    refreshGroups,
    replyTo,
    resetComposeUiAfterSend,
    selectedOtherUuid,
    selectedGroupUuid,
    selectedGroupChat,
    selectedTarget,
    groupChatMe,
    resolveGroupMemberUuids,
    sending,
  ]);

  useEffect(() => {
    const stagedVoiceId = autoSendVoiceIdRef.current;
    if (!stagedVoiceId) return;
    if (!compose.voices.some((voice) => voice.id === stagedVoiceId)) return;
    autoSendVoiceIdRef.current = null;
    if (sending || voiceRecorder.recording || compose.mediaPreparing) return;
    void handleSend();
  }, [compose.mediaPreparing, compose.voices, handleSend, sending, voiceRecorder.recording]);

  const startVoiceRecording = useCallback(() => {
    if (sending || threadLoading || compose.mediaPreparing) return;
    const overflow = stagedMediaOverflowMessage("voice", composeStageCounts);
    if (overflow) {
      setThreadError(overflow);
      return;
    }
    requestCloseStickerPanel();
    prefetchVoiceTranscodeEngine();
    compose.openVoiceMode();
    void voiceRecorder.start();
  }, [
    compose,
    composeStageCounts,
    requestCloseStickerPanel,
    sending,
    threadLoading,
    voiceRecorder,
  ]);

  const discardVoiceRecording = useCallback(() => {
    sendVoiceAfterRecordingRef.current = false;
    autoSendVoiceIdRef.current = null;
    voiceRecorder.cancel();
    compose.openTextMode();
  }, [compose, voiceRecorder]);

  const stopVoiceRecording = useCallback(() => {
    sendVoiceAfterRecordingRef.current = false;
    voiceRecorder.stop();
  }, [voiceRecorder]);

  const insertComposeToken = useCallback(
    (value: string) => {
      if (sending || threadLoading) return;

      const input = composeInputRef.current;
      const current = compose.text;
      const start = input?.selectionStart ?? current.length;
      const end = input?.selectionEnd ?? current.length;
      const next = `${current.slice(0, start)}${value}${current.slice(end)}`;
      const caret = start + value.length;

      compose.setText(next);
      window.requestAnimationFrame(() => {
        composeInputRef.current?.focus();
        composeInputRef.current?.setSelectionRange(caret, caret);
      });
    },
    [compose, sending, threadLoading],
  );

  const sendVoiceCompose = useCallback(() => {
    if (voiceRecorder.recording) {
      sendVoiceAfterRecordingRef.current = true;
      voiceRecorder.stop();
      return;
    }
    void handleSend();
  }, [handleSend, voiceRecorder]);

  const chatOpenAnimClassName = messagesChatOpenAnimClassName(panelTransition, {
    fromRight: styles.messagesChatAnimFromRight,
    fromBottom: styles.messagesChatAnimFromBottom,
    fromTop: styles.messagesChatAnimFromTop,
  });

  const isGroupChatOpen = selectedTarget?.kind === "groupChat";
  const composeBusy = sending || threadLoading;
  const composeMediaDisabled = composeBusy;
  const composeStickersDisabled = composeBusy || isGroupChatOpen;

  useEffect(() => {
    if (!isGroupChatOpen) return;
    if (stickerPanelRendered) requestCloseStickerPanel();
  }, [isGroupChatOpen, stickerPanelRendered, requestCloseStickerPanel]);

  const voiceComposeActive = voiceRecorder.recording;
  const voiceComposeSource = voiceRecorder.liveWaveform;
  const voiceComposeBars = useMemo(
    () => buildInlineComposeWaveform(voiceComposeSource, voiceRecorder.recording),
    [voiceComposeSource, voiceRecorder.recording],
  );
  const voiceComposeDurationMs = voiceRecorder.recording ? voiceRecorder.recordingMs : 0;

  return (
    <>
    <section className={styles.page}>
        {selectedTarget == null ? (
          <div
            key={`list-${panelAnimEpoch}`}
            className={`${styles.messagesListView} ${
              panelTransition === "fromLeft" ? styles.messagesListAnimFromLeft : ""
            }`}
          >
            <header className={styles.messagesListHeader}>
              <div className={styles.messagesSearchHeader}>
                <TabSearchInput
                  placeholder="Поиск чатов и сообщений"
                  value={searchQuery}
                  onChange={setSearchQuery}
                  classNames={{
                    wrap: styles.messagesSearchWrap,
                    box: styles.messagesSearchBox,
                    icon: styles.messagesSearchIcon,
                    input: styles.messagesSearchInput,
                    actionButton: styles.messagesSearchSendBtn,
                    actionButtonShown: styles.messagesSearchSendBtnShown,
                    actionButtonHidden: styles.messagesSearchSendBtnHidden,
                  }}
                />
              </div>

              <div className={styles.messagesDropdowns}>
                <div className={styles.messagesDropdownWrap}>
                  <button
                    type="button"
                    className={`${styles.messagesDropdownBtn} ${dropdownSortOpen ? styles.messagesDropdownBtnOpen : ""}`}
                    onClick={() => {
                      setDropdownSortOpen((value) => !value);
                      setDropdownFilterOpen(false);
                      setCreateMenuOpen(false);
                    }}
                  >
                    <span className={styles.messagesDropdownBtnLeft} aria-hidden={true} />
                    <span className={styles.messagesDropdownBtnText}>{sortBy === "recent" ? "Последние" : "Непрочитанные"}</span>
                    <span className={styles.messagesDropdownBtnRight}>
                      <svg className={styles.messagesDropdownIcon} width="var(--flora-sPx-16)" height="var(--flora-sPx-16)" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
                        <path d="M7 10l5 5 5-5z" />
                      </svg>
                    </span>
                  </button>
                  {dropdownSortOpen ? (
                    <div className={styles.messagesDropdownMenu}>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${sortBy === "recent" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setSortBy("recent");
                          setDropdownSortOpen(false);
                        }}
                      >
                        Последние
                      </button>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${sortBy === "unread" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setSortBy("unread");
                          setDropdownSortOpen(false);
                        }}
                      >
                        Непрочитанные
                      </button>
                    </div>
                  ) : null}
                </div>

                <div className={styles.messagesDropdownWrap}>
                  <button
                    type="button"
                    className={`${styles.messagesDropdownBtn} ${dropdownFilterOpen ? styles.messagesDropdownBtnOpen : ""}`}
                    onClick={() => {
                      setDropdownFilterOpen((value) => !value);
                      setDropdownSortOpen(false);
                      setCreateMenuOpen(false);
                    }}
                  >
                    <span className={styles.messagesDropdownBtnLeft} aria-hidden={true} />
                    <span className={styles.messagesDropdownBtnText}>
                      {filterFrom === "all"
                        ? "От всех"
                        : filterFrom === "people"
                          ? "От людей"
                          : filterFrom === "communities"
                            ? "От сообществ"
                            : "От разработчика"}
                    </span>
                    <span className={styles.messagesDropdownBtnRight}>
                      <svg className={styles.messagesDropdownIcon} width="var(--flora-sPx-16)" height="var(--flora-sPx-16)" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
                        <path d="M7 10l5 5 5-5z" />
                      </svg>
                    </span>
                  </button>
                  {dropdownFilterOpen ? (
                    <div className={styles.messagesDropdownMenu}>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${filterFrom === "all" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setFilterFrom("all");
                          setDropdownFilterOpen(false);
                        }}
                      >
                        От всех
                      </button>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${filterFrom === "people" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setFilterFrom("people");
                          setDropdownFilterOpen(false);
                        }}
                      >
                        От людей
                      </button>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${filterFrom === "communities" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setFilterFrom("communities");
                          setDropdownFilterOpen(false);
                        }}
                      >
                        От сообществ
                      </button>
                      <button
                        type="button"
                        className={`${styles.messagesDropdownItem} ${filterFrom === "dev" ? styles.messagesDropdownItemActive : ""}`}
                        onClick={() => {
                          setFilterFrom("dev");
                          setDropdownFilterOpen(false);
                        }}
                      >
                        От разработчика
                      </button>
                    </div>
                  ) : null}
                </div>
              </div>

              {/* Горизонталь 7: папки ← Архив ← «+»@88 */}
              <MessagesChatFolders
                folders={visibleFolders}
                activeFolder={activeFolder}
                onSelect={setListFolder}
                onDeleteFolder={(folderId) => {
                  void removeChatListFolder(folderId);
                  if (listFolder === folderId) setListFolder("all");
                }}
              />
              <div className={styles.messagesCreateWrap}>
                <button
                  type="button"
                  className={styles.messagesCreateBtn}
                  aria-label="Создать папку или группу"
                  aria-expanded={createMenuOpen}
                  onClick={() => {
                    setDropdownSortOpen(false);
                    setDropdownFilterOpen(false);
                    setCreateMenuOpen((open) => !open);
                  }}
                >
                  <svg width="var(--flora-sPx-22)" height="var(--flora-sPx-22)" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
                    <path d="M12 5v14M5 12h14" strokeLinecap="round" />
                  </svg>
                </button>
                {createMenuOpen ? (
                  <div className={styles.messagesCreateMenu} role="menu">
                    <button
                      type="button"
                      className={styles.messagesCreateMenuItem}
                      role="menuitem"
                      onClick={() => {
                        setCreateMenuOpen(false);
                        if (!canCreateFolder) {
                          window.alert(
                            "Можно показать не больше четырёх иконок, включая Архив. Удалите папку или уберите чаты из архива.",
                          );
                          return;
                        }
                        setCreateFolderOpen(true);
                      }}
                    >
                      <span className={styles.messagesCreateMenuItemIcon}>
                        <svg width="var(--flora-sPx-18)" height="var(--flora-sPx-18)" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
                          <path d="M3 7a2 2 0 012-2h5l2 2h9a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2V7z" />
                        </svg>
                      </span>
                      Папка
                    </button>
                    <button
                      type="button"
                      className={styles.messagesCreateMenuItem}
                      role="menuitem"
                      onClick={() => {
                        setCreateMenuOpen(false);
                        setCreateGroupOpen(true);
                      }}
                    >
                      <span className={styles.messagesCreateMenuItemIcon}>
                        <svg width="var(--flora-sPx-18)" height="var(--flora-sPx-18)" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden>
                          <path d="M17 21v-2a4 4 0 00-4-4H5a4 4 0 00-4 4v2" />
                          <circle cx="9" cy="7" r="4" />
                          <path d="M23 21v-2a4 4 0 00-3-3.87M16 3.13a4 4 0 010 7.75" />
                        </svg>
                      </span>
                      Группа
                    </button>
                  </div>
                ) : null}
              </div>
            </header>

            {listError ? <p className={styles.messagesError}>{listError}</p> : null}
            {listLoading && conversations.length === 0 && mergedListItems.length === 0 ? (
              <ul className={styles.messagesConversationList} aria-hidden>
                {Array.from({ length: 6 }, (_, i) => (
                  <li key={i} className={styles.messagesConversationSkeletonRow}>
                    <div className={styles.messagesConversationSkeletonAvatar} />
                    <div className={styles.messagesConversationSkeletonBody}>
                      <div className={styles.messagesConversationSkeletonLinePrimary} />
                      <div className={styles.messagesConversationSkeletonLineSecondary} />
                    </div>
                  </li>
                ))}
              </ul>
            ) : null}

            {!listLoading && mergedListItems.length === 0 ? (
              <p className={emptyHintStyles.hint}>
                {activeFolder === "archived"
                  ? archivedConversationsCount === 0
                    ? "Пока нет переписок в архиве. Перенесите чат в архив из меню ⋮."
                    : "Ничего не найдено. Измените запрос в поиске."
                  : activeFolder !== "all"
                    ? "В этой папке пока нет чатов."
                    : conversations.length === 0 && groupChats.length === 0
                      ? "Пока нет переписок. Найдите человека во вкладке «Люди»."
                      : activeConversationsCount === 0 && groupChats.length === 0
                        ? "Все чаты в архиве. Откройте Архив справа от фильтров."
                        : "Ничего не найдено. Измените запрос в поиске."}
              </p>
            ) : null}

            {mergedListItems.length > 0 ? (
              <ul className={styles.messagesConversationList} onScroll={() => noteMessagesListScroll()}>
                {mergedListItems.map((item) => {
                  const row =
                    item.kind === "groupChat"
                      ? {
                          key: `groupChat:${item.group.conversationUuid}`,
                          kind: "group" as const,
                          title: item.group.title,
                          handle: null as string | null,
                          preview: formatGroupListPreview({
                            preview: item.group.lastMessagePreview ?? "",
                            isFromMe: item.group.lastMessageIsFromMe,
                            senderDisplayName: item.group.lastMessageSenderDisplayName,
                          }),
                          unreadCount: item.group.unreadCount,
                          online: false,
                          mute: null as ReturnType<typeof getPeerMute>,
                          archived: isConversationArchived(
                            item.group.conversationUuid,
                            archivedByConversation,
                          ),
                          avatar: {
                            displayName: item.group.title,
                            username: undefined as string | undefined,
                            avatarUuid: undefined as string | null | undefined,
                            communityName: item.group.title,
                            seed: item.group.conversationUuid,
                            accountBlocked: undefined as boolean | undefined,
                          },
                          onOpen: () => openGroupChat(item.group.conversationUuid),
                          onPrefetch: () => prefetchGroupThread(item.group.conversationUuid),
                          onCancelPrefetch: () => cancelGroupThreadWarm(item.group.conversationUuid),
                          more: {
                            conversationMenuKind: "group" as const,
                            accessibility: {
                              dialog: `Меню группы «${item.group.title}»`,
                              triggerOpen: `Действия — ${item.group.title}`,
                              triggerClose: "Закрыть меню группы",
                            },
                          },
                          peerUuid: null as string | null,
                          groupUuid: item.group.conversationUuid as string | null,
                        }
                      : (() => {
                          const chat = item.conversation;
                          const title = chat.otherDisplayName || chat.otherUsername;
                          return {
                            key: chat.otherUserUuid,
                            kind: "dm" as const,
                            title,
                            handle: chat.otherUsername.replace(/^@+/, "") || "…",
                            preview: conversationPreview(
                              chat,
                              listPreviewDecryptedByPeer,
                              listPreviewDecryptFailByPeer,
                            ),
                            unreadCount: chat.unreadCount,
                            online: chat.otherUserIsOnline,
                            mute: getPeerMute(chat.otherUserUuid),
                            archived: isPeerArchived(chat.otherUserUuid),
                            avatar: {
                              displayName: title,
                              username: chat.otherUsername,
                              avatarUuid: chat.otherAvatarUuid,
                              communityName: undefined as string | undefined,
                              seed: chat.otherUserUuid,
                              accountBlocked: chat.otherAccountBlocked,
                            },
                            onOpen: () => switchChat(chat),
                            onPrefetch: () => prefetchPeerThread(chat.otherUserUuid),
                            onCancelPrefetch: () => cancelPeerThreadWarm(chat.otherUserUuid),
                            more: {
                              conversationMenuKind: "dm" as const,
                              accessibility: {
                                dialog: `Меню чата с ${title}`,
                                triggerOpen: `Действия — ${title}`,
                                triggerClose: "Закрыть меню чата",
                              },
                            },
                            peerUuid: chat.otherUserUuid,
                            groupUuid: null as string | null,
                          };
                        })();
                  const peerUuid = row.peerUuid;
                  const groupUuid = row.groupUuid;

                  return (
                    <li key={row.key} className={styles.messagesConversationRow}>
                      <button
                        type="button"
                        className={`${styles.messagesConversationItem} flora-type-15`}
                        onClick={row.onOpen}
                        onPointerEnter={row.onPrefetch}
                        onPointerLeave={row.onCancelPrefetch}
                        onFocus={row.onPrefetch}
                        onBlur={row.onCancelPrefetch}
                      >
                        <div className={styles.messagesConversationAvatarWrap}>
                          <FloraAvatar
                            plain
                            fill
                            displayName={row.avatar.displayName}
                            username={row.avatar.username}
                            avatarUuid={row.avatar.avatarUuid}
                            communityName={row.avatar.communityName}
                            seed={row.avatar.seed}
                            accountBlocked={row.avatar.accountBlocked}
                          />
                          {row.kind === "dm" ? (
                            <span
                              className={`${styles.messagesChatHeaderOnlineBadge}${
                                row.online ? ` ${styles.messagesChatHeaderOnlineBadgeVisible}` : ""
                              }`}
                              title={row.online ? "В сети" : undefined}
                              aria-hidden
                            />
                          ) : null}
                        </div>
                        <div className={styles.messagesConversationBody}>
                          <div className={styles.messagesConversationTitleRow}>
                            <span className={styles.messagesConversationName}>{row.title}</span>
                            {row.handle !== null ? (
                              <span className={styles.messagesConversationHandleGroup}>
                                <span className={styles.messagesConversationHandle}>
                                  @{row.handle}
                                </span>
                                {row.mute ? (
                                  <MessagesConversationMuteIndicator
                                    mute={row.mute}
                                    onExpired={() => {
                                      if (peerUuid) clearLocalTemporaryMute(peerUuid);
                                    }}
                                  />
                                ) : null}
                              </span>
                            ) : null}
                          </div>
                          <span className={styles.messagesConversationPreview}>{row.preview}</span>
                        </div>
                      </button>
                      <div className={styles.messagesConversationActions}>
                        {row.unreadCount > 0 ? (
                          <span className={styles.messagesConversationUnread}>
                            {row.unreadCount > 99 ? "99+" : row.unreadCount}
                          </span>
                        ) : null}
                      </div>
                      <PostMoreMenuRect
                        variant="conversation"
                        conversationMenuKind={row.more.conversationMenuKind}
                        wrapClassName={`${styles.messagesConversationMoreWrap} ${postMoreMenuStyles.wrapGlyphNudgeLeft1} ${postMoreMenuStyles.wrapBackdropNudgeLeft1}`}
                        buttonClassName={styles.messagesConversationMoreBtn}
                        conversationIsMuted={row.mute !== null}
                        conversationIsArchived={row.archived}
                        onConversationMuteForever={
                          peerUuid ? () => setPeerMutedForever(peerUuid) : undefined
                        }
                        onConversationMuteTemporary={
                          peerUuid ? () => setPeerMutedTemporary(peerUuid) : undefined
                        }
                        onConversationUnmute={
                          peerUuid ? () => clearPeerMuted(peerUuid) : undefined
                        }
                        onConversationArchive={
                          groupUuid
                            ? () => archiveGroup(groupUuid)
                            : peerUuid
                              ? () => archivePeer(peerUuid)
                              : undefined
                        }
                        onConversationUnarchive={
                          groupUuid
                            ? () => unarchiveGroup(groupUuid)
                            : peerUuid
                              ? () => unarchivePeer(peerUuid)
                              : undefined
                        }
                        folderOptions={row.kind === "dm" ? folderPickOptions : []}
                        onAddToFolder={
                          peerUuid
                            ? (folderId) => {
                                void addPeerToChatListFolder(folderId, peerUuid);
                              }
                            : undefined
                        }
                        onDeleteConversation={
                          groupUuid
                            ? () => openDeleteGroupModal(groupUuid, row.title)
                            : peerUuid
                              ? () => openDeleteConversationModal(peerUuid, row.title)
                              : undefined
                        }
                        accessibility={row.more.accessibility}
                      />
                    </li>
                  );
                })}
              </ul>
            ) : null}
          </div>
        ) : openChatHeader ? (
          <div className={styles.messagesChatSplit}>
            <div
              key={`${selectedOtherUuid ?? selectedGroupUuid}-${panelAnimEpoch}`}
              className={`${styles.messagesChatPanelInner} ${chatOpenAnimClassName}`}
            >
              <div
                ref={messagesChatViewRef}
                className={styles.messagesChatView}
                style={messagesChatViewStyle}
                data-messages-chat-view=""
                data-group-chat={openChatHeader.kind === "group" ? "" : undefined}
              >
              <div className={styles.messagesChatTop}>
              <header className={styles.messagesChatHeader}>
                <button
                  type="button"
                  className={styles.messagesChatHeaderBackBtn}
                  onClick={closeChat}
                  title="Назад"
                  aria-label="Назад к списку чатов"
                >
                  <svg
                    width="var(--flora-sPx-18)"
                    height="var(--flora-sPx-18)"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    aria-hidden
                  >
                    <path d="M15 18l-6-6 6-6" />
                  </svg>
                </button>
                <div className={styles.messagesChatHeaderAvatarWrap}>
                  {openChatHeader.avatar.kind === "group" ? (
                    <FloraAvatar
                      plain
                      fill
                      displayName={openChatHeader.avatar.title}
                      communityName={openChatHeader.avatar.title}
                      seed={openChatHeader.avatar.seed}
                    />
                  ) : (
                    <FloraAvatar
                      plain
                      fill
                      displayName={openChatHeader.avatar.displayName}
                      username={openChatHeader.avatar.username}
                      avatarUuid={openChatHeader.avatar.avatarUuid}
                      seed={openChatHeader.avatar.seed}
                      accountBlocked={openChatHeader.avatar.accountBlocked}
                    />
                  )}
                  {openChatHeader.kind === "dm" ? (
                    <span
                      className={`${styles.messagesChatHeaderOnlineBadge}${
                        openChatHeader.online
                          ? ` ${styles.messagesChatHeaderOnlineBadgeVisible}`
                          : ""
                      }`}
                      title={openChatHeader.online ? "В сети" : undefined}
                      aria-hidden
                    />
                  ) : null}
                </div>
                <div className={styles.messagesChatHeaderInfo}>
                  {openChatHeader.kind === "group" ? (
                    <button
                      type="button"
                      className={styles.messagesChatHeaderNameLink}
                      onClick={() => {
                        setGroupMembersError(null);
                        setGroupMembersOpen(true);
                      }}
                      aria-label={`${openChatHeader.title}, ${openChatHeader.status?.text ?? ""}`}
                    >
                      <div className={styles.messagesChatHeaderNameRow}>
                        <span className={styles.messagesChatHeaderName}>
                          {openChatHeader.title}
                        </span>
                      </div>
                    </button>
                  ) : openChatHeader.profileHref ? (
                    <Link
                      href={openChatHeader.profileHref}
                      className={styles.messagesChatHeaderNameLink}
                    >
                      <div className={styles.messagesChatHeaderNameRow}>
                        <span className={styles.messagesChatHeaderName}>
                          {openChatHeader.title}
                        </span>
                        {openChatHeader.handle ? (
                          <span className={styles.messagesChatHeaderHandle}>
                            @{openChatHeader.handle}
                          </span>
                        ) : null}
                      </div>
                    </Link>
                  ) : null}
                  {openChatHeader.status ? (
                    <div
                      className={styles.messagesChatHeaderStatus}
                      role="status"
                      aria-label={openChatHeader.status.aria}
                    >
                      {openChatHeader.status.kind === "typing" ? (
                        <>
                          Печатает
                          <span className={styles.messagesChatHeaderTypingDots} aria-hidden="true">
                            <span>.</span>
                            <span>.</span>
                            <span>.</span>
                          </span>
                        </>
                      ) : (
                        openChatHeader.status.text
                      )}
                    </div>
                  ) : null}
                </div>
                <PostMoreMenuRect
                  variant="chat"
                  chatMenuKind={openChatHeader.more.chatMenuKind}
                  wrapClassName={styles.messagesChatHeaderMoreWrap}
                  buttonClassName={styles.messagesChatHeaderMoreBtn}
                  conversationIsMuted={openChatHeader.more.conversationIsMuted}
                  conversationIsArchived={
                    openChatHeader.kind === "group" && selectedGroupUuid
                      ? isConversationArchived(selectedGroupUuid, archivedByConversation)
                      : openChatHeader.kind === "dm" && selectedOtherUuid
                        ? isPeerArchived(selectedOtherUuid)
                        : false
                  }
                  onConversationMuteForever={
                    openChatHeader.kind === "dm" && selectedOtherUuid
                      ? () => setPeerMutedForever(selectedOtherUuid)
                      : undefined
                  }
                  onConversationMuteTemporary={
                    openChatHeader.kind === "dm" && selectedOtherUuid
                      ? () => setPeerMutedTemporary(selectedOtherUuid)
                      : undefined
                  }
                  onConversationUnmute={
                    openChatHeader.kind === "dm" && selectedOtherUuid
                      ? () => clearPeerMuted(selectedOtherUuid)
                      : undefined
                  }
                  onConversationArchive={
                    openChatHeader.kind === "group" && selectedGroupUuid
                      ? () => archiveGroup(selectedGroupUuid)
                      : openChatHeader.kind === "dm" && selectedOtherUuid
                        ? () => archivePeer(selectedOtherUuid)
                        : undefined
                  }
                  onConversationUnarchive={
                    openChatHeader.kind === "group" && selectedGroupUuid
                      ? () => unarchiveGroup(selectedGroupUuid)
                      : openChatHeader.kind === "dm" && selectedOtherUuid
                        ? () => unarchivePeer(selectedOtherUuid)
                        : undefined
                  }
                  onChatSafetyNumber={
                    openChatHeader.kind === "dm" && selectedOtherUuid
                      ? () =>
                          openSafetyNumberModal(
                            selectedOtherUuid,
                            openChatHeader.title,
                          )
                      : undefined
                  }
                  onDeleteConversation={
                    openChatHeader.kind === "group" && selectedGroupUuid
                      ? () => openDeleteGroupModal(selectedGroupUuid, openChatHeader.title)
                      : openChatHeader.kind === "dm" && selectedOtherUuid
                        ? () =>
                            openDeleteConversationModal(
                              selectedOtherUuid,
                              openChatHeader.title,
                            )
                        : undefined
                  }
                  accessibility={openChatHeader.more.accessibility}
                />
              </header>

              {threadError ? <p className={styles.messagesError}>{threadError}</p> : null}
              {openChatHeader.kind === "dm" &&
              fscpStatus === "transient_error" &&
              !localE2eReady ? (
                // Транзиент/сбой окружения — баннер, НЕ сырая строка ошибки ядра и НЕ модалка пароля
                // (см. план fscp_restore_reliability, дефект 5): дашборд уже тихо повторяет резолв.
                // Рабочие локальные ключи не сопровождаются баннером о метаданных.
                <p className={styles.messagesError}>
                  {fscpFailure === "transient"
                    ? `Проверяем ключи шифрования${FLORA_TITLE_SEPARATOR}временные проблемы с сетью, повторяем попытку автоматически.`
                    : "Ключи шифрования временно недоступны из-за ошибки окружения на этом устройстве."}
                </p>
              ) : (openChatHeader.kind === "dm" || openChatHeader.kind === "group") &&
                fscpBootstrapError ? (
                <p className={styles.messagesError}>
                  FSCP: {fscpBootstrapError}
                  {fscpStatusNeedsPassword(fscpStatus) ? (
                    <>
                      {" — "}
                      <button
                        type="button"
                        onClick={openFscpUnlock}
                        style={{
                          padding: 0,
                          border: 0,
                          background: "none",
                          font: "inherit",
                          color: "inherit",
                          textDecoration: "underline",
                          cursor: "pointer",
                        }}
                      >
                        ввести пароль
                      </button>
                    </>
                  ) : null}
                </p>
              ) : null}
              {threadLoading ? <p className={emptyHintStyles.hint}>Загрузка…</p> : null}
              {openChatHeader.kind === "dm" ? (
                <MessagesIdentityWarningsBanner
                  warnings={identityWarningsForPeer(identityWarnings, selectedOtherUuid ?? "")}
                  peerDisplayName={openChatHeader.title}
                  onDismiss={dismissIdentityWarning}
                  onVerify={
                    selectedOtherUuid
                      ? () => openSafetyNumberModal(selectedOtherUuid, openChatHeader.title)
                      : undefined
                  }
                />
              ) : null}
            </div>

            <div className={styles.messagesChatScrollShell}>
              <div className={styles.messagesChatMessages}>
                <div
                  ref={scrollMessagesRef}
                  className={styles.messagesChatMessagesScroll}
                  onScroll={handleMessagesScroll}
                >
                  <div
                    ref={messagesGrowthHostRef}
                    className={styles.messagesChatMessagesGrowthHost}
                  >
                  <div ref={messagesInnerRef} className={styles.messagesChatMessagesInner}>
                    <div className={styles.messagesChatMessagesSpacer} aria-hidden />
                  {threadRenderItems.map((item) => {
                    const renderMessageBubble = (message: MessageThreadItemDto) => {
                      const content = displayMessageContent(message);
                      const voiceOnly =
                        content !== "decrypting" && content !== "failed" && isVoiceOnlyPayload(content);
                      const voiceBlock = voiceOnly ? getVoiceBlockFromPayload(content) : null;
                      const payloadBlocks =
                        content !== "decrypting" && content !== "failed" ? content.blocks : null;
                      const mediaBlocks =
                        !voiceOnly && payloadBlocks
                          ? payloadBlocks.filter(
                              (block): block is FscpImageBlock | FscpVideoBlock =>
                                block.kind === "image" || block.kind === "video",
                            )
                          : [];
                      const captionBlocks =
                        payloadBlocks?.filter((block) => block.kind !== "image" && block.kind !== "video") ??
                        [];
                      const photoBubble = mediaBlocks.length > 0;
                      const imageMediaBlocks = mediaBlocks.filter(
                        (block): block is FscpImageBlock => block.kind === "image",
                      );
                      const photoCollage = imageMediaBlocks.length >= 2;
                      const videoMediaBlocks = mediaBlocks.filter(
                        (block): block is FscpVideoBlock => block.kind === "video",
                      );
                      const photoOnly = photoBubble && captionBlocks.length === 0;
                      const lastPayloadBlock = payloadBlocks
                        ? payloadBlocks[payloadBlocks.length - 1]
                        : undefined;
                      const lastCaptionBlock = captionBlocks[captionBlocks.length - 1];
                      const inlineTime =
                        content === "decrypting" || content === "failed"
                          ? true
                          : voiceOnly
                            ? false
                            : photoBubble
                              ? !photoOnly && lastCaptionBlock?.kind === "text"
                              : lastPayloadBlock?.kind === "text";
                      const replyQuote =
                        content !== "decrypting" && content !== "failed" && content.replyTo ? (
                          <MessageBubbleReplyQuote reply={content.replyTo} isFromMe={message.isFromMe} />
                        ) : null;
                      const deliveryState = messageDeliveryState(message);
                      const timeMeta = deliveryState ? <MessageReadReceipt state={deliveryState} /> : null;
                      const timeInlineReservePx = deliveryState ? MESSAGE_RECEIPT_INLINE_RESERVE_PX : 0;
                      const canReply = message.sendStatus !== "sending";
                      return (
                        <>
                        <MessageBubbleAnchor
                          anchorClassName={styles.messagesBubbleAnchor}
                          isFromMe={message.isFromMe}
                          wrapClassName={styles.messagesBubbleMoreWrap}
                          buttonClassName={styles.messagesBubbleMoreBtn}
                          onCopy={() => void copyMessageContent(content)}
                          onReply={canReply ? () => beginReplyToMessage(message) : undefined}
                          onDelete={
                            message.isFromMe && !isGroupChatOpen
                              ? () => void handleDeleteMessage(message)
                              : undefined
                          }
                        >
                          <div
                            className={`${styles.messagesBubble} ${message.isFromMe ? styles.messagesBubbleMe : styles.messagesBubbleThem} ${voiceOnly ? styles.messagesBubbleVoiceOnly : ""} ${photoBubble ? styles.messagesBubblePhoto : ""} ${photoCollage ? styles.messagesBubblePhotoCollage : ""} ${inlineTime ? styles.messagesBubbleInlineTime : ""}`}
                          >
                            {content === "failed" ? (
                              <>
                                {replyQuote}
                                <p className={styles.messagesBubbleText}>
                                  {FSCP_DECRYPT_FAIL_LABEL}
                                  <MessageBubbleTime
                                    message={message}
                                    className={styles.messagesBubbleTimeFloat}
                                  />
                                </p>
                              </>
                            ) : content === "decrypting" ? null : voiceOnly && voiceBlock ? (
                              <>
                                {replyQuote}
                                <VoiceMessageCard
                                  durationMs={voiceBlock.durationMs}
                                  waveform={voiceBlock.waveform}
                                  voiceBlock={
                                    isDemoPlaintextWire(message.encryptedForMe) ? undefined : voiceBlock
                                  }
                                  localBlob={localVoiceBlobForAsset(voiceBlock.assetUuid)}
                                  timeSlot={<MessageBubbleTime message={message} />}
                                />
                              </>
                            ) : photoBubble ? (
                              <>
                                {replyQuote}
                                <div className={styles.messagesBubblePhotoMedia}>
                                  {imageMediaBlocks.length >= 2 ? (
                                    <MessageImageCollage
                                      blocks={imageMediaBlocks}
                                      getLocalBlob={devGetImageBlob}
                                      skipDecrypt={isDemoPlaintextWire(message.encryptedForMe)}
                                    />
                                  ) : imageMediaBlocks.length === 1 ? (
                                    <ImageMessageCard
                                      key={`${message.messageUuid}-${imageMediaBlocks[0]!.assetUuid}`}
                                      imageBlock={
                                        isDemoPlaintextWire(message.encryptedForMe)
                                          ? undefined
                                          : imageMediaBlocks[0]
                                      }
                                      localBlob={devGetImageBlob(imageMediaBlocks[0]!.assetUuid)}
                                    />
                                  ) : null}
                                  {videoMediaBlocks.map((block) => (
                                    <VideoMessageCard
                                      key={`${message.messageUuid}-${block.assetUuid}`}
                                      videoBlock={
                                        isDemoPlaintextWire(message.encryptedForMe) ? undefined : block
                                      }
                                      localBlob={devGetVideoBlob(block.assetUuid)}
                                    />
                                  ))}
                                  {photoOnly ? (
                                    <MessageBubbleTime
                                      message={message}
                                      className={styles.messagesBubblePhotoTime}
                                    />
                                  ) : null}
                                </div>
                                {!photoOnly ? (
                                  <div className={styles.messagesBubblePhotoCaption}>
                                    {captionBlocks.map((block, index) =>
                                      block.kind === "text" ? (
                                        <MessageBubbleText
                                          key={`${message.messageUuid}-${index}`}
                                          body={block.body}
                                          inlineTime={inlineTime && index === captionBlocks.length - 1}
                                          timeLabel={formatChatTime(message.createdAt)}
                                          timeMeta={timeMeta}
                                          timeInlineReservePx={timeInlineReservePx}
                                        />
                                      ) : block.kind === "voice" ? (
                                        <VoiceMessageCard
                                          key={`${message.messageUuid}-${block.assetUuid}`}
                                          durationMs={block.durationMs}
                                          waveform={block.waveform}
                                          voiceBlock={
                                            isDemoPlaintextWire(message.encryptedForMe)
                                              ? undefined
                                              : block
                                          }
                                          localBlob={localVoiceBlobForAsset(block.assetUuid)}
                                        />
                                      ) : null,
                                    )}
                                    {!inlineTime ? <MessageBubbleTime message={message} /> : null}
                                  </div>
                                ) : null}
                              </>
                            ) : (
                              <div className={styles.messagesBubbleBlocks}>
                                {replyQuote}
                                {content.blocks.map((block, index) =>
                                  block.kind === "text" ? (
                                    <MessageBubbleText
                                      key={`${message.messageUuid}-${index}`}
                                      body={block.body}
                                      inlineTime={inlineTime && index === content.blocks.length - 1}
                                      timeLabel={formatChatTime(message.createdAt)}
                                      timeMeta={timeMeta}
                                      timeInlineReservePx={timeInlineReservePx}
                                    />
                                  ) : block.kind === "image" ? (
                                    <ImageMessageCard
                                      key={`${message.messageUuid}-${block.assetUuid}`}
                                      imageBlock={
                                        isDemoPlaintextWire(message.encryptedForMe) ? undefined : block
                                      }
                                      localBlob={devGetImageBlob(block.assetUuid)}
                                    />
                                  ) : block.kind === "video" ? (
                                    <VideoMessageCard
                                      key={`${message.messageUuid}-${block.assetUuid}`}
                                      videoBlock={
                                        isDemoPlaintextWire(message.encryptedForMe) ? undefined : block
                                      }
                                      localBlob={devGetVideoBlob(block.assetUuid)}
                                    />
                                  ) : block.kind === "voice" ? (
                                    <VoiceMessageCard
                                      key={`${message.messageUuid}-${block.assetUuid}`}
                                      durationMs={block.durationMs}
                                      waveform={block.waveform}
                                      voiceBlock={
                                        isDemoPlaintextWire(message.encryptedForMe) ? undefined : block
                                      }
                                      localBlob={localVoiceBlobForAsset(block.assetUuid)}
                                    />
                                  ) : (
                                    <MessageBubbleText
                                      key={`${message.messageUuid}-${index}`}
                                      body="Контент недоступен в этой версии приложения."
                                      inlineTime={inlineTime && index === content.blocks.length - 1}
                                      timeLabel={formatChatTime(message.createdAt)}
                                      timeMeta={timeMeta}
                                      timeInlineReservePx={timeInlineReservePx}
                                    />
                                  ),
                                )}
                              </div>
                            )}
                            {!photoBubble && !inlineTime && !voiceOnly ? (
                              <MessageBubbleTime message={message} />
                            ) : null}
                          </div>
                        </MessageBubbleAnchor>
                        </>
                      );
                    };

                    if (item.kind === "own") {
                      return (
                        <div
                          key={item.message.messageUuid}
                          data-messages-bubble-wrap
                          className={`${styles.messagesBubbleWrap} ${styles.messagesBubbleWrapMe}`}
                        >
                          {renderMessageBubble(item.message)}
                        </div>
                      );
                    }

                    return (
                      <div
                        key={`peer-${item.groupKey}`}
                        data-messages-peer-group=""
                        className={styles.messagesPeerGroup}
                      >
                        <div className={styles.messagesPeerGroupBubbles}>
                          {item.messages.map((message) => (
                            <div
                              key={message.messageUuid}
                              data-messages-bubble-wrap
                              className={styles.messagesBubbleWrapInPeerGroup}
                            >
                              {renderMessageBubble(message)}
                            </div>
                          ))}
                        </div>
                        <div
                          key={`peer-avatar-${item.groupKey}`}
                          data-messages-peer-avatar=""
                          className={`${styles.messagesBubblePeerAvatar} ${styles.messagesBubblePeerAvatarFlora}`}
                          aria-hidden
                        >
                          {selectedGroupChat ? (
                            (() => {
                              const senderUuid =
                                item.messages[item.messages.length - 1]?.senderUserUuid?.trim() ||
                                item.messages[0]?.senderUserUuid?.trim() ||
                                "";
                              const member = findGroupMember(
                                selectedGroupChat.members,
                                senderUuid,
                              );
                              const label =
                                member?.displayName || member?.username || "Участник";
                              return (
                                <FloraAvatar
                                  plain
                                  fill
                                  displayName={label}
                                  username={member?.username || ""}
                                  avatarUuid={member?.avatarUuid}
                                  seed={senderUuid || label}
                                  accountBlocked={member?.accountBlocked}
                                />
                              );
                            })()
                          ) : (
                            <FloraAvatar
                              plain
                              fill
                              displayName={peerThreadAvatar.displayName}
                              username={peerThreadAvatar.username}
                              avatarUuid={peerThreadAvatar.avatarUuid}
                              seed={peerThreadAvatar.seed}
                              accountBlocked={peerThreadAvatar.accountBlocked}
                            />
                          )}
                        </div>
                      </div>
                    );
                  })}
                  </div>
                  </div>
                </div>
              </div>
              {peerBelowScrollCount > 0 ? (
                <button
                  type="button"
                  className={styles.messagesJumpToLatest}
                  onClick={jumpToLatestMessages}
                  aria-label={`Новые сообщения: ${peerBelowScrollCount}. Прокрутить вниз.`}
                >
                  <svg className={styles.messagesJumpToLatestIcon} width="var(--flora-sPx-18)" height="var(--flora-sPx-18)" viewBox="0 0 24 24" fill="currentColor" aria-hidden>
                    <path d="M7.41 8.59L12 13.17l4.59-4.58L18 10l-6 6-6-6 1.41-1.41z" />
                  </svg>
                  <span className={styles.messagesJumpToLatestBadge}>
                    {peerBelowScrollCount > 99 ? "99+" : peerBelowScrollCount}
                  </span>
                </button>
              ) : null}
            </div>

            <div
              className={styles.messagesChatCompose}
            >
              <div ref={composeSurfaceRef} className={styles.messagesComposeStack}>
                {!voiceComposeActive && stickerPanelRendered ? (
                  <MessageStickerPanelAnchor>
                    <MessageStickerPanel
                      panelId="messages-sticker-panel"
                      active={stickerPanelOpen && !stickerPanelClosing}
                      closing={stickerPanelClosing}
                      layoutMotion={stickerPanelRendered && !stickerPanelClosing}
                      tab={stickerPanelTab}
                      tabTransition={stickerTabTransition}
                      tabAnimEpoch={stickerTabAnimEpoch}
                      onPickEmoji={insertComposeToken}
                      onSelectTab={selectStickerPanelTab}
                    />
                  </MessageStickerPanelAnchor>
                ) : null}
                <div
                  className={`${styles.messagesComposeField} ${
                    voiceComposeActive ? styles.messagesComposeFieldRecording : ""
                  }`}
                >
                  {!voiceComposeActive && (replyTo || composeHasStagedMedia) ? (
                    <div ref={composeAttachStripsRef} className={styles.messagesComposeAttachStrips}>
                      {replyTo ? (
                        <MessageComposeReplyBar reply={replyTo} onDismiss={() => setReplyTo(null)} />
                      ) : null}
                      {composeHasStagedMedia ? (
                        <div className={styles.messagesComposeStageWrap}>
                          <div
                            className={styles.messagesComposeStage}
                            role="group"
                            aria-label={stagedMediaSummary(composeStageCounts)}
                            aria-busy={compose.mediaPreparing}
                            data-staged-media=""
                            onKeyDown={(event) => {
                              if (event.key !== "Escape") return;
                              // Escape dismisses the stage; it must never send the message.
                              event.preventDefault();
                              event.stopPropagation();
                              clearStagedMedia();
                            }}
                          >
                            {compose.images.map((image, index) => (
                              <div
                                key={image.id}
                                className={styles.messagesComposeImageItem}
                                data-staged-kind="image"
                              >
                                {image.objectUrl ? (
                                  // eslint-disable-next-line @next/next/no-img-element
                                  <img
                                    className={styles.messagesComposeImageThumb}
                                    src={image.objectUrl}
                                    alt=""
                                    decoding="async"
                                  />
                                ) : (
                                  <span className={styles.messagesComposeImagePending} aria-hidden />
                                )}
                                {image.preparing ? (
                                  <span className={styles.messagesComposeVideoBadge}>Сжатие…</span>
                                ) : image.sizeBytes > 0 ? (
                                  <span className={styles.messagesComposeVideoBadge}>
                                    {formatMediaSize(image.sizeBytes)}
                                  </span>
                                ) : null}
                                <button
                                  type="button"
                                  data-staged-remove=""
                                  className={styles.messagesComposeImageRemove}
                                  aria-label={`Убрать фото ${index + 1}: ${stagedMediaMetaLabel("image", { sizeBytes: image.sizeBytes })}`}
                                  onClick={() => removeStagedItem("image", index)}
                                >
                                  ×
                                </button>
                              </div>
                            ))}
                            {compose.videos.map((video, index) => (
                              <div
                                key={video.id}
                                className={styles.messagesComposeImageItem}
                                data-staged-kind="video"
                              >
                                <video
                                  className={styles.messagesComposeVideoThumb}
                                  src={video.objectUrl}
                                  muted
                                  playsInline
                                  preload="metadata"
                                />
                                {video.preparing ? (
                                  <span className={styles.messagesComposeVideoBadge}>Сжатие…</span>
                                ) : (
                                  <span className={styles.messagesComposeVideoBadge}>
                                    {formatMediaDuration(video.durationMs)}
                                  </span>
                                )}
                                <button
                                  type="button"
                                  className={styles.messagesComposeVideoDownload}
                                  aria-label={`Скачать видео ${index + 1}`}
                                  onClick={() =>
                                    triggerVideoBlobDownload(
                                      video.objectUrl,
                                      video.contentType,
                                      "flora-video-draft",
                                    )
                                  }
                                >
                                  ↓
                                </button>
                                <button
                                  type="button"
                                  data-staged-remove=""
                                  className={styles.messagesComposeImageRemove}
                                  aria-label={`Убрать видео ${index + 1}: ${stagedMediaMetaLabel("video", { durationMs: video.durationMs, sizeBytes: video.sizeBytes })}`}
                                  onClick={() => removeStagedItem("video", index)}
                                >
                                  ×
                                </button>
                              </div>
                            ))}
                            {compose.voices.map((voice, index) => (
                              <div
                                key={voice.id}
                                className={`${styles.messagesComposeImageItem} ${styles.messagesComposeVoiceItem}`}
                                data-staged-kind="voice"
                              >
                                <span className={styles.messagesComposeVoiceGlyph} aria-hidden>
                                  <svg
                                    width="var(--flora-sPx-22)"
                                    height="var(--flora-sPx-22)"
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="1.6"
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                  >
                                    <rect x="9" y="3" width="6" height="11" rx="3" />
                                    <path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6" />
                                  </svg>
                                </span>
                                <span className={styles.messagesComposeVideoBadge}>
                                  {formatMediaDuration(voice.durationMs)}
                                </span>
                                <button
                                  type="button"
                                  data-staged-remove=""
                                  className={styles.messagesComposeImageRemove}
                                  aria-label={`Убрать голосовое ${index + 1}: ${stagedMediaMetaLabel("voice", { durationMs: voice.durationMs, sizeBytes: voice.sizeBytes })}`}
                                  onClick={() => removeStagedItem("voice", index)}
                                >
                                  ×
                                </button>
                              </div>
                            ))}
                          </div>
                          <div className={styles.messagesComposeStageBar}>
                            <span className={styles.messagesComposeStageSummary}>
                              {stagedMediaSummary(composeStageCounts)}
                            </span>
                            <button
                              type="button"
                              className={styles.messagesComposeStageClear}
                              aria-label="Убрать все вложения"
                              onClick={clearStagedMedia}
                            >
                              Очистить
                            </button>
                          </div>
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                  <div className={styles.messagesComposeFieldShell}>
                    <div className={styles.messagesComposeFieldBody}>
                  <div className={styles.messagesComposeRow}>
                {voiceComposeActive ? (
                  <button
                    type="button"
                    className={styles.messagesComposeTrash}
                    aria-label="Удалить голосовое"
                    disabled={sending || threadLoading}
                    onClick={discardVoiceRecording}
                  >
                    <svg width="var(--flora-sPx-22)" height="var(--flora-sPx-22)" viewBox="0 0 24 24" fill="none" aria-hidden>
                      <path d="M4 7h16" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
                      <path d="M10 11v6M14 11v6" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
                      <path
                        d="M6 7l1 14h10l1-14M9 7V4h6v3"
                        stroke="currentColor"
                        strokeWidth="1.7"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                  </button>
                ) : (
                  <MessageComposeAttachMenu
                    wrapClassName={styles.messagesComposeAttachWrap}
                    buttonClassName={styles.messagesComposePlus}
                    panelPlacement="above"
                    disabled={composeMediaDisabled}
                    closeNonce={composeAttachMenuCloseNonce}
                    onPick={handleAttachPick}
                    onPickVoice={startVoiceRecording}
                    onOpenChange={(open) => {
                      setComposeAttachMenuOpen(open);
                      if (open && stickerPanelRendered) requestCloseStickerPanel();
                    }}
                  />
                )}

                {voiceComposeActive ? (
                  <div className={styles.messagesVoiceInlineCard} role="status" aria-label="Запись голосового сообщения">
                    <span className={styles.messagesVoiceInlineDuration}>
                      {formatMediaDuration(voiceComposeDurationMs)}
                    </span>
                    <div className={styles.messagesVoiceInlineWave} aria-hidden>
                      {voiceComposeBars.map((level, index) => (
                        <span key={index} style={{ height: `calc(var(--flora-grid-step-fine) + ${level} * var(--flora-sPx-22))` }} />
                      ))}
                    </div>
                    {voiceRecorder.error ? <span className={styles.messagesVoiceInlineError}>{voiceRecorder.error}</span> : null}
                  </div>
                ) : (
                  <div className={styles.messagesComposeBlocks}>
                    <textarea
                      ref={composeInputRef}
                      className={styles.messagesComposeInput}
                      placeholder="Сообщение…"
                      rows={1}
                      value={compose.text}
                      disabled={sending || threadLoading}
                      onChange={(event) => compose.setText(event.target.value)}
                      onPaste={(event) => {
                        const pasted = extractPastedMessageImages(event.clipboardData);
                        if (pasted.length === 0) return;
                        event.preventDefault();
                        const result = compose.mergeImages(pasted);
                        const err = messageImageAttachError(result);
                        if (err) setThreadError(err);
                        else setThreadError(null);
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" && !event.shiftKey) {
                          event.preventDefault();
                          void handleSend();
                        }
                      }}
                    />
                  </div>
                )}

                {!voiceComposeActive ? (
                  <>
                    <button
                      type="button"
                      className={styles.messagesStickerButton}
                      aria-label="Стикеры и эмодзи"
                      aria-controls="messages-sticker-panel"
                      aria-expanded={stickerPanelOpen}
                      disabled={composeStickersDisabled}
                      onClick={toggleStickerPanel}
                    >
                      <svg width="var(--flora-sPx-22)" height="var(--flora-sPx-22)" viewBox="0 0 24 24" fill="none" aria-hidden>
                        <path
                          d="M12 20.2a8.2 8.2 0 1 0 0-16.4 8.2 8.2 0 0 0 0 16.4Z"
                          stroke="currentColor"
                          strokeWidth="1.55"
                        />
                        <path
                          d="M16.65 17.25c1.04-.24 1.98-.82 2.72-1.65-.42 2.02-1.85 3.46-3.92 3.9.63-.57 1.04-1.35 1.2-2.25Z"
                          stroke="currentColor"
                          strokeWidth="1.55"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                        <path d="M9.25 11.15h.01M15.1 11.15h.01" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" />
                        <path d="M9.4 14.6c1.28 1.1 3.62 1.1 4.9 0" stroke="currentColor" strokeWidth="1.45" strokeLinecap="round" />
                      </svg>
                    </button>
                  </>
                ) : null}

                <div className={styles.messagesComposeActions}>
                  {voiceComposeActive ? (
                    <>
                      {voiceRecorder.recording ? (
                        <button
                          type="button"
                          className={styles.messagesComposeStop}
                          aria-label="Остановить запись"
                          disabled={sending || threadLoading}
                          onClick={stopVoiceRecording}
                        >
                          <span aria-hidden />
                        </button>
                      ) : null}
                      <button
                        type="button"
                        className={styles.messagesComposeSend}
                        aria-label={voiceRecorder.recording ? "Остановить и отправить голосовое" : "Отправить голосовое"}
                        disabled={sending || threadLoading}
                        onClick={sendVoiceCompose}
                      >
                        <svg width="var(--flora-sPx-20)" height="var(--flora-sPx-20)" viewBox="0 0 24 24" fill="none" aria-hidden>
                          <path
                            d="M4 20 20 12 4 4l3 8-3 8Z"
                            stroke="currentColor"
                            strokeWidth="1.6"
                            strokeLinecap="round"
                            strokeLinejoin="round"
                          />
                          <path
                            d="M7 12h13"
                            stroke="currentColor"
                            strokeWidth="1.6"
                            strokeLinecap="round"
                          />
                        </svg>
                      </button>
                    </>
                  ) : !compose.canSend ? (
                    <button
                      type="button"
                      className={styles.messagesComposeMic}
                      aria-label="Голосовое сообщение"
                      onClick={startVoiceRecording}
                      disabled={composeMediaDisabled}
                    >
                      <MusicTrackKindIcon kind="mic" className={styles.messagesComposeMicIcon} />
                    </button>
                  ) : (
                    <button
                      type="button"
                      className={styles.messagesComposeSend}
                      aria-label="Отправить"
                      disabled={isStagedSendBlocked({
                        sending: sending || threadLoading,
                        recording: voiceRecorder.recording,
                        mediaPreparing: compose.mediaPreparing,
                      })}
                      onClick={() => void handleSend()}
                    >
                      <svg width="var(--flora-sPx-20)" height="var(--flora-sPx-20)" viewBox="0 0 24 24" fill="none" aria-hidden>
                        <path
                          d="M4 20 20 12 4 4l3 8-3 8Z"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                        <path
                          d="M7 12h13"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                        />
                      </svg>
                    </button>
                  )}
                </div>
                  </div>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
        {/* Мини-список справа от чата — временно скрыт.
            При включении: map(mergedListItems.slice(0, 16)):
            - kind "dm" → switchChat(conversation), online badge, preview decrypt
            - kind "groupChat" → openGroupChat(conversationUuid), group avatar, lastMessagePreview
            Active row: selectedTarget match on kind + id.
        <aside
              className={`${styles.messagesChatRail} ${chatOpenAnimClassName}`}
              aria-label="Другие диалоги"
            >
              ...
            </aside>
        */}
          </div>
        ) : null}
      </section>
      <MessagesDeleteConversationModal
        open={pendingDeleteConversation != null}
        closing={deleteConversationModalClosing}
        busy={deleteConversationBusy}
        error={deleteConversationError}
        peerDisplayName={pendingDeleteConversation?.displayName ?? ""}
        targetKind={pendingDeleteConversation?.kind === "group" ? "group" : "dm"}
        onClose={closeDeleteConversationModal}
        onConfirm={confirmDeleteConversation}
      />
      <MessagesSafetyNumberModal
        open={pendingSafetyNumber != null}
        closing={safetyNumberClosing}
        peerDisplayName={pendingSafetyNumber?.displayName ?? ""}
        viewerUserUuid={me?.userUuid?.trim() ?? ""}
        peerUserUuid={pendingSafetyNumber?.peerUuid ?? ""}
        keysReady={localE2eReady}
        peerIdentityPublicKeyBase64Url={peerIdentityPublicKeyB64}
        peerV2Identity={peerV2Identity}
        loadViewerV2Identity={loadViewerV2Identity}
        onClose={closeSafetyNumberModal}
      />

      <CreateChatFolderDialog
        open={createFolderOpen}
        conversations={conversations}
        onClose={() => setCreateFolderOpen(false)}
        onCreate={(result) => {
          void (async () => {
            const created = await createChatListFolder({
              label: result.name,
              icon: result.icon,
              memberPeerUuids: result.memberUserUuids,
            });
            if (created) {
              setListFolder(created.id);
              return;
            }
            window.alert(
              "Не удалось создать папку. Возможно, заняты все слоты иконок — удалите папку или очистите архив.",
            );
          })();
        }}
      />

      <CreateGroupDialog
        open={createGroupOpen}
        conversations={conversations}
        onClose={() => setCreateGroupOpen(false)}
        onCreate={async (result) => {
          if (!groupChatMe) {
            window.alert("Войдите в аккаунт, чтобы создать группу.");
            return false;
          }
          try {
            const { ok, missing } = await filterMembersWithE2eKeys(result.memberUserUuids);
            if (missing.length > 0) {
              window.alert(
                "У некоторых участников нет ключа шифрования. Пусть они один раз войдут в аккаунт.",
              );
              return false;
            }
            if (ok.length === 0) {
              window.alert("Выберите хотя бы одного участника с ключом шифрования.");
              return false;
            }
            const created = await apiCreateGroup({
              title: result.title,
              memberUserUuids: ok,
            });
            await refreshGroups();
            openGroupChat(created.conversationUuid);
            return true;
          } catch (e) {
            window.alert(
              e instanceof ApiRequestError
                ? e.message
                : "Не удалось создать группу. Проверьте участников и ключи.",
            );
            return false;
          }
        }}
      />

      {selectedGroupChat ? (
        <GroupMembersPanel
          open={groupMembersOpen}
          title={selectedGroupChat.title}
          members={selectedGroupChat.members}
          meUserUuid={me?.userUuid ?? ""}
          isCreator={
            (me?.userUuid?.trim().toLowerCase() ?? "") !== "" &&
            selectedGroupChat.createdByUserUuid.trim().toLowerCase() ===
              (me?.userUuid?.trim().toLowerCase() ?? "")
          }
          addCandidates={conversations}
          busy={groupMembersBusy}
          error={groupMembersError}
          onClose={() => {
            if (groupMembersBusy) return;
            setGroupMembersError(null);
            setGroupMembersOpen(false);
          }}
          onSaveTitle={handleGroupSaveTitle}
          onRemoveMember={handleGroupRemoveMember}
          onAddMember={handleGroupAddMember}
        />
      ) : null}
    </>
  );
}

function MessagesPageContent() {
  const { isClient, hasToken } = useProtectedPage();
  if (!isClient || !hasToken) {
    return <div className={styles.page} />;
  }
  return <MessagesChatInner />;
}

export default function MessagesPage() {
  return (
    <Suspense fallback={<div className={styles.page} />}>
      <MessagesPageContent />
    </Suspense>
  );
}
