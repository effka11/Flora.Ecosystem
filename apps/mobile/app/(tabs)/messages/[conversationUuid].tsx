import { useFloraTheme } from "@/lib/flora_theme_provider";
import { ENERGETIC_OPEN_MS } from "@/lib/energetic_settle";
import { liveGridStyles } from "@/lib/live_grid_styles";
import {
  apiGetConversations,
  apiMarkConversationRead,
  apiDeleteConversation,
  apiDeleteMessage,
  apiGetPushPreviewTargets,
  submitFrankingMessageReport,
} from "@flora/client-core/api";
import {
  apiGetUserE2ePublicKey,
  buildBlocksMessageWire,
  buildNotificationPreviewBundle,
  messageBlocksToPreview,
  sendTextMessage,
  type FscpImageBlock,
  type FscpMessageBlock,
  type FscpVoiceBlock,
  type NotificationPreviewKind,
} from "@flora/client-core/fscp";
import type {
  FrankingReportCategory,
  MsgConversationDto,
  MsgMessageDto,
} from "@flora/client-core/contracts";
import {
  apiPostTyping,
  apiPresenceHeartbeat,
  createTypingEmitter,
  type TypingEmitter,
} from "@flora/client-core/presence";
import { FlashList } from "@shopify/flash-list";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { router, useFocusEffect, useLocalSearchParams, useNavigation } from "expo-router";
import {
  forwardRef,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  ActivityIndicator,
  AppState,
  BackHandler,
  LayoutChangeEvent,
  NativeScrollEvent,
  NativeSyntheticEvent,
  Platform,
  Pressable,
  StyleSheet,
  Text,
  useWindowDimensions,
  View,
  Alert,
  type ScrollViewProps,
  type StyleProp,
  type ViewStyle,
} from "react-native";
import { Pressable as GesturePressable } from "react-native-gesture-handler";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { KeyboardGestureArea, KeyboardEvents } from "react-native-keyboard-controller";
import Reanimated, {
  measure,
  runOnJS,
  runOnUI,
  useAnimatedReaction,
  useAnimatedRef,
  useAnimatedStyle,
  useFrameCallback,
  useSharedValue,
} from "react-native-reanimated";
import {
  estimateBlocksInsertLiftPx,
  estimateRowInsertLiftPx,
  playChatListInsertLift,
} from "@/lib/chat_list_insert_lift";
import { maxTextBubbleInnerWidth } from "@/lib/message_bubble_layout";
import { sliceThreadListToViewport } from "@/lib/thread_list_window";
import {
  buildThreadListItems,
  reuseThreadListItems,
  shouldHoldTrailingPeerAvatar,
  forEachThreadListMessage,
  trailingPeerRunMessages,
  type ThreadListItem,
} from "@/lib/thread_message_groups";
import {
  ChatComposeField,
  type ChatComposeFieldHandle,
} from "@/components/messages/chat_compose_field";
import { ChatComposeReplyBar } from "@/components/messages/chat_compose_reply_bar";
import { ChatMessageBubble, type ThreadBubbleItem } from "@/components/messages/chat_message_bubble";
import { ChatPeerMessageRow } from "@/components/messages/chat_peer_message_row";
import { ChatMessageEmojiPanel } from "@/components/messages/chat_message_emoji_panel";
import { ChatGroupThreadHeader } from "@/components/messages/chat_group_thread_header";
import { ChatMoreMenu } from "@/components/messages/chat_more_menu";
import { ChatReportMessageModal } from "@/components/messages/chat_report_message_modal";
import { GroupMembersSheet } from "@/components/messages/group_members_sheet";
import { V2IdentityWarningBanner } from "@/components/messages/v2_identity_warning_banner";
import { V2SafetyNumberModal } from "@/components/messages/v2_safety_number_modal";
import {
  MessageBubbleMoreMenu,
  useOpenMessageMenuUuid,
  type BubbleAnchorRect,
} from "@/components/messages/message_bubble_more_menu";
import {
  estimateMenuPanelHeight,
  lockMenuFit,
  MENU_ROW_HEIGHT_PX,
  shouldCloseMessageMenuOnListMotion,
} from "@/lib/message_bubble_more_menu_layout";
import { canReportMessage, frankingReportUserError } from "@/lib/message_report";
import { ChatThreadHeader, type ChatPeerInfo } from "@/components/messages/chat_thread_header";
import { floraColors, floraMessages, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";
import { useChatListOverlayStore } from "@/lib/chat_list_overlay_store";
import {
  canArchiveChatListPeer,
  countArchivedForFolderIcon,
  dmConversationUuidsOfArchivedPeers,
  isConversationArchived,
} from "@flora/client-core/messaging";
import {
  clearTemporaryMute,
  setTemporaryMute,
  useTemporaryMuteUntilByPeer,
} from "@/lib/conversation_temporary_mute";
import {
  type ChatPushParkParams,
  chatPushProgress,
  abortChatPushBeforeShell,
  didAlreadyRunChatPushEnter,
  getChatPushDriven,
  getChatPushEnterGeneration,
  getChatPushHolding,
  getChatPushOffEdge,
  getChatPushOverlay,
  getChatPushSliding,
  isChatPushEnterArmed,
  isChatPushExiting,
  isChatPushHoldingSlide,
  isChatPushOverlayOwner,
  isChatPushSlideHeld,
  notifyChatPushListMounted,
  notifyChatPushWindowClosed,
  notifyChatWarmMeasureYielded,
  notifyChatWarmWindowClosed,
  completeChatPushExitVisual,
  disarmChatPushExitPop,
  getChatPushParkPhase,
  getChatPushShellInStack,
  isChatPushExitPopArmed,
  isChatPushThreadRouteMounted,
  registerChatPushDriven,
  unregisterChatPushDriven,
  repairChatPushSurface,
  runChatPushEnter,
  runChatPushExit,
  subscribeChatPush,
  clearChatWarmGateOwner,
  setChatPushShellInStack,
  setChatPushThreadRouteMounted,
  setChatWarmScreenFocused,
  setChatWarmScrollBusy,
} from "@/lib/chat_push_transition";
import { setActiveMessageThread } from "@/lib/active_message_thread";
import {
  abandonChatPickActivity,
  beginChatPickActivity,
  CHAT_PICK_ACTIVITY_STUCK_MS,
  endChatPickActivity,
  isChatPickActivityActive,
  runAfterChatPickActivity,
} from "@/lib/chat_pick_activity";
import { buildChatSurfaceRecord } from "@/lib/chat_surface_record_core";
import { forgetChatSurface, syncChatSurface } from "@/lib/chat_surface_record";
import { clearChatPickPending, markChatPickPending } from "@/lib/chat_pick_pending";
import {
  CHAT_PUSH_OFF_EDGE,
  CHAT_WARM_THREAD_SETTLE_MS,
  chatBenchPromoteKeepsReveal,
  chatListShouldMountSettled,
  chatPushShellShouldPop,
  chatBenchSlotTranslateX,
  chatListHiddenUntilReveal,
  chatPushRepeatBackKeepsIntercept,
  chatThreadListRevealInput,
  nextChatListMounted,
  shouldResetChatListMount,
  shouldRevealMeasuredWindow,
  shouldRunChatPushEnter,
  warmLayoutEffectMayReveal,
  warmLayoutRevealAction,
} from "@/lib/chat_list_enter_mount";
import {
  CHAT_LIST_MOUNT_WATCHDOG_MS,
  CHAT_SURFACE_REPAIR_WATCHDOG_MS,
  shouldForceChatListMount,
  shouldForceChatSurfaceOpen,
} from "@/lib/chat_thread_visibility";
import { createScrollBusyTracker } from "@/lib/chat_warm_assembly_gate";
import {
  diagnoseChatWarmOpen,
  formatChatWarmOpenDiagnosis,
} from "@/lib/chat_warm_reveal";
import { readChatPrefetchGates } from "@/lib/chat_prefetch_policy";
import { shouldRefetchThreadAfterReveal } from "@/lib/thread_reveal_refresh";
import {
  markChatOpenStage,
  noteChatBenchWindowClosed,
  noteChatOpenCellRender,
  noteChatOpenLayoutWarm,
  noteChatOpenScreenRender,
  noteChatOpenWarmCheck,
} from "@/lib/chat_open_trace";
import {
  finishParkedAvatarWarm,
  parkedChatAvatarsReadyNow,
  prefetchMeasuringChatAvatars,
  warmParkedChatAvatars,
} from "@/lib/chat_open_avatar_warm";
import { collectChatOpenAvatarUuids } from "@/lib/chat_open_avatars";
import { warmThreadTextLayoutFromRows } from "@/lib/chat_open_layout_warm";
import { findGroupMember } from "@/lib/group_chat_map";
import {
  fetchThreadFirstPage,
  threadFirstPageQueryKey,
  THREAD_FIRST_PAGE_STALE_MS,
} from "@/lib/thread_first_page";
import { getCachedBodyMeasure } from "@/lib/message_text_measure_cache";
import { warmMeasureRowInnerWidthPx } from "@/lib/message_text_measure_warm";
import { dismissMessagePushNotifications } from "@/lib/push_notifications";
import { subscribeMessageRealtime } from "@/lib/realtime_sync";
import { requestTabBadgesRefresh } from "@/lib/use_tab_badges";
import { chatListAnchorOffset, useChatComposeDock } from "@/lib/use_chat_compose_dock";
import {
  ChatScrollView,
} from "@/lib/chat_scroll_view";
import {
  CHAT_AT_BOTTOM_THRESHOLD_PX,
  COMPOSE_BASELINE_FALLBACK_PX,
  emojiPanelChromePadding,
  keyboardStickyOffsets,
  resolveMessagesDockBottomInset,
} from "@/lib/messages_dock_insets";
import { ChatMessageBirthHost } from "@/components/messages/chat_message_birth_host";
import { floraNewUuid } from "@/lib/flora_uuid";
import {
  markBirthPending,
  rememberClientMessageKey,
  resetBirthTracking,
  seedHydratedKeys,
} from "@/lib/message_birth_registry";
import {
  seedMessageImageUri,
  uploadPreparedMessageImage,
} from "@/lib/message_image_assets";
import { copyTextToClipboard } from "@/lib/copy_to_clipboard";
import {
  applyMessagesPageToCaches,
  insertOptimisticOutgoingThreadMessage,
  markOutgoingMessagesReadInCache,
  removeOptimisticOutgoingThreadMessage,
  replaceOptimisticOutgoingThreadMessage,
} from "@/lib/message_thread_outgoing";
import { subscribeRead } from "@/lib/read_events";
import { replyDraftFromMessage, canReplyToMessage, type MessageReplyDraft } from "@/lib/message_reply";
import { uploadPreparedMessageVoice } from "@/lib/message_voice_assets";
import {
  clearPendingVoiceUri,
  registerPendingVoiceUri,
} from "@/lib/pending_voice_outgoing";
import { useMessageComposeImages } from "@/lib/use_message_compose_images";
import { useMessageComposeVoice } from "@/lib/use_message_compose_voice";
import { useVoiceRecorder } from "@/lib/use_voice_recorder";
import { useGroupChatThread } from "@/lib/use_group_chat_thread";
import { getV2ActiveDevices } from "@/lib/fscp/v2_approve_api";
import { createV2ChatSafetyController, selectPeerSafetyWire } from "@/lib/fscp/v2_chat_safety";
import {
  filterV2IdentityWarnings,
  isV2IdentityWarningForPeer,
  mergeV2IdentityWarning,
} from "@/lib/fscp/v2_chat_warnings";
import { createV2DmSend } from "@/lib/fscp/v2_dm_send";
import { retryV2DeviceProvisioning } from "@/lib/fscp/v2_device_provisioning";
import { v2ProvisioningOwnsEncryption, v2ThreadBlockedText } from "@/lib/fscp/v2_provisioning_status";
import {
  drainV2IdentityWarnings,
  recordV2IdentityWarning,
  subscribeV2IdentityWarnings,
  type V2IdentityWarning,
} from "@/lib/fscp/v2_identity_warnings";
import { createV2OwnReceive } from "@/lib/fscp/v2_own_receive";
import { isThreadLocked, resolveActiveDeviceUuid } from "@/lib/fscp/v2_runtime";
import { floraV2Runtime } from "@/lib/fscp/v2_runtime_expo";
import { createV2SafetyService } from "@/lib/fscp/v2_safety_service";
import { createV2SafetyStateStorage } from "@/lib/fscp/v2_safety_state_storage";
import type { V2SafetyViewState } from "@/lib/fscp/v2_safety_ui";
import { createV2TextSendMessage } from "@/lib/fscp/v2_send_message";
import {
  captureV2HistoryBackupPlaintext,
  lookupV2HistoryBackupPlaintext,
} from "@/lib/fscp/v2_history_backup";
import { createV2SenderFactsResolver } from "@/lib/fscp/v2_sender_facts";
import { createV2ThreadReceive } from "@/lib/fscp/v2_thread_receive";
import { createV2ThreadProvisioningRetry } from "@/lib/fscp/v2_thread_provisioning_core";
import { THREAD_REVEAL_WINDOW, messageDecryptCacheKey, useThreadMessageDecrypt } from "@/lib/use_thread_message_decrypt";
import {
  messageThreadCache,
  messageThreadDecryptCache,
  retainMessageDecryptThreads,
} from "@/stores/message_thread_cache";
import { useFscpStore } from "@/stores/fscp_store";
import { FscpUnlockSheet } from "@/components/fscp/fscp_unlock_sheet";
import { useSessionStore } from "@/stores/session_store";
import { useV2ProvisioningStore } from "@/stores/v2_provisioning_store";
import { FRC_I_MIME } from "@flora/client-core/frc_i";

/**
 * Shared thread/foreground retry gate: one provisioning attempt per owner+conversation cooldown,
 * re-reading the active device uuid after the attempt settles. Module-level so remounts share the
 * cooldown and the in-flight attempt itself is deduped by the provisioning runner.
 */
const v2ThreadProvisioningRetry = createV2ThreadProvisioningRetry({
  isAvailable: () => floraV2Runtime.available(),
  provision: (ownerUserUuid) => retryV2DeviceProvisioning(ownerUserUuid),
  resolveActiveDeviceUuid: (ownerUserUuid) =>
    resolveActiveDeviceUuid({
      ownerUserUuid,
      host: () => floraV2Runtime.host(),
    }),
});

function previewKind(blocks: FscpMessageBlock[]): NotificationPreviewKind {
  const kinds = new Set(
    blocks.map((block) => (block.kind === "image" ? "photo" : block.kind)),
  );
  if (kinds.size !== 1) return "mixed";
  const only = [...kinds][0];
  return only === "text" || only === "photo" || only === "voice" || only === "video"
    ? only
    : "mixed";
}

async function buildEncryptedPushPreviews(params: {
  wire: string;
  recipientUserUuid: string;
  senderSigningPrivateKey: Uint8Array;
  blocks: FscpMessageBlock[];
}) {
  const targets = await apiGetPushPreviewTargets(params.recipientUserUuid).catch(() => []);
  if (targets.length === 0) return [];
  return buildNotificationPreviewBundle({
    messageWire: params.wire,
    recipientUserUuid: params.recipientUserUuid,
    senderSigningPrivateKey: params.senderSigningPrivateKey,
    preview: messageBlocksToPreview(params.blocks),
    kind: previewKind(params.blocks),
    targets,
  }).catch(() => []);
}

const EMPTY_MESSAGES: MsgMessageDto[] = [];

/** Сколько ждать расшифровки, прежде чем показать ленту как есть. */
const LIST_REVEAL_DEADLINE_MS = 1200;
/**
 * Пауза перед снятием «пустой» оболочки маршрута: чат уже за краем, а
 * прозрачный modal всё ещё в стеке (иначе он держит список и ест тапы).
 */
const STALE_SHELL_POP_MS = 500;

/** Пауза между первым видимым кадром ленты и тихим сетевым догрузом. */
const POST_REVEAL_REFRESH_DELAY_MS = 250;

/** Запас к вьюпорту у окна первого коммита (оценки высот строк неточны). */
const LIST_WINDOW_BUFFER_PX = () => 52 * floraSpacing.gridFine;
/** Доклейка хвоста истории за окном — после первого видимого кадра. */
const LIST_WINDOW_EXPAND_DELAY_MS = 150;
/**
 * Отпуск фоновых волн расшифровки. Раньше они отпускались ровно в кадр
 * показа — тяжёлый JS-коммит волны (монтаж десятков строк) совпадал с
 * моментом, когда пользователь начинает скроллить: лента появлялась и тут же
 * «замирала». Волны идут после доклейки окна.
 */
const WAVES_RELEASE_DELAY_MS = 400;

/**
 * Весь вьюпорт — одним коммитом FlashList. Дефолт v2 — прогрессивные волны по
 * 2 ячейки (6–8 коммитов на экран чата), из-за которых пузыри монтируются
 * пачками. Лента до onLoad скрыта, поэтому один тяжёлый коммит строго лучше
 * восьми лёгких: меньше суммарной работы и onLoad наступает раньше.
 */
const LIST_INITIAL_DRAW = { initialDrawBatchSize: 32 };

const PLACEHOLDER_AES = {
  algorithm: "aes-gcm" as const,
  keyBase64Url: "AAAAAAAAAAAAAAAAAAAAAA",
  nonceBase64Url: "AAAAAAAAAAAA",
};

function provisionalImageBlock(assetUuid: string, contentType: string): FscpImageBlock {
  return {
    kind: "image",
    assetUuid,
    contentType: contentType || FRC_I_MIME,
    encryption: PLACEHOLDER_AES,
  };
}

function provisionalVoiceBlock(params: {
  assetUuid: string;
  durationMs: number;
  waveform: number[];
  contentType: string;
}): FscpVoiceBlock {
  return {
    kind: "voice",
    assetUuid: params.assetUuid,
    durationMs: params.durationMs,
    waveform: params.waveform,
    contentType: params.contentType,
    encryption: PLACEHOLDER_AES,
  };
}

function routeParam(value: string | string[] | undefined): string {
  if (Array.isArray(value)) return value[0] ?? "";
  return value ?? "";
}

function parseBoolParam(value: string | string[] | undefined): boolean {
  const raw = routeParam(value);
  return raw === "1" || raw === "true";
}

/**
 * Coarse recycle pools: own/peer × voice/photo/text. Хвост run'а (строка с
 * аватаром) — тот же пул, что и остальные peer-строки: аватар — условный
 * ребёнок слота, а отдельный тип заставлял бы FlashList ремоунтить строку,
 * когда isGroupTail мигрирует при доклейке сообщений в run.
 */
const messageItemType = (item: ThreadListItem): string => {
  const message = item.message;
  const content = message.voiceBlock
    ? "voice"
    : message.imageBlocks.length > 0
      ? "photo"
      : "text";
  return item.kind === "own" ? content : `peer-${content}`;
};

function listItemKey(item: ThreadListItem): string {
  return item.message.clientMessageKey ?? item.message.messageUuid;
}

/**
 * Ширина текста строки окна показа — включая подписи медиа: у фото/голосового
 * своя колонка текста. Ровно та геометрия, которой греет offscreen-хост.
 */
function threadRowMeasureWidthPx(row: ThreadBubbleItem): number {
  return warmMeasureRowInnerWidthPx({
    isFromMe: row.isFromMe,
    media: row.voiceBlock ? "voice" : row.imageBlocks.length > 0 ? "photo" : undefined,
  });
}

/**
 * Сколько текстовых строк окна показа (включая подписи медиа) уже имеют
 * прогретый замер раскладки. Всё окно с кэш-хитом = первый кадр ленты
 * финальный: коррекций высот не будет, и гейт тишины сужается до кадра.
 */
function reportChatOpenLayoutWarm(rows: readonly ThreadBubbleItem[]): {
  hits: number;
  total: number;
} {
  let hits = 0;
  let total = 0;
  for (const row of rows.slice(-THREAD_REVEAL_WINDOW)) {
    if (!row.text?.trim()) continue;
    total += 1;
    if (getCachedBodyMeasure(row.text, threadRowMeasureWidthPx(row)) != null) hits += 1;
  }
  if (__DEV__) noteChatOpenLayoutWarm(hits, total);
  return { hits, total };
}

/** Тихая (без дев-счётчиков) проверка: все тексты окна показа с замером. */
function threadWindowTextMeasuresWarm(rows: readonly ThreadBubbleItem[]): boolean {
  for (const row of rows.slice(-THREAD_REVEAL_WINDOW)) {
    if (!row.text?.trim()) continue;
    if (getCachedBodyMeasure(row.text, threadRowMeasureWidthPx(row)) == null) {
      return false;
    }
  }
  return true;
}

/** Опрос готовности замеров окна (кэш наполняют хост и сами ячейки). */
const TEXT_LAYOUT_POLL_MS = 32;
/** Потолок ожидания замеров перед показом — страховка от зависшего хоста. */
const TEXT_LAYOUT_READY_CAP_MS = 400;

function threadListItemHasMessage(item: ThreadListItem, messageUuid: string): boolean {
  return item.message.messageUuid === messageUuid;
}

function subscribeChatWarmIdle(): () => void {
  return () => {};
}

function chatPushHoldingOff(): boolean {
  return false;
}

function chatPushSlidingOff(): boolean {
  return false;
}

function chatPushOffEdgeOff(): boolean {
  return false;
}

function chatPushGenerationIdle(): number {
  return 0;
}

export function ThreadScreen({
  overlayParams,
  bench = false,
  benchAttempt = 0,
  measureFrame = false,
  threadSurfaced = false,
}: {
  overlayParams?: ChatPushParkParams;
  /** Окно собирается на скамье и не владеет слайдом, пока его не повысили. */
  bench?: boolean;
  /**
   * Повтор замера yielded-окна (очередь вернула слот). Тот же инстанс:
   * сбрасывает ожидание кругов и перепроверяет высоты, дедлайн заводится заново.
   */
  benchAttempt?: number;
  /**
   * Единственный слот в кадре замера: без translateX, список его закрывает.
   * Закрытый слот и активный до runEnter остаются на `translateX: screenWidth`.
   */
  measureFrame?: boolean;
  /**
   * Маршрут этого чата уже в стеке и не на выходе: экран — текущая сцена.
   * Слайд по progress больше не применяется — сброшенный извне progress не
   * должен увести видимый чат за край (пузыри и поле «пропадают»).
   */
  threadSurfaced?: boolean;
} = {}) {
  useFloraTheme();
  const insets = useSafeAreaInsets();
  const { width: screenWidth, height: windowHeight } = useWindowDimensions();
  /** Исходящий текст — без peer inset (как ChatMessageBubble isFromMe). */
  const outgoingLiftCtx = useMemo(
    () => ({
      maxInnerWidthPx: maxTextBubbleInnerWidth({
        screenWidth,
        isFromMe: true,
        showPeerAvatar: false,
        isPeerIndented: false,
      }),
    }),
    [screenWidth],
  );
  /**
   * Peer inset: `showPeerAvatar || isPeerIndented` дают одну ширину
   * (`messageBubbleLayout.peerInset`) — и хвост с аватаром, и inPeerGroup.
   */
  const peerLiftCtx = useMemo(
    () => ({
      maxInnerWidthPx: maxTextBubbleInnerWidth({
        screenWidth,
        isFromMe: false,
        showPeerAvatar: false,
        isPeerIndented: true,
      }),
    }),
    [screenWidth],
  );
  const navigation = useNavigation();
  /**
   * Нижний системный инсет — константа устройства на сессию. Во время IME /
   * edge-to-edge safe-area может кратко отдать 0; скачок инсета меняет
   * translate дока посреди анимации — поле «проваливается». Держим последнее
   * ненулевое значение.
   */
  const navBottomInsetRef = useRef(0);
  if (insets.bottom > 0) navBottomInsetRef.current = insets.bottom;
  const systemNavBottomInset = resolveMessagesDockBottomInset({
    ...insets,
    bottom: insets.bottom > 0 ? insets.bottom : navBottomInsetRef.current,
  });

  const {
    dockStickyStyle,
    emojiPanelLayerStyle,
    jumpBtnBottomStyle,
    listGapPx,
    listInsetZeroSv,
    freezeListSv,
    listAnimatedRef,
    listScrollOffsetSv,
    pinListToBottom,
    setListPinned,
    listLiftStyle,
    listPlaceholderStyle,
    listEnterCoverStyle,
    hideListUntilReady,
    allowListReveal,
    setListRevealQuietFrames,
    setListTextLayoutReady,
    revealListNow,
    onListLoad,
    onListContentSizeChange,
    listRevealed,
    enterCoverVisible,
    recoverSurface,
    finishEnterTransition,
    composeBaselinePx,
    emojiPanelHeightPx,
    emojiPanelReady,
    onComposeShellLayout,
    composeGrowthHoldSv,
    onDockColumnIdleLayout,
    setDeleteBarHeightPx,
    emojiPanelMounted,
    emojiAccessoryActive,
    keyboardOpen,
    composeDockActive,
    closeEmoji,
    toggleEmoji,
    dismissKeyboard,
    settleKeyboardIdle,
    resetDock,
    // Темп проявления ленты зависит от того, едет ли ещё сцена: под слайдом
    // движение маскирует появление контента, и фейд короче (см. док).
  } = useChatComposeDock({
    systemNavBottomInsetPx: systemNavBottomInset,
    enterMotionSv: chatPushProgress,
  });

  /** Зона интерактивного свайпа над клавиатурой = высота закрытого дока. */
  const kgaOffsetPx = composeBaselinePx || COMPOSE_BASELINE_FALLBACK_PX();
  /**
   * FlashList строит тип анимированного компонента из `renderScrollComponent`
   * и мемоизирует его по идентичности колбэка, поэтому новая идентичность
   * перемонтирует весь скролл: теряется позиция и все смонтированные ячейки.
   * `kgaOffsetPx` меняется, как только док измерит baseline, — читаем его
   * через ref, чтобы не захватывать в замыкание.
   */
  const kgaOffsetRef = useRef(kgaOffsetPx);
  kgaOffsetRef.current = kgaOffsetPx;

  const composeRef = useRef<ChatComposeFieldHandle>(null);
  /** Повторный тап по «+» не должен открыть второй пикер поверх первого. */
  const pickerBusyRef = useRef(false);
  /** Поколение пикера: поздний результат прошлого не трогает состояние нового. */
  const pickGenerationRef = useRef(0);
  /** Страховка потерянного activity-result: «+» не остаётся мёртвым навсегда. */
  const pickStuckTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Видимость ленты на момент запуска пикера — что восстанавливать на возврате. */
  const listRevealedAtPickRef = useRef(false);
  const moreBtnRef = useRef<View>(null);
  const dockFooterRef = useAnimatedRef<Reanimated.View>();
  const chatHeaderWrapRef = useRef<View>(null);
  const atBottomRef = useRef(true);
  const [menuTarget, setMenuTarget] = useState<{
    message: ThreadBubbleItem;
    anchor: BubbleAnchorRect;
    placement: "above" | "below";
    shiftY: number;
    panelHeight: number;
    feedTopY: number | null;
  } | null>(null);
  const [feedTopY, setFeedTopY] = useState<number | null>(null);
  const [feedBottomY, setFeedBottomY] = useState<number | null>(null);
  const [replyTo, setReplyTo] = useState<MessageReplyDraft | null>(null);
  const [pendingReportMessage, setPendingReportMessage] = useState<ThreadBubbleItem | null>(null);
  const [reportBusy, setReportBusy] = useState(false);
  const [reportError, setReportError] = useState<string | null>(null);

  const closeMessageMenu = useCallback(() => {
    setMenuTarget(null);
  }, []);
  const closeMessageMenuRef = useRef(closeMessageMenu);
  closeMessageMenuRef.current = closeMessageMenu;

  const applyFeedBounds = useCallback((topY: number, bottomY: number) => {
    setFeedTopY(topY);
    setFeedBottomY(bottomY);
  }, []);

  const syncFeedBoundsY = useCallback(() => {
    chatHeaderWrapRef.current?.measureInWindow((_headerX, headerY, _headerW, headerH) => {
      const dividerY = headerY + headerH;
      runOnUI(() => {
        const dock = measure(dockFooterRef);
        if (dock == null) return;
        runOnJS(applyFeedBounds)(dividerY, dock.pageY);
      })();
    });
  }, [applyFeedBounds, dockFooterRef]);

  useEffect(() => {
    syncFeedBoundsY();
    const frame = requestAnimationFrame(syncFeedBoundsY);
    const willHide = KeyboardEvents.addListener("keyboardWillHide", syncFeedBoundsY);
    const didHide = KeyboardEvents.addListener("keyboardDidHide", syncFeedBoundsY);
    const willShow = KeyboardEvents.addListener("keyboardWillShow", syncFeedBoundsY);
    const didShow = KeyboardEvents.addListener("keyboardDidShow", syncFeedBoundsY);
    return () => {
      cancelAnimationFrame(frame);
      willHide.remove();
      didHide.remove();
      willShow.remove();
      didShow.remove();
    };
  }, [syncFeedBoundsY]);

  const clearReplyDraft = useCallback(() => {
    setReplyTo(null);
    setDeleteBarHeightPx(0);
  }, [setDeleteBarHeightPx]);
  /** Пока идёт отправка — черновик виден, но не редактируется. */
  const ignoreRemoveWhileSending = useCallback(() => {}, []);

  const routeParams = useLocalSearchParams<{
    conversationUuid: string;
    kind?: string;
    title?: string;
    otherUserUuid?: string;
    otherDisplayName?: string;
    otherUsername?: string;
    otherAvatarUuid?: string;
    otherAccountBlocked?: string;
    otherUserIsOnline?: string;
    otherUserLastSeenAt?: string;
  }>();
  const params = overlayParams ?? routeParams;
  const overlayHost = overlayParams != null;
  const benchRef = useRef(bench);
  benchRef.current = bench;
  const measureFrameRef = useRef(measureFrame);
  measureFrameRef.current = measureFrame;
  // Чужие окна не подписываются на слайд: иначе каждый кадр входа перерисовывает всю скамью.
  const chatPushHolding = useSyncExternalStore(
    bench ? subscribeChatWarmIdle : subscribeChatPush,
    bench ? chatPushHoldingOff : getChatPushHolding,
  );
  const chatPushSliding = useSyncExternalStore(
    bench ? subscribeChatWarmIdle : subscribeChatPush,
    bench ? chatPushSlidingOff : getChatPushSliding,
  );
  const chatPushEnterGeneration = useSyncExternalStore(
    bench ? subscribeChatWarmIdle : subscribeChatPush,
    bench ? chatPushGenerationIdle : getChatPushEnterGeneration,
  );
  /**
   * Снимок off-edge: под живым маршрутом треда progress обязан быть 1.
   * Сброс приходит только извне (фокус списка после activity); ловим его
   * здесь и возвращаем кадр в согласованное состояние.
   */
  const chatPushOffEdge = useSyncExternalStore(
    bench ? subscribeChatWarmIdle : subscribeChatPush,
    bench ? chatPushOffEdgeOff : getChatPushOffEdge,
  );
  const preparingWindow = bench || chatPushHolding;

  const conversationUuid = routeParam(params.conversationUuid);
  const isGroupChat = routeParam(params.kind) === "groupChat";
  const groupTitleHint = routeParam(params.title);
  const paramOtherUserUuid = routeParam(params.otherUserUuid);
  // Дев-трасса: сколько раз экран перерендерился от тапа до показа.
  if (__DEV__) noteChatOpenScreenRender(conversationUuid);

  const scrollTrackingReadyRef = useRef(false);
  const seenMessageIdsRef = useRef<Set<string>>(new Set());
  /**
   * Новейший createdAt на момент посева: всё, что не новее его, — история
   * (дорасшифровка фоном, дозагрузка страницы), а не живое сообщение.
   * Без этой отсечки фоновые волны расшифровки длинных чатов считались
   * «входящими»: insertLift + pin на каждую волну — лента дёргалась и мигала.
   */
  const seedNewestCreatedAtRef = useRef("");
  /** Компенсация скачка layout → анимация подъёма ленты+пузыря одним transform. */
  const insertLiftSv = useSharedValue(0);
  /** Контр к insertLift для аватара хвоста peer-группы (паритет Web holdViewport). */
  const peerAvatarHoldSv = useSharedValue(0);
  const listInsertLiftStyle = useAnimatedStyle(() => ({
    transform: [{ translateY: insertLiftSv.value }],
  }));
  const peerAvatarHoldStyle = useAnimatedStyle(() => ({
    transform: [{ translateY: peerAvatarHoldSv.value }],
  }));

  /**
   * Держим UI-runtime/DisplayLink тёплым, пока чат в фокусе: после простоя
   * без жестов кадры «засыпают», и insertLift стартует рывком только на тап.
   */
  const chatUiFrameKeepAlive = useFrameCallback(() => {
    "worklet";
  }, false);

  /** Один тихий догруз на открытие треда (сбрасывается при смене треда). */
  const postRevealRefreshedRef = useRef<string | null>(null);

  /**
   * Свежесть listRevealed на переиспользованном экране. setListRevealed(false)
   * из layout-сброса попадает во ВТОРОЙ коммит, а passive-эффекты ПЕРВОГО
   * коммита нового треда выполняются с устаревшим listRevealed=true прошлого
   * треда: mark-read с инвалидацией списка бесед, таймеры доклейки/волн и
   * трасса reveal стреляли прямо в окно открытия. Ref взводится синхронно в
   * layout-сбросе (раньше любых passive), снимается эффектом на
   * listRevealed=false (второй коммит) — потребители reveal-эффектов читают
   * его в теле и пропускают устаревший первый коммит.
   */
  const listRevealedStaleRef = useRef(false);
  /** Парковый показ: layout-эффект после коммита listRevealed гасит ковёр в переходе. */
  const parkCarpetCommitRef = useRef(false);
  /** Закрытие скамьи: false, если bitmap отпустил только потолок 200 мс. */
  const benchCloseWarmRef = useRef(true);
  const listRevealedLiveRef = useRef(false);
  listRevealedLiveRef.current = listRevealed;

  /**
   * Пост-показ по фазам: сперва доклейка хвоста истории за окном первого
   * коммита, затем отпуск фоновых волн расшифровки. До показа лента монтирует
   * только окно вьюпорта — остальное принципиально после первого кадра.
   *
   * Состояния ключуются по uuid, а не сбрасываются эффектом: FlashList живёт
   * через смены тредов, и в ПЕРВОМ коммите нового uuid оба флага обязаны быть
   * ложными синхронно. Сброс эффектом опаздывал на коммит — свап рендерил
   * ленту с раскрытым окном прошлого треда (полные данные в самом тяжёлом
   * коммите): mount вырастал вдвое, а усадка окна доезжала после показа
   * (видимый сдвиг content-size вниз).
   */
  const [windowExpandedUuid, setWindowExpandedUuid] = useState<string | null>(null);
  const [wavesReleasedUuid, setWavesReleasedUuid] = useState<string | null>(null);
  const listWindowExpanded = windowExpandedUuid === conversationUuid;
  const decryptWavesReleased = wavesReleasedUuid === conversationUuid;

  /**
   * Layout-эффект, не useEffect: роутер переиспользует инстанс экрана при
   * переходе чат → список → чат, и listRevealSv остаётся 1 от прошлого треда.
   * Пассивный эффект гонялся с коммитом ячеек FlashList и проигрывал —
   * пара кадров видимой неякорёной ленты нового треда (вспышка), потом
   * скрытие; а поздний hide обрывал уже запущенный цикл показа, и лента
   * ждала дедлайна LIST_REVEAL_DEADLINE_MS (~секунда чёрного экрана).
   * Layout-эффект прячет ленту синхронно в коммите смены треда — до paint.
   * bench → active тот же uuid: показ не сбрасывается и второй reveal не ждётся.
   *
   * Guard по uuid: перезапуск эффекта БЕЗ смены треда (flap isGroupChat из
   * параметров маршрута и т.п.) не должен прятать уже показанную ленту.
   * Такой ложный hide — «редкое мигание»: кадр контента → чёрный экран, и
   * повторный показ доезжает только по потолку ожидания (FlashList без
   * ремоунта onLoad не повторяет).
   */
  const threadResetUuidRef = useRef("");
  useLayoutEffect(() => {
    if (threadResetUuidRef.current === conversationUuid) {
      if (__DEV__) {
        console.log(
          `[chat-open] сброс пропущен: тред тот же (${conversationUuid}, group=${String(isGroupChat)})`,
        );
      }
      return;
    }
    threadResetUuidRef.current = conversationUuid;
    markChatOpenStage("mount", conversationUuid);
    listRevealedStaleRef.current = true;
    parkCarpetCommitRef.current = false;
    // Замеры ячеек — потредные: высоты прошлого треда не должны подтверждать
    // видимый префикс нового (uuid глобально уникальны, но Map без чистки
    // рос бы всю жизнь экрана).
    cellHeightsRef.current.clear();
    windowMeasuredUuidRef.current = "";
    parkAvatarWaitRef.current = false;
    parkedOpenGenRef.current += 1;
    resetDock();
    hideListUntilReady();
    setMenuTarget(null);
    setReplyTo(null);
    // Позиция ленты — величина потреда: перенесённая из прошлого треда, она
    // оставила бы новый тред «отмотанным вверх» и могла бы показать в нём
    // чужую плашку «Новые сообщения». pinToBottomSv живёт в доке и переживает
    // смену треда. scrollTo — отдельным эффектом, когда FlashList уже
    // смонтирован: до этого ref пуст и Reanimated предупреждает на слайде.
    atBottomRef.current = true;
    setShowJumpToLatest(false);
    resetBirthTracking();
    scrollTrackingReadyRef.current = false;
    seenMessageIdsRef.current = new Set();
    seedNewestCreatedAtRef.current = "";
    insertLiftSv.value = 0;
    peerAvatarHoldSv.value = 0;
    postRevealRefreshedRef.current = null;
    // Окно/волны сбрасывать не нужно: они ключованы по uuid и в первом же
    // коммите нового треда ложны сами (см. windowExpandedUuid выше).
    // resetDock is stable (ref-backed); only re-run on thread / kind change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conversationUuid, isGroupChat]);

  useLayoutEffect(() => {
    // Только парковый показ. Дедлайн и deep link ковёр слайда не гасят.
    // Коммит listRevealed уже прошёл: если палец поднят, runEnter — следующий кадр.
    if (!overlayHost || !parkCarpetCommitRef.current) return;
    if (!listRevealed || listRevealedStaleRef.current) return;
    parkCarpetCommitRef.current = false;
    if (benchRef.current) {
      noteChatBenchWindowClosed(conversationUuid, benchCloseWarmRef.current);
    }
    notifyChatWarmWindowClosed(conversationUuid);
    notifyChatPushWindowClosed(conversationUuid);
  }, [conversationUuid, listRevealed, overlayHost]);

  useEffect(() => {
    // Устаревший true первого коммита переиспользованного экрана снимаем здесь:
    // это самый ранний reveal-эффект, дальше по файлу все читают уже false.
    if (!listRevealed) {
      listRevealedStaleRef.current = false;
      return;
    }
    if (listRevealedStaleRef.current) return;
    // В парковке и на скамье хвост не доклеивать: play ещё впереди.
    if (preparingWindow) return;
    // Доклейка раньше отпуска волн: оба — коммиты FlashList, и разнесение по
    // времени держит кадры сразу после показа свободными для жестов.
    // Пока слайд ещё едет, ждём его конец. На конце progress уже 1 — второй
    // паузы нет: снимок «парковка» держал эффект молча всю дорогу.
    const slidePad =
      chatPushSliding && chatPushProgress.value < 1 ? ENERGETIC_OPEN_MS : 0;
    const expand = setTimeout(
      () => setWindowExpandedUuid(conversationUuid),
      slidePad + LIST_WINDOW_EXPAND_DELAY_MS,
    );
    const waves = setTimeout(
      () => setWavesReleasedUuid(conversationUuid),
      slidePad + WAVES_RELEASE_DELAY_MS,
    );
    return () => {
      clearTimeout(expand);
      clearTimeout(waves);
    };
  }, [bench, chatPushHolding, chatPushSliding, conversationUuid, listRevealed]);

  /**
   * Видимость таб-бара в треде — не ответственность экрана: её ведёт единый
   * `MessagesTabBarGate` по маршруту. Императивные setOptions отсюда и из
   * списка спорили друг с другом при возврате фокуса (activity-return),
   * открывая бар поверх поля ввода.
   */
  const warmGateOwner = useMemo(() => Symbol("chat-thread"), []);
  useEffect(() => () => clearChatWarmGateOwner(warmGateOwner), [warmGateOwner]);
  useFocusEffect(
    useCallback(() => {
      // Оверлей парковки не экран маршрута: фокус остаётся у списка,
      // пока play не запушит оболочку треда.
      if (overlayHost) return;
      chatUiFrameKeepAlive.setActive(true);
      // Тред маршрута — экран вкладки Messages: очередь скамьи продолжает под
      // ним, после паузы на доклейку окна и волны расшифровки этого чата.
      setChatWarmScreenFocused(warmGateOwner, true, CHAT_WARM_THREAD_SETTLE_MS);
      return () => {
        setChatWarmScreenFocused(warmGateOwner, false);
        chatUiFrameKeepAlive.setActive(false);
        resetDock();
      };
    }, [chatUiFrameKeepAlive, overlayHost, resetDock, warmGateOwner]),
  );
  useEffect(() => {
    if (!overlayHost || preparingWindow) return;
    chatUiFrameKeepAlive.setActive(true);
    return () => {
      chatUiFrameKeepAlive.setActive(false);
    };
  }, [bench, chatPushHolding, chatUiFrameKeepAlive, overlayHost]);

  /**
   * Заглушке можно появляться сразу, как только hideListUntilReady сбросил
   * ленту: push-слайд везёт экран целиком, внутри него кадр стабилен.
   * Эффект ниже hide-эффекта по порядку объявления — enter-флаг успевает
   * подняться и опуститься в одном проходе, без кадра «заглушка до hide».
   */
  useEffect(() => {
    finishEnterTransition();
  }, [conversationUuid, finishEnterTransition]);

  /**
   * Push-переход (chatPushTransition): экран заезжает справа непрозрачным
   * слоем поверх списка (transparentModal — список виден под нами и играет
   * параллакс + затемнение).
   *
   * Стартовый driven — из isChatPushEnterArmed() ещё в первом рендере, иначе
   * первый кадр покажет чат уже на месте; сам слайд запускается из
   * useLayoutEffect того же коммита, то есть движение начинается кадром, где
   * шапка и док уже нарисованы.
   */
  const [chatPushEnterArmed] = useState(
    () => !bench && (isChatPushEnterArmed() || isChatPushHoldingSlide()),
  );
  const chatPushDriven = useSharedValue(chatPushEnterArmed);
  const slideOwnedSv = useSharedValue(!bench);
  const measureFrameSv = useSharedValue(measureFrame);
  useLayoutEffect(() => {
    slideOwnedSv.value = !bench;
    measureFrameSv.value = measureFrame;
  }, [bench, measureFrame, measureFrameSv, slideOwnedSv]);
  const chatPushSlideStyle = useAnimatedStyle(() => {
    const translateX = chatBenchSlotTranslateX({
      measureFrame: measureFrameSv.value,
      slideOwned: slideOwnedSv.value,
      slideDriven: chatPushDriven.value,
      slideProgress: chatPushProgress.value,
      screenWidth,
      surfacePinned: threadSurfaced,
    });
    if (translateX == null) return {};
    return { transform: [{ translateX }] };
  });
  useLayoutEffect(() => {
    if (bench) return;
    registerChatPushDriven(chatPushDriven);
    // Оверлей при progress 0 остаётся за краем, пока runEnter не поехал.
    if (overlayHost) chatPushDriven.value = true;
    return () => unregisterChatPushDriven(chatPushDriven);
  }, [bench, chatPushDriven, overlayHost]);
  useLayoutEffect(() => {
    // Скамья слайд не начинает. Парковка и закоммиченный play — тоже:
    // вход зовёт сам переход, иначе runEnter делит кадры с коммитом треда.
    if (
      !shouldRunChatPushEnter({
        bench,
        overlayHost,
        holdingSlide: isChatPushHoldingSlide(),
        slideHeld: isChatPushSlideHeld(),
        enterAlreadyRun: didAlreadyRunChatPushEnter(),
      })
    ) {
      return;
    }
    runChatPushEnter(chatPushDriven);
  }, [bench, chatPushDriven, chatPushEnterGeneration, conversationUuid, overlayHost]);

  /**
   * Ремонт поверхности треда: маршрут открыт и не на выходе, а progress
   * сброшен снаружи (фокус списка после activity-return). Кадр уже стоит
   * (surfacePinned), но бар и параллакс списка живут по progress — возвращаем 1.
   * Во время слайда driven=true — его анимацию не трогаем. Скамья сюда не
   * входит: её окна стоят за краем с progress = 0.
   */
  const surfaceOpen = !bench && (threadSurfaced || !overlayHost);
  useLayoutEffect(() => {
    if (!surfaceOpen || !chatPushOffEdge) return;
    if (chatPushDriven.value) return;
    repairChatPushSurface();
  }, [chatPushDriven, chatPushOffEdge, surfaceOpen]);
  /**
   * Страховка поверхности: анимация входа/сброс прогресса могли потеряться в
   * activity-переходе (пикер фото) и оставить `driven` взведённым навсегда.
   * Тогда немедленный ремонт выше молчит, а маршрут треда уже открыт —
   * проверяем фактический край ещё раз с задержкой и возвращаем кадр силой.
   * Идущий слайд успевает уйти с края за эти 320 мс и условие не проходит.
   */
  const surfaceOpenRef = useRef(surfaceOpen);
  surfaceOpenRef.current = surfaceOpen;
  useLayoutEffect(() => {
    if (!surfaceOpen || !chatPushOffEdge) return;
    const timer = setTimeout(() => {
      if (
        !shouldForceChatSurfaceOpen({
          surfaceOpen: surfaceOpenRef.current,
          offEdge: getChatPushOffEdge(),
          exiting: isChatPushExiting(),
        })
      ) {
        return;
      }
      if (__DEV__) {
        console.debug("[chat-push] surface-watchdog: поверхность открыта, progress за краем");
      }
      repairChatPushSurface();
    }, CHAT_SURFACE_REPAIR_WATCHDOG_MS);
    return () => clearTimeout(timer);
  }, [chatPushOffEdge, surfaceOpen]);

  /**
   * В парковке FlashList монтируется сразу: коммит пузырей идёт, пока экран
   * стоит за правым краем. На уже едущем слайде ленту не начинать. Уже
   * смонтированная остаётся и на слайде, и на выходе.
   *
   * Взведённый вход без парковки (deep link сюда не входит — он не armed)
   * гасит защёлку в этом же рендере: слайд едет без FlashList, список
   * появляется на progress = 1. Shared value в рендере не читаем.
   *
   * Ремоунт (а не пустые данные) сохраняет контракт FlashList: начальные
   * данные — сразу окно показа, значит `initialDrawBatchSize` рисует его
   * одним проходом, без волн и доезжающих пузырей.
   */
  const listEnterSettledRef = useRef(false);
  const [, setListMountEpoch] = useState(0);
  const enterArmedAtRender = isChatPushEnterArmed();
  // Свежий arm без парковки снимает ленту на время слайда. play из парковки
  // уже sliding — защёлку не сбрасывать, коммит не начинается заново.
  // На уже открытом треде (парковка/overlay или показанная лента) взвод не
  // должен размонтировать FlashList: иначе после activity-return или повторного
  // arm пузыри исчезают «насовсем» до переоткрытия чата.
  if (
    !isChatPushThreadRouteMounted() &&
    shouldResetChatListMount({
      overlayHost,
      listRevealed,
      enterArmed: enterArmedAtRender,
      holding: chatPushHolding,
      sliding: chatPushSliding,
    })
  ) {
    listEnterSettledRef.current = false;
  }
  const listMounted =
    nextChatListMounted({
      parked: preparingWindow,
      sliding: chatPushSliding,
      enterArmed: enterArmedAtRender,
      enterProgress: listEnterSettledRef.current ? 1 : 0,
      mounted: listEnterSettledRef.current,
    }) ||
    // Страховка overlay-треда: если progress уже открытого чата сбросили
    // (activity-return), защёлка не должна оставить тред без FlashList —
    // пузыри иначе пропадают до переоткрытия. Слайд/парковку не трогаем.
    (overlayHost && !chatPushHolding && !chatPushSliding);
  if (listMounted) listEnterSettledRef.current = true;
  const latchListMounted = useCallback(() => {
    const next = nextChatListMounted({
      parked: isChatPushHoldingSlide(),
      sliding: getChatPushSliding(),
      enterArmed: isChatPushEnterArmed(),
      enterProgress: chatPushProgress.value,
      mounted: listEnterSettledRef.current,
    });
    if (listEnterSettledRef.current === next) return;
    listEnterSettledRef.current = next;
    if (next) setListMountEpoch((epoch) => epoch + 1);
  }, []);
  useLayoutEffect(() => {
    if (listMounted) notifyChatPushListMounted(conversationUuid);
  }, [conversationUuid, listMounted]);
  useLayoutEffect(() => {
    if (listEnterSettledRef.current) return;
    // Вход не анимируется или уже закончился (driven снят). Progress < 1 здесь —
    // не слайд, а внешний reset под живым тредом: оставлять тред без FlashList
    // нельзя, пузыри пропадают до переоткрытия чата.
    const settled = chatListShouldMountSettled({
      holding: chatPushHolding,
      driven: chatPushDriven.value,
      progress: chatPushProgress.value,
      mounted: false,
    });
    if (!settled) return;
    listEnterSettledRef.current = true;
    setListMountEpoch((epoch) => epoch + 1);
  }, [chatPushDriven, chatPushHolding, conversationUuid]);
  useAnimatedReaction(
    () => {
      if (!slideOwnedSv.value) return -1;
      return chatPushProgress.value;
    },
    (progress, prev) => {
      if (progress < 0) return;
      if (prev == null || prev >= 1 || progress < 1) return;
      runOnJS(latchListMounted)();
    },
    [latchListMounted],
  );
  useLayoutEffect(() => {
    if (!listMounted) return;
    if (!atBottomRef.current) return;
    pinListToBottom(false);
  }, [conversationUuid, listMounted, pinListToBottom]);
  /**
   * Страховка защёлки ленты: маршрут открыт, а монтирование так и не
   * открылось (реакция на progress = 1 потерялась в activity-переходе).
   * Данные к этому моменту готовы — монтируем список без ожидания
   * следующего события, иначе пузыри не появятся до перезапуска.
   */
  useEffect(() => {
    if (!shouldForceChatListMount({ surfaceOpen, listMounted })) return;
    const timer = setTimeout(() => {
      if (
        !shouldForceChatListMount({
          surfaceOpen: surfaceOpenRef.current,
          listMounted: listEnterSettledRef.current,
        })
      ) {
        return;
      }
      if (__DEV__) {
        console.debug("[chat-push] mount-watchdog: лента не смонтировалась — открываем защёлку");
      }
      listEnterSettledRef.current = true;
      setListMountEpoch((epoch) => epoch + 1);
    }, CHAT_LIST_MOUNT_WATCHDOG_MS);
    return () => clearTimeout(timer);
  }, [listMounted, surfaceOpen]);

  /**
   * Назад — зеркало входа: перехватываем pop (кнопка, системный back
   * Android), уводим экран вправо тем же темпом и кривой, что заезд, и только
   * потом отпускаем отложенный action. Повторный back в том же выходе
   * остаётся перехваченным. Отложенный dispatch в конце слайда помечен
   * pass-флагом и проходит.
   */
  const chatPushClosingRef = useRef(false);
  const chatPushPassRemoveRef = useRef(false);
  useEffect(() => {
    if (overlayHost) return;
    chatPushClosingRef.current = false;
    chatPushPassRemoveRef.current = false;
    const unsubscribe = navigation.addListener("beforeRemove", (event) => {
      if (chatPushPassRemoveRef.current) return;
      if (chatPushRepeatBackKeepsIntercept(chatPushClosingRef.current || isChatPushExiting())) {
        event.preventDefault();
        return;
      }
      const action = event.data.action;
      const started = runChatPushExit(chatPushDriven, () => {
        chatPushPassRemoveRef.current = true;
        navigation.dispatch(action);
      });
      if (started) {
        chatPushClosingRef.current = true;
        event.preventDefault();
      }
    });
    return unsubscribe;
  }, [chatPushDriven, navigation, overlayHost]);

  const paramOtherDisplayName = routeParam(params.otherDisplayName);
  const paramOtherUsername = routeParam(params.otherUsername);
  const paramOtherAvatarUuid = routeParam(params.otherAvatarUuid);
  const paramOtherAccountBlocked = params.otherAccountBlocked;
  const paramOtherUserIsOnline = params.otherUserIsOnline;
  const paramOtherUserLastSeenAt = routeParam(params.otherUserLastSeenAt);
  const [sending, setSending] = useState(false);
  const [moreMenuOpen, setMoreMenuOpen] = useState(false);
  const [showJumpToLatest, setShowJumpToLatest] = useState(false);
  const [unlockOpen, setUnlockOpen] = useState(false);

  const me = useSessionStore((s) => s.me);
  const hydrateOverlay = useChatListOverlayStore((s) => s.hydrate);
  const setOverlayFscpKeys = useChatListOverlayStore((s) => s.setFscpKeys);
  const setMuted = useChatListOverlayStore((s) => s.setMuted);
  const setGroupArchived = useChatListOverlayStore((s) => s.setGroupArchived);
  const mutedByPeer = useChatListOverlayStore((s) => s.state.mutedByPeer);
  const archivedByPeer = useChatListOverlayStore((s) => s.state.archivedByPeer);
  const archivedByConversation = useChatListOverlayStore(
    (s) => s.state.archivedByConversation ?? {},
  );
  const customEntityCount = useChatListOverlayStore((s) => s.state.entities.length);
  const temporaryUntilByPeer = useTemporaryMuteUntilByPeer();
  const archivedCount = useMemo(() => {
    const owner = me?.userUuid?.trim();
    const dmSet = owner
      ? dmConversationUuidsOfArchivedPeers(owner, archivedByPeer)
      : undefined;
    return countArchivedForFolderIcon(archivedByPeer, archivedByConversation, dmSet);
  }, [archivedByConversation, archivedByPeer, me?.userUuid]);
  const canArchivePeer = useMemo(
    () => canArchiveChatListPeer(archivedCount, customEntityCount),
    [archivedCount, customEntityCount],
  );
  const groupIsArchived = isConversationArchived(conversationUuid, archivedByConversation);

  useEffect(() => {
    hydrateOverlay(me?.userUuid ?? null);
  }, [hydrateOverlay, me?.userUuid]);
  const fscpStatus = useFscpStore((s) => s.status);
  const fscpReady = useFscpStore((s) => s.status === "ready");
  const v2Provisioning = useV2ProvisioningStore((s) =>
    me?.userUuid ? s.byOwner[me.userUuid.trim().toLowerCase()] : undefined,
  );
  const v2OwnsEncryption = v2ProvisioningOwnsEncryption(v2Provisioning);
  const fscpMaterial = useFscpStore((s) => s.material);
  const fscpCanDecrypt = useFscpStore((s) => s.canDecrypt);
  const fscpDecryptKey = useFscpStore((s) => s.localPubKey);
  const canSend = useFscpStore((s) => s.canSend);
  const decryptWirePlaintext = useFscpStore((s) => s.decryptWirePlaintext);
  const organizerKeysReady = Boolean(fscpMaterial && fscpCanDecrypt());

  /**
   * Active v2 device of the owner for DM threads. A DM with usable v2 material works without
   * v1 keys, so the blocked banner, decrypt hint and composer placeholder follow this alongside
   * v1 readiness; group chats keep requiring v1 readiness. Probe rejections count as not ready.
   */
  const [v2DmActiveDeviceUuid, setV2DmActiveDeviceUuid] = useState<string | null>(null);
  const v2DmActiveDeviceUuidRef = useRef<string | null>(null);
  useEffect(() => {
    v2DmActiveDeviceUuidRef.current = null;
    setV2DmActiveDeviceUuid(null);
    const owner = me?.userUuid?.trim() ?? "";
    if (isGroupChat || owner.length === 0 || !conversationUuid) return;
    let cancelled = false;
    const applyActiveDeviceUuid = (deviceUuid: string | null) => {
      if (cancelled) return;
      v2DmActiveDeviceUuidRef.current = deviceUuid;
      setV2DmActiveDeviceUuid(deviceUuid);
    };
    const resolveActive = () =>
      resolveActiveDeviceUuid({
        ownerUserUuid: owner,
        host: () => floraV2Runtime.host(),
      }).then((deviceUuid) => {
        if (cancelled) return;
        // Keep a known device when a transient probe failure answers null.
        if (deviceUuid === null && v2DmActiveDeviceUuidRef.current !== null) return;
        applyActiveDeviceUuid(deviceUuid);
      });
    const retryProvisioning = () => {
      if (cancelled || v2DmActiveDeviceUuidRef.current !== null) return;
      void v2ThreadProvisioningRetry
        .retry({
          ownerUserUuid: owner,
          conversationUuid,
          isGroupChat,
          activeDeviceUuid: v2DmActiveDeviceUuidRef.current,
        })
        .then((outcome) => {
          if (cancelled || outcome.kind !== "settled") return;
          if (outcome.activeDeviceUuid !== null) {
            v2DmActiveDeviceUuidRef.current = outcome.activeDeviceUuid;
            setV2DmActiveDeviceUuid(outcome.activeDeviceUuid);
          }
        })
        .catch(() => undefined);
    };
    void resolveActive();
    retryProvisioning();
    const subscription = AppState.addEventListener("change", (state) => {
      if (state === "active") retryProvisioning();
    });
    return () => {
      cancelled = true;
      subscription.remove();
    };
  }, [conversationUuid, isGroupChat, me?.userUuid]);
  const blocked = isThreadLocked({ fscpReady, isGroupChat, v2DmActiveDeviceUuid });

  useEffect(() => {
    if (fscpMaterial && fscpCanDecrypt()) {
      setOverlayFscpKeys({
        agreementPrivateKey: fscpMaterial.agreementPrivateKey,
        signingPrivateKey: fscpMaterial.signingPrivateKey,
      });
    } else {
      setOverlayFscpKeys(null);
    }
  }, [fscpMaterial, fscpCanDecrypt, fscpStatus, setOverlayFscpKeys]);
  const {
    images: composeImages,
    hasPendingPrepare,
    prepareError: composePrepareError,
    clearPrepareError,
    clearImages,
    restoreImages,
    removeImageAt,
    pickImages,
  } = useMessageComposeImages();

  /**
   * Тред, в котором живёт поле прямо сейчас: экран переиспользуется под другой
   * чат, и поздний сбой отправки не должен возвращать фото в чужой композер.
   */
  const composeThreadUuidRef = useRef(conversationUuid);
  composeThreadUuidRef.current = conversationUuid;

  const {
    mode: voiceMode,
    draft: voiceDraft,
    canSendVoice,
    setVoiceFromRecording,
    enterVoiceMode,
    clearDraft: clearVoiceDraft,
  } = useMessageComposeVoice();

  const voiceRecorder = useVoiceRecorder({
    onRecorded: setVoiceFromRecording,
  });

  const typingEmitterRef = useRef<TypingEmitter | null>(null);
  useEffect(() => {
    if (!composePrepareError) return;
    Alert.alert("Фото", composePrepareError);
    clearPrepareError();
  }, [clearPrepareError, composePrepareError]);


  useEffect(() => {
    if (voiceRecorder.error) {
      Alert.alert("Запись", voiceRecorder.error);
      voiceRecorder.setError(null);
    }
  }, [voiceRecorder.error, voiceRecorder]);

  useEffect(() => {
    if (voiceDraft?.transcodeError) {
      Alert.alert("Голосовое", voiceDraft.transcodeError);
      clearVoiceDraft();
    }
  }, [voiceDraft?.transcodeError, clearVoiceDraft]);

  // Images / voice / recorder reset when switching thread or DM↔group.
  useEffect(() => {
    clearImages();
    clearVoiceDraft();
    void voiceRecorder.discard();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conversationUuid, isGroupChat]);

  const queryClient = useQueryClient();

  const conversationsForGroup = useQuery({
    queryKey: ["conversations"],
    queryFn: () => apiGetConversations(),
    enabled: isGroupChat,
    staleTime: 30_000,
  });
  const groupThread = useGroupChatThread({
    enabled: isGroupChat,
    conversationUuid,
    titleHint: groupTitleHint,
    meUserUuid: me?.userUuid,
    dmConversations: conversationsForGroup.data?.items ?? [],
  });

  const peer = useMemo((): ChatPeerInfo => {
    const fromList = queryClient
      .getQueryData<{ items: MsgConversationDto[] }>(["conversations"])
      ?.items
      ?.find((c) => c.conversationUuid === conversationUuid);
    if (fromList) {
      return {
        conversationUuid,
        otherUserUuid: fromList.otherUserUuid,
        otherUsername: fromList.otherUsername,
        otherDisplayName: fromList.otherDisplayName,
        otherAvatarUuid: fromList.otherAvatarUuid,
        otherAccountBlocked: fromList.otherAccountBlocked,
        otherUserIsOnline: fromList.otherUserIsOnline,
        otherUserLastSeenAt: fromList.otherUserLastSeenAt,
      };
    }
    return {
      conversationUuid,
      otherUserUuid: paramOtherUserUuid,
      otherUsername: paramOtherUsername,
      otherDisplayName: paramOtherDisplayName || paramOtherUsername || "Пользователь",
      otherAvatarUuid: paramOtherAvatarUuid.trim() ? paramOtherAvatarUuid : null,
      otherAccountBlocked: parseBoolParam(paramOtherAccountBlocked),
      otherUserIsOnline: parseBoolParam(paramOtherUserIsOnline),
      otherUserLastSeenAt: paramOtherUserLastSeenAt.trim() || null,
    };
  }, [
    conversationUuid,
    queryClient,
    paramOtherAccountBlocked,
    paramOtherAvatarUuid,
    paramOtherDisplayName,
    paramOtherUserIsOnline,
    paramOtherUserLastSeenAt,
    paramOtherUserUuid,
    paramOtherUsername,
  ]);

  const otherUserUuid = peer.otherUserUuid || paramOtherUserUuid;
  const peerDisplayName = peer.otherDisplayName || peer.otherUsername || "Пользователь";
  const temporaryMuteActive =
    !!otherUserUuid &&
    temporaryUntilByPeer[otherUserUuid] != null &&
    temporaryUntilByPeer[otherUserUuid]! > Date.now();
  const conversationMuted =
    !!otherUserUuid && (otherUserUuid in mutedByPeer || temporaryMuteActive);

  useEffect(() => {
    if (isGroupChat || !conversationUuid || otherUserUuid) return;
    void queryClient
      .fetchQuery({
        queryKey: ["conversations"],
        queryFn: () => apiGetConversations(),
        staleTime: 30_000,
      })
      .catch(() => undefined);
  }, [conversationUuid, isGroupChat, otherUserUuid, queryClient]);

  const messagesQuery = useQuery({
    queryKey: ["messages", conversationUuid, otherUserUuid || ""],
    enabled: !isGroupChat && !!conversationUuid && !!otherUserUuid,
    staleTime: 60_000,
    refetchOnMount: false,
    refetchOnWindowFocus: false,
    initialData: () => {
      if (!otherUserUuid) return undefined;
      const cached = messageThreadCache.get(conversationUuid);
      return cached
        ? applyMessagesPageToCaches({
            conversationUuid,
            otherUserUuid,
            page: { items: cached, nextCursor: null },
          })
        : undefined;
    },
    // Тот же фетч, которым греет тред prefetch по касанию строки списка (ключ
    // у них общий) — открытие холодного чата идёт одним сетевым полётом.
    queryFn: () => fetchThreadFirstPage({ kind: "dm", conversationUuid, otherUserUuid }),
  });

  useEffect(() => {
    if (!conversationUuid || bench) return;
    // Парковка ещё не открытие: список в фокусе, тред не считаем активным.
    if (isChatPushHoldingSlide()) return;
    setActiveMessageThread(conversationUuid);
    retainMessageDecryptThreads("open", [conversationUuid]);
    return () => {
      setActiveMessageThread(null);
      retainMessageDecryptThreads("open", []);
    };
  }, [bench, chatPushHolding, conversationUuid]);

  useEffect(() => {
    if (!conversationUuid) return;
    const norm = conversationUuid.toLowerCase();
    return subscribeMessageRealtime((incomingUuid) => {
      if (incomingUuid.toLowerCase() !== norm) return;
      if (benchRef.current) return;
      // Background/push must not mark-read (or imply the user is looking at chat).
      if (AppState.currentState !== "active") return;
      if (isChatPushHoldingSlide()) return;
      if (isGroupChat) {
        void groupThread.refetchMessages();
        void groupThread.markRead();
      } else {
        void messagesQuery.refetch();
        void apiMarkConversationRead(conversationUuid)
          .then(() => {
            void queryClient.invalidateQueries({ queryKey: ["conversations"] });
            requestTabBadgesRefresh();
          })
          .catch(() => undefined);
      }
      void dismissMessagePushNotifications(conversationUuid);
    });
  }, [
    conversationUuid,
    groupThread.markRead,
    groupThread.refetchMessages,
    isGroupChat,
    messagesQuery,
    queryClient,
  ]);

  useEffect(() => {
    if (isGroupChat || !conversationUuid) return;
    const norm = conversationUuid.toLowerCase();
    return subscribeRead((detail) => {
      if (detail.conversationUuid.trim().toLowerCase() !== norm) return;
      markOutgoingMessagesReadInCache({
        queryClient,
        conversationUuid,
        otherUserUuid: otherUserUuid || undefined,
      });
    });
  }, [conversationUuid, isGroupChat, otherUserUuid, queryClient]);

  /**
   * Read-ack — после первого видимого кадра ленты, не в окне открытия:
   * markRead → invalidate(conversations) → рефетч списка + расшифровка превью
   * раньше падали ровно в кадры монтажа пузырей. Смысл не меняется —
   * «прочитано, когда увидел».
   */
  useEffect(() => {
    if (!listRevealed || !conversationUuid) return;
    if (listRevealedStaleRef.current) return;
    if (bench || isChatPushHoldingSlide()) return;
    const delay = getChatPushSliding() && chatPushProgress.value < 1 ? ENERGETIC_OPEN_MS : 0;
    const timer = setTimeout(() => {
      if (isGroupChat) {
        void groupThread.markRead();
        void dismissMessagePushNotifications(conversationUuid);
        return;
      }
      void apiMarkConversationRead(conversationUuid)
        .then(() => {
          void queryClient.invalidateQueries({ queryKey: ["conversations"] });
          requestTabBadgesRefresh();
          return dismissMessagePushNotifications(conversationUuid);
        })
        .catch(() => undefined);
    }, delay);
    return () => clearTimeout(timer);
  }, [bench, chatPushHolding, conversationUuid, groupThread.markRead, isGroupChat, listRevealed, queryClient]);

  /**
   * Тихий догруз треда — строго ПОСЛЕ первого видимого кадра ленты (reveal),
   * а не «после интеракций»: InteractionManager не видит нативный push RNS
   * и срабатывал почти сразу, сетевой merge с ре-рендерами падал в середину
   * открытия. Строки сохраняют identity (structural sharing RQ +
   * identity-preserving merge в decrypt-хуке), поэтому ответ «без изменений»
   * не перерисовывает ни одной ячейки.
   */
  const groupThreadRef = useRef(groupThread);
  groupThreadRef.current = groupThread;
  useEffect(() => {
    if (!listRevealed || !conversationUuid) return;
    if (listRevealedStaleRef.current) return;
    if (bench || isChatPushHoldingSlide()) return;
    if (!isGroupChat && !otherUserUuid) return;
    if (postRevealRefreshedRef.current === conversationUuid) return;
    postRevealRefreshedRef.current = conversationUuid;
    const slidePad = getChatPushSliding() && chatPushProgress.value < 1 ? ENERGETIC_OPEN_MS : 0;
    const timer = setTimeout(() => {
      const target = isGroupChat
        ? ({ kind: "group", conversationUuid } as const)
        : ({ kind: "dm", conversationUuid, otherUserUuid } as const);
      const queryKey = threadFirstPageQueryKey(target);
      const state = queryClient.getQueryState(queryKey);
      const page = queryClient.getQueryData<{ items: { createdAt: string }[] }>(queryKey);
      const newestCreatedAt =
        page?.items && page.items.length > 0
          ? (page.items[page.items.length - 1]?.createdAt ?? null)
          : null;
      const lastMessageAt = isGroupChat
        ? (queryClient
            .getQueryData<{ conversationUuid: string; lastMessageAt: string | null }[]>(["groups"])
            ?.find((group) => group.conversationUuid === conversationUuid)?.lastMessageAt ?? null)
        : (queryClient
            .getQueryData<{ items: { conversationUuid: string; lastMessageAt: string | null }[] }>([
              "conversations",
            ])
            ?.items.find((conversation) => conversation.conversationUuid === conversationUuid)
            ?.lastMessageAt ?? null);
      if (
        !shouldRefetchThreadAfterReveal({
          isInvalidated: state?.isInvalidated === true,
          lastMessageAt,
          newestCreatedAt,
        })
      ) {
        return;
      }
      if (isGroupChat) {
        void groupThreadRef.current.refetchMessages();
        return;
      }
      void queryClient
        .fetchQuery({
          queryKey,
          queryFn: () => fetchThreadFirstPage(target),
          staleTime: THREAD_FIRST_PAGE_STALE_MS,
        })
        .catch(() => undefined);
    }, slidePad + POST_REVEAL_REFRESH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [bench, chatPushHolding, conversationUuid, isGroupChat, listRevealed, otherUserUuid, queryClient]);

  const chatWarmRevealOnMountRef = useRef(readChatPrefetchGates().warmReveal);
  useLayoutEffect(() => {
    if (!conversationUuid) return;
    const gateOn = chatWarmRevealOnMountRef.current;
    let diagnosisWarm = false;
    if (__DEV__) {
      const queryKey = threadFirstPageQueryKey(
        isGroupChat
          ? { kind: "group", conversationUuid }
          : { kind: "dm", conversationUuid, otherUserUuid: otherUserUuid || "" },
      );
      const page = queryClient.getQueryData<{ items: MsgMessageDto[] }>(queryKey);
      const diagnosis = diagnoseChatWarmOpen({
        messages: page?.items ?? null,
        readDecrypt: (message) =>
          messageThreadDecryptCache.getMessage(messageDecryptCacheKey(message)),
        hasMeasure: (row) => {
          const text = row.text?.trim() ?? "";
          if (!text) return true;
          return getCachedBodyMeasure(text, threadRowMeasureWidthPx(row)) != null;
        },
      });
      diagnosisWarm = diagnosis.warm;
      const action = warmLayoutRevealAction({ gateOn, listMounted, diagnosisWarm });
      noteChatOpenWarmCheck(
        conversationUuid,
        `mounted=${listMounted ? 1 : 0} gate=${gateOn ? "on" : "off"} ${formatChatWarmOpenDiagnosis(diagnosis)} → ${action}`,
      );
    }
    // Показ не здесь: ковёр держим, пока maybeConfirmWindowMeasured не закроет
    // окно реальными onLayout. Иначе фейд стартует по пустому content-size.
    // Повышение закрытого слота показ не повторяет: listRevealed уже true.
    if (
      !bench &&
      chatBenchPromoteKeepsReveal(listRevealedLiveRef.current) &&
      windowMeasuredUuidRef.current === conversationUuid
    ) {
      return;
    }
    if (
      warmLayoutEffectMayReveal({
        gateOn,
        listMounted,
        diagnosisWarm,
        parked: isChatPushHoldingSlide() || bench,
        windowClosedByHeights: windowMeasuredUuidRef.current === conversationUuid,
      })
    ) {
      revealListNow({ immediateCover: true });
    }
  }, [bench, conversationUuid, isGroupChat, listMounted, otherUserUuid, queryClient, revealListNow]);

  const messages = useMemo(() => {
    if (isGroupChat) return groupThread.messages;
    return (
      messagesQuery.data?.items ??
      messageThreadCache.get(conversationUuid) ??
      EMPTY_MESSAGES
    );
  }, [
    conversationUuid,
    groupThread.messages,
    isGroupChat,
    messagesQuery.data?.items,
  ]);

  const messagesKey = useMemo(
    () =>
      messages
        .map((m) => {
          const enc = (m.encryptedPayload ?? "").slice(0, 48);
          return `${m.messageUuid}:${m.createdAt}:${m.isRead ? 1 : 0}:${enc}`;
        })
        .join("|"),
    [messages],
  );

  const [identityWarnings, setIdentityWarnings] = useState<readonly V2IdentityWarning[]>([]);
  const [safetyModalOpen, setSafetyModalOpen] = useState(false);
  const [safetyViewState, setSafetyViewState] = useState<"idle" | "loading" | V2SafetyViewState>(
    "idle",
  );

  useEffect(() => {
    const owner = me?.userUuid;
    if (!owner || isGroupChat || !otherUserUuid) {
      setIdentityWarnings([]);
      return;
    }
    setIdentityWarnings(filterV2IdentityWarnings(drainV2IdentityWarnings(owner), otherUserUuid));
    return subscribeV2IdentityWarnings(owner, (warning) => {
      if (!isV2IdentityWarningForPeer(warning, otherUserUuid)) return;
      setIdentityWarnings((current) => mergeV2IdentityWarning(current, warning));
    });
  }, [isGroupChat, me?.userUuid, otherUserUuid]);

  const runSafetyAction = useCallback(
    (mode: "open" | "verify") => {
      if (isGroupChat) return;
      const owner = me?.userUuid;
      const host = floraV2Runtime.host();
      const peerWire = selectPeerSafetyWire(messages);
      if (!owner || !host || !peerWire) {
        setSafetyViewState({ kind: "unavailable", reason: "params" });
        setSafetyModalOpen(true);
        return;
      }
      const controller = createV2ChatSafetyController({
        service: createV2SafetyService(host, {
          ownerUserUuid: owner,
          storage: createV2SafetyStateStorage(),
        }),
        conversationUuid,
        peerWire: () => peerWire,
      });
      setSafetyModalOpen(true);
      setSafetyViewState("loading");
      void (mode === "verify" ? controller.verify() : controller.open()).then(setSafetyViewState);
    },
    [conversationUuid, isGroupChat, me?.userUuid, messages],
  );

  const receiveV2Wire = useMemo(() => {
    if (!me?.userUuid) return undefined;
    const ownerUserUuid = me.userUuid;
    const senderFacts = createV2SenderFactsResolver({
      getActiveDevices: (userUuid) => getV2ActiveDevices(userUuid),
    });
    const base = createV2ThreadReceive({
      ownerUserUuid,
      host: () => floraV2Runtime.host(),
      senderFacts,
      onIdentity: (info) => recordV2IdentityWarning(ownerUserUuid, info),
      lookupHistoryPlaintext: (wire) => lookupV2HistoryBackupPlaintext(ownerUserUuid, wire),
      onPlaintext: (wire, plaintext) =>
        captureV2HistoryBackupPlaintext(ownerUserUuid, wire, plaintext),
    });
    return createV2OwnReceive({ ownerUserUuid: me.userUuid, base });
  }, [me?.userUuid]);

  // v2-only environments (no v1 keys) still send over FCS-2, so compose stays enabled.
  const v2RuntimeAvailable = useMemo(() => floraV2Runtime.available(), []);
  const composeEnabled = isGroupChat ? canSend() : canSend() || v2RuntimeAvailable;

  const decrypted = useThreadMessageDecrypt({
    conversationUuid,
    messages,
    messagesKey,
    isGroupChat,
    viewerUserUuid: me?.userUuid,
    fscpReady,
    fscpDecryptKey,
    decryptWirePlaintext,
    receiveV2Wire,
    v2ActiveDeviceUuid: v2DmActiveDeviceUuid,
    // Фоновая дорасшифровка истории — не просто после показа, а после паузы
    // (WAVES_RELEASE_DELAY_MS): волна, отпущенная в кадр показа, коммитила
    // десятки строк ровно в момент, когда пользователь начинает скроллить.
    holdBackgroundWaves: !decryptWavesReleased,
    // Уход из чата: волна коммитила ленту в кадрах анимации возврата, а экран
    // через них всё равно размонтируется.
    shouldHoldBackgroundWaves: isChatPushExiting,
  });

  /**
   * Лента перевёрнута: данные от новых к старым (индекс 0 у якоря).
   * Группы по raw `decrypted` (стабильный groupKey); чужие decrypting не в item —
   * иначе мелькает «Расшифровка…». Item-обёртки переиспользуются между
   * пересборками (reuseThreadListItems) — иначе каждый setRows ре-рендерил
   * весь вьюпорт ячеек.
   */
  const listDataPrevRef = useRef<readonly ThreadListItem[]>([]);
  const listData = useMemo(() => {
    const chronological = buildThreadListItems(
      decrypted,
      (m) => m.isFromMe || m.decryptState !== "decrypting",
    );
    chronological.reverse();
    const reused = reuseThreadListItems(listDataPrevRef.current, chronological);
    listDataPrevRef.current = reused;
    return reused;
  }, [decrypted]);

  /**
   * Окно первого коммита: до показа FlashList получает только строки,
   * закрывающие вьюпорт (+запас), — медиа-чаты не монтируют 2–3 экрана
   * истории до первого кадра. После показа окно доклеивается до полного
   * listData (эффект по listRevealed выше). Для коротких/текстовых лент срез
   * не срабатывает и возвращается тот же массив — ничего не перерендеривается.
   */
  const listDataWindow = useMemo(() => {
    if (listWindowExpanded) return listData;
    // Зона дока (listGapPx) — не вьюпорт ленты: без вычета окно тянуло в
    // первый коммит 1–2 лишних пузыря, а монтаж ячеек — самая дорогая фаза
    // открытия (load−cell в трассе). Запас поверх остаётся полным.
    const target = Math.max(0, windowHeight - listGapPx) + LIST_WINDOW_BUFFER_PX();
    return sliceThreadListToViewport(listData, target, {
      own: outgoingLiftCtx,
      peer: peerLiftCtx,
    });
  }, [listData, listGapPx, listWindowExpanded, outgoingLiftCtx, peerLiftCtx, windowHeight]);
  // Дев-трасса: FlashList впервые получает непустые данные в этом рендере.
  if (__DEV__ && listDataWindow.length > 0) markChatOpenStage("data", conversationUuid);
  /**
   * Дев-трасса пересборок окна после показа: если content-size сдвигается без
   * строки «ячейка …», виновник — сам срез (окно отдало FlashList другой набор
   * строк: доклейка хвоста, волна расшифровки, пересчёт по listGapPx).
   */
  const windowSizeLogRef = useRef(0);
  useEffect(() => {
    if (!__DEV__) return;
    const prev = windowSizeLogRef.current;
    windowSizeLogRef.current = listDataWindow.length;
    const at = revealedAtRef.current;
    if (at <= 0 || prev === listDataWindow.length) return;
    const dt = Date.now() - at;
    if (dt > 2000) return;
    console.log(
      `[chat-settle] окно ${prev}→${listDataWindow.length} строк (+${dt}мс после reveal)`,
    );
  }, [listDataWindow]);

  const listDataRef = useRef(listDataWindow);
  listDataRef.current = listDataWindow;
  /**
   * FlashList cells are `position: absolute`. Inner zIndex cannot stack above a
   * later sibling cell, so a menu that opens toward older messages (visually
   * down) is covered. Raise overflow + zIndex on the cell that owns the menu.
   */
  /**
   * Фактические высоты ячеек по onLayout (ключ — messageUuid). Прод: гейт
   * показа считает по ним покрытие вьюпорта (maybeConfirmWindowMeasured).
   * Дев: та же карта питает трассировку осадки — лог на изменении высоты в
   * окне после reveal называет виновника сдвигов content-size поимённо.
   */
  const cellHeightsRef = useRef(new Map<string, number>());

  const MenuCellRenderer = useMemo(
    () =>
      forwardRef<
        View,
        { index?: number; style?: StyleProp<ViewStyle>; children?: React.ReactNode }
      >(function MessageMenuCell({ style, index, children, ...rest }, ref) {
        const menuUuid = useOpenMessageMenuUuid();
        const item = typeof index === "number" ? listDataRef.current[index] : undefined;
        const isOwner = Boolean(
          menuUuid && item && threadListItemHasMessage(item, menuUuid),
        );
        const blocked = Boolean(menuUuid && !isOwner);
        const onCellLayout = (e: LayoutChangeEvent) => {
          const h = Math.round(e.nativeEvent.layout.height);
          const key = item ? item.message.messageUuid : `i${String(index)}`;
          const prev = cellHeightsRef.current.get(key);
          cellHeightsRef.current.set(key, h);
          // Прод-часть: замер учтён — возможно, видимый префикс окна собран
          // и пора открывать гейт показа (наш «onLoad», см.
          // maybeConfirmWindowMeasured). После подтверждения — no-op.
          if (item) maybeConfirmWindowMeasuredRef.current();
          if (!__DEV__) return;
          const at = revealedAtRef.current;
          if (at <= 0 || prev === h) return;
          const dt = Date.now() - at;
          if (dt > 2000) return;
          const row = item?.message;
          const label = !row
            ? "?"
            : row.voiceBlock
              ? "голос"
              : row.imageBlocks.length > 0
                ? "фото"
                : `«${row.text.slice(0, 16)}»`;
          // prev == null — ячейка впервые получила layout уже ПОСЛЕ показа
          // (позднее домонтирование): раньше такие не логировались, и
          // сдвиги content-size оставались безымянными.
          console.log(
            prev == null
              ? `[chat-settle] ячейка ${label} первый замер ${h} (+${dt}мс после reveal)`
              : `[chat-settle] ячейка ${label} ${prev}→${h} (+${dt}мс после reveal)`,
          );
        };
        return (
          <View
            ref={ref}
            collapsable={false}
            {...rest}
            pointerEvents="box-none"
            style={[style, styles.menuCell, isOwner ? styles.menuCellOpen : null]}
            onLayout={onCellLayout}
          >
            {children}
            <GesturePressable
              accessibilityRole="button"
              accessibilityLabel="Закрыть меню"
              pointerEvents={blocked ? "auto" : "none"}
              style={styles.menuCellDismiss}
              onPress={() => closeMessageMenuRef.current()}
            />
          </View>
        );
      }),
    [],
  );

  const listMessageCount = useMemo(() => {
    let n = 0;
    forEachThreadListMessage(listData, () => {
      n += 1;
    });
    return n;
  }, [listData]);

  const hasDecryptFailures = useMemo(
    () =>
      !blocked &&
      decrypted.some(
        (row) =>
          row.decryptState === "failed" && row.decryptFailureKind !== "own_other_device",
      ),
    [blocked, decrypted],
  );

  /**
   * Тред можно показывать, когда новейшие THREAD_REVEAL_WINDOW сообщений
   * терминальны (включая скрытые peer-decrypting): вся видимая часть у якоря
   * собрана и высоты больше не поедут. Ждать весь тред нельзя — время
   * открытия росло линейно с историей. Старые строки дорасшифровываются
   * фоном: peer-строки до готовности скрыты и появляются выше вьюпорта.
   */
  const threadReady = useMemo(() => {
    if (listMessageCount === 0) return false;
    const start = Math.max(0, decrypted.length - THREAD_REVEAL_WINDOW);
    for (let i = decrypted.length - 1; i >= start; i--) {
      if (decrypted[i]!.decryptState === "decrypting") return false;
    }
    return true;
  }, [decrypted, listMessageCount]);
  const listPending =
    (isGroupChat ? groupThread.isLoading : messagesQuery.isLoading) ||
    (listMessageCount > 0 && !threadReady);
  const threadLoading = isGroupChat ? groupThread.isLoading : messagesQuery.isLoading;
  const collectParkedAvatars = useCallback(
    (items: readonly ThreadListItem[]) => {
      const header = isGroupChat ? null : peer.otherAvatarUuid;
      const tails = items.flatMap((item) => {
        if (item.kind !== "peer" || !item.isGroupTail) return [];
        const avatarUuid = isGroupChat
          ? findGroupMember(groupThread.members, item.message.senderUserUuid)?.avatarUuid
          : header;
        return [{ avatarUuid }];
      });
      return collectChatOpenAvatarUuids(header, tails);
    },
    [groupThread.members, isGroupChat, peer.otherAvatarUuid],
  );
  useEffect(() => {
    // Декод хвостов идёт вместе с onLayout, не после него. Закрытие окна
    // по-прежнему ждёт и высоты, и paint — этот эффект слайд не открывает.
    if (!preparingWindow || !listMounted) return;
    if (isGroupChat && groupThread.members.length === 0 && groupThread.isLoading) return;
    void warmParkedChatAvatars(collectParkedAvatars(listDataWindow));
  }, [
    bench,
    chatPushHolding,
    collectParkedAvatars,
    groupThread.isLoading,
    groupThread.members.length,
    isGroupChat,
    listDataWindow,
    listMounted,
  ]);
  useEffect(() => {
    // Prefetch только у слота в кадре замера. На тап его не вешаем: строка
    // списка уже могла декодировать URI, и ожидание prefetch держало ковёр.
    if (!measureFrame || !listMounted) return;
    if (isGroupChat && groupThread.members.length === 0 && groupThread.isLoading) return;
    void prefetchMeasuringChatAvatars(collectParkedAvatars(listDataWindow));
  }, [
    collectParkedAvatars,
    groupThread.isLoading,
    groupThread.members.length,
    isGroupChat,
    listDataWindow,
    listMounted,
    measureFrame,
  ]);

  const commitParkCarpet = useCallback(() => {
    const already = listRevealedLiveRef.current && !listRevealedStaleRef.current;
    // Уже закоммиченный показ: ковёр гасим здесь, вход — следующий кадр, не этот вызов.
    parkCarpetCommitRef.current = !already;
    revealListNow({ immediateCover: true });
    if (already) {
      if (benchRef.current) {
        noteChatBenchWindowClosed(conversationUuid, benchCloseWarmRef.current);
      }
      notifyChatWarmWindowClosed(conversationUuid);
      notifyChatPushWindowClosed(conversationUuid);
    }
  }, [conversationUuid, revealListNow]);

  useEffect(() => {
    // Пустой тред не даёт onLayout ячеек — окно закрыто, как только страница пришла.
    // Шапка всё равно носит FRI: play ждёт bitmap, иначе круг вспыхивает на слайде.
    if (!preparingWindow || !listMounted || listMessageCount > 0 || threadLoading) return;
    if (bench && !measureFrame) return;
    let cancelled = false;
    const gen = parkedOpenGenRef.current;
    const header = isGroupChat ? null : peer.otherAvatarUuid;
    void finishParkedAvatarWarm(header ? [header] : []).then((pace) => {
      if (cancelled || parkedOpenGenRef.current !== gen) return;
      if ((!isChatPushHoldingSlide() && !benchRef.current) || listDataRef.current.length > 0) return;
      if (benchRef.current && !measureFrameRef.current && pace !== "ready") return;
      benchCloseWarmRef.current = pace === "ready";
      commitParkCarpet();
    });
    return () => {
      cancelled = true;
    };
  }, [
    bench,
    benchAttempt,
    chatPushHolding,
    measureFrame,
    conversationUuid,
    isGroupChat,
    listMessageCount,
    listMounted,
    peer.otherAvatarUuid,
    commitParkCarpet,
    threadLoading,
  ]);

  /**
   * Детерминированный «load»: тред, у которого замерены все строки ПЕРВОГО
   * ВИДИМОГО КАДРА — от якоря (низ) вверх по фактическим onLayout-высотам,
   * пока не закрыт вьюпорт. onLoad самого FlashList не годится: несмеренные
   * строки он оценивает средним по типу, на свежем списке среднее
   * промахивается в разы, и реальная видимая ячейка выпадает из
   * engaged-диапазона — onLoad проходит без неё, а пузырь доезжает уже после
   * показа (видимое «появление элементов»). Ждать ВСЁ окно (вьюпорт + запас)
   * тоже нельзя: буферные строки за краем экрана FlashList дорисовывает
   * лениво (сотни мс), это удерживало заглушку ради невидимых пикселей
   * (load вырастал с ~650 до ~1200 мс).
   */
  const windowMeasuredUuidRef = useRef("");
  /** Пока ждём bitmap аватаров, повторный onLayout не стартует второй warm. */
  const parkAvatarWaitRef = useRef(false);
  /** Смена треда отменяет warm, который ещё не открыл слайд. */
  const parkedOpenGenRef = useRef(0);

  /**
   * Показ ждёт ещё и замера дока. У перевёрнутой ленты зазор под последним
   * сообщением — это `contentInset`, то есть inset задаёт видимую позицию
   * напрямую. До замера он считается по оценке `COMPOSE_BASELINE_FALLBACK_PX()`,
   * и пока она не сошлась с реальной высотой поля, лента стоит не на месте.
   * На холодном открытии это незаметно (расшифровка дольше замера), на тёплом
   * тред готов на первом кадре — и без этого условия показ попадает в окно
   * оценки.
   */
  useEffect(() => {
    if (threadReady) {
      markChatOpenStage("ready", conversationUuid);
      const warm = reportChatOpenLayoutWarm(decrypted);
      // Всё окно показа с прогретыми замерами: высоты финальны с первого
      // коммита, коррекций не будет — сужаем гейт тишины дока до одного
      // кадра (−2 кадра ожидания). Иначе оставляем консервативный дефолт.
      if (warm.total > 0 && warm.hits === warm.total) {
        setListRevealQuietFrames(1);
      }
      // Холодный тред: тап-прогрев покрыл только расшифрованное ДО тапа.
      // Ставим замеры сразу после расшифровки — хост успевает до onLoad
      // FlashList, и коррекции высот не тревожат гейт тишины.
      warmThreadTextLayoutFromRows(decrypted);
    }
    // `listRevealed` в зависимостях — самовосстановление: hide после уже
    // запущенного цикла показа (сброс на смене треда и т.п.) роняет
    // listRevealed в false, и эффект перезапускает показ сразу, а не через
    // дедлайн LIST_REVEAL_DEADLINE_MS. После состоявшегося показа повторный
    // вызов — no-op (guard listRevealStartedSv).
    // Цикл показа не стартует, пока списка нет: иначе 60 кадров тикают на
    // пустом слайде и дедлайн гасит ковёр в момент монтажа, до onLayout.
    // Парковка сама гасит ковёр, когда bitmap аватаров готов. Цикл фейда
    // здесь снял бы его раньше и круг вспыхнул бы уже на слайде.
    if (threadReady && composeBaselinePx > 0 && listMounted && !isChatPushHoldingSlide() && !benchRef.current) {
      // Окно этого треда уже подтверждено замеренным, но hide сбросил флаг
      // дока — повторного подтверждения от ячеек не будет (их layout не
      // меняется), и повторный показ ждал бы потолок кадров (~1 с чёрного
      // экрана). Подтверждаем сами.
      if (!listRevealed && windowMeasuredUuidRef.current === conversationUuid) {
        onListLoad();
      }
      allowListReveal();
    }
    // Тред мог смениться на такой же готовый — сброс делает эффект по треду выше.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [allowListReveal, composeBaselinePx, conversationUuid, listMounted, listRevealed, onListLoad, setListRevealQuietFrames, threadReady]);

  /**
   * Гейт финальной раскладки текста: пока замеры тел окна показа не в кэше,
   * показ не открывается (SV-гейт дока) — иначе пузыри доизмерялись бы уже на
   * экране (видимый сдвиг: «элементы появляются не сразу»). Кэш наполняют
   * срочная полоса хоста замеров и сами ячейки — опрашиваем дёшево (≤16
   * кэш-чтений раз в 32 мс); потолок — страховка от любого зависания.
   */
  useEffect(() => {
    if (!threadReady) return;
    if (threadWindowTextMeasuresWarm(decrypted)) {
      setListTextLayoutReady(true);
      return;
    }
    setListTextLayoutReady(false);
    const startedAt = Date.now();
    const timer = setInterval(() => {
      const capped = Date.now() - startedAt >= TEXT_LAYOUT_READY_CAP_MS;
      if (!capped && !threadWindowTextMeasuresWarm(decrypted)) return;
      clearInterval(timer);
      if (__DEV__ && capped) {
        console.log("[chat-open] потолок ожидания замеров текста — показ как есть");
      }
      setListTextLayoutReady(true);
    }, TEXT_LAYOUT_POLL_MS);
    return () => clearInterval(timer);
  }, [conversationUuid, decrypted, setListTextLayoutReady, threadReady]);

  /** Момент показа ленты (JS) — окно дев-трассировки осадки пузырей. */
  const revealedAtRef = useRef(0);
  const settleOffsetLogsRef = useRef(0);
  useEffect(() => {
    if (listRevealed && !listRevealedStaleRef.current) {
      revealedAtRef.current = Date.now();
      settleOffsetLogsRef.current = 0;
      markChatOpenStage("reveal", conversationUuid);
    } else if (!listRevealed) {
      revealedAtRef.current = 0;
    }
  }, [conversationUuid, listRevealed]);

  const reportInsertLiftSettle = useCallback((liftPx: number) => {
    const at = revealedAtRef.current;
    if (at <= 0) return;
    const dt = Date.now() - at;
    if (dt > 2000) return;
    console.log(
      `[chat-settle] insert-lift старт ${Math.round(liftPx)}px (+${dt}мс после reveal)`,
    );
  }, []);

  /**
   * Дев-ловушка ложного insertLift: по гварду createdAt лифт положен только
   * живым входящим, и запуск в первые секунды после показа — почти наверняка
   * «прыжок пузырей», о котором речь. Логируем только старт (0 → px).
   */
  // Гейт __DEV__ — внутри тела: функции должны стоять прямыми аргументами
  // хука, иначе babel-плагин Reanimated их не воркетизирует (краш UI-потока).
  // В release prepare сразу отдаёт null — реакция не срабатывает.
  useAnimatedReaction(
    () => {
      if (!__DEV__) return null;
      return insertLiftSv.value;
    },
    (cur, prev) => {
      if (!__DEV__ || cur === null || prev == null || cur === prev) return;
      if (prev === 0 && cur !== 0) runOnJS(reportInsertLiftSettle)(cur);
    },
    [reportInsertLiftSettle],
  );

  /**
   * Зеркала для стабильного onLoad-колбэка: тёплый быстрый путь читает
   * актуальные threadReady/decrypted без пересоздания колбэка на каждую волну.
   */
  const threadReadyRef = useRef(threadReady);
  threadReadyRef.current = threadReady;
  const decryptedRef = useRef(decrypted);
  decryptedRef.current = decrypted;

  /**
   * Наш «onLoad»: гейт listLoadedSv дока открывается, когда фактические
   * высоты ячеек (cellHeightsRef, по onLayout) закрывают вьюпорт от якоря.
   * Строки глубже видимого края не ждём — они монтируются после показа за
   * экраном, как и доклейка хвоста. Вызовы: из onLayout обёртки ячейки
   * (через ref — MenuCellRenderer мемоизирован без зависимостей) и из
   * эффекта ниже (пере-срез окна без новых layout-событий: listGapPx
   * устаканился, срез стал короче).
   */
  const maybeConfirmWindowMeasured = useCallback(() => {
    if (windowMeasuredUuidRef.current === conversationUuid) return;
    const window = listDataRef.current;
    if (window.length === 0) return;
    const measured = cellHeightsRef.current;
    // Тот же видимый диапазон, что у среза окна (зона дока — не вьюпорт),
    // но БЕЗ запаса: запас — буфер за краем, его замеры не влияют на кадр.
    const targetPx = Math.max(0, windowHeight - listGapPx);
    let coveredPx = 0;
    let windowClosedByHeights = false;
    for (const it of window) {
      const h = measured.get(it.message.messageUuid);
      // Строка видимого префикса ещё без layout — кадр не собран, ждём.
      if (h == null) {
        windowClosedByHeights = false;
        break;
      }
      coveredPx += h;
      windowClosedByHeights = true;
      if (coveredPx >= targetPx) break;
    }
    // Короткий тред: вьюпорт не закрыт, но все строки замерены — готово.
    if (!windowClosedByHeights) return;
    const preparing = isChatPushHoldingSlide() || benchRef.current;
    if (preparing) {
      // Сосед за краем onLayout не снимает. Кадр замера — один, без translateX.
      if (benchRef.current && !measureFrameRef.current) return;
      if (parkAvatarWaitRef.current) return;
      // Ростер группы ещё в пути: без него круги — инициалы, и FRI доезжает на слайде.
      if (isGroupChat && groupThread.members.length === 0 && groupThread.isLoading) return;
      parkAvatarWaitRef.current = true;
      markChatOpenStage("load", conversationUuid);
      onListLoad();
      const avatars = collectParkedAvatars(listDataRef.current);
      // Bitmap уже в cache первого кадра или круг уже снял onLoad. Файл в
      // индексе после рестарта этого не значит. Тап по закрытому окну слайд
      // стартует сразу, без второго reveal и без prefetch.
      if (parkedChatAvatarsReadyNow(avatars)) {
        windowMeasuredUuidRef.current = conversationUuid;
        benchCloseWarmRef.current = true;
        commitParkCarpet();
        return;
      }
      // Иначе ждём onLoad или prefetch в тот же cache. Потолок отпускает
      // показ, но такое закрытие не тёплое.
      const gen = parkedOpenGenRef.current;
      void finishParkedAvatarWarm(avatars).then((pace) => {
        if (parkedOpenGenRef.current !== gen) return;
        if (!isChatPushHoldingSlide() && !benchRef.current) return;
        if (benchRef.current && !measureFrameRef.current && pace !== "ready") {
          parkAvatarWaitRef.current = false;
          return;
        }
        windowMeasuredUuidRef.current = conversationUuid;
        benchCloseWarmRef.current = pace === "ready";
        // Ковёр и listRevealed в этом проходе, до runEnter. Вход — следующий
        // кадр после коммита, если палец уже поднят.
        commitParkCarpet();
      });
      return;
    }
    windowMeasuredUuidRef.current = conversationUuid;
    markChatOpenStage("load", conversationUuid);
    onListLoad();
    // Тёплый показ — в этом же JS-коммите, но только по уже собранной ленте:
    // высоты onLayout закрыли вьюпорт и замеры текста хвоста в кэше. Ковёр
    // до этого непрозрачный, фейд идёт opacity и не двигает ячейки.
    if (
      shouldRevealMeasuredWindow({
        windowClosedByHeights,
        threadReady: threadReadyRef.current,
        textMeasuresWarm: threadWindowTextMeasuresWarm(decryptedRef.current),
      })
    ) {
      revealListNow();
    }
  }, [
    collectParkedAvatars,
    conversationUuid,
    groupThread.isLoading,
    groupThread.members,
    isGroupChat,
    listGapPx,
    commitParkCarpet,
    onListLoad,
    peer.otherAvatarUuid,
    windowHeight,
  ]);
  const maybeConfirmWindowMeasuredRef = useRef(maybeConfirmWindowMeasured);
  maybeConfirmWindowMeasuredRef.current = maybeConfirmWindowMeasured;
  useEffect(() => {
    if (listDataWindow.length > 0) maybeConfirmWindowMeasured();
  }, [listDataWindow, maybeConfirmWindowMeasured]);
  useEffect(() => {
    // Очередь вернула слот yielded-окну. Инстанс тот же: снять ожидание кругов
    // прошлой попытки и перепроверить высоты — onLayout заново не придёт.
    if (!bench || benchAttempt === 0) return;
    parkAvatarWaitRef.current = false;
    maybeConfirmWindowMeasuredRef.current();
  }, [bench, benchAttempt]);
  useEffect(() => {
    // Слот снова в кадре замера после чужого слайда. Прерванный потолок
    // окно не закрыл — высоты перепроверяем на том же инстансе.
    if (!bench || !measureFrame || parkAvatarWaitRef.current) return;
    maybeConfirmWindowMeasuredRef.current();
  }, [bench, measureFrame]);

  /**
   * Ограничение сверху на ожидание. Расшифровка может не состояться вовсе —
   * при `blocked` (`!fscpReady`) строки остаются в `decrypting` навсегда, и без
   * этого лента не показалась бы никогда. На скамье дедлайн отдаёт слот
   * (`yielded`), не показывает; повтор слота заводит его заново.
   */
  useEffect(() => {
    const timer = setTimeout(() => {
      if (benchRef.current) {
        if (!listRevealedLiveRef.current) notifyChatWarmMeasureYielded(conversationUuid);
        return;
      }
      allowListReveal();
    }, LIST_REVEAL_DEADLINE_MS);
    return () => clearTimeout(timer);
  }, [allowListReveal, bench, benchAttempt, conversationUuid]);

  /**
   * Скроллит док: он единственный писатель офсета. Своей ручки скролла у ленты
   * нет намеренно — два писателя `contentOffset` дают борьбу за позицию.
   */
  const scrollToEnd = useCallback(
    (animated = true) => {
      if (listMessageCount === 0) return;
      pinListToBottom(animated);
      atBottomRef.current = true;
      setShowJumpToLatest(false);
    },
    [listMessageCount, pinListToBottom],
  );

  const onEndVisible = useCallback((visible: boolean) => {
    atBottomRef.current = visible;
    if (visible) setShowJumpToLatest(false);
  }, []);

  /**
   * Геометрия контент-контейнера перевёрнутой ленты (flip-пространство):
   *  - paddingTop — визуальный низ: зазор под доком (listGapPx). React-проп,
   *    а не inset KCSV: animatedProps-инсет терялся на React-коммитах FlashList
   *    (лента вставала вплотную к доку — «прыжок» в кадре показа);
   *  - paddingBottom — визуальный верх над самым старым сообщением: столько же,
   *    сколько marginBottom пузыря до линии compose.
   */
  const listContentStyle = useMemo(
    () => ({
      paddingTop: listGapPx,
      paddingBottom: floraMessages.bubbleRowGap,
    }),
    [listGapPx],
  );

  const renderScrollComponent = useCallback(
    (props: ScrollViewProps) => (
      <ChatScrollView
        {...props}
        offset={kgaOffsetRef.current}
        // Ноль: зазор дока — paddingTop контент-контейнера (listGapPx), а не
        // inset KCSV. Инсет жил в animatedProps, и React-коммиты FlashList
        // затирали его нативное значение — «прыжок пузырей» в кадре показа.
        extraContentPadding={listInsetZeroSv}
        freeze={freezeListSv}
        animatedRef={listAnimatedRef}
        scrollOffsetSv={listScrollOffsetSv}
        // Математика KCSV перевёрнутой ленты: «конец» — офсет у нуля.
        inverted
      />
    ),
    [freezeListSv, listAnimatedRef, listInsetZeroSv, listScrollOffsetSv],
  );

  // До paint (паритет Web useLayoutEffect): иначе после idle первый кадр без
  // counter-lift, а withTiming часто «оживает» только на жест.
  useLayoutEffect(() => {
    if (!threadReady || listMessageCount === 0) return;
    if (!scrollTrackingReadyRef.current) {
      // Посев из ПОЛНОЙ истории (`decrypted`), не из отфильтрованного listData:
      // чужие decrypting-строки в listData скрыты, и посев по нему считал бы
      // старую историю «входящими», когда фоновые волны расшифровки доводят её
      // до терминала, — insertLift + pin на каждую волну, лента дёргалась и
      // мигала при открытии длинных чатов.
      const keys: string[] = [];
      const ids = new Set<string>();
      let newestCreatedAt = "";
      for (const row of decrypted) {
        keys.push(row.clientMessageKey ?? row.messageUuid);
        ids.add(row.messageUuid);
        // Отсечка — только по серверным createdAt: у оптимистичных строк время
        // локальных часов, и при их уходе вперёд отсечка глотала бы живые входящие.
        if (row.sendStatus !== "sending" && row.createdAt > newestCreatedAt) {
          newestCreatedAt = row.createdAt;
        }
      }
      seedHydratedKeys(keys);
      seenMessageIdsRef.current = ids;
      seedNewestCreatedAtRef.current = newestCreatedAt;
      scrollTrackingReadyRef.current = true;
      return;
    }

    const seen = seenMessageIdsRef.current;
    const seedNewestCreatedAt = seedNewestCreatedAtRef.current;
    let incomingLiftPx = 0;
    let anyLiveNew = false;
    const newlyPeerUuids = new Set<string>();
    forEachThreadListMessage(listData, (row) => {
      // Ack исходящего меняет uuid на серверный; clientMessageKey уже в seen —
      // это не новое сообщение (иначе гонка с добавлением uuid в onSend).
      if (seen.has(row.messageUuid) || seen.has(row.clientMessageKey ?? "")) {
        seen.add(row.messageUuid);
        return;
      }
      seen.add(row.messageUuid);
      rememberClientMessageKey(
        row.messageUuid,
        row.clientMessageKey ?? row.messageUuid,
      );
      // Не новее посева — дорасшифрованная/дозагруженная история: без lift/плашки.
      if (row.createdAt <= seedNewestCreatedAt) {
        seedHydratedKeys([row.clientMessageKey ?? row.messageUuid]);
        return;
      }
      anyLiveNew = true;
      // Исходящие уже крутят insertLift в onSend; здесь — только peer delta.
      if (!row.isFromMe) {
        newlyPeerUuids.add(row.messageUuid);
        markBirthPending(row.clientMessageKey ?? row.messageUuid);
        incomingLiftPx += estimateRowInsertLiftPx(row, peerLiftCtx);
      }
    });
    if (!anyLiveNew) return;
    // Вне якоря приход строк позицию не трогает — только плашка (у якоря есть
    // допуск CHAT_AT_BOTTOM_THRESHOLD_PX(), строка внутри него ушла бы под док).
    if (!atBottomRef.current) {
      setShowJumpToLatest(true);
      return;
    }
    // pin + lift в одном layout-кадре (как Web runInsertLift).
    pinListToBottom(false);
    setShowJumpToLatest(false);
    if (incomingLiftPx > 0) {
      // Hold только при append в уже видимую группу; новая группа — аватар
      // едет вместе с сообщением (без контр-transform).
      const holdAvatar = shouldHoldTrailingPeerAvatar(
        trailingPeerRunMessages(listData),
        newlyPeerUuids,
      );
      playChatListInsertLift(
        insertLiftSv,
        incomingLiftPx,
        holdAvatar ? peerAvatarHoldSv : undefined,
      );
    }
  }, [
    decrypted,
    insertLiftSv,
    listData,
    listMessageCount,
    peerAvatarHoldSv,
    peerLiftCtx,
    pinListToBottom,
    threadReady,
  ]);


  useEffect(() => {
    if (Platform.OS !== "android") return;
    const sub = BackHandler.addEventListener("hardwareBackPress", () => {
      if (isGroupChat && groupThread.membersOpen) {
        groupThread.setMembersOpen(false);
        return true;
      }
      if (emojiAccessoryActive) {
        closeEmoji();
        return true;
      }
      if (keyboardOpen) {
        dismissKeyboard();
        return true;
      }
      if (emojiPanelMounted) {
        // Хвост перехода (панель ещё дотлевает под клавиатурой) — закрыть.
        closeEmoji();
        return true;
      }
      if (menuTarget) {
        closeMessageMenu();
        return true;
      }
      // Оболочки ещё нет: back отменяет слайд и не пушит маршрут.
      if (abortChatPushBeforeShell()) return true;
      return false;
    });
    return () => sub.remove();
  }, [
    emojiAccessoryActive,
    emojiPanelMounted,
    groupThread.membersOpen,
    groupThread.setMembersOpen,
    isGroupChat,
    keyboardOpen,
    closeEmoji,
    dismissKeyboard,
    menuTarget,
    closeMessageMenu,
  ]);

  const onScroll = useCallback(
    (event: NativeSyntheticEvent<NativeScrollEvent>) => {
      const { contentOffset } = event.nativeEvent;
      // Лента перевёрнута: последнее сообщение стоит на якоре (офсет 0), а не
      // в конце контента. Порог отсчитывается от якоря.
      const distanceFromAnchor = contentOffset.y - chatListAnchorOffset();
      if (__DEV__) {
        // Осадка офсета после показа: лента обязана стоять на якоре; любой
        // сдвиг в первые секунды — «прыжок» и есть. Первые 6 событий на показ.
        const at = revealedAtRef.current;
        if (
          at > 0 &&
          Date.now() - at < 2000 &&
          Math.abs(distanceFromAnchor) > 1 &&
          settleOffsetLogsRef.current < 6
        ) {
          settleOffsetLogsRef.current += 1;
          console.log(
            `[chat-settle] scroll-offset ${Math.round(distanceFromAnchor)}px от якоря ` +
              `(+${Date.now() - at}мс после reveal)`,
          );
        }
      }
      const atBottom = distanceFromAnchor <= CHAT_AT_BOTTOM_THRESHOLD_PX();
      atBottomRef.current = atBottom;
      // Здесь прижатие только включаем. Снять его может лишь жест — иначе
      // промежуточный кадр собственной коррекции низа отменил бы коррекцию.
      if (atBottom) setListPinned(true);
      onEndVisible(atBottom);
      if (shouldCloseMessageMenuOnListMotion("offset-change")) {
        closeMessageMenu();
      }
    },
    [closeMessageMenu, onEndVisible, setListPinned],
  );

  /**
   * Скролл открытого треда глушит очередь скамьи: коммит чужого FlashList не
   * должен попасть в кадры жеста. Скамья и парковка жестов не получают.
   */
  const threadScrollBusy = useMemo(
    () =>
      createScrollBusyTracker({
        setBusy: (busy) => setChatWarmScrollBusy(warmGateOwner, busy),
        schedule: (run, ms) => {
          const timer = setTimeout(run, ms);
          return () => clearTimeout(timer);
        },
      }),
    [warmGateOwner],
  );
  useEffect(() => () => threadScrollBusy.dispose(), [threadScrollBusy]);

  /** Программные скроллы дока drag-событий не порождают — снимает только палец. */
  const onScrollBeginDrag = useCallback(() => {
    threadScrollBusy.beginDrag();
    setListPinned(false);
    if (shouldCloseMessageMenuOnListMotion("user-drag")) {
      closeMessageMenu();
    }
  }, [closeMessageMenu, setListPinned, threadScrollBusy]);
  const onScrollEndDrag = useCallback(
    (event: NativeSyntheticEvent<NativeScrollEvent>) => {
      threadScrollBusy.endDrag(event.nativeEvent.velocity?.y ?? 0);
    },
    [threadScrollBusy],
  );
  const onMomentumScrollBegin = useCallback(() => {
    threadScrollBusy.momentumBegin();
  }, [threadScrollBusy]);
  const onMomentumScrollEnd = useCallback(() => {
    threadScrollBusy.momentumEnd();
  }, [threadScrollBusy]);

  const copyMessageContent = useCallback(async (previewText: string) => {
    const ok = await copyTextToClipboard(previewText);
    if (!ok) {
      Alert.alert(
        "Копирование",
        "Буфер обмена недоступен. Пересоберите dev-client: npm run install:android:debug с флагом -ReplaceExisting.",
      );
    }
  }, []);

  const beginReplyToMessage = useCallback(
    (message: ThreadBubbleItem) => {
      const draft = replyDraftFromMessage(message, peerDisplayName);
      if (!draft) return;
      closeMessageMenu();
      setReplyTo(draft);
      closeEmoji();
      composeRef.current?.focusInput();
    },
    [closeEmoji, closeMessageMenu, peerDisplayName],
  );

  const handleDeleteMessage = useCallback(
    (messageUuid: string) => {
      closeMessageMenu();
      if (!conversationUuid) return;
      Alert.alert("Удалить сообщение?", "Сообщение исчезнет у обоих участников.", [
        { text: "Отмена", style: "cancel" },
        {
          text: "Удалить",
          style: "destructive",
          onPress: () => {
            void (async () => {
              try {
                await apiDeleteMessage(conversationUuid, messageUuid);
                const queryKey = ["messages", conversationUuid, otherUserUuid || ""] as const;
                queryClient.setQueryData(
                  queryKey,
                  (old: { items: MsgMessageDto[]; nextCursor: string | null } | undefined) => {
                    if (!old) return old;
                    const items = old.items.filter((m) => m.messageUuid !== messageUuid);
                    messageThreadCache.set(conversationUuid, items);
                    return { ...old, items };
                  },
                );
                void queryClient.invalidateQueries({ queryKey: ["conversations"] });
              } catch (e) {
                Alert.alert(
                  "Ошибка",
                  e instanceof Error ? e.message : "Не удалось удалить сообщение.",
                );
              }
            })();
          },
        },
      ]);
    },
    [closeMessageMenu, conversationUuid, otherUserUuid, queryClient],
  );

  const dismissReportMessageModal = useCallback(() => {
    if (reportBusy) return;
    setPendingReportMessage(null);
    setReportError(null);
  }, [reportBusy]);

  const beginReportMessage = useCallback((message: ThreadBubbleItem) => {
    setReportError(null);
    setPendingReportMessage(message);
  }, []);

  const handleConfirmReportMessage = useCallback(
    async (category: FrankingReportCategory) => {
      const message = pendingReportMessage;
      const peer = otherUserUuid?.trim();
      const viewerUserUuid = me?.userUuid?.trim();
      const material = fscpMaterial;
      const dto = messages.find((row) => row.messageUuid === message?.messageUuid);
      const wire = dto?.encryptedPayload?.trim();
      if (!message || !peer || !viewerUserUuid || !material || !dto || !wire) return;
      setReportBusy(true);
      setReportError(null);
      try {
        await submitFrankingMessageReport({
          category,
          persistedMessageUuid: message.messageUuid,
          wire,
          viewerUserUuid,
          agreementPrivateKey: material.agreementPrivateKey,
          serverFrankReceipt: dto.serverFrankReceipt ?? null,
          frankTagBase64Url: dto.frankTagBase64Url ?? null,
          localMaterial: material,
        });
        setPendingReportMessage(null);
      } catch (e) {
        setReportError(frankingReportUserError(e));
      } finally {
        setReportBusy(false);
      }
    },
    [fscpMaterial, me?.userUuid, messages, otherUserUuid, pendingReportMessage],
  );

  const canReportThreadMessage = useCallback(
    (message: ThreadBubbleItem) => {
      const dto = messages.find((row) => row.messageUuid === message.messageUuid);
      return (
        Boolean(otherUserUuid) &&
        canReportMessage({
          isFromMe: message.isFromMe,
          isGroupChat,
          sendStatus: message.sendStatus,
          decryptState: message.decryptState,
          frankTagBase64Url: dto?.frankTagBase64Url,
          wire: dto?.encryptedPayload,
          hasServerFrankReceipt: Boolean(dto?.serverFrankReceipt),
        })
      );
    },
    [isGroupChat, messages, otherUserUuid],
  );

  /**
   * Обработчик тапа по пузырю обязан быть НАВСЕГДА стабильным: он уходит в
   * memo-пузыри как prop, и смена identity (клавиатура, замеры фида) вела к
   * перерисовке всей ленты. Живые значения читаются через ref в момент тапа.
   */
  const onMessagePressImplRef = useRef<
    (message: ThreadBubbleItem, anchor: BubbleAnchorRect) => void
  >(() => undefined);
  onMessagePressImplRef.current = (message, anchor) => {
    setMenuTarget((prev) => {
      if (prev) return null;
      const canDelete =
        !isGroupChat && message.isFromMe && message.sendStatus !== "sending";
      const canReport = canReportThreadMessage(message);
      const panelHeight = estimateMenuPanelHeight(message.isFromMe, canDelete, canReport);
      const allowBottomClamp = !keyboardOpen;
      const fit = lockMenuFit({
        visualTop: anchor.visualTop,
        visualBottom: anchor.visualBottom,
        pressWindowY: anchor.originY,
        feedTopY,
        feedBottomY,
        windowHeight,
        panelHeight,
        menuGap: floraMessages.bubbleMenuGap,
        feedInset: floraMessages.bubbleMenuFeedInset,
        allowBottomClamp,
      });
      return {
        message,
        anchor,
        placement: fit.placement,
        shiftY: fit.shiftY,
        panelHeight: panelHeight + MENU_ROW_HEIGHT_PX(),
        feedTopY,
      };
    });
    closeEmoji();
    dismissKeyboard();
  };
  const onMessagePress = useCallback(
    (message: ThreadBubbleItem, anchor: BubbleAnchorRect) =>
      onMessagePressImplRef.current(message, anchor),
    [],
  );

  /**
   * Ключ trailing peer-run'а (у якоря) — отдельной строкой, а не чтением
   * listData внутри renderMessage: зависимость от всего массива меняла
   * identity renderItem на каждой волне расшифровки/доклейке окна, и
   * FlashList перерендеривал все смонтированные ячейки.
   */
  const trailingPeerGroupKey =
    listData[0]?.kind === "peer" ? listData[0].groupKey : null;

  const renderMessage = useCallback(
    ({ item }: { item: ThreadListItem }) => {
      if (__DEV__) noteChatOpenCellRender(conversationUuid);
      // Обратный переворот строки: лента перевёрнута целиком (см. listInverted).
      if (item.kind === "peer") {
        // Хвост trailing run'а (у якоря) — hold avatar на insertLift.
        const isTrailingTail = item.isGroupTail && item.groupKey === trailingPeerGroupKey;
        return (
          <View style={styles.rowInverted}>
            <ChatPeerMessageRow
              message={item.message}
              showAvatar={item.isGroupTail}
              peer={peer}
              groupMembers={isGroupChat ? groupThread.members : undefined}
              onPress={onMessagePress}
              holdAvatarStyle={isTrailingTail ? peerAvatarHoldStyle : undefined}
            />
          </View>
        );
      }

      const message = item.message;
      const clientKey = message.clientMessageKey ?? message.messageUuid;
      return (
        <View style={styles.rowInverted}>
          <ChatMessageBirthHost clientMessageKey={clientKey}>
            <ChatMessageBubble
              message={message}
              peer={peer}
              showPeerAvatar={false}
              isPeerIndented={false}
              onPress={onMessagePress}
            />
          </ChatMessageBirthHost>
        </View>
      );
    },
    [
      conversationUuid,
      groupThread.members,
      isGroupChat,
      onMessagePress,
      peer,
      peerAvatarHoldStyle,
      trailingPeerGroupKey,
    ],
  );

  /**
   * Пикер уходит в чужое activity — экран может быть размонтирован (слот
   * скамьи), и страховка не должна стрелять по мёртвому дереву.
   */
  useEffect(
    () => () => {
      if (pickStuckTimerRef.current != null) {
        clearTimeout(pickStuckTimerRef.current);
        pickStuckTimerRef.current = null;
      }
    },
    [],
  );

  const onPickImages = useCallback(async () => {
    if (!canSend()) return;
    // Второй тап по «+», пока пикер уже открывается, — это второй запуск
    // activity и гонка результатов; на возврате она читается как зависание.
    if (pickerBusyRef.current) return;
    // Пикер — отдельная activity. Запускать её в середине входного слайда
    // нельзя: пауза activity прерывает withTiming входа, маршрут не пушится,
    // и тред остаётся в фазе playing с недоехавшим progress. Проверяем именно
    // идущий слайд: сброшенный извне progress при открытом маршруте (возврат
    // из activity, полный экран без парковки) — не повод глушить «+» навсегда.
    if (getChatPushSliding() && chatPushProgress.value < 1) return;
    pickerBusyRef.current = true;
    const pickGeneration = pickGenerationRef.current + 1;
    pickGenerationRef.current = pickGeneration;
    // Показанную ленту пикер возвращает уже видимой: если после возврата она
    // окажется скрытой, это потерянный кадр, а не новый тред. Непоказанный
    // тред ведёт обычный путь показа со своим watchdog'ом.
    listRevealedAtPickRef.current = listRevealed;
    // Пока пикер на экране, аварийные сбросы поверхности (фокус списка,
    // stale-shell pop) молчат: возврат не должен застать снятый маршрут.
    beginChatPickActivity();
    // Метка на диск: если система выгрузит процесс, холодный старт вернёт
    // этот чат по ней (см. ChatSurfaceRestorer).
    markChatPickPending(conversationUuid);
    // Страховка от потерянного activity-result: кнопка «+» не должна остаться
    // мёртвой до перезапуска приложения.
    pickStuckTimerRef.current = setTimeout(() => {
      pickStuckTimerRef.current = null;
      if (pickGenerationRef.current !== pickGeneration) return;
      pickerBusyRef.current = false;
      clearChatPickPending();
      abandonChatPickActivity();
      recoverSurface(listRevealedAtPickRef.current);
    }, CHAT_PICK_ACTIVITY_STUCK_MS);
    // Гасим IME (и снимаем фокус с поля), панель до запуска пикера, иначе
    // окно и клавиатура возвращаются в рассогласованном состоянии и док
    // остаётся ниже своего места.
    composeRef.current?.blurInput();
    dismissKeyboard();
    closeEmoji();
    try {
      const error = await pickImages();
      if (error) Alert.alert("Фото", error);
    } catch (err) {
      // Unhandled rejection в release не виден и оставляет пустой экран без
      // объяснения — показываем причину обычным Alert.
      Alert.alert("Фото", err instanceof Error ? err.message : "Не удалось открыть галерею.");
    } finally {
      if (pickStuckTimerRef.current != null) {
        clearTimeout(pickStuckTimerRef.current);
        pickStuckTimerRef.current = null;
      }
      // Результат прошлого пикера, чью страховку уже снял таймер: его возврат
      // не имеет права снимать флаги нового пикера.
      if (pickGenerationRef.current !== pickGeneration) return;
      // Пикер вернулся: метка больше не нужна, холодному старту восстанавливать
      // нечего.
      clearChatPickPending();
      pickerBusyRef.current = false;
      // Возврат из activity: финальный move IME мог не дойти, а система могла
      // восстановить клавиатуру. Повторно гасим панель и IME и ставим док в
      // idle — иначе он висит под клавиатурой до следующей ручной анимации.
      closeEmoji();
      settleKeyboardIdle();
      // Поверхность треда могла быть сброшена, пока activity была в фоне.
      // Маршрут чинит ChatSurfaceRestorer; здесь — progress/хиты и показ ленты:
      // UI-цикл reveal в паузе мог не доехать и оставить пузыри под ковром.
      if (getChatPushOverlay() != null && !isChatPushExiting()) repairChatPushSurface();
      recoverSurface(listRevealedAtPickRef.current);
      // Последним: отложенный выход из чата (404/403 за время пикера) обязан
      // идти после ремонта поверхности.
      endChatPickActivity();
    }
  }, [
    canSend,
    closeEmoji,
    conversationUuid,
    dismissKeyboard,
    listRevealed,
    pickImages,
    recoverSurface,
    settleKeyboardIdle,
  ]);

  // Голосовой режим закрывает панель эмодзи (closeEmoji); клавиатуру явно не трогаем.
  // Инпут остаётся смонтированным и сфокусированным (ChatComposeField прячет его).
  const onStartVoice = useCallback(async () => {
    if (!canSend()) return;
    if (!isGroupChat && !otherUserUuid) return;
    typingEmitterRef.current?.stop();
    closeEmoji();
    enterVoiceMode();
    await voiceRecorder.start();
  }, [canSend, closeEmoji, enterVoiceMode, isGroupChat, otherUserUuid, voiceRecorder]);

  const onDiscardVoice = useCallback(async () => {
    await voiceRecorder.discard();
    clearVoiceDraft();
  }, [clearVoiceDraft, voiceRecorder]);

  const stopVoiceRef = useRef(voiceRecorder.stop);
  stopVoiceRef.current = voiceRecorder.stop;

  const onStopVoice = useCallback(() => {
    void stopVoiceRef.current();
  }, []);

  const onSendVoice = useCallback(async () => {
    if (!conversationUuid || !me?.userUuid || !voiceDraft) return;
    if (!isGroupChat && !otherUserUuid) return;
    if (!canSendVoice || voiceDraft.transcoding || voiceDraft.transcodeError) return;
    if (!canSend()) return;
    const material = useFscpStore.getState().material;
    if (!material) return;

    const sourceUri = voiceDraft.uri;
    const contentType = voiceDraft.contentType;
    const durationMs = voiceDraft.durationMs;
    const waveform = voiceDraft.waveform;
    const activeReply = replyTo;
    const clientMessageKey = floraNewUuid();
    const provisionalAssetUuid = floraNewUuid();

    registerPendingVoiceUri(provisionalAssetUuid, sourceUri);
    const optimisticBlocks: FscpMessageBlock[] = [
      provisionalVoiceBlock({
        assetUuid: provisionalAssetUuid,
        durationMs,
        waveform,
        contentType,
      }),
    ];

    typingEmitterRef.current?.stop();
    setSending(true);
    await voiceRecorder.discard();
    clearVoiceDraft();
    setReplyTo(null);
    setDeleteBarHeightPx(0);
    atBottomRef.current = true;

    if (isGroupChat) {
      try {
        const voiceBlock = await uploadPreparedMessageVoice({
          uploadTarget: { kind: "group", conversationUuid },
          sourceUri,
          contentType,
          durationMs,
          waveform,
        });
        registerPendingVoiceUri(voiceBlock.assetUuid, sourceUri);
        clearPendingVoiceUri(provisionalAssetUuid);
        const result = await groupThread.sendBlocks([voiceBlock], {
          voiceAssetUuids: [voiceBlock.assetUuid],
          replyTo: activeReply ?? undefined,
          onPending: (key) => {
            seenMessageIdsRef.current.add(key);
            pinListToBottom(false);
            playChatListInsertLift(insertLiftSv, estimateBlocksInsertLiftPx([voiceBlock], outgoingLiftCtx));
          },
        });
        if (result.ok) seenMessageIdsRef.current.add(result.clientMessageKey);
      } catch (err) {
        clearPendingVoiceUri(provisionalAssetUuid);
        const message = err instanceof Error ? err.message : "Не удалось отправить голосовое";
        Alert.alert("Отправка", message);
      } finally {
        setSending(false);
      }
      return;
    }

    insertOptimisticOutgoingThreadMessage({
      queryClient,
      conversationUuid,
      otherUserUuid: otherUserUuid!,
      senderUserUuid: me.userUuid,
      clientMessageKey,
      blocks: optimisticBlocks,
      replyTo: activeReply ?? undefined,
    });
    seenMessageIdsRef.current.add(clientMessageKey);
    pinListToBottom(false);
    playChatListInsertLift(insertLiftSv, estimateBlocksInsertLiftPx(optimisticBlocks, outgoingLiftCtx));

    try {
      const peerKey = await apiGetUserE2ePublicKey(otherUserUuid!);
      if (!peerKey.publicKeyBase64) throw new Error("У собеседника нет E2E-ключа");

      const voiceBlock = await uploadPreparedMessageVoice({
        toUserUuid: otherUserUuid!,
        sourceUri,
        contentType,
        durationMs,
        waveform,
      });

      registerPendingVoiceUri(voiceBlock.assetUuid, sourceUri);
      clearPendingVoiceUri(provisionalAssetUuid);

      const wire = await buildBlocksMessageWire({
        senderUserUuid: me.userUuid,
        receiverUserUuid: otherUserUuid!,
        material,
        receiverAgreementPublicKeyBase64: peerKey.publicKeyBase64,
        blocks: [voiceBlock],
        replyTo: activeReply ?? undefined,
      });
      const encryptedPushPreviews = await buildEncryptedPushPreviews({
        wire,
        recipientUserUuid: otherUserUuid!,
        senderSigningPrivateKey: material.signingPrivateKey,
        blocks: [voiceBlock],
      });
      const sent = await sendTextMessage({
        conversationUuid,
        wire,
        attachments: { voiceAssetUuids: [voiceBlock.assetUuid] },
        encryptedPushPreviews,
      });
      replaceOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid: otherUserUuid!,
        senderUserUuid: me.userUuid,
        clientMessageKey,
        sent,
        wire,
        blocks: [voiceBlock],
        replyTo: activeReply ?? undefined,
      });
      seenMessageIdsRef.current.add(sent.messageUuid);
      setMenuTarget((prev) => {
        if (!prev || prev.message.messageUuid !== clientMessageKey) return prev;
        return {
          ...prev,
          message: {
            ...prev.message,
            messageUuid: sent.messageUuid,
            clientMessageKey,
            sendStatus: undefined,
          },
        };
      });
      void queryClient.invalidateQueries({ queryKey: ["conversations"] });
    } catch (err) {
      removeOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid: otherUserUuid!,
        clientMessageKey,
      });
      clearPendingVoiceUri(provisionalAssetUuid);
      const message = err instanceof Error ? err.message : "Не удалось отправить голосовое";
      Alert.alert("Отправка", message);
    } finally {
      setSending(false);
    }
  }, [
    canSend,
    canSendVoice,
    clearVoiceDraft,
    conversationUuid,
    groupThread,
    isGroupChat,
    me?.userUuid,
    otherUserUuid,
    outgoingLiftCtx,
    pinListToBottom,
    queryClient,
    replyTo,
    setDeleteBarHeightPx,
    insertLiftSv,
    voiceDraft,
    voiceRecorder,
  ]);

  useEffect(() => {
    if (isGroupChat || !conversationUuid || !otherUserUuid) {
      typingEmitterRef.current?.dispose();
      typingEmitterRef.current = null;
      return undefined;
    }
    const conv = conversationUuid;
    const other = otherUserUuid;
    const emitter = createTypingEmitter({
      postTyping: (isTyping) => apiPostTyping(conv, isTyping, other),
      onTrueHeartbeat: () => {
        if (AppState.currentState !== "active") return;
        return apiPresenceHeartbeat();
      },
    });
    typingEmitterRef.current?.dispose();
    typingEmitterRef.current = emitter;
    return () => {
      emitter.dispose();
      if (typingEmitterRef.current === emitter) typingEmitterRef.current = null;
    };
  }, [conversationUuid, isGroupChat, otherUserUuid]);

  useEffect(() => {
    if (voiceMode === "voice") {
      typingEmitterRef.current?.stop();
    }
  }, [voiceMode]);

  /** Текущий текст поля без поднятия состояния в экран — нужен для возврата черновика. */
  const composeTextRef = useRef("");
  const onComposeTextChange = useCallback((text: string) => {
    composeTextRef.current = text;
    typingEmitterRef.current?.onText(text);
  }, []);
  /**
   * One v2 text-send adapter per screen mount. The runtime host is resolved on every call,
   * so a host that starts later still serves the same adapter, and a retry after a failed
   * start needs no re-creation.
   */
  const v2DmSendRef = useRef<ReturnType<typeof createV2DmSend> | null>(null);
  const getV2DmSend = () => {
    let v2Send = v2DmSendRef.current;
    if (v2Send === null) {
      v2Send = createV2DmSend({
        enabled: () => floraV2Runtime.host() !== null,
        resolveSenderDeviceUuid: (owner) =>
          resolveActiveDeviceUuid({
            ownerUserUuid: owner,
            host: () => floraV2Runtime.host(),
          }),
        sendMessage: (params) => {
          const host = floraV2Runtime.host();
          if (!host) throw new Error("FCS-2 runtime is not available.");
          return createV2TextSendMessage(host, {
            captureHistory: captureV2HistoryBackupPlaintext,
          }).sendMessage(params);
        },
      });
      v2DmSendRef.current = v2Send;
    }
    return v2Send;
  };

  const onSend = async (draft: string) => {
    if (sending) return;
    const trimmed = draft.trim();
    /**
     * Снимок поля на момент тапа: текст и полоса очищаются сразу, а сбой
     * отправки возвращает черновик.
     */
    const imageDrafts = composeImages;
    const restoreClearedImages = () => {
      if (imageDrafts.length === 0) return;
      if (composeThreadUuidRef.current !== conversationUuid) return;
      restoreImages(imageDrafts);
    };
    const restoreClearedText = () => {
      if (draft.length === 0) return;
      if (composeThreadUuidRef.current !== conversationUuid) return;
      // Пока сообщение летело, пользователь мог начать новое — его текст не трогаем.
      if (composeTextRef.current.length > 0) return;
      composeRef.current?.setText(draft);
    };

    if (isGroupChat) {
      if (!conversationUuid || !me?.userUuid) return;
      if (!trimmed && composeImages.length === 0) return;
      if (hasPendingPrepare) return;
      if (!canSend() || !useFscpStore.getState().material) {
        setUnlockOpen(true);
        Alert.alert(
          "Шифрование",
          "Нужно разблокировать ключи шифрования, чтобы писать в группу.",
        );
        return;
      }
      const imageSnapshot = composeImages.map((image) => ({
        uri: image.uri,
        contentType: image.contentType,
      }));
      const activeReply = replyTo;
      setSending(true);
      atBottomRef.current = true;
      /* Поле и полоса уходят на «Отправить», а не по факту доставки: ожидание
         сети внизу читается как «сообщение не отправилось». */
      if (imageDrafts.length > 0) clearImages();
      if (draft.length > 0) composeRef.current?.clearText();
      try {
        if (imageSnapshot.length === 0) {
          const result = await groupThread.sendText(trimmed, {
            replyTo: activeReply ?? undefined,
            onPending: (clientMessageKey) => {
              seenMessageIdsRef.current.add(clientMessageKey);
              pinListToBottom(false);
              playChatListInsertLift(
                insertLiftSv,
                estimateBlocksInsertLiftPx([{ kind: "text", body: trimmed }], outgoingLiftCtx),
              );
            },
          });
          if (result.ok) {
            setReplyTo(null);
            setDeleteBarHeightPx(0);
          } else {
            restoreClearedText();
          }
          return;
        }
        const blocks: FscpMessageBlock[] = [];
        const imageAssetUuids: string[] = [];
        if (trimmed) blocks.push({ kind: "text", body: trimmed });
        for (const image of imageSnapshot) {
          const uploaded = await uploadPreparedMessageImage({
            uploadTarget: { kind: "group", conversationUuid },
            prepared: {
              uri: image.uri,
              contentType: image.contentType,
              fileName: "photo.jpg",
            },
          });
          seedMessageImageUri(uploaded.assetUuid, image.uri);
          blocks.push(uploaded);
          imageAssetUuids.push(uploaded.assetUuid);
        }
        if (blocks.length === 0) return;
        const result = await groupThread.sendBlocks(blocks, {
          imageAssetUuids,
          replyTo: activeReply ?? undefined,
          onPending: (clientMessageKey) => {
            seenMessageIdsRef.current.add(clientMessageKey);
            pinListToBottom(false);
            playChatListInsertLift(insertLiftSv, estimateBlocksInsertLiftPx(blocks, outgoingLiftCtx));
          },
        });
        if (result.ok) {
          setReplyTo(null);
          setDeleteBarHeightPx(0);
        } else {
          restoreClearedImages();
          restoreClearedText();
        }
      } catch (err) {
        restoreClearedImages();
        restoreClearedText();
        const message = err instanceof Error ? err.message : "Не удалось отправить сообщение";
        Alert.alert("Отправка", message);
      } finally {
        setSending(false);
      }
      return;
    }

    if (!conversationUuid || !me?.userUuid || !otherUserUuid) return;
    if (!trimmed && composeImages.length === 0) return;

    const imageSnapshot = composeImages.map((image) => ({
      uri: image.uri,
      contentType: image.contentType,
    }));
    const activeReply = replyTo;
    const clientMessageKey = floraNewUuid();
    /* v2 needs no v1 material, so a text DM attempts it before the v1 gates. */
    const v2First =
      trimmed.length > 0 && composeImages.length === 0 && floraV2Runtime.host() !== null;
    if (!v2First) {
      if (!canSend() || hasPendingPrepare) return;
      if (!useFscpStore.getState().material) return;
    }
    /* Set while the v2 attempt owns the optimistic row; the legacy path below
       reuses that row only when v2 rejected the wire suite alone. */
    let optimisticReady = false;

    if (v2First) {
      const v2Blocks: FscpMessageBlock[] = [{ kind: "text", body: trimmed }];
      typingEmitterRef.current?.stop();
      setSending(true);
      atBottomRef.current = true;
      insertOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid,
        senderUserUuid: me.userUuid,
        clientMessageKey,
        blocks: v2Blocks,
        replyTo: activeReply ?? undefined,
      });
      optimisticReady = true;
      seenMessageIdsRef.current.add(clientMessageKey);
      pinListToBottom(false);
      playChatListInsertLift(insertLiftSv, estimateBlocksInsertLiftPx(v2Blocks, outgoingLiftCtx));
      if (draft.length > 0) composeRef.current?.clearText();

      try {
        const clientCreatedAt = new Date().toISOString();
        const outcome = await getV2DmSend().send({
          ownerUserUuid: me.userUuid,
          conversationUuid,
          recipientUserUuid: otherUserUuid,
          text: trimmed,
          messageUuid: clientMessageKey,
          messageKeyId: floraNewUuid(),
          clientCreatedAt,
          replyTo: activeReply ?? undefined,
        });

        if (outcome.kind === "sent") {
          setReplyTo(null);
          setDeleteBarHeightPx(0);
          replaceOptimisticOutgoingThreadMessage({
            queryClient,
            conversationUuid,
            otherUserUuid,
            senderUserUuid: me.userUuid,
            clientMessageKey,
            sent: {
              messageUuid: outcome.messageUuid,
              createdAt: clientCreatedAt,
              encryptedForMe: outcome.encryptedForMe,
            },
            wire: outcome.encryptedForMe,
            blocks: v2Blocks,
            replyTo: activeReply ?? undefined,
          });
          seenMessageIdsRef.current.add(outcome.messageUuid);
          setMenuTarget((prev) => {
            if (!prev || prev.message.messageUuid !== clientMessageKey) return prev;
            return {
              ...prev,
              message: {
                ...prev.message,
                messageUuid: outcome.messageUuid,
                clientMessageKey,
                sendStatus: undefined,
              },
            };
          });
          void queryClient.invalidateQueries({ queryKey: ["conversations"] });
          return;
        }

        if (outcome.kind === "pending") {
          return;
        }

        if (outcome.kind === "rejected" && outcome.code !== "messaging.e2e.wire.unsupported_suite") {
          removeOptimisticOutgoingThreadMessage({
            queryClient,
            conversationUuid,
            otherUserUuid,
            clientMessageKey,
          });
          optimisticReady = false;
          restoreClearedText();
          Alert.alert("Отправка", outcome.message);
          return;
        }

        if (outcome.kind === "unsupported") {
          /* Clean rollback; the legacy path below inserts its own optimistic row. */
          removeOptimisticOutgoingThreadMessage({
            queryClient,
            conversationUuid,
            otherUserUuid,
            clientMessageKey,
          });
          optimisticReady = false;
          restoreClearedText();
        }
      } catch (err) {
        removeOptimisticOutgoingThreadMessage({
          queryClient,
          conversationUuid,
          otherUserUuid,
          clientMessageKey,
        });
        optimisticReady = false;
        restoreClearedText();
        const message = err instanceof Error ? err.message : "Не удалось отправить сообщение";
        Alert.alert("Отправка", message);
        return;
      } finally {
        setSending(false);
      }
    }

    const material = useFscpStore.getState().material;
    if (!canSend() || hasPendingPrepare || !material) {
      if (optimisticReady) {
        /* The suite rejection left the optimistic row; no legacy send follows. */
        removeOptimisticOutgoingThreadMessage({
          queryClient,
          conversationUuid,
          otherUserUuid,
          clientMessageKey,
        });
        restoreClearedText();
      }
      return;
    }

    const optimisticBlocks: FscpMessageBlock[] = [];
    if (trimmed) optimisticBlocks.push({ kind: "text", body: trimmed });
    for (const image of imageSnapshot) {
      const provisionalId = floraNewUuid();
      seedMessageImageUri(provisionalId, image.uri);
      optimisticBlocks.push(provisionalImageBlock(provisionalId, image.contentType));
    }
    if (optimisticBlocks.length === 0) return;

    typingEmitterRef.current?.stop();
    setSending(true);
    atBottomRef.current = true;

    if (!optimisticReady) {
      insertOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid,
        senderUserUuid: me.userUuid,
        clientMessageKey,
        blocks: optimisticBlocks,
        replyTo: activeReply ?? undefined,
      });
      seenMessageIdsRef.current.add(clientMessageKey);
      pinListToBottom(false);
      playChatListInsertLift(insertLiftSv, estimateBlocksInsertLiftPx(optimisticBlocks, outgoingLiftCtx));
    }
    /* Фото и текст уже в оптимистичной строке (локальные URI посеяны выше) —
       поле и полоса уходят сразу, не дожидаясь доставки. */
    if (imageDrafts.length > 0) clearImages();
    if (draft.length > 0) composeRef.current?.clearText();

    try {
      /* The v2 attempt above already ran for this text DM; never repeat it here. */
      if (!v2First && trimmed.length > 0 && composeImages.length === 0) {
        const v2Send = getV2DmSend();
        const clientCreatedAt = new Date().toISOString();
        const outcome = await v2Send.send({
          ownerUserUuid: me.userUuid,
          conversationUuid,
          recipientUserUuid: otherUserUuid,
          text: trimmed,
          messageUuid: clientMessageKey,
          messageKeyId: floraNewUuid(),
          clientCreatedAt,
          replyTo: activeReply ?? undefined,
        });

        if (outcome.kind === "sent") {
          setReplyTo(null);
          setDeleteBarHeightPx(0);
          replaceOptimisticOutgoingThreadMessage({
            queryClient,
            conversationUuid,
            otherUserUuid,
            senderUserUuid: me.userUuid,
            clientMessageKey,
            sent: {
              messageUuid: outcome.messageUuid,
              createdAt: clientCreatedAt,
              encryptedForMe: outcome.encryptedForMe,
            },
            wire: outcome.encryptedForMe,
            blocks: [{ kind: "text", body: trimmed }],
            replyTo: activeReply ?? undefined,
          });
          seenMessageIdsRef.current.add(outcome.messageUuid);
          setMenuTarget((prev) => {
            if (!prev || prev.message.messageUuid !== clientMessageKey) return prev;
            return {
              ...prev,
              message: {
                ...prev.message,
                messageUuid: outcome.messageUuid,
                clientMessageKey,
                sendStatus: undefined,
              },
            };
          });
          void queryClient.invalidateQueries({ queryKey: ["conversations"] });
          return;
        }

        if (outcome.kind === "pending") {
          return;
        }

        if (outcome.kind === "rejected" && outcome.code !== "messaging.e2e.wire.unsupported_suite") {
          removeOptimisticOutgoingThreadMessage({
            queryClient,
            conversationUuid,
            otherUserUuid,
            clientMessageKey,
          });
          restoreClearedText();
          Alert.alert("Отправка", outcome.message);
          return;
        }
      }

      const peerKey = await apiGetUserE2ePublicKey(otherUserUuid);
      if (!peerKey.publicKeyBase64) throw new Error("У собеседника нет E2E-ключа");

      const blocks: FscpMessageBlock[] = [];
      const imageAssetUuids: string[] = [];
      if (trimmed) blocks.push({ kind: "text", body: trimmed });
      for (let i = 0; i < imageSnapshot.length; i++) {
        const image = imageSnapshot[i]!;
        const uploaded = await uploadPreparedMessageImage({
          toUserUuid: otherUserUuid,
          prepared: {
            uri: image.uri,
            contentType: image.contentType,
            fileName: "photo.jpg",
          },
        });
        seedMessageImageUri(uploaded.assetUuid, image.uri);
        blocks.push(uploaded);
        imageAssetUuids.push(uploaded.assetUuid);
      }
      if (blocks.length === 0) {
        removeOptimisticOutgoingThreadMessage({
          queryClient,
          conversationUuid,
          otherUserUuid,
          clientMessageKey,
        });
        restoreClearedImages();
        restoreClearedText();
        return;
      }

      const wire = await buildBlocksMessageWire({
        senderUserUuid: me.userUuid,
        receiverUserUuid: otherUserUuid,
        material,
        receiverAgreementPublicKeyBase64: peerKey.publicKeyBase64,
        blocks,
        replyTo: activeReply ?? undefined,
      });
      const encryptedPushPreviews = await buildEncryptedPushPreviews({
        wire,
        recipientUserUuid: otherUserUuid,
        senderSigningPrivateKey: material.signingPrivateKey,
        blocks,
      });
      const sent = await sendTextMessage({
        conversationUuid,
        wire,
        attachments: imageAssetUuids.length > 0 ? { imageAssetUuids } : undefined,
        encryptedPushPreviews,
      });
      setReplyTo(null);
      setDeleteBarHeightPx(0);
      replaceOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid,
        senderUserUuid: me.userUuid,
        clientMessageKey,
        sent,
        wire,
        blocks,
        replyTo: activeReply ?? undefined,
      });
      seenMessageIdsRef.current.add(sent.messageUuid);
      setMenuTarget((prev) => {
        if (!prev || prev.message.messageUuid !== clientMessageKey) return prev;
        return {
          ...prev,
          message: {
            ...prev.message,
            messageUuid: sent.messageUuid,
            clientMessageKey,
            sendStatus: undefined,
          },
        };
      });
      void queryClient.invalidateQueries({ queryKey: ["conversations"] });
    } catch (err) {
      removeOptimisticOutgoingThreadMessage({
        queryClient,
        conversationUuid,
        otherUserUuid,
        clientMessageKey,
      });
      restoreClearedImages();
      restoreClearedText();
      const message = err instanceof Error ? err.message : "Не удалось отправить сообщение";
      Alert.alert("Отправка", message);
    } finally {
      setSending(false);
    }
  };

  const blockedText = v2OwnsEncryption
    ? v2ThreadBlockedText(v2Provisioning)
    : fscpStatus === "backup_not_found"
      ? "Резервная копия ключей не найдена. Войдите с паролем на вебе, затем нажмите, чтобы повторить."
      : fscpStatus === "key_mismatch"
        ? "Ключи не совпадают с аккаунтом. Нажмите, чтобы восстановить паролем."
        : "Расшифровка недоступна. Нажмите, чтобы ввести пароль и восстановить ключи.";
  const decryptFailHint = v2OwnsEncryption
    ? "Не удалось расшифровать"
    : "Не удалось расшифровать. Нажмите, чтобы ввести пароль и восстановить ключи.";
  const onBlockedPress = () => {
    if (v2OwnsEncryption) {
      if (v2Provisioning?.kind === "pending" && me?.userUuid) {
        void retryV2DeviceProvisioning(me.userUuid);
      }
      return;
    }
    setUnlockOpen(true);
  };
  const insertEmoji = useCallback((emoji: string) => {
    composeRef.current?.insertToken(emoji);
  }, []);

  /** Хвост-заглушка под доком: idle-подъём на navInset не должен оголять ленту. */
  const dockTailHeightPx = -keyboardStickyOffsets(systemNavBottomInset).closed;

  const composeBottomInset =
    Platform.OS === "android"
      ? 0
      : composeDockActive
        ? 0
        : systemNavBottomInset;

  return (
    // Пока слайд не встал, хиты остаются у списка и таб-бара: transform не
    // двигает hit-box, и кнопки под кадром анимации не должны глохнуть.
    <Reanimated.View
      pointerEvents={preparingWindow ? "none" : "auto"}
      style={[styles.root, chatPushSlideStyle]}
    >
      <MessageBubbleMoreMenu
        open={menuTarget != null}
        targetUuid={menuTarget?.message.messageUuid ?? null}
        anchor={menuTarget?.anchor ?? null}
        placement={menuTarget?.placement ?? "above"}
        shiftY={menuTarget?.shiftY ?? 0}
        visualTop={menuTarget?.anchor.visualTop ?? null}
        feedTopY={menuTarget?.feedTopY ?? null}
        panelHeight={menuTarget?.panelHeight ?? 0}
        menuGap={floraMessages.bubbleMenuGap}
        feedInset={floraMessages.bubbleMenuFeedInset}
        isFromMe={menuTarget?.message.isFromMe ?? false}
        canReplyCopy={
          menuTarget != null &&
          menuTarget.message.decryptState === "ok" &&
          menuTarget.message.previewText.length > 0
        }
        canReply={canReplyToMessage(menuTarget?.message)}
        canDelete={
          !isGroupChat &&
          menuTarget != null &&
          menuTarget.message.isFromMe &&
          menuTarget.message.sendStatus !== "sending"
        }
        onClose={closeMessageMenu}
        onReply={
          menuTarget ? () => beginReplyToMessage(menuTarget.message) : undefined
        }
        onCopy={
          menuTarget
            ? () => void copyMessageContent(menuTarget.message.previewText)
            : undefined
        }
        onDelete={
          !isGroupChat && menuTarget?.message.isFromMe
            ? () => handleDeleteMessage(menuTarget.message.messageUuid)
            : undefined
        }
        onReport={
          menuTarget && canReportThreadMessage(menuTarget.message)
            ? () => beginReportMessage(menuTarget.message)
            : undefined
        }
      >
      <View
        ref={chatHeaderWrapRef}
        collapsable={false}
        style={menuTarget != null ? styles.chromeDismissHost : undefined}
      >
        {isGroupChat ? (
          <ChatGroupThreadHeader
            title={groupThread.title}
            conversationUuid={conversationUuid}
            memberCount={groupThread.memberCount}
            onMembersPress={() => {
              dismissKeyboard();
              groupThread.setMembersOpen(true);
            }}
            onMorePress={() => setMoreMenuOpen((open) => !open)}
            moreMenuOpen={moreMenuOpen}
            moreButtonRef={moreBtnRef}
          />
        ) : (
          <ChatThreadHeader
            peer={peer}
            moreButtonRef={moreBtnRef}
            moreMenuOpen={moreMenuOpen}
            onMorePress={() => setMoreMenuOpen((open) => !open)}
          />
        )}
        {menuTarget != null ? (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Закрыть меню"
            style={styles.chromeDismissFill}
            onPress={closeMessageMenu}
          />
        ) : null}
      </View>

      <View style={menuTarget != null ? styles.chromeDismissHost : undefined}>
      {blocked ? (
        <Pressable style={styles.blockedBanner} onPress={onBlockedPress}>
          <Text style={styles.blockedText}>{blockedText}</Text>
        </Pressable>
      ) : null}

      {!blocked && hasDecryptFailures ? (
        <Pressable style={styles.blockedBanner} onPress={onBlockedPress}>
          <Text style={styles.blockedText}>{decryptFailHint}</Text>
        </Pressable>
      ) : null}

      {!isGroupChat ? (
        <V2IdentityWarningBanner
          warnings={identityWarnings}
          peerDisplayName={peerDisplayName}
          onVerify={() => runSafetyAction("open")}
          onDismiss={() => setIdentityWarnings([])}
        />
      ) : null}
        {menuTarget != null ? (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Закрыть меню"
            style={styles.chromeDismissFill}
            onPress={closeMessageMenu}
          />
        ) : null}
      </View>

      <KeyboardGestureArea
        style={styles.chatBody}
        interpolator="ios"
        textInputNativeID="chat-compose-input"
        offset={kgaOffsetPx}
      >
      <View style={styles.messagesArea}>
        {/*
          Видимость ленты — React-состояние, НЕ animated style. Анимированный
          opacity применялся с UI-потока, а следующий React-коммит возвращал
          запечённый начальный opacity:0 из useAnimatedStyle — лента гасла
          через кадр после показа и не возвращалась до реального жеста
          («редкое мигание» на первом открытии группы). Закоммиченный через
          состояние opacity стабилен к любым последующим коммитам.
        */}
        <Reanimated.View
          style={[
            styles.listFill,
            // Парковка: лента opacity 1 под непрозрачным ковром и за правым
            // краем. opacity 0 не даёт expo-image снять bitmap, и FRI
            // вспыхивает в первом кадре слайда (reveal на ~кадр позже play).
            chatListHiddenUntilReveal(
              chatThreadListRevealInput({
                listRevealed,
                overlayHost,
                bench,
                holding: chatPushHolding,
                sliding: chatPushSliding,
              }),
            )
              ? styles.listHiddenUntilReveal
              : null,
            listLiftStyle,
          ]}
        >
          {/* insertLift: тот же transform для ленты и нового пузыря (без отдельного bubble translate). */}
          <Reanimated.View style={[styles.listFill, listInsertLiftStyle]}>
            {/*
              key = ремоунт списка на смене треда — ИЗМЕРЕННОЕ решение, не
              недосмотр. Реюз инстанса (свап данных на живом списке) проверен
              и проиграл: перепривязка ячейки в React стоит почти как монтаж,
              а FlashList кеширует раскладку по индексам — контент нового
              треда жил на высотах старого, коррекции сыпались волнами уже
              после показа (усадки content-size). С ремоунтом onLoad честно
              стреляет на каждый тред, и initialDrawBatchSize рисует окно
              одним проходом.

              listMounted: в парковке лента уже в дереве за правым краем.
              На едущем слайде без ленты её не начинать.
            */}
            {listMounted ? (
              <FlashList
                key={conversationUuid}
                data={listDataWindow}
                keyExtractor={listItemKey}
                getItemType={messageItemType}
                style={styles.listInverted}
                contentContainerStyle={listContentStyle}
                renderScrollComponent={renderScrollComponent}
                onScroll={onScroll}
                onScrollBeginDrag={onScrollBeginDrag}
                onScrollEndDrag={onScrollEndDrag}
                onMomentumScrollBegin={onMomentumScrollBegin}
                onMomentumScrollEnd={onMomentumScrollEnd}
                scrollEventThrottle={16}
                // always: иначе первый тап по play только закрывает клавиатуру.
                keyboardShouldPersistTaps="always"
                // Строки чата выше дефолтных 250 px (коллаж — до 470), из-за чего
                // соседние ячейки размонтируются прямо у края вьюпорта.
                drawDistance={480}
                /*
                  `startRenderingFromBottom` тут больше не нужен и вреден: он прижимал
                  короткий тред к низу отступом `windowSize - childContainerSize`,
                  который уменьшался ступенями по мере домера строк — лента ехала
                  вверх, и офсетом это не лечилось. У перевёрнутой ленты короткий тред
                  стоит у низа по построению. Автоподстройка позиции тоже не нужна:
                  новое сообщение приходит в начало данных, то есть ровно туда, где
                  стоит скролл, и попадает в кадр само.
                */
                maintainVisibleContentPosition={{ disabled: true }}
                CellRendererComponent={MenuCellRenderer}
                // Показ ленты НЕ ждёт onLoad FlashList: он оценивает несмеренные
                // строки средним по типу и на свежем списке срабатывает до
                // монтажа реально видимых строк (пузырь доезжал после показа).
                // Наш «onLoad» — maybeConfirmWindowMeasured: фактические высоты
                // ячеек закрыли вьюпорт от якоря.
                // Показ ждёт тишины лэйаута: пара кадров без изменений размера
                // контента, чтобы поздние коррекции не двигали видимые пузыри.
                onContentSizeChange={onListContentSizeChange}
                overrideProps={LIST_INITIAL_DRAW}
                renderItem={renderMessage}
              />
            ) : null}
          </Reanimated.View>
        </Reanimated.View>

        {/*
          Enter-ковёр поверх ленты: непрозрачный фон, пока первый кадр не
          собран; на reveal гаснет Flora-фейдом (энергия вкладок) — сцена
          проявляется, а не вспыхивает. Лента под ним уже видима и стоит на
          якоре, поэтому движения нет — только проявление.
        */}
        {enterCoverVisible ? (
          <Reanimated.View
            pointerEvents="none"
            style={[styles.listFill, styles.listEnterCover, listEnterCoverStyle]}
          />
        ) : null}

        {/*
          Заглушка — слой над ковром (спиннер должен быть виден на нём), не
          `ListEmptyComponent`: иначе пустой FlashList занимает всю раскладку,
          и между спиннером и контентом зияет промежуток. Opacity
          переключается мгновенно, без кроссфейда.
        */}
        <Reanimated.View
          pointerEvents="none"
          style={[
            styles.listFill,
            styles.listPlaceholder,
            listPlaceholderStyle,
            // Тот же коммит, что показывает ленту, гасит заглушку: подмена
            // атомарна, без кадра «обе прозрачны» между SV и состоянием.
            listRevealed ? styles.listHiddenUntilReveal : null,
          ]}
        >
          {/* count>0 — лента домеряется невидимо: держим пустой фон, как
              Telegram; спиннер только когда данных ещё реально нет. */}
          {listPending ? (
            <>
              <ActivityIndicator color={floraColors.greenLight} />
              <Text style={styles.emptyText}>Загрузка сообщений…</Text>
            </>
          ) : listMessageCount > 0 ? null : (
            <Text style={styles.emptyText}>
              {blocked ? "Расшифровка недоступна" : "Напишите первое сообщение"}
            </Text>
          )}
        </Reanimated.View>

        {showJumpToLatest ? (
          <Reanimated.View
            style={[styles.jumpBtn, jumpBtnBottomStyle]}
            pointerEvents={menuTarget != null ? "box-none" : "auto"}
          >
            <Pressable onPress={() => scrollToEnd(true)}>
              <Text style={styles.jumpBtnText}>Новые сообщения</Text>
            </Pressable>
            {menuTarget != null ? (
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Закрыть меню"
                style={styles.chromeDismissFill}
                onPress={closeMessageMenu}
              />
            ) : null}
          </Reanimated.View>
        ) : null}
      </View>

      <Reanimated.View
        ref={dockFooterRef}
        collapsable={false}
        style={[styles.dockFooter, dockStickyStyle]}
      >
        <View
          style={styles.dockColumn}
          onLayout={(e) => onDockColumnIdleLayout(e.nativeEvent.layout.height)}
        >
          {replyTo ? (
            <ChatComposeReplyBar
              reply={replyTo}
              onDismiss={() => {
                if (!sending) clearReplyDraft();
              }}
              onLayout={(height) => setDeleteBarHeightPx(height)}
            />
          ) : null}

          <ChatComposeField
            ref={composeRef}
            onSend={(draft) => void onSend(draft)}
            sending={sending}
            disabled={!composeEnabled || (!isGroupChat && !otherUserUuid)}
            /* EditText — вне критического пути открытия: до показа ленты поле
               живёт фасадом (инпут absolute и в layout не участвует), тап по
               нему монтирует и фокусирует. Latch внутри — при переключении
               чатов инпут уже смонтирован, повторной цены нет. */
            mountInput={listRevealed}
            placeholder={blocked ? "Отправка недоступна" : "Сообщение"}
            bottomInset={composeBottomInset}
            onShellLayout={onComposeShellLayout}
            growthHoldSv={composeGrowthHoldSv}
            emojiAccessoryActive={emojiAccessoryActive}
            onToggleEmoji={() =>
              toggleEmoji(() => composeRef.current?.showInputKeyboard())
            }
            onTextChange={onComposeTextChange}
            images={composeImages}
            onRemoveImageAt={sending ? ignoreRemoveWhileSending : removeImageAt}
            onPickImages={() => void onPickImages()}
            hasPendingImages={hasPendingPrepare}
            voiceMode={voiceMode === "voice"}
            voiceRecording={voiceRecorder.recording}
            voiceShowStopControl={voiceRecorder.showStopControl}
            voiceRecordingStartedAt={voiceRecorder.recordingStartedAt}
            voiceWaveform={voiceDraft?.waveform ?? []}
            voiceTranscoding={voiceDraft?.transcoding ?? false}
            voiceCanSend={canSendVoice}
            onStartVoice={() => void onStartVoice()}
            onDiscardVoice={() => void onDiscardVoice()}
            onStopVoice={onStopVoice}
            onSendVoice={() => void onSendVoice()}
          />

        </View>

        {menuTarget != null ? (
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Закрыть меню"
            style={styles.chromeDismissFill}
            onPress={closeMessageMenu}
          />
        ) : null}

        {/* При смонтированной панели полосу navInset закрывает статичная
            шторка (см. emojiNavShutter): хвост едет с доком и при открытой
            панели перекрыл бы её верх (z дока выше). Подмена одноимённой
            полосы происходит в одном коммите — попиксельно незаметна. */}
        {dockTailHeightPx > 0 && !emojiPanelMounted ? (
          <View style={[styles.dockTail, { height: dockTailHeightPx }]} />
        ) : null}
      </Reanimated.View>

      {emojiPanelMounted ? (
        /* Панель — фиксированный слой у низа экрана (top: 100% контейнера),
           едет тем же transform-ом, что и док: верх слоя всегда совпадает с
           нижней гранью дока, layout считается один раз при маунте.
           +navInset к высоте: нижняя полоса подложки доводит фон до низа окна
           при полностью открытой панели. */
        <Reanimated.View
          style={[
            styles.emojiPanelUnderlay,
            { height: emojiPanelHeightPx + dockTailHeightPx },
            emojiPanelLayerStyle,
          ]}
        >
          <View style={[styles.emojiPanelFixed, { height: emojiPanelHeightPx }]}>
            <View style={styles.emojiPanelCard}>
              {/* Тяжёлый контент — после осадки дока: React-коммит грида не
                  должен попадать в кадры transform-анимации (источник рывков). */}
              {emojiPanelReady ? <ChatMessageEmojiPanel onPickEmoji={insertEmoji} /> : null}
            </View>
          </View>
        </Reanimated.View>
      ) : null}

      {emojiPanelMounted && dockTailHeightPx > 0 ? (
        /* Статичная шторка nav-зоны (z между панелью и доком): в покое слой
           панели выглядывал бы из-за нижней грани на navInset (там transform
           дока даёт зазор) — шторка прячет его до старта анимации и превращает
           закрытие в уход карточки за край. При открытой панели она же —
           пустая полоса над системной навигацией (как у IME). */
        <View
          pointerEvents="none"
          style={[styles.emojiNavShutter, { height: dockTailHeightPx }]}
        />
      ) : null}
      </KeyboardGestureArea>
      </MessageBubbleMoreMenu>

      <ChatMoreMenu
        open={moreMenuOpen}
        onClose={() => setMoreMenuOpen(false)}
        anchorRef={moreBtnRef}
        kind={isGroupChat ? "groupChat" : "dm"}
        isMuted={conversationMuted}
        isArchived={isGroupChat ? groupIsArchived : false}
        onSafetyNumber={isGroupChat ? undefined : () => runSafetyAction("open")}
        onMuteForever={() => {
          if (otherUserUuid && conversationUuid) {
            clearTemporaryMute(otherUserUuid);
            void setMuted(otherUserUuid, conversationUuid, true);
          }
        }}
        onMuteTemporary={() => {
          if (otherUserUuid && conversationUuid) {
            setTemporaryMute(otherUserUuid);
            void setMuted(otherUserUuid, conversationUuid, true);
          }
        }}
        onUnmute={() => {
          if (otherUserUuid && conversationUuid) {
            clearTemporaryMute(otherUserUuid);
            void setMuted(otherUserUuid, conversationUuid, false);
          }
        }}
        onArchive={
          isGroupChat
            ? () => {
                if (!organizerKeysReady) {
                  setUnlockOpen(true);
                  return;
                }
                if (!canArchivePeer) {
                  Alert.alert(
                    "Лимит папок",
                    "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
                  );
                  return;
                }
                void (async () => {
                  const ok = await setGroupArchived(conversationUuid, true);
                  if (!ok) {
                    Alert.alert(
                      "Лимит папок",
                      "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
                    );
                    return;
                  }
                  requestTabBadgesRefresh();
                  router.back();
                })();
              }
            : undefined
        }
        onUnarchive={
          isGroupChat
            ? () => {
                if (!organizerKeysReady) {
                  setUnlockOpen(true);
                  return;
                }
                void (async () => {
                  await setGroupArchived(conversationUuid, false);
                  requestTabBadgesRefresh();
                })();
              }
            : undefined
        }
        onDelete={() => {
          if (isGroupChat) {
            groupThread.leaveGroup();
            return;
          }
          if (!conversationUuid) return;
          const peerName = peer.otherDisplayName || peer.otherUsername || "пользователем";
          Alert.alert("Удалить чат?", `Чат с ${peerName} будет удалён.`, [
            { text: "Отмена", style: "cancel" },
            {
              text: "Удалить",
              style: "destructive",
              onPress: () => {
                void (async () => {
                  try {
                    await apiDeleteConversation(conversationUuid, peer.otherUserUuid);
                    void queryClient.invalidateQueries({ queryKey: ["conversations"] });
                    router.back();
                  } catch {
                    Alert.alert("Не удалось удалить чат", "Попробуйте ещё раз.");
                  }
                })();
              },
            },
          ]);
        }}
      />

      {isGroupChat ? (
        <GroupMembersSheet
          open={groupThread.membersOpen}
          title={groupThread.title}
          members={groupThread.members}
          meUserUuid={me?.userUuid ?? ""}
          isCreator={groupThread.isCreator}
          addCandidates={groupThread.addCandidates}
          busy={groupThread.membersBusy}
          error={groupThread.membersError}
          onClose={() => groupThread.setMembersOpen(false)}
          onSaveTitle={groupThread.isCreator ? groupThread.saveTitle : undefined}
          onRemoveMember={groupThread.isCreator ? groupThread.removeMember : undefined}
          onAddMember={groupThread.isCreator ? groupThread.addMember : undefined}
        />
      ) : null}

      <FscpUnlockSheet
        visible={unlockOpen}
        userUuid={me?.userUuid ?? null}
        onClose={() => setUnlockOpen(false)}
      />

      <V2SafetyNumberModal
        visible={safetyModalOpen}
        peerDisplayName={peerDisplayName}
        state={safetyViewState}
        onClose={() => setSafetyModalOpen(false)}
        onVerify={() => runSafetyAction("verify")}
        onRetry={() => runSafetyAction("open")}
      />

      <ChatReportMessageModal
        visible={pendingReportMessage != null}
        busy={reportBusy}
        error={reportError}
        onDismiss={dismissReportMessageModal}
        onConfirm={(category) => void handleConfirmReportMessage(category)}
      />
    </Reanimated.View>
  );
}

