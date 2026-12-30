import { useFloraTheme } from "@/lib/flora_theme_provider";
import { liveGridStyles } from "@/lib/live_grid_styles";
import {
  apiDeleteConversation,
  apiGetConversations,
  apiLeaveGroup,
  apiListGroups,
  ApiRequestError,
} from "@flora/client-core/api";
import type { MsgConversationDto, MsgMessageDto } from "@flora/client-core/contracts";
import {
  decryptGroupMessagePreview,
  type FscpBootstrapStatus,
} from "@flora/client-core/fscp";
import {
  canArchiveChatListPeer,
  canCreateChatListFolder,
  CHAT_LIST_ARCHIVE_FOLDER_ID,
  chatListFolderPageIds,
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
import { sharedPresenceStore } from "@flora/client-core/presence";
import { Ionicons } from "@expo/vector-icons";
import { FlashList } from "@shopify/flash-list";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useFocusEffect, useNavigation } from "expo-router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ActivityIndicator,
  Alert,
  AppState,
  BackHandler,
  Pressable,
  StyleSheet,
  Text,
  useWindowDimensions,
  View,
} from "react-native";
import { RefreshControl } from "react-native-gesture-handler";
import Reanimated, { useAnimatedStyle, useSharedValue } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { ConversationListRow } from "@/components/messages/conversation_list_row";
import { ConversationMoreMenu } from "@/components/messages/conversation_more_menu";
import { CreateChatFolderSheet } from "@/components/messages/create_chat_folder_sheet";
import { CreateGroupSheet } from "@/components/messages/create_group_sheet";
import { GroupConversationListRow } from "@/components/messages/group_conversation_list_row";
import { MessagesChatFolders } from "@/components/messages/messages_chat_folders";
import {
  MessagesFolderPager,
  type MessagesFolderConversationRow,
  type MessagesFolderListRow,
  type MessagesFolderPagerHandle,
} from "@/components/messages/messages_folder_pager";
import { DropdownMenuOverlay } from "@/components/dropdown_menu_overlay";
import { FscpUnlockSheet } from "@/components/fscp/fscp_unlock_sheet";
import { TabDropdownPicker, type TabDropdownOption } from "@/components/tab_dropdown_picker";
import { useHamburgerMenu } from "@/components/hamburger_menu_provider";
import { SEARCH_SUGGESTION_TAGS } from "@/components/search_suggestion_tags";
import { TabScreenHeader } from "@/components/tab_screen_header";
import { useChatListOverlayStore } from "@/lib/chat_list_overlay_store";
import { warmChatOpenThreadAtPressIn } from "@/lib/chat_open_layout_warm";
import {
  CHAT_PUSH_DIM,
  CHAT_PUSH_PARALLAX,
  cancelChatPushParkFromLeave,
  cancelChatPushParkFromScroll,
  chatPushProgress,
  clearChatWarmGateOwner,
  resetChatPushProgress,
  setChatWarmCachedProbe,
  setChatWarmHeldProbe,
  setChatWarmScreenFocused,
  setChatWarmScrollBusy,
  syncChatWarmTargets,
  type ChatPushParkParams,
} from "@/lib/chat_push_transition";
import {
  clearTemporaryMute,
  pruneExpiredTemporaryMutes,
  setTemporaryMute,
  useTemporaryMuteUntilByPeer,
} from "@/lib/conversation_temporary_mute";
import { setConversationsListFocused } from "@/lib/conversations_push_coalesce";
import { mapGroupListItem, mergeGroupListRefresh } from "@/lib/group_chat_map";
import { groupSortAt, type GroupChat } from "@/lib/group_chat_types";
import { warmGroupListPreviews } from "@/lib/group_list_preview_warm";
import { imeStableWindowWidth } from "@/lib/ime_visible";
import { isScrollSettled, subscribeScrollSettled } from "@/lib/scroll_activity";
import { isChatWarmBenchPageReady } from "@/lib/chat_warm_reveal";
import { threadFirstPageQueryKey } from "@/lib/thread_first_page";
import { messageDecryptCacheKey } from "@/lib/use_thread_message_decrypt";
import { PagerOverlayScroll } from "@/lib/pager_flash_list_scroll";
import { openGroupChat } from "@/lib/open_group_chat";
import { createV2Preview } from "@/lib/fscp/v2_preview";
import {
  captureV2HistoryBackupPlaintext,
  lookupV2HistoryBackupPlaintext,
} from "@/lib/fscp/v2_history_backup";
import { provisionV2DeviceForOwner } from "@/lib/fscp/v2_device_provisioning";
import { v2ProvisioningBanner, v2ProvisioningOwnsEncryption } from "@/lib/fscp/v2_provisioning_status";
import { resolveActiveDeviceUuid } from "@/lib/fscp/v2_runtime";
import { floraV2Runtime } from "@/lib/fscp/v2_runtime_expo";
import { useMessagesListPreviewDecrypt } from "@/lib/use_messages_list_preview_decrypt";

import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, floraTabBarContentPadding, kegl, sPx, tracking } from "@/lib/theme";
import { usePullToRefresh } from "@/lib/use_pull_to_refresh";
import { requestTabBadgesRefresh } from "@/lib/use_tab_badges";
import { useFscpStore } from "@/stores/fscp_store";
import { messageThreadDecryptCache } from "@/stores/message_thread_cache";
import { useSessionStore } from "@/stores/session_store";
import { useV2ProvisioningStore } from "@/stores/v2_provisioning_store";

type SortBy = "recent" | "unread";

const SORT_OPTIONS: TabDropdownOption[] = [
  { id: "recent", label: "Последние" },
  { id: "unread", label: "Непрочитанные" },
];

function emptyListMessage(
  hasSearch: boolean,
  totalCount: number,
  folder: ChatListFolderId,
): string {
  if (hasSearch) return "Ничего не найдено. Измените запрос в поиске.";
  if (folder === "archived") {
    return "Пока нет переписок в архиве.";
  }
  if (folder !== "all") {
    return "В этой папке пока нет чатов. Добавьте их при создании папки.";
  }
  if (totalCount === 0) return "Пока нет переписок. Найдите человека во вкладке «Люди».";
  return "Ничего не найдено. Измените запрос в поиске.";
}

function toFolderListRows(
  list: readonly MsgConversationDto[],
  previews: Readonly<Record<string, string>>,
  groups: readonly GroupChat[],
  groupPreviews: Readonly<Record<string, string>>,
  folder: ChatListFolderId,
  sortBy: SortBy,
  archivedByConversation: Readonly<Record<string, true>> | undefined,
): MessagesFolderListRow[] {
  const dmRows: MessagesFolderListRow[] = toConversationRows(list, previews).map((item) => ({
    kind: "dm",
    item,
  }));
  if (folder !== "all" && folder !== "archived") return dmRows;

  let groupRows: MessagesFolderListRow[] = filterGroupsByFolder(
    groups,
    folder,
    archivedByConversation,
  ).map((g) => ({
    kind: "groupChat" as const,
    group: g,
    preview: groupPreviews[g.conversationUuid] ?? g.lastMessagePreview ?? "",
  }));
  if (sortBy === "unread") {
    groupRows = groupRows.filter((r) => r.kind === "groupChat" && r.group.unreadCount > 0);
  }

  const merged = [...dmRows, ...groupRows];
  merged.sort((a, b) => {
    const aAt =
      a.kind === "dm" ? a.item.lastMessageAt || "" : groupSortAt(a.group);
    const bAt =
      b.kind === "dm" ? b.item.lastMessageAt || "" : groupSortAt(b.group);
    return bAt.localeCompare(aAt);
  });
  return merged;
}

