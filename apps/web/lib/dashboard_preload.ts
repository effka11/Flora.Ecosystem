import {
  apiGetMe,
  apiGetPrivacySettings,
  avatarImageUrl,
  isDevLocalOfflineSession,
  syncStoredSessionTokens,
} from "@/lib/auth";
import { createCachedResource, createKeyedCachedResource, type CachedResource } from "@/lib/cached_resource";
import { preloadConversationThreads } from "@/lib/conversation_threads_cache";
import { preloadGroupConversationThreads } from "@/lib/group_threads_cache";
import { msgGetConversations, type MsgConversationsPage } from "@/lib/messaging_api";
import {
  apiGetMusicLibrary,
  apiGetMusicPlaylists,
  type MusicPlaylistSummaryDto,
  type MusicTrackDto,
} from "@/lib/music_api";
import { apiListNotifications, type NotificationDto } from "@/lib/notifications_api";
import {
  apiGetFeed,
  apiGetProfileFollowers,
  apiGetProfileFollowing,
  apiGetProfilePosts,
  apiGetPublicProfile,
  apiGetRecommendedCommunities,
  apiGetRecommendedUsers,
  apiListOwnedCommunities,
  apiListProfileCommunities,
  apiListPublicCommunities,
  type FeedKind,
  type FeedPageDto,
  type OwnedCommunityDto,
  type PeopleListEntryDto,
  type ProfileCommunityDto,
  type ProfilePostDto,
  type PublicProfileDto,
  type RecommendedUserDto,
} from "@/lib/social_api";

export type { CachedResource } from "@/lib/cached_resource";

/** Пауза между задачами внутри фоновой волны (некритичные вкладки). */
const PREFETCH_WAVE_DELAY_MS = 250;
/** Старт фоновых волн после критического prefetch (feed/messages/notifications уже без задержки). */
const PREFETCH_BACKGROUND_START_MS = 400;
const IMAGE_WARMUP_LIMIT = 12;
/** Сколько верхних диалогов прогревать до открытия Messages. */
export const TOP_THREAD_PRELOAD_COUNT = 4;

export type CommunitiesPreloadBundle = {
  ownedList: OwnedCommunityDto[];
  meUsername: string | null;
  recommendedList: OwnedCommunityDto[];
  publicList: OwnedCommunityDto[];
  subscribedList: ProfileCommunityDto[];
};

export type ProfilePreloadBundle = {
  publicProfile: PublicProfileDto;
  posts: ProfilePostDto[];
};

async function fetchCommunitiesBundle(): Promise<CommunitiesPreloadBundle> {
  const [ownedList, me] = await Promise.all([apiListOwnedCommunities(), apiGetMe().catch(() => null)]);

  if (isDevLocalOfflineSession()) {
    return {
      ownedList,
      meUsername: me?.username ?? null,
      recommendedList: [],
      publicList: [],
      subscribedList: [],
    };
  }

  const [recommendedList, publicList] = await Promise.all([
    apiGetRecommendedCommunities(),
    apiListPublicCommunities(),
  ]);
  const subscribedList = me?.username
    ? await apiListProfileCommunities(me.username).catch(() => [])
    : [];

  return {
    ownedList,
    meUsername: me?.username ?? null,
    recommendedList,
    publicList,
    subscribedList,
  };
}

export const feedRecommendationsCache = createCachedResource(() => apiGetFeed(30, null, "recommendations"));
export const feedSubscriptionsCache = createCachedResource(() => apiGetFeed(30, null, "subscriptions"));
export const conversationsCache = createCachedResource(() => msgGetConversations());
export const peopleRecommendedCache = createCachedResource(() => apiGetRecommendedUsers(40));
export const peopleFollowersCache = createKeyedCachedResource((username: string) =>
  apiGetProfileFollowers(username, 0, 50),
);
export const peopleFollowingCache = createKeyedCachedResource((username: string) =>
  apiGetProfileFollowing(username, 0, 50),
);
export const communitiesBundleCache = createCachedResource(fetchCommunitiesBundle);
export const musicLibraryCache = createCachedResource(() => apiGetMusicLibrary());
export const musicPlaylistsCache = createCachedResource(() => apiGetMusicPlaylists());
export const notificationsAllCache = createCachedResource(() =>
  apiListNotifications({ category: "all", take: 100 }),
);
export const profileBundleCache = createKeyedCachedResource(async (username: string): Promise<ProfilePreloadBundle> => {
  const [publicProfile, posts] = await Promise.all([
    apiGetPublicProfile(username),
    apiGetProfilePosts(username, 0, 30),
  ]);
  return { publicProfile, posts };
});
export const privacySettingsCache = createCachedResource(() => apiGetPrivacySettings());

export function feedCacheForKind(kind: FeedKind): CachedResource<FeedPageDto> {
  return kind === "subscriptions" ? feedSubscriptionsCache : feedRecommendationsCache;
}

export function invalidateFeedCaches(): void {
  feedRecommendationsCache.invalidate();
  feedSubscriptionsCache.invalidate();
}