function OverlayRouteShell({ conversationUuid }: { conversationUuid: string }) {
  const navigation = useNavigation();
  const warmGateOwner = useMemo(() => Symbol("chat-thread-shell"), []);
  const closingRef = useRef(false);
  const shellFocusedRef = useRef(false);
  const shellPopOnceRef = useRef(false);
  useEffect(() => () => clearChatWarmGateOwner(warmGateOwner), [warmGateOwner]);
  useLayoutEffect(() => {
    setChatPushShellInStack(true);
    return () => {
      setChatPushShellInStack(false);
      shellFocusedRef.current = false;
    };
  }, []);
  const popShellAtEdge = useCallback(() => {
    // Шапка уже сняла маршрут — второго back нет. park (progress = 0) сюда
    // доходит как пересечение вниз, но фаза parked и снятый взвод его гасят.
    // В предикат кладём 0: порог уже пройден на UI, JS-значение progress отстаёт.
    if (shellPopOnceRef.current || closingRef.current) return;
    const should = chatPushShellShouldPop({
      exitStarted: isChatPushExitPopArmed(),
      phase: getChatPushParkPhase(),
      progress: 0,
      crossedDown: true,
      shellFocused: shellFocusedRef.current,
      shellInStack: getChatPushShellInStack(),
    });
    if (!should) return;
    shellPopOnceRef.current = true;
    disarmChatPushExitPop();
    router.back();
  }, []);
  useAnimatedReaction(
    () => chatPushProgress.value,
    (progress, prev) => {
      if (prev == null || prev <= CHAT_PUSH_OFF_EDGE) return;
      if (progress > CHAT_PUSH_OFF_EDGE) return;
      runOnJS(popShellAtEdge)();
    },
    [popShellAtEdge],
  );
  useFocusEffect(
    useCallback(() => {
      shellFocusedRef.current = true;
      // Таб-бар прячет `MessagesTabBarGate` по маршруту — оболочка его не трогает.
      // Оболочка — экран вкладки Messages: список потерял фокус, но вкладка
      // на месте, и очередь скамьи продолжает под открытым чатом.
      setChatWarmScreenFocused(warmGateOwner, true, CHAT_WARM_THREAD_SETTLE_MS);
      return () => {
        shellFocusedRef.current = false;
        setChatWarmScreenFocused(warmGateOwner, false);
      };
    }, [warmGateOwner]),
  );
  useEffect(() => {
    closingRef.current = false;
    const unsubscribe = navigation.addListener("beforeRemove", (event) => {
      // Повторный back в том же выходе не pop-ает список. Первый back оболочку
      // не удерживает: пустой экран иначе съедает касания, пока слайд ещё едет.
      if (chatPushRepeatBackKeepsIntercept(closingRef.current)) {
        event.preventDefault();
        return;
      }
      const driven = getChatPushDriven();
      if (!driven) return;
      const started = runChatPushExit(driven, () => {
        completeChatPushExitVisual();
      });
      if (started) closingRef.current = true;
    });
    return unsubscribe;
  }, [navigation]);

  /**
   * Маршрут треда мог быть запушен не хореографией парка (пуш уведомления,
   * диплинк, восстановление поверхности), когда парк того же чата остался за
   * краем от прошлого выхода. Тогда экран — текущая сцена, а не остаток
   * выхода: возвращаем progress в кадр, иначе stale-pop ниже снимает живой
   * маршрут через полсекунды — «выбросило в список чатов» при открытии.
   */
  useEffect(() => {
    if (isChatPushExiting()) return;
    if (!getChatPushOffEdge()) return;
    repairChatPushSurface();
  }, []);

  /**
   * Пустая оболочка не должна переживать сам чат. Если overlay уже за краем,
   * а прозрачный маршрут остался в стеке (сорванный pop, возврат из activity),
   * список под ним виден, но не получает касаний — снимаем маршрут повторно.
   * Пауза — чтобы не спорить с живой анимацией свала.
   */
  const chatOffEdge = useSyncExternalStore(subscribeChatPush, getChatPushOffEdge);
  const chatExiting = useSyncExternalStore(subscribeChatPush, isChatPushExiting);
  useEffect(() => {
    if (!chatOffEdge || chatExiting) return;
    const timer = setTimeout(() => {
      if (!getChatPushOffEdge() || isChatPushExiting()) return;
      if (!isChatPushOverlayOwner(conversationUuid)) return;
      // Пикер — отдельная activity: back под ним исполнится невидимо, и
      // пользователь вернётся из галереи в список чатов. Решение о выходе
      // принимается после возврата (ChatSurfaceRestorer).
      if (isChatPickActivityActive()) return;
      if (AppState.currentState !== "active") return;
      closingRef.current = false;
      shellPopOnceRef.current = true;
      disarmChatPushExitPop();
      runAfterChatPickActivity(() => router.back());
    }, STALE_SHELL_POP_MS);
    return () => clearTimeout(timer);
  }, [chatExiting, chatOffEdge, conversationUuid]);

  return null;
}