function toConversationRows(
  list: readonly MsgConversationDto[],
  previews: Readonly<Record<string, string>>,
): MessagesFolderConversationRow[] {
  return list.map((item) => {
    const preview =
      previews[item.conversationUuid] ??
      item.lastMessageContent ??
      (item.lastMessageEncryptedForMe ? "Расшифровка…" : "Нет сообщений");
    return { ...item, preview };
  });
}

/** Параметры окна без живого presence: тики онлайна не пересобирают скамью. */
function parkParamsFromListRow(row: MessagesFolderListRow): ChatPushParkParams {
  if (row.kind === "groupChat") {
    return {
      conversationUuid: row.group.conversationUuid,
      kind: "groupChat",
      title: row.group.title,
    };
  }
  const item = row.item;
  return {
    conversationUuid: item.conversationUuid,
    otherUserUuid: item.otherUserUuid,
    otherDisplayName: item.otherDisplayName,
    otherUsername: item.otherUsername,
    otherAvatarUuid: item.otherAvatarUuid ?? "",
    otherAccountBlocked: item.otherAccountBlocked ? "1" : "0",
    otherUserIsOnline: item.otherUserIsOnline ? "1" : "0",
    otherUserLastSeenAt: item.otherUserLastSeenAt ?? "",
  };
}

function fscpBannerMessage(status: FscpBootstrapStatus): { text: string; action?: string } | null {
  switch (status) {
    case "needs_restore":
      return {
        text: "Ключей нет на этом устройстве. Введите пароль аккаунта, чтобы восстановить доступ.",
        action: "Ввести пароль",
      };
    case "wrong_password":
      return {
        text: "Ключи не открылись паролем входа (смена пароля?). Введите актуальный пароль.",
        action: "Ввести пароль",
      };
    case "key_mismatch":
      return {
        text: "Ключи на устройстве и на аккаунте различаются. Восстановите паролем аккаунта.",
        action: "Ввести пароль",
      };
    case "orphan_local_profile":
      return {
        text: "Локальные ключи не связаны с аккаунтом на сервере.",
        action: "Опубликовать",
      };
    case "backup_not_found":
      return { text: "Backup ключей на сервере не найден.", action: "Ввести пароль" };
    case "registration_pending":
      return {
        text: "Ключи сохранены, синхронизация с сервером не завершена.",
        action: "Повторить",
      };
    default:
      return null;
  }
}

const EMPTY_CONVERSATIONS: MsgConversationDto[] = [];
const EMPTY_SELECTED = new Set<string>();
// Matches the global staleTime in providers/flora_providers.tsx.
const CONVERSATIONS_STALE_REFETCH_MS = 15_000;
const GROUPS_STALE_REFETCH_MS = 15_000;
/**
 * Пауза между фокусом списка и его сетевыми обновлениями свежести. Возврат из
 * чата отпускает pop только после анимации (см. `chatPushTransition`), поэтому
 * размонтирование треда и коммиты этих запросов иначе складываются в один
 * кадр — ровно тот, с которого список снова принимает скролл.
 */
const FOCUS_REFRESH_DELAY_MS = 200;