export function invalidateProfileCache(username?: string): void {
  if (username) {
    profileBundleCache.invalidate(username);
    return;
  }
  profileBundleCache.invalidate();
}

export function invalidateMusicCaches(): void {
  musicLibraryCache.invalidate();
  musicPlaylistsCache.invalidate();
}

export function invalidatePeopleCaches(username?: string): void {
  peopleRecommendedCache.invalidate();
  if (username) {
    peopleFollowersCache.invalidate(username);
    peopleFollowingCache.invalidate(username);
    return;
  }
  peopleFollowersCache.invalidate();
  peopleFollowingCache.invalidate();
}

export function invalidateNotificationsCache(): void {
  notificationsAllCache.invalidate();
}

function normalizeUsernameKey(username: string): string {
  return username.trim().replace(/^@+/, "");
}

function collectAvatarWarmupUrls(): string[] {
  const urls = new Set<string>();

  const conversations = conversationsCache.peek();
  if (conversations) {
    for (const item of conversations.items) {
      const avatarUuid = item.otherAvatarUuid?.trim();
      if (avatarUuid) urls.add(avatarImageUrl(avatarUuid));
      if (urls.size >= IMAGE_WARMUP_LIMIT) break;
    }
  }

  return [...urls].slice(0, IMAGE_WARMUP_LIMIT);
}

export function warmupDashboardAvatarImages(): void {
  if (typeof window === "undefined") return;
  for (const url of collectAvatarWarmupUrls()) {
    const img = new Image();
    img.decoding = "async";
    img.src = url;
  }
}

function scheduleIdleTask(task: () => void, delayMs = 0): void {
  if (typeof window === "undefined") return;
  const run = () => {
    if ("requestIdleCallback" in window) {
      window.requestIdleCallback(() => task(), { timeout: 2_000 });
      return;
    }
    task();
  };
  if (delayMs <= 0) {
    run();
    return;
  }
  window.setTimeout(run, delayMs);
}

function runPrefetchWave(tasks: Array<() => void>, startDelayMs: number): void {
  tasks.forEach((task, index) => {
    scheduleIdleTask(task, startDelayMs + index * PREFETCH_WAVE_DELAY_MS);
  });
}

function preloadMessageEmojiPickerChunk(): void {
  void import("@/app/(dashboard)/messages/message_emoji_picker")
    .then((mod) => mod.preloadMessageEmojiPicker())
    .catch(() => {});
}

/** Dedupe фоновых волн + pending thread prefetch до появления viewerUuid. */
let backgroundPrefetchUserKey: string | null = null;
let pendingThreadPrefetch: Promise<MsgConversationsPage | null> | null = null;
let pendingThreadViewerNorm = "";
let lastThreadPrefetchSignature = "";

function runTopThreadPrefetch(viewerNorm: string, page: MsgConversationsPage): void {
  const peerUuids = page.items
    .slice(0, TOP_THREAD_PRELOAD_COUNT)
    .map((item) => item.otherUserUuid)
    .filter(Boolean);
  if (peerUuids.length === 0) return;
  const signature = `${viewerNorm}|${peerUuids.join(",")}`;
  if (lastThreadPrefetchSignature === signature) return;
  lastThreadPrefetchSignature = signature;
  preloadConversationThreads(viewerNorm, peerUuids);
}

/** Ciphertext only: refresh stale DM and group pages of the idle warm set. */
export function refreshIdleCiphertext(
  viewerNorm: string,
  peerUuids: readonly string[],
  groupUuids: readonly string[],
): void {
  if (!viewerNorm.trim()) return;
  preloadConversationThreads(viewerNorm, [...peerUuids]);
  preloadGroupConversationThreads(viewerNorm, [...groupUuids]);
}

/**
 * После списка чатов — прогреть верхние треды.
 * Без viewerUuid только держит список в pending; треды стартуют через attachPendingThreadPrefetchViewer.
 */
function prefetchTopConversationThreads(viewerUuid?: string | null): void {
  const viewerNorm = viewerUuid?.trim().toLowerCase() ?? pendingThreadViewerNorm;

  const finish = (page: MsgConversationsPage | null) => {
    if (!page?.items.length) return;
    if (!viewerNorm) {
      pendingThreadPrefetch = Promise.resolve(page);
      return;
    }
    pendingThreadPrefetch = null;
    runTopThreadPrefetch(viewerNorm, page);
  };

  const cached = conversationsCache.peek();
  if (cached) {
    finish(cached);
    return;
  }

  if (!pendingThreadPrefetch) {
    pendingThreadPrefetch = conversationsCache.get().catch(() => null);
  }
  void pendingThreadPrefetch.then(finish);
}

/** Когда apiGetMe вернул uuid — догрузить треды, если список уже прогрет без viewer. */
export function attachPendingThreadPrefetchViewer(viewerUuid: string): void {
  const viewerNorm = viewerUuid.trim().toLowerCase();
  if (!viewerNorm) return;
  pendingThreadViewerNorm = viewerNorm;
  prefetchTopConversationThreads(viewerNorm);
}