export default function ThreadRoute() {
  useFloraTheme();
  const params = useLocalSearchParams<{
    conversationUuid?: string;
    kind?: string;
    title?: string;
    otherUserUuid?: string;
    otherDisplayName?: string;
    otherUsername?: string;
    otherAvatarUuid?: string;
    otherAccountBlocked?: string;
  }>();
  const conversationUuid = routeParam(params.conversationUuid);
  const paramKind = routeParam(params.kind);
  const paramTitle = routeParam(params.title);
  const paramOtherUserUuid = routeParam(params.otherUserUuid);
  const paramOtherDisplayName = routeParam(params.otherDisplayName);
  const paramOtherUsername = routeParam(params.otherUsername);
  const paramOtherAvatarUuid = routeParam(params.otherAvatarUuid);
  const paramOtherAccountBlocked = routeParam(params.otherAccountBlocked);
  /**
   * Запись поверхности: какой чат открыт. Живёт на маршруте, а не на экране:
   * она обязана пережить смерть процесса, но исчезнуть при намеренном выходе.
   *
   * Пишется на фокусе (стек мог держать другой чат сверху) и стирается на
   * блюре — pop, архив, удаление, выход из группы. Уход в фон и смерть процесса
   * до cleanup не доходят, поэтому возврат из пикера восстанавливает именно этот
   * чат. Хранятся только параметры маршрута: без текстов и ключей.
   */
  useFocusEffect(
    useCallback(() => {
      const record = buildChatSurfaceRecord({
        conversationUuid,
        kind: paramKind || undefined,
        title: paramTitle || undefined,
        otherUserUuid: paramOtherUserUuid || undefined,
        otherDisplayName: paramOtherDisplayName || undefined,
        otherUsername: paramOtherUsername || undefined,
        otherAvatarUuid: paramOtherAvatarUuid || undefined,
        otherAccountBlocked: paramOtherAccountBlocked || undefined,
      });
      if (record != null) syncChatSurface(record);
      return () => {
        // Blur в фоне — это pop под системной activity (пикер фото): маршрут
        // снят без действия пользователя, и запись нужна возврату. Намеренный
        // выход (back, архив, удаление) случается на активном приложении.
        if (AppState.currentState !== "active") return;
        if (conversationUuid) forgetChatSurface(conversationUuid);
      };
    }, [
      conversationUuid,
      paramKind,
      paramOtherAccountBlocked,
      paramOtherAvatarUuid,
      paramOtherDisplayName,
      paramOtherUserUuid,
      paramOtherUsername,
      paramTitle,
    ]),
  );
  /**
   * Пока маршрут треда в стеке (оболочка парковки или полный экран), никакой
   * аварийный reset не имеет права снимать парковку/слайд: экран остался бы
   * прозрачным modal'ом поверх списка и съедал его тапы.
   */
  useLayoutEffect(() => {
    setChatPushThreadRouteMounted(true);
    return () => {
      setChatPushThreadRouteMounted(false);
    };
  }, []);
  const overlayOwner = useSyncExternalStore(subscribeChatPush, () =>
    isChatPushOverlayOwner(conversationUuid),
  );
  if (overlayOwner) return <OverlayRouteShell conversationUuid={conversationUuid} />;
  return <ThreadScreen />;
}