export default function MessagesScreen() {
  useFloraTheme();
  const insets = useSafeAreaInsets();
  const sp = useSPx();
  const navigation = useNavigation();
  const tabBarBottomInset = Math.max(insets.bottom, sPx(8));
  const listPaddingBottom = floraTabBarContentPadding(tabBarBottomInset);
  const me = useSessionStore((s) => s.me);
  const fscpStatus = useFscpStore((s) => s.status);
  const v2Provisioning = useV2ProvisioningStore((s) =>
    me?.userUuid ? s.byOwner[me.userUuid.trim().toLowerCase()] : undefined,
  );
  const v2OwnsEncryption = v2ProvisioningOwnsEncryption(v2Provisioning);
  const publishLocalKeyConfirmed = useFscpStore((s) => s.publishLocalKeyConfirmed);
  const retryPendingOperation = useFscpStore((s) => s.retryPendingOperation);

  const [search, setSearch] = useState("");
  const [searchTagId, setSearchTagId] = useState<string>(SEARCH_SUGGESTION_TAGS.messages[0].id);
  const holdSearchFocusRef = useRef<(() => void) | null>(null);
  const [searchDismissEpoch, setSearchDismissEpoch] = useState(0);
  const bumpSearchDismiss = useCallback(() => {
    setSearchDismissEpoch((n) => n + 1);
  }, []);
  const onListScrollBegan = useCallback(() => {
    cancelChatPushParkFromScroll();
  }, []);
  const [sortOpen, setSortOpen] = useState(false);
  const { closeMenu } = useHamburgerMenu();
  const [sortBy, setSortBy] = useState<SortBy>("recent");
  const [listFolder, setListFolder] = useState<ChatListFolderId>("all");
  const folderPagerRef = useRef<MessagesFolderPagerHandle>(null);
  const createAnchorRef = useRef<View>(null);
  const selectionMoreAnchorRef = useRef<View>(null);
  const folderScrollX = useSharedValue(0);
  const folderPageWidthSV = useSharedValue(imeStableWindowWidth());
  /** Тап с иконки N обратно в «все» — fade chrome на N, без проезда по промежуточным. */
  const folderReturnFromPageSV = useSharedValue(0);
  const folderReturnProgressSV = useSharedValue(0);
  const [createMenuOpen, setCreateMenuOpen] = useState(false);
  const [createFolderOpen, setCreateFolderOpen] = useState(false);
  const [createGroupOpen, setCreateGroupOpen] = useState(false);
  const [unlockOpen, setUnlockOpen] = useState(false);
  const [selectionMenuOpen, setSelectionMenuOpen] = useState(false);
  /** `null` — обычный список; иначе TG-like multi-select по conversationUuid. */
  const [selectedConversationUuids, setSelectedConversationUuids] = useState<Set<string> | null>(
    null,
  );
  const selectionMode = selectedConversationUuids != null;
  const queryClient = useQueryClient();
  const [groupChats, setGroupChats] = useState<GroupChat[]>([]);
  const [groupPreviews, setGroupPreviews] = useState<Record<string, string>>({});
  const overlayState = useChatListOverlayStore((s) => s.state);
  const hydrateOverlay = useChatListOverlayStore((s) => s.hydrate);
  const setOverlayFscpKeys = useChatListOverlayStore((s) => s.setFscpKeys);
  const refreshOverlay = useChatListOverlayStore((s) => s.refreshFromServer);
  const createFolder = useChatListOverlayStore((s) => s.createFolder);
  const addPeerToEntity = useChatListOverlayStore((s) => s.addPeerToEntity);
  const removeEntity = useChatListOverlayStore((s) => s.removeEntity);
  const setArchived = useChatListOverlayStore((s) => s.setArchived);
  const setGroupArchived = useChatListOverlayStore((s) => s.setGroupArchived);
  const setKnownGroupUuids = useChatListOverlayStore((s) => s.setKnownGroupUuids);
  const setMuted = useChatListOverlayStore((s) => s.setMuted);
  const fscpMaterial = useFscpStore((s) => s.material);
  const fscpCanDecrypt = useFscpStore((s) => s.canDecrypt);
  const organizerKeysReady = Boolean(fscpMaterial && fscpCanDecrypt());
  /** Пользователь закрыл sheet — не открывать автоматически снова, пока статус не сменится. */
  const unlockDismissedRef = useRef(false);
  /** Preload/unfocused: false until useFocusEffect. Ref for AppState/presence (same tick). */
  const [tabFocused, setTabFocused] = useState(false);
  const tabFocusedRef = useRef(false);
  const [presenceEpoch, setPresenceEpoch] = useState(() => sharedPresenceStore.getSessionEpoch());

  useEffect(() => {
    hydrateOverlay(me?.userUuid ?? null);
  }, [hydrateOverlay, me?.userUuid]);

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

  useEffect(() => {
    if (!me?.userUuid || !fscpMaterial || !fscpCanDecrypt()) return;
    const sub = AppState.addEventListener("change", (state) => {
      if (state === "active" && tabFocusedRef.current) void refreshOverlay();
    });
    return () => sub.remove();
  }, [me?.userUuid, refreshOverlay, fscpMaterial, fscpCanDecrypt]);

  useEffect(
    () =>
      sharedPresenceStore.subscribe(() => {
        setPresenceEpoch(sharedPresenceStore.getSessionEpoch());
      }),
    [],
  );

  const hasSearch = search.trim().length > 0;

  // Авто-показ строго по «нужен пароль» статусам; сетевые/500/registration не триггерят (ревью п.5).
  // На fcs2-аккаунте (v2-провижининг ответил lifecycle-статусом) legacy v1-пароль не поможет.
  const needsPassword =
    !v2OwnsEncryption &&
    (fscpStatus === "needs_restore" ||
      fscpStatus === "wrong_password" ||
      fscpStatus === "backup_not_found");

  useEffect(() => {
    if (needsPassword && tabFocused && !unlockDismissedRef.current) {
      setUnlockOpen(true);
    } else if (!needsPassword) {
      unlockDismissedRef.current = false;
      setUnlockOpen(false);
    } else if (!tabFocused) {
      setUnlockOpen(false);
    }
  }, [needsPassword, tabFocused]);

  const [v2ListActiveDeviceUuid, setV2ListActiveDeviceUuid] = useState<string | null>(null);
  useEffect(() => {
    setV2ListActiveDeviceUuid(null);
  }, [me?.userUuid]);
  useEffect(() => {
    const owner = me?.userUuid?.trim() ?? "";
    if (!owner || !tabFocused) return;
    let cancelled = false;
    void resolveActiveDeviceUuid({
      ownerUserUuid: owner,
      host: () => floraV2Runtime.host(),
    })
      .then((deviceUuid) => {
        if (!cancelled && deviceUuid !== null) setV2ListActiveDeviceUuid(deviceUuid);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [me?.userUuid, tabFocused]);

  const query = useQuery({
    queryKey: ["conversations"],
    queryFn: () => apiGetConversations(),
  });
  // Throw on error — never feed `[]` into sticky knownGroups (error ≠ 0 groups).
  const groupsQuery = useQuery({
    queryKey: ["groups"],
    queryFn: () => apiListGroups(),
  });
  const conversationQueryRef = useRef(query);
  const groupsQueryRef = useRef(groupsQuery);

  useEffect(() => {
    conversationQueryRef.current = query;
  }, [query]);

  useEffect(() => {
    groupsQueryRef.current = groupsQuery;
  }, [groupsQuery]);

  const pullMessages = useCallback(async () => {
    await Promise.all([query.refetch(), groupsQuery.refetch()]);
  }, [groupsQuery, query]);
  const { pullRefreshing, onRefresh: onPullRefresh } = usePullToRefresh(pullMessages);

  const items = query.data?.items ?? EMPTY_CONVERSATIONS;
  const previewV2 = useMemo(
    () =>
      me?.userUuid
        ? createV2Preview({
            ownerUserUuid: me.userUuid,
            host: () => floraV2Runtime.host(),
            lookupHistoryPlaintext: (wire) => lookupV2HistoryBackupPlaintext(me.userUuid, wire),
            onPlaintext: (wire, plaintext) =>
              captureV2HistoryBackupPlaintext(me.userUuid, wire, plaintext),
          })
        : undefined,
    [me?.userUuid],
  );
  const previews = useMessagesListPreviewDecrypt(
    items,
    me?.userUuid,
    previewV2,
    v2ListActiveDeviceUuid,
  );

  useEffect(() => {
    if (!groupsQuery.isSuccess || !groupsQuery.data) return;
    const mapped = groupsQuery.data.map((item) => mapGroupListItem(item));
    setGroupChats((prev) => mergeGroupListRefresh(prev, mapped));
    setKnownGroupUuids(mapped.map((g) => g.conversationUuid));
  }, [groupsQuery.data, groupsQuery.isSuccess, setKnownGroupUuids]);

  useEffect(() => {
    if (!tabFocused || !me?.userUuid || !fscpMaterial || groupChats.length === 0) return;
    const viewerUserUuid = me.userUuid;
    const agreementPrivateKey = fscpMaterial.agreementPrivateKey;
    const handle = warmGroupListPreviews(groupChats, {
      decryptOne: async (group) => {
        const wire = group.lastMessageEncryptedWire?.trim();
        if (!wire) return group.lastMessagePreview ?? "";
        const preview = await decryptGroupMessagePreview({
          encryptedPayload: wire,
          viewerUserUuid,
          agreementPrivateKey,
        });
        return preview ?? "🔒";
      },
    });
    void handle.done.then((next) => {
      if (next) setGroupPreviews(next);
    });
    return () => {
      handle.cancel();
    };
  }, [fscpMaterial, groupChats, me?.userUuid, tabFocused]);

  const archivedByPeer = overlayState.archivedByPeer;
  const archivedByConversation = overlayState.archivedByConversation ?? {};
  const mutedByPeer = overlayState.mutedByPeer;
  const customEntities = overlayState.entities;
  const customFolderDefs = useMemo(() => entitiesToFolderDefs(customEntities), [customEntities]);
  const membership = useMemo(() => membershipByEntityId(customEntities), [customEntities]);
  const knownCustomIds = useMemo(
    () => new Set(customEntities.map((e) => e.id)),
    [customEntities],
  );

  // Иконка Архива / лимит слотов — ORG maps + exact DM uuid dedupe.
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
  /** Pager: «все» слева (0), затем иконки папок слева→направо. */
  const folderPages = useMemo(
    () => chatListFolderPageIds(visibleFolders),
    [visibleFolders],
  );

  const folderPagerScroll = useMemo(
    () => ({
      scrollX: folderScrollX,
      pageWidthSV: folderPageWidthSV,
      pages: folderPages,
      returnFromPageSV: folderReturnFromPageSV,
      returnProgressSV: folderReturnProgressSV,
    }),
    [
      folderPageWidthSV,
      folderPages,
      folderReturnFromPageSV,
      folderReturnProgressSV,
      folderScrollX,
    ],
  );
  const canCreateFolder = useMemo(
    () => canCreateChatListFolder(archivedCount, customFolderDefs.length),
    [archivedCount, customFolderDefs.length],
  );
  const canArchivePeer = useMemo(
    () => canArchiveChatListPeer(archivedCount, customFolderDefs.length),
    [archivedCount, customFolderDefs.length],
  );

  const temporaryUntilByPeer = useTemporaryMuteUntilByPeer();
  const mutedDisplayByPeer = useMemo(() => {
    const now = Date.now();
    const next: Record<string, true> = { ...mutedByPeer };
    for (const [peerUuid, untilMs] of Object.entries(temporaryUntilByPeer)) {
      if (untilMs > now) next[peerUuid] = true;
    }
    return next;
  }, [mutedByPeer, temporaryUntilByPeer]);

  useEffect(() => {
    const id = setInterval(() => pruneExpiredTemporaryMutes(), 30_000);
    return () => clearInterval(id);
  }, []);

  const folderPickOptions = useMemo(
    () =>
      visibleFolders
        .filter((f) => f.id !== CHAT_LIST_ARCHIVE_FOLDER_ID)
        .map((f) => ({ id: f.id, label: f.label })),
    [visibleFolders],
  );

  const enterConversationSelect = useCallback((conversationUuid: string) => {
    setSearch("");
    setSortOpen(false);
    setCreateMenuOpen(false);
    setSelectionMenuOpen(false);
    closeMenu();
    setSelectedConversationUuids(new Set([conversationUuid]));
  }, [closeMenu]);

  const toggleConversationSelect = useCallback((conversationUuid: string) => {
    setSelectedConversationUuids((prev) => {
      if (!prev) return new Set([conversationUuid]);
      const next = new Set(prev);
      if (next.has(conversationUuid)) next.delete(conversationUuid);
      else next.add(conversationUuid);
      return next.size === 0 ? null : next;
    });
  }, []);

  const clearConversationSelect = useCallback(() => {
    setSelectionMenuOpen(false);
    setSelectedConversationUuids(null);
  }, []);

  const selectedDms = useMemo(() => {
    if (!selectedConversationUuids) return [] as MsgConversationDto[];
    return items.filter((c) => selectedConversationUuids.has(c.conversationUuid));
  }, [items, selectedConversationUuids]);

  const selectedGroups = useMemo(() => {
    if (!selectedConversationUuids) return [] as GroupChat[];
    return groupChats.filter((g) => selectedConversationUuids.has(g.conversationUuid));
  }, [groupChats, selectedConversationUuids]);

  const selectionMenuKind =
    selectedDms.length === 0 && selectedGroups.length > 0 ? "groupChat" : "dm";

  const selectionAnyMuted = selectedDms.some((c) => c.otherUserUuid in mutedDisplayByPeer);

  const selectionAllArchived = useMemo(() => {
    if (selectedDms.length === 0 && selectedGroups.length === 0) return false;
    const dmsArchived = selectedDms.every((c) => c.otherUserUuid in archivedByPeer);
    const groupsArchived = selectedGroups.every((g) =>
      isConversationArchived(g.conversationUuid, archivedByConversation),
    );
    return dmsArchived && groupsArchived;
  }, [archivedByConversation, archivedByPeer, selectedDms, selectedGroups]);

  const requireOrganizerKeys = useCallback(() => {
    if (organizerKeysReady) return true;
    setUnlockOpen(true);
    return false;
  }, [organizerKeysReady]);

  const notifyGroupsSkipped = useCallback(
    (action: "mute" | "unmute" | "folder") => {
      if (selectedGroups.length === 0) return;
      const hasDms = selectedDms.length > 0;
      if (action === "mute") {
        Alert.alert(
          hasDms ? "Заглушены личные чаты" : "Недоступно",
          "Заглушение групп пока не поддерживается.",
        );
        return;
      }
      if (action === "unmute") {
        Alert.alert(
          hasDms ? "Личные чаты снова со звуком" : "Недоступно",
          "Размут групп пока не поддерживается.",
        );
        return;
      }
      Alert.alert(
        hasDms ? "В папку добавлены личные чаты" : "Недоступно",
        "Группы в кастомные папки пока нельзя добавить.",
      );
    },
    [selectedDms.length, selectedGroups.length],
  );

  const bulkMuteForever = useCallback(() => {
    if (selectedDms.length === 0) {
      notifyGroupsSkipped("mute");
      return;
    }
    for (const c of selectedDms) {
      clearTemporaryMute(c.otherUserUuid);
      void setMuted(c.otherUserUuid, c.conversationUuid, true);
    }
    const skipped = selectedGroups.length > 0;
    clearConversationSelect();
    if (skipped) notifyGroupsSkipped("mute");
  }, [clearConversationSelect, notifyGroupsSkipped, selectedDms, selectedGroups.length, setMuted]);

  const bulkMuteTemporary = useCallback(() => {
    if (selectedDms.length === 0) {
      notifyGroupsSkipped("mute");
      return;
    }
    for (const c of selectedDms) {
      setTemporaryMute(c.otherUserUuid);
      void setMuted(c.otherUserUuid, c.conversationUuid, true);
    }
    const skipped = selectedGroups.length > 0;
    clearConversationSelect();
    if (skipped) notifyGroupsSkipped("mute");
  }, [clearConversationSelect, notifyGroupsSkipped, selectedDms, selectedGroups.length, setMuted]);

  const bulkUnmute = useCallback(() => {
    if (selectedDms.length === 0) {
      notifyGroupsSkipped("unmute");
      return;
    }
    for (const c of selectedDms) {
      clearTemporaryMute(c.otherUserUuid);
      void setMuted(c.otherUserUuid, c.conversationUuid, false);
    }
    const skipped = selectedGroups.length > 0;
    clearConversationSelect();
    if (skipped) notifyGroupsSkipped("unmute");
  }, [clearConversationSelect, notifyGroupsSkipped, selectedDms, selectedGroups.length, setMuted]);

  const bulkAddToFolder = useCallback(
    (folderId: string) => {
      if (!folderId || folderPickOptions.length === 0) {
        Alert.alert("Нет папок", "Сначала создайте папку или группу через «+».");
        return;
      }
      if (selectedDms.length === 0) {
        notifyGroupsSkipped("folder");
        return;
      }
      for (const c of selectedDms) {
        void addPeerToEntity(folderId, c.otherUserUuid);
      }
      const skipped = selectedGroups.length > 0;
      clearConversationSelect();
      if (skipped) notifyGroupsSkipped("folder");
    },
    [
      addPeerToEntity,
      clearConversationSelect,
      folderPickOptions.length,
      notifyGroupsSkipped,
      selectedDms,
      selectedGroups.length,
    ],
  );

  const bulkArchive = useCallback(
    (archived: boolean) => {
      if (!requireOrganizerKeys()) return;
      if (archived && !canArchivePeer) {
        Alert.alert(
          "Лимит папок",
          "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
        );
        return;
      }
      void (async () => {
        let failed = false;
        for (const c of selectedDms) {
          const ok = await setArchived(c.otherUserUuid, c.conversationUuid, archived);
          if (archived && !ok) failed = true;
        }
        for (const g of selectedGroups) {
          const ok = await setGroupArchived(g.conversationUuid, archived);
          if (archived && !ok) failed = true;
        }
        if (failed) {
          Alert.alert(
            "Лимит папок",
            "Нельзя архивировать: уже заняты все четыре слота иконок. Удалите папку, чтобы освободить место для Архива.",
          );
        }
        requestTabBadgesRefresh();
        clearConversationSelect();
      })();
    },
    [
      canArchivePeer,
      clearConversationSelect,
      requireOrganizerKeys,
      selectedDms,
      selectedGroups,
      setArchived,
      setGroupArchived,
    ],
  );

  const bulkDelete = useCallback(() => {
    const dmCount = selectedDms.length;
    const groupCount = selectedGroups.length;
    const title =
      groupCount > 0 && dmCount === 0
        ? groupCount === 1
          ? "Выйти из группы?"
          : `Выйти из ${groupCount} групп?`
        : dmCount + groupCount === 1
          ? "Удалить чат?"
          : `Удалить ${dmCount + groupCount} чатов?`;
    const body =
      groupCount > 0 && dmCount === 0
        ? "Вы больше не будете получать сообщения этих групп."
        : "Выбранные чаты будут удалены.";
    Alert.alert(title, body, [
      { text: "Отмена", style: "cancel" },
      {
        text: groupCount > 0 && dmCount === 0 ? "Выйти" : "Удалить",
        style: "destructive",
        onPress: () => {
          void (async () => {
            try {
              for (const c of selectedDms) {
                await apiDeleteConversation(c.conversationUuid, c.otherUserUuid);
              }
              for (const g of selectedGroups) {
                try {
                  await apiLeaveGroup(g.conversationUuid);
                } catch (e) {
                  if (!(e instanceof ApiRequestError && (e.status === 404 || e.status === 403))) {
                    throw e;
                  }
                }
              }
              void queryClient.invalidateQueries({ queryKey: ["conversations"] });
              void queryClient.invalidateQueries({ queryKey: ["groups"] });
              requestTabBadgesRefresh();
              clearConversationSelect();
            } catch {
              Alert.alert("Не удалось выполнить", "Попробуйте ещё раз.");
            }
          })();
        },
      },
    ]);
  }, [clearConversationSelect, queryClient, selectedDms, selectedGroups]);

  useEffect(() => {
    if (!selectionMode) return;
    const sub = BackHandler.addEventListener("hardwareBackPress", () => {
      if (selectionMenuOpen) {
        setSelectionMenuOpen(false);
        return true;
      }
      clearConversationSelect();
      return true;
    });
    return () => sub.remove();
  }, [clearConversationSelect, selectionMenuOpen, selectionMode]);

  const activeFolder = normalizeChatListFolder(listFolder, archivedCount, knownCustomIds);

  useEffect(() => {
    clearConversationSelect();
  }, [activeFolder, clearConversationSelect]);

  // Вход в поиск сбрасывает выбор; выход из поиска (в т.ч. при long-press) — нет.
  useEffect(() => {
    if (!hasSearch) return;
    clearConversationSelect();
  }, [clearConversationSelect, hasSearch]);

  useEffect(() => {
    if (listFolder !== activeFolder) setListFolder(activeFolder);
  }, [activeFolder, listFolder]);

  /**
   * Владелец записей гейта скамьи: фокус списка и его скролл. Пуш треда
   * снимает фокус отсюда, но оболочка треда тут же держит вкладку сама —
   * очередь не гаснет, пока открыт чат; гаснет уход с вкладки Messages.
   */
  const warmGateOwner = useMemo(() => Symbol("chat-list"), []);
  useEffect(() => () => clearChatWarmGateOwner(warmGateOwner), [warmGateOwner]);
  useFocusEffect(
    useCallback(() => {
      tabFocusedRef.current = true;
      setTabFocused(true);
      setConversationsListFocused(true);
      // Страховка push-перехода: exit уже отыграл к моменту фокуса,
      // сброс чинит аварийные пути (pop без анимации). Пока в стеке есть
      // маршрут треда — сброс запрещён даже в окне между shellPushed
      // и маунтом оболочки: release парковки оставил бы прозрачный modal
      // поверх списка и уронил бы поле ввода в список.
      const stackRoutes = navigation.getState()?.routes;
      if ((stackRoutes?.length ?? 1) <= 1) resetChatPushProgress();
      // Сборка окон — гейт включает её следующим кадром, не вместе с сетевым
      // добором свежести; скролл списка он читает сам (см. ниже).
      setChatWarmScreenFocused(warmGateOwner, true);
      // Обновления свежести — за кадрами посадки (FOCUS_REFRESH_DELAY_MS).
      // Ни одно из них не нужно первому кадру списка: данные уже показаны из
      // кэша, запросы лишь досыпают изменения, сделанные в других клиентах.
      const refreshTimer = setTimeout(() => {
        // Папки/архив с сервера (Web мог создать, пока Mobile был в фоне).
        void refreshOverlay();
        const conversationQuery = conversationQueryRef.current;
        if (
          Date.now() - conversationQuery.dataUpdatedAt >
          CONVERSATIONS_STALE_REFETCH_MS
        ) {
          void conversationQuery.refetch();
        }
        const groups = groupsQueryRef.current;
        if (Date.now() - groups.dataUpdatedAt > GROUPS_STALE_REFETCH_MS) {
          void groups.refetch();
        }
        if (fscpStatus === "registration_pending") {
          void retryPendingOperation();
        }
        void sharedPresenceStore.resyncSnapshots().catch(() => {});
      }, FOCUS_REFRESH_DELAY_MS);
      return () => {
        clearTimeout(refreshTimer);
        tabFocusedRef.current = false;
        setTabFocused(false);
        setConversationsListFocused(false);
        setChatWarmScreenFocused(warmGateOwner, false);
      };
    }, [
      fscpStatus,
      navigation,
      refreshOverlay,
      retryPendingOperation,
      warmGateOwner,
    ]),
  );
  useEffect(() => {
    // Уход со списка (вкладка, другой экран). Push play уже не holding — не снимается.
    return navigation.addListener("blur", () => {
      cancelChatPushParkFromLeave();
    });
  }, [navigation]);

  /**
   * Push-переход чата: список остаётся на месте с параллаксом и затемнением.
   * Dim только opacity и касания не перехватывает — кнопки списка и таб-бара
   * живы, пока чат ещё не встал на место.
   */
  const { width: windowWidth } = useWindowDimensions();
  const chatPushParallaxStyle = useAnimatedStyle(() => ({
    transform: [
      { translateX: -CHAT_PUSH_PARALLAX * windowWidth * chatPushProgress.value },
    ],
  }));
  const chatPushDimStyle = useAnimatedStyle(() => ({
    opacity: CHAT_PUSH_DIM * chatPushProgress.value,
  }));
  const banner = v2OwnsEncryption
    ? v2ProvisioningBanner(v2Provisioning)
    : fscpBannerMessage(fscpStatus);

  const filterFolderList = useCallback(
    (folder: ChatListFolderId) => {
      let list = filterConversationsByFolder(items, folder, archivedByPeer, membership);
      if (sortBy === "unread") {
        list = list.filter((item) => item.unreadCount > 0);
      }
      return list;
    },
    [archivedByPeer, items, membership, sortBy],
  );

  const dataByPage = useMemo(() => {
    const map = new Map<ChatListFolderId, MessagesFolderListRow[]>();
    for (const folder of folderPages) {
      map.set(
        folder,
        toFolderListRows(
          filterFolderList(folder),
          previews,
          groupChats,
          groupPreviews,
          folder,
          sortBy,
          archivedByConversation,
        ),
      );
    }
    return map;
  }, [
    archivedByConversation,
    filterFolderList,
    folderPages,
    groupChats,
    groupPreviews,
    previews,
    sortBy,
  ]);

  const chatWarmTargets = useMemo(() => {
    const ordered: ChatPushParkParams[] = [];
    const seen = new Set<string>();
    const pushFolder = (folder: ChatListFolderId) => {
      const rows = dataByPage.get(folder);
      if (!rows) return;
      for (const row of rows) {
        const params = parkParamsFromListRow(row);
        const id = params.conversationUuid.trim().toLowerCase();
        if (!id || seen.has(id)) continue;
        seen.add(id);
        ordered.push(params);
      }
    };
    pushFolder(activeFolder);
    for (const folder of folderPages) pushFolder(folder);
    return ordered;
  }, [activeFolder, dataByPage, folderPages]);
  useEffect(() => {
    const byId = new Map(
      chatWarmTargets.map((params) => [params.conversationUuid.trim().toLowerCase(), params]),
    );
    const readPage = (id: string): readonly MsgMessageDto[] | null | undefined => {
      const params = byId.get(id);
      if (params == null) return null;
      const key = threadFirstPageQueryKey(
        params.kind === "groupChat"
          ? { kind: "group", conversationUuid: params.conversationUuid }
          : {
              kind: "dm",
              conversationUuid: params.conversationUuid,
              otherUserUuid: params.otherUserUuid ?? "",
            },
      );
      return queryClient.getQueryData<{ items?: readonly MsgMessageDto[] }>(key)?.items;
    };
    const readDecrypt = (message: MsgMessageDto) =>
      messageThreadDecryptCache.getMessage(messageDecryptCacheKey(message));
    // Слот берёт только терминальный хвост. Страница без расшифровки не
    // холодная: иначе очередь монтирует ленту поверх того же decrypt.
    setChatWarmCachedProbe((id) =>
      isChatWarmBenchPageReady({ messages: readPage(id), readDecrypt }),
    );
    setChatWarmHeldProbe((id) => {
      const messages = readPage(id);
      if (messages == null) return false;
      return !isChatWarmBenchPageReady({ messages, readDecrypt });
    });
    syncChatWarmTargets(chatWarmTargets);
    return () => {
      setChatWarmCachedProbe(null);
      setChatWarmHeldProbe(null);
    };
  }, [chatWarmTargets, queryClient]);
  useEffect(() => {
    // Скролл списка (реестр scrollActivity) — пауза очереди; покой — пачка
    // следующим кадром. Фокус вкладки гейт складывает сам.
    setChatWarmScrollBusy(warmGateOwner, !isScrollSettled());
    return subscribeScrollSettled((settled) => {
      setChatWarmScrollBusy(warmGateOwner, !settled);
    });
  }, [warmGateOwner]);

  /** Поиск — один список без pager (папки скрыты). */
  const searchListData = useMemo(() => {
    const queryText = search.trim().toLowerCase();
    if (!queryText) return [] as MessagesFolderListRow[];
    let rows = toFolderListRows(
      filterFolderList(activeFolder),
      previews,
      groupChats,
      groupPreviews,
      activeFolder,
      sortBy,
      archivedByConversation,
    );
    rows = rows.filter((row) => {
      if (row.kind === "groupChat") {
        const preview = formatGroupListPreview({
          preview: row.preview || row.group.lastMessagePreview || "",
          isFromMe: row.group.lastMessageIsFromMe,
          senderDisplayName: row.group.lastMessageSenderDisplayName,
        }).toLowerCase();
        return row.group.title.toLowerCase().includes(queryText) || preview.includes(queryText);
      }
      const preview = (
        previews[row.item.conversationUuid] ??
        row.item.lastMessageContent ??
        "…"
      ).toLowerCase();
      return (
        row.item.otherDisplayName.toLowerCase().includes(queryText) ||
        row.item.otherUsername.toLowerCase().includes(queryText) ||
        preview.includes(queryText)
      );
    });
    return rows;
  }, [
    activeFolder,
    archivedByConversation,
    filterFolderList,
    groupChats,
    groupPreviews,
    previews,
    search,
    sortBy,
  ]);

  useEffect(() => {
    const uuids = items.map((c) => c.otherUserUuid).filter(Boolean);
    if (!sharedPresenceStore.surfacesAccepted) {
      return () => sharedPresenceStore.unregisterSurface("messages-list");
    }
    sharedPresenceStore.registerSurface("messages-list", uuids);
    if (tabFocusedRef.current) {
      void sharedPresenceStore.resyncSnapshots().catch(() => {});
    }
    return () => sharedPresenceStore.unregisterSurface("messages-list");
  }, [items, presenceEpoch]);

  const closeDropdowns = useCallback(() => {
    setSortOpen(false);
    setCreateMenuOpen(false);
    setSelectionMenuOpen(false);
  }, []);

  const handleSortOpenChange = useCallback((open: boolean) => {
    setSortOpen(open);
    if (open) {
      setCreateMenuOpen(false);
      closeMenu();
    }
  }, [closeMenu]);

  const onBannerAction = () => {
    if (v2OwnsEncryption) {
      if (v2Provisioning?.kind === "pending" && me?.userUuid) {
        void provisionV2DeviceForOwner(me.userUuid);
      }
      return;
    }
    if (fscpStatus === "orphan_local_profile") {
      void publishLocalKeyConfirmed();
      return;
    }
    if (fscpStatus === "registration_pending") {
      void retryPendingOperation();
      return;
    }
    // Парольные статусы (needs_restore/wrong_password/backup_not_found/key_mismatch) →
    // inline-восстановление на месте, без перехода в Настройки → Безопасность.
    unlockDismissedRef.current = false;
    setUnlockOpen(true);
  };

  return (
    <Reanimated.View style={[styles.root, chatPushParallaxStyle]}>
      <TabScreenHeader
        title="Сообщения"
        placeholder="Поиск чатов и сообщений"
        value={search}
        onChangeText={(value) => {
          setSearch(value);
          closeDropdowns();
        }}
        dismissKey={`${activeFolder}:${searchDismissEpoch}`}
        onBeforeMenuOpen={closeDropdowns}
        onSearchActiveChange={(active) => {
          if (active) closeDropdowns();
        }}
        holdSearchFocusRef={holdSearchFocusRef}
        createAction={{
          accessibilityLabel: "Создать папку или группу",
          anchorRef: createAnchorRef,
          onPress: () => {
            setSortOpen(false);
            closeMenu();
            setCreateMenuOpen(true);
          },
        }}
        selectionChrome={
          selectionMode
            ? {
                selectedCount: selectedConversationUuids?.size ?? 0,
                onClose: clearConversationSelect,
                moreAction: {
                  accessibilityLabel: "Действия с выбранными",
                  anchorRef: selectionMoreAnchorRef,
                  onPress: () => {
                    setSortOpen(false);
                    closeMenu();
                    setCreateMenuOpen(false);
                    setSelectionMenuOpen(true);
                  },
                },
              }
            : undefined
        }
        searchTags={SEARCH_SUGGESTION_TAGS.messages}
        searchTagId={searchTagId}
        onSearchTagIdChange={setSearchTagId}
        idleMode="custom"
        extraBeforeSwap={
          banner ? (
            <View style={styles.banner}>
              <Text style={styles.bannerText}>{banner.text}</Text>
              {banner.action ? (
                <Pressable onPress={onBannerAction}>
                  <Text style={styles.bannerAction}>{banner.action}</Text>
                </Pressable>
              ) : null}
            </View>
          ) : null
        }
        idle={
          <View style={styles.navigationRow}>
            <TabDropdownPicker
              accessibilityLabel="Сортировка"
              options={SORT_OPTIONS}
              activeId={sortBy}
              open={sortOpen}
              onOpenChange={handleSortOpenChange}
              onSelect={(id) => setSortBy(id as SortBy)}
            />
            <MessagesChatFolders
              folders={visibleFolders}
              activeFolder={activeFolder}
              pagerScroll={folderPagerScroll}
              onSelect={(folder) => {
                // Как switchKind на ленте: цель + cancel предыдущего settle.
                folderPagerRef.current?.selectFolder(folder);
              }}
              onDeleteFolder={(folderId) => {
                void removeEntity(folderId);
                if (listFolder === folderId) {
                  folderPagerRef.current?.selectFolder("all");
                }
              }}
            />
          </View>
        }
      />

      <ConversationMoreMenu
        open={selectionMenuOpen}
        onClose={() => setSelectionMenuOpen(false)}
        anchorRef={selectionMoreAnchorRef}
        kind={selectionMenuKind}
        isMuted={selectionAnyMuted}
        isArchived={selectionAllArchived}
        onMuteForever={bulkMuteForever}
        onMuteTemporary={bulkMuteTemporary}
        onUnmute={bulkUnmute}
        folderOptions={folderPickOptions}
        onAddToFolder={bulkAddToFolder}
        onArchive={() => bulkArchive(true)}
        onUnarchive={() => bulkArchive(false)}
        onDelete={bulkDelete}
      />

      <DropdownMenuOverlay
        open={createMenuOpen}
        onClose={() => setCreateMenuOpen(false)}
        anchorRef={createAnchorRef}
        menuStyle={styles.createMenu}
        alignEnd
      >
        <Pressable
          accessibilityRole="menuitem"
          style={({ pressed }) => [styles.createMenuItem, pressed && styles.createMenuItemPressed]}
          onPress={() => {
            setCreateMenuOpen(false);
            if (!canCreateFolder) {
              Alert.alert(
                "Лимит папок",
                "Можно показать не больше четырёх иконок, включая Архив. Удалите папку или уберите чаты из архива.",
              );
              return;
            }
            setCreateFolderOpen(true);
          }}
        >
          <View style={styles.createMenuItemIcon}>
            <Ionicons name="folder-outline" size={sp(18)} color={floraColors.gray} />
          </View>
          <Text style={styles.createMenuLabel}>Папка</Text>
        </Pressable>
        <Pressable
          accessibilityRole="menuitem"
          style={({ pressed }) => [styles.createMenuItem, pressed && styles.createMenuItemPressed]}
          onPress={() => {
            setCreateMenuOpen(false);
            setCreateGroupOpen(true);
          }}
        >
          <View style={styles.createMenuItemIcon}>
            <Ionicons name="people-outline" size={sp(18)} color={floraColors.gray} />
          </View>
          <Text style={styles.createMenuLabel}>Группа</Text>
        </Pressable>
      </DropdownMenuOverlay>

      <View style={styles.body}>
        <View style={styles.pagerHost} pointerEvents={hasSearch ? "none" : "auto"}>
          <MessagesFolderPager
            ref={folderPagerRef}
            pages={folderPages}
            activeFolder={activeFolder}
            onActiveFolderChange={setListFolder}
            scrollX={folderScrollX}
            pageWidthSV={folderPageWidthSV}
            returnFromPageSV={folderReturnFromPageSV}
            returnProgressSV={folderReturnProgressSV}
            dataByPage={dataByPage}
            listPaddingBottom={listPaddingBottom}
            refreshing={pullRefreshing}
            onRefresh={onPullRefresh}
            loading={query.isLoading}
            error={query.isError}
            emptyMessage={(folder) => emptyListMessage(false, items.length + groupChats.length, folder)}
            selectionMode={selectionMode}
            selectedConversationUuids={selectedConversationUuids ?? EMPTY_SELECTED}
            onEnterSelect={enterConversationSelect}
            onToggleSelect={toggleConversationSelect}
            onPanStart={bumpSearchDismiss}
            onListScrollBegin={onListScrollBegan}
            onListIdle={(row) => {
              if (row.kind === "groupChat") {
                warmChatOpenThreadAtPressIn({
                  kind: "group",
                  conversationUuid: row.group.conversationUuid,
                });
                return;
              }
              warmChatOpenThreadAtPressIn({
                kind: "dm",
                conversationUuid: row.item.conversationUuid,
                otherUserUuid: row.item.otherUserUuid,
              });
            }}
          />
        </View>
        {hasSearch ? (
          <View style={styles.searchOverlay}>
            <FlashList
              data={searchListData}
              keyExtractor={(item) =>
                item.kind === "groupChat"
                  ? `g:${item.group.conversationUuid}`
                  : item.item.conversationUuid
              }
              contentContainerStyle={[styles.listContent, { paddingBottom: listPaddingBottom }]}
              showsVerticalScrollIndicator={false}
              nestedScrollEnabled={false}
              keyboardDismissMode="on-drag"
              onScrollBeginDrag={() => {
                bumpSearchDismiss();
                onListScrollBegan();
              }}
              renderScrollComponent={PagerOverlayScroll}
              refreshControl={
                <RefreshControl
                  refreshing={pullRefreshing}
                  onRefresh={onPullRefresh}
                  tintColor={floraColors.greenLight}
                />
              }
              extraData={`${selectionMode ? "1" : "0"}|${[...(selectedConversationUuids ?? EMPTY_SELECTED)].join(",")}`}
              renderItem={({ item }) => {
                const uuid =
                  item.kind === "groupChat"
                    ? item.group.conversationUuid
                    : item.item.conversationUuid;
                const selected = selectedConversationUuids?.has(uuid) ?? false;
                return item.kind === "groupChat" ? (
                  <GroupConversationListRow
                    group={item.group}
                    preview={item.preview}
                    selectionMode={selectionMode}
                    selected={selected}
                    onEnterSelect={() => enterConversationSelect(uuid)}
                    onToggleSelect={() => toggleConversationSelect(uuid)}
                  />
                ) : (
                  <ConversationListRow
                    item={item.item}
                    selectionMode={selectionMode}
                    selected={selected}
                    onEnterSelect={() => enterConversationSelect(uuid)}
                    onToggleSelect={() => toggleConversationSelect(uuid)}
                  />
                );
              }}
              ListEmptyComponent={
                query.isLoading ? (
                  <View style={styles.loading}>
                    <ActivityIndicator color={floraColors.greenLight} />
                    <Text style={styles.emptyHint}>Загрузка чатов…</Text>
                  </View>
                ) : query.isError ? (
                  <Text style={styles.emptyHint}>Не удалось загрузить чаты.</Text>
                ) : (
                  <Text style={styles.emptyHint}>
                    {emptyListMessage(true, items.length, activeFolder)}
                  </Text>
                )
              }
            />
          </View>
        ) : null}
      </View>

      <CreateChatFolderSheet
        visible={createFolderOpen}
        onClose={() => setCreateFolderOpen(false)}
        conversations={items}
        onCreate={(result) => {
          void (async () => {
            const created = await createFolder({
              label: result.name,
              icon: result.icon,
              memberPeerUuids: result.memberUserUuids,
            });
            if (created) {
              folderPagerRef.current?.selectFolder(created.id);
              return;
            }
            Alert.alert(
              "Не удалось создать папку",
              "Возможно, заняты все слоты иконок — удалите папку или очистите архив.",
            );
          })();
        }}
      />

      <CreateGroupSheet
        visible={createGroupOpen}
        conversations={items}
        onClose={() => setCreateGroupOpen(false)}
        onCreated={(detail) => {
          void queryClient.invalidateQueries({ queryKey: ["groups"] });
          openGroupChat(detail.conversationUuid, detail.title);
        }}
      />

      <FscpUnlockSheet
        visible={unlockOpen}
        userUuid={me?.userUuid ?? null}
        onClose={() => {
          unlockDismissedRef.current = true;
          setUnlockOpen(false);
        }}
      />

      <Reanimated.View pointerEvents="none" style={[styles.chatPushDim, chatPushDimStyle]} />
    </Reanimated.View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  root: { flex: 1, backgroundColor: floraColors.bg },
  /** Затемнение списка под push чата (внутри параллаксящего root). */
  chatPushDim: {
    position: "absolute",
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
    backgroundColor: "#000",
    opacity: 0,
    zIndex: 200,
  },
  body: {
    flex: 1,
    overflow: "hidden",
  },
  pagerHost: {
    flex: 1,
  },
  searchOverlay: {
    ...StyleSheet.absoluteFill,
    backgroundColor: floraColors.bg,
    zIndex: 1,
  },
  banner: {
    backgroundColor: "rgba(255, 180, 60, 0.12)",
    borderRadius: sPx(8),
    padding: sPx(12),
    gap: sPx(8),
  },
  bannerText: {
    color: floraColors.text,
    fontSize: kegl(13),
    lineHeight: sPx(18),
  },
  bannerAction: {
    color: floraColors.greenLight,
    fontSize: kegl(14),
    fontWeight: "600",
  },
  navigationRow: {
    flexDirection: "row",
    alignItems: "flex-end",
    justifyContent: "space-between",
    width: "100%",
    gap: floraSpacing.grid,
    overflow: "visible",
  },
  /** Как PostMoreMenu / TabDropdown — не popoverInset из compose. */
  createMenu: {
    minWidth: 40 * floraSpacing.gridFine,
    maxWidth: 56 * floraSpacing.gridFine,
    borderRadius: sPx(12),
    backgroundColor: floraColors.bg,
    borderWidth: 1,
    borderColor: floraColors.overlay(0.06),
    padding: floraSpacing.gridFine * 1.5,
    overflow: "hidden",
    shadowColor: "#000",
    shadowOffset: { width: 0, height: 4 },
    shadowOpacity: 0.4,
    shadowRadius: 24,
    elevation: 12,
  },
  createMenuItem: {
    flexDirection: "row",
    alignItems: "center",
    gap: floraSpacing.grid,
    width: "100%",
    paddingVertical: floraSpacing.gridFine * 1.5,
    paddingHorizontal: floraSpacing.gridFine * 2,
    borderRadius: sPx(8),
  },
  createMenuItemPressed: {
    backgroundColor: floraColors.overlay(0.06),
  },
  createMenuItemIcon: {
    width: sPx(24),
    height: sPx(24),
    alignItems: "center",
    justifyContent: "center",
  },
  createMenuLabel: {
    flex: 1,
    color: floraColors.overlay(0.9),
    fontSize: kegl(14),
    fontWeight: "400",
    letterSpacing: tracking(0.42),
  },
  listContent: {},
  loading: {
    alignItems: "center",
    gap: floraSpacing.grid,
    paddingVertical: floraSpacing.grid * 3,
  },
  emptyHint: {
    color: floraColors.gray,
    textAlign: "center",
    marginTop: floraSpacing.grid * 3,
    paddingHorizontal: floraSpacing.grid * 2,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
    lineHeight: sPx(22),
  },
}));