/** Сброс dedupe фоновых волн / pending thread prefetch (logout / смена сессии). */
export function resetDashboardPrefetchState(): void {
  backgroundPrefetchUserKey = null;
  pendingThreadPrefetch = null;
  pendingThreadViewerNorm = "";
  lastThreadPrefetchSignature = "";
}

/** Ранний prefetch вкладки «Сообщения» (наведение / pointerdown в сайдбаре). */
export function startMessagesTabPrefetch(viewerUuid?: string | null): void {
  if (typeof window === "undefined") return;
  conversationsCache.prefetch();
  preloadMessageEmojiPickerChunk();
  prefetchTopConversationThreads(viewerUuid);
}

/** Prefetch данных вкладки по href сайдбара (hover / pointerdown до перехода). */
export function startTabPrefetch(href: string, options?: { username?: string | null; viewerUuid?: string | null }): void {
  if (typeof window === "undefined") return;
  const path = href.split("?")[0]?.split("#")[0] ?? href;
  const username = options?.username ? normalizeUsernameKey(options.username) : "";

  if (path === "/messages" || path.startsWith("/messages/")) {
    startMessagesTabPrefetch(options?.viewerUuid);
    return;
  }
  if (path === "/feed" || path.startsWith("/feed/")) {
    feedRecommendationsCache.prefetch();
    feedSubscriptionsCache.prefetch();
    return;
  }
  if (path === "/notifications" || path.startsWith("/notifications/")) {
    notificationsAllCache.prefetch();
    return;
  }
  if (path === "/people" || path.startsWith("/people/")) {
    peopleRecommendedCache.prefetch();
    if (username) {
      peopleFollowersCache.prefetch(username);
      peopleFollowingCache.prefetch(username);
    }
    return;
  }
  if (path === "/communities" || path.startsWith("/communities/")) {
    communitiesBundleCache.prefetch();
    return;
  }
  if (path === "/music" || path.startsWith("/music/")) {
    musicLibraryCache.prefetch();
    musicPlaylistsCache.prefetch();
    return;
  }
  if (path === "/settings" || path.startsWith("/settings/")) {
    privacySettingsCache.prefetch();
    return;
  }
  if (path === "/profile" || path.startsWith("/profile/")) {
    if (username) profileBundleCache.prefetch(username);
  }
}

/**
 * Тихая фоновая предзагрузка данных всех вкладок после входа в дашборд.
 * Критичные вкладки (лента / сообщения / уведомления) стартуют сразу;
 * остальное — короткими idle-волнами, чтобы не конкурировать с первым экраном.
 */

/** Критический prefetch без ожидания профиля — можно вызывать сразу при наличии токена. */
export async function startCriticalDashboardPrefetch(): Promise<void> {
  if (typeof window === "undefined") return;
  await syncStoredSessionTokens();
  feedRecommendationsCache.prefetch();
  feedSubscriptionsCache.prefetch();
  conversationsCache.prefetch();
  notificationsAllCache.prefetch();
  preloadMessageEmojiPickerChunk();
  // Список чатов → pending треды; сами треды стартуют после attachPendingThreadPrefetchViewer.
  prefetchTopConversationThreads();
}

export function startDashboardDataPrefetch(username?: string | null, viewerUuid?: string | null): void {
  if (typeof window === "undefined") return;

  const normalizedUsername = username ? normalizeUsernameKey(username) : "";
  const viewerNorm = viewerUuid?.trim().toLowerCase() ?? "";

  void startCriticalDashboardPrefetch();
  if (viewerNorm) {
    attachPendingThreadPrefetchViewer(viewerNorm);
  }

  const userKey = viewerNorm || normalizedUsername || "_";
  if (backgroundPrefetchUserKey === userKey) return;
  backgroundPrefetchUserKey = userKey;

  runPrefetchWave(
    [
      () => peopleRecommendedCache.prefetch(),
      () => communitiesBundleCache.prefetch(),
      () => musicLibraryCache.prefetch(),
      () => musicPlaylistsCache.prefetch(),
    ],
    PREFETCH_BACKGROUND_START_MS,
  );

  runPrefetchWave(
    [
      () => privacySettingsCache.prefetch(),
      () => {
        if (normalizedUsername) {
          profileBundleCache.prefetch(normalizedUsername);
          peopleFollowersCache.prefetch(normalizedUsername);
          peopleFollowingCache.prefetch(normalizedUsername);
        }
      },
      () => {
        void Promise.all([
          conversationsCache.get().catch(() => null),
          peopleRecommendedCache.get().catch(() => null),
        ]).finally(() => warmupDashboardAvatarImages());
      },
    ],
    PREFETCH_BACKGROUND_START_MS + PREFETCH_WAVE_DELAY_MS * 4,
  );
}

export type { FeedPageDto, MsgConversationsPage, NotificationDto, MusicTrackDto, MusicPlaylistSummaryDto };
export type { RecommendedUserDto, PeopleListEntryDto };