const styles = liveGridStyles(() => StyleSheet.create({
  root: {
    flex: 1,
    minHeight: 0,
    backgroundColor: floraColors.bg,
  },
  blockedBanner: {
    backgroundColor: "rgba(255, 180, 60, 0.12)",
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.grid,
    marginHorizontal: floraSpacing.grid,
    borderRadius: sPx(8),
  },
  blockedText: {
    color: floraColors.text,
    fontSize: kegl(13),
    lineHeight: sPx(18),
  },
  chromeDismissHost: {
    position: "relative",
  },
  chromeDismissFill: {
    ...StyleSheet.absoluteFill,
    zIndex: 6,
  },
  menuCellDismiss: {
    ...StyleSheet.absoluteFill,
    zIndex: 1,
  },
  chatBody: {
    flex: 1,
    minHeight: 0,
  },
  messagesArea: {
    flex: 1,
    minHeight: 0,
    position: "relative",
    // Лента поднимается transform-ом: без клипа поднятый вьюпорт рисуется поверх шапки.
    overflow: "hidden",
  },
  listFill: {
    ...StyleSheet.absoluteFill,
    overflow: "visible",
  },
  /** До показа лента (или после показа — заглушка) прозрачна: см. listRevealed. */
  listHiddenUntilReveal: {
    opacity: 0,
  },
  /** Enter-ковёр области ленты: фон, гаснущий Flora-фейдом на reveal. */
  listEnterCover: {
    backgroundColor: floraColors.bg,
  },
  /**
   * Переворот ленты целиком: последнее сообщение оказывается в начале скролла,
   * то есть «внизу» — это константный офсет, а не считаемый из высот предел.
   */
  listInverted: {
    ...StyleSheet.absoluteFill,
    transform: [{ scaleY: -1 }],
    overflow: "visible",
  },
  rowInverted: {
    transform: [{ scaleY: -1 }],
    overflow: "visible",
  },
  rowMenuOpen: {
    zIndex: 8,
    elevation: 8,
  },
  menuCell: {
    overflow: "visible",
  },
  menuCellOpen: {
    zIndex: 20,
    elevation: 20,
  },
  /**
   * Док — absolute-оверлей у низа: рост слота не влияет на layout ленты
   * (зазор под доком несёт paddingTop контент-контейнера, см. listContentStyle),
   * двигается transform-ом.
   */
  dockFooter: {
    position: "absolute",
    left: 0,
    right: 0,
    bottom: 0,
    zIndex: 20,
    elevation: 20,
    backgroundColor: floraColors.bg,
  },
  dockColumn: {
    backgroundColor: floraColors.bg,
  },
  /** Заглушка под доком: закрывает полосу navInset при idle-подъёме (Android). */
  dockTail: {
    position: "absolute",
    top: "100%",
    left: 0,
    right: 0,
    backgroundColor: floraColors.bg,
  },
  /**
   * Слой панели: сиблинг дока, верх на нижней грани контейнера чата (top:100%),
   * двигается тем же transform-ом, что и док. z ниже дока, выше ленты.
   */
  emojiPanelUnderlay: {
    position: "absolute",
    top: "100%",
    left: 0,
    right: 0,
    zIndex: 15,
    elevation: 15,
    backgroundColor: floraColors.bg,
  },
  /** Фиксированный слой панели: высота = panelTarget, лэйаутится один раз. */
  emojiPanelFixed: {
    ...emojiPanelChromePadding,
  },
  /** Статичная шторка nav-зоны при смонтированной панели (z: панель < шторка < док). */
  emojiNavShutter: {
    position: "absolute",
    left: 0,
    right: 0,
    bottom: 0,
    zIndex: 18,
    elevation: 18,
    backgroundColor: floraColors.bg,
  },
  emojiPanelCard: {
    flex: 1,
    borderRadius: floraMessages.emojiPanelRadius,
    borderWidth: 1,
    borderColor: floraMessages.composeBorderColor,
    overflow: "hidden",
    backgroundColor: floraColors.surfaceElevated,
  },
  listPlaceholder: {
    alignItems: "center",
    gap: floraSpacing.grid,
    paddingTop: floraMessages.bubbleRowGap + floraSpacing.grid * 4,
  },
  emptyText: {
    color: floraColors.gray,
    textAlign: "center",
    marginTop: floraSpacing.grid * 4,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
  },
  jumpBtn: {
    position: "absolute",
    alignSelf: "center",
    zIndex: 10,
    elevation: 10,
    backgroundColor: floraColors.greenDark,
    borderRadius: sPx(16),
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.gridFine * 2,
    borderWidth: 1,
    borderColor: floraMessages.composeBorderColor,
  },
  jumpBtnText: {
    color: floraColors.greenLight,
    fontSize: kegl(13),
    fontWeight: "300",
    letterSpacing: tracking(0.39),
  },
}));
