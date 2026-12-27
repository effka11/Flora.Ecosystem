# Android motion parity + preload — work plan

## Goal

1. **Motion (D8):** apply the existing RN motion tokens (`FloraMotion` / `FloraEasing` in
   `apps/mobile/android/core/design`) to the native Compose app in the same places the Expo/RN
   reference animates: tab/drawer route reveal, shell drawer, sheets/menus/dialogs, auth panels/toast,
   lightbox, search chrome, chip strips, settings pager, chat push (list → thread) and compose push
   (feed → compose), message bubble menu, compose field growth, online status dot. Timings, curves,
   delays, interruption semantics and reduce-motion behaviour follow the RN reference 1:1; no new
   magic numbers in UI code.
2. **Preload:** restore the RN preload areas in Kotlin with a cache-first, idle-gated,
   single-flight design: app-level idle tab sequence (messages → notifications → profile → music →
   people → communities → settings → contribute), shared `me` cache, feed staged next-page prefetch,
   chat thread first-page prefetch (top 12 DM / 6 groups), active-tab skip, scroll-settle quiet
   window, serial gap, offline/background cancellation, logout wipe. Do not preload hidden Compose
   trees or dead media pipelines — warm only data/caches that screens actually consume.

## Architecture decisions

- **Single motion source.** `core/design` owns tokens and pure motion math (`FloraMotion`,
  `FloraEasing`, `FloraMotionLogic`). `core/ui` owns shared UI infrastructure (`FloraReduceMotion`,
  `FloraActivity` scroll/busy registry, `FloraSearchSwap`). Feature screens only compose these
  primitives; they never invent durations/easings.
- **No new dependencies.** Compose `animation-core` only; no Compose UI test / Roborazzi
  dependencies (offline cache is fixed). Motion math and state machines are covered by JVM unit
  tests; device visual/motion gate remains a human/device step.
- **Preload is data + cache, not hidden composition.** New `social.flora.mobile.preload` package in
  the app module: `FloraDataCache` (TTL, in-flight dedupe, clear), pure `IdleTabPreload` state
  machine (port of `lib/idle_tab_preload.ts`), `ChatThreadsPrefetchPolicy`, `FeedPrefetchPolicy`,
  and `FloraPreloadHost` composition host. Screens read/write the same cache keys, so a prefetch and
  a screen mount share one request; stale data may seed the first frame and refresh quietly.
- **Activity gate.** `FloraActivity` mirrors `lib/scroll_activity.ts` (owners + reasons
  `drag/momentum/touch/pager/strip/route/mount`); lists and route transitions publish busy, the idle
  preloader waits `IDLE_TAB_PRELOAD_QUIET_MS = 400` of settled time and a `120 ms` serial gap.
- **Cache keys and TTL are frozen** in `FloraPreloadKeys` / `FloraPreloadTtl`: default stale time
  `15 s` (RN global), notifications `30 s`, thread screen `60 s`, thread prefetch refresh `15 s`,
  group detail refresh `30 s`. Mutations invalidate/update relevant keys; logout clears the cache.
- **Hot security zone is read-mostly.** Files modified by the parallel vulnerability-fix agent
  (`Fscp*`, `MessagesApi.kt`, `ThreadLogic.kt`, `FloraRuntime.kt`, `FloraShellActivity.kt`,
  `FloraShellRouting.kt`, `core/ffi/**`, existing `core/platform/**` files) are not edited except
  the minimal cache wiring in part 10 (`MessagesScreen.kt`, `MessagesThreadScreen.kt`), which must
  preserve all uncommitted security changes.
- **Out of scope / deliberately not added (no dead code):** FRC image prewarm and avatar bitmap
  warm (Kotlin feed/avatar UI is still the D7 placeholder, no image loader); message text-measure
  warm host and decrypt-warm disk persistence (no Kotlin text-measure/decrypt disk cache exists);
  chat insert lift (thread list is in the hot zone, no token in `FloraMotion`); feed/messages
  horizontal pager gestures (Kotlin screens have chip strips only, except settings which is ported);
  drawer edge-swipe open (drag-close settle is ported).

## Parts

| # | Part | Wave | Depends on |
|---|------|------|------------|
| 1 | Motion tokens + pure motion math + core UI infra (`FloraReduceMotion`, `FloraActivity`, `FloraSearchSwap`) | 1 | — |
| 2 | Preload core: `FloraDataCache`, idle/thread/feed policies, `FloraPreloadHost` + controller contract | 1 | — |
| 3 | Core UI motion: `FloraOverlays` (sheet/menu/dialog), `RnChipTabs`, theme/reduced-motion wiring | 2 | 1 |
| 4 | Shell + root route motion (tab/drawer reveal, chat/compose push, drawer timing) + wire `FloraPreloadHost` | 2 | 1, 2 |
| 5 | Auth motion tokens (`AuthComponents`: panel parallel, toast state machine, spin, focus) | 2 | 1 |
| 6 | Messages clean UI motion (`ThreadComposer` grow, bubble menu, online dot, messages search chrome) | 2 | 1 |
| 7 | Feed: staged next-page prefetch + cache + scroll activity + lightbox fade + search chrome | 3 | 1, 2 |
| 8 | Notifications + Profile: cache preload consumption, search chrome, profile online dot | 3 | 1, 2 |
| 9 | Settings: cache consumption + pager/strip motion (snap/settle/follow/decay) | 3 | 1, 2 |
| 10 | Messages hot wiring: list/thread cache consumption, active-thread marker, scroll activity | 3 | 1, 2 |
| 11a | Music: cache consumption + scroll activity + search chrome + tab strip motion | 4 | 1, 2 |
| 11b | People + Communities: cache consumption + scroll activity + search chrome | 4 | 1, 2 |

### Part 1 — Motion tokens + pure motion math + core UI infra

Zone:
- `apps/mobile/android/core/design/src/main/kotlin/social/flora/design/FloraMotion.kt`
- new `apps/mobile/android/core/design/src/main/kotlin/social/flora/design/FloraMotionLogic.kt`
- `apps/mobile/android/core/design/src/test/kotlin/social/flora/design/FloraMotionTest.kt`
- new `apps/mobile/android/core/design/src/test/kotlin/social/flora/design/FloraMotionLogicTest.kt`
- new `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraReduceMotion.kt`
- new `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraActivity.kt`
- new `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraSearchSwap.kt`
- new tests `core/ui/src/test/kotlin/social/flora/ui/FloraActivityTest.kt`,
  `FloraSearchSwapTest.kt` (pure parts)

Frozen contract:
- Extend `FloraMotion` with RN-captured constants:
  `ROUTE_TRANSITION_CLEAR_MS = 520` (`TAB_TRANSITION_DURATION_MS + TAB_TRANSITION_DELAY_MS + 50`),
  `PAGER_SNAP_VX = 220f`, `CHIP_GRAB_VELOCITY_PX_PER_SEC = 320f`,
  `CHAT_PUSH_PARALLAX = 0.3f`, `CHAT_PUSH_DIM = 0.32f`, `CHAT_INSERT_LIFT_MS = 220`,
  `MENU_MOTION_MS = BASE_MS`, `MENU_SCALE_FROM = 0.92f`, `ONLINE_DOT_FADE_MS = 220`,
  `SEARCH_CHROME_MS = (BASE_MS * 4f / 3f).toInt()` (200), `AUTH_FIELD_FOCUS_MS = 180`.
- Extend `FloraEasing`: `CubicOut` (RN `Easing.out(Easing.cubic)` = `0.215, 0.61, 0.355, 1`),
  `CubicIn` (`0.55, 0.055, 0.675, 0.19`), `ReanimatedDefault` (inOutQuad = `0.455, 0.03, 0.515, 0.955`,
  `withTiming` default), `AnimatedDefault` (exact `Easing.inOut(Easing.ease)` semantics for RN
  `Animated.timing`).
- `FloraSettle`: port of `settleEnergetic` duration math:
  `durationMs(distance, fullSpan, pxPerUnit, velocityPxPerSec, fullSpanMs, minMs, maxMs, minVelocity): Int?`
  where `null` means snap immediately (`remainingPx < 0.5 || fullSpan <= 0`), otherwise
  `clamp(minMs, maxMs, max(round(remainingPx / max(minVelocity, |v|) * 1000), round(fullSpanMs * distance / fullSpan)))`.
  `FloraPagerSnap.snapPagerOffset(offsetX, pageWidth, pageCount, fingerVelocityX)` exact port of
  `lib/energetic_pager_snap.ts` (threshold `PAGER_SNAP_VX`, `1e-3` epsilon, clamp).
  `FloraDrawerTiming.openMs(distance) = max(BASE_MS, round(OPEN_MS * distance))`,
  `closeMs(distance) = max(BASE_MS, round(CLOSE_MS * distance))`.
  `FloraSheetMotion` pure state helpers: `firstPaintProgress(skip)`, `shouldPresent(open, presented)`,
  `openRising(wasOpen, open)`, `closeFalling(wasOpen, open)`, `shouldCommitClose(stillOpen)`.
- `FloraReduceMotion.kt`:
  `val LocalFloraReduceMotion = compositionLocalOf<Boolean?> { null }`;
  `fun shouldSkipFloraMotion(reduceMotion: Boolean?): Boolean = reduceMotion != false`;
  `@Composable fun rememberFloraReduceMotionState(): Boolean?` reads the system setting the same way
  as `ThemeCrossfadeNative` (`ValueAnimator.areAnimatorsEnabled()` + `Settings.Global.TRANSITION_ANIMATION_SCALE == 0`)
  and observes changes via `ContentResolver.registerContentObserver`; no new module dependency.
- `FloraActivity.kt`: process-wide synchronized registry like RN `scroll_activity.ts`:
  `enum class FloraActivityReason { DRAG, MOMENTUM, TOUCH, PAGER, STRIP, ROUTE, MOUNT }`,
  `object FloraActivity { fun set(owner: Any, reason: FloraActivityReason, active: Boolean); fun clearOwner(owner: Any); fun setPagerBusy(owner: Any, touch: Boolean, pager: Boolean, strip: Boolean); fun isSettled(): Boolean; fun subscribeSettled(listener: (Boolean) -> Unit): () -> Unit }`;
  composables `FloraListScrollActivity(state: LazyListState, owner: Any)` and
  `FloraScrollActivity(state: ScrollState, owner: Any)` report `isScrollInProgress` as `DRAG`
  through `snapshotFlow` and clear the owner on dispose.
- `FloraSearchSwap.kt`: RN `search_chrome_layers` behaviour — incoming search layer fades in over
  an opaque idle layer with `SEARCH_CHROME_MS` + `FloraEasing.Open`; expose
  `@Composable fun FloraSearchSwap(searchActive: Boolean, modifier: Modifier = Modifier, idle: @Composable () -> Unit, search: @Composable () -> Unit)`.
  Pure visibility/progress helper `floraSearchChromeProgress(searchActive: Boolean)` if needed for
  tests.

DoD: tokens + math tests mirror RN `energetic_settle.test.ts` / `energetic_pager_snap.test.ts` /
`use_energetic_sheet_motion.test.ts`; `FloraActivity` tests cover owner reasons, pager batch swap
without settled flap, clearOwner, subscribe.
Gate: `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest`.

### Part 2 — Preload core + host contract

Zone (all new files):
- `apps/mobile/android/app/src/main/java/social/flora/mobile/preload/FloraDataCache.kt`
- `.../preload/FloraPreloadKeys.kt`
- `.../preload/IdleTabPreload.kt`
- `.../preload/ChatThreadsPrefetchPolicy.kt`
- `.../preload/FeedPrefetchPolicy.kt`
- `.../preload/FloraPreloadRuntime.kt` (host + controller + locals)
- tests `app/src/testDebug/java/social/flora/mobile/preload/*Test.kt`

Frozen contract:
- `FloraDataCache(clock: () -> Long = { System.currentTimeMillis() })`:
  `suspend fun <T : Any> fetch(key: String, ttlMs: Long = FloraPreloadTtl.DEFAULT_MS, force: Boolean = false, loader: suspend () -> T?): T?`;
  `fun <T : Any> peek(key: String): T?` (last cached value regardless of TTL, for instant first
  frame); `fun <T : Any> put(key: String, value: T)`; `fun invalidate(key: String)`;
  `fun invalidatePrefix(prefix: String)`; `fun clear()`; `fun ageMs(key: String): Long?`.
  Semantics: fresh + !force → cached; concurrent fetches for the same key share one in-flight
  loader (force re-checks freshness; no duplicate); `null` is never cached; loader exceptions are
  not cached and must not escape as crashes (except `CancellationException` which propagates);
  clock injected for tests; bounded entries (e.g. 64 LRU) and thread-safe.
- `FloraPreloadKeys`: `AUTH_ME = "auth:me"`, `MESSAGES_CONVERSATIONS = "messages:conversations"`,
  `MESSAGES_GROUPS = "messages:groups"`, `MESSAGES_OVERLAY = "messages:overlay"`,
  `MESSAGES_VIEWER_UUID = "messages:viewer-uuid"`, `NOTIFICATIONS_ALL = "notifications:all"`,
  `fun notifications(category, search)`, `fun profile(username)`, `fun profilePosts(username)`,
  `MUSIC_LIBRARY`, `MUSIC_PLAYLISTS`, `PEOPLE_RECOMMENDED`, `fun peopleFollowers(username)`,
  `fun peopleFollowing(username)`, `COMMUNITIES_RECOMMENDED`, `COMMUNITIES_OWNED`,
  `fun communitiesSubscriptions(username)`, `SETTINGS_ME`, `SETTINGS_SECURITY`, `SETTINGS_FEED`,
  `SETTINGS_PRIVACY`, `fun feed(kind)`, `fun threadFirst(conversationUuid)`,
  `fun groupDetail(conversationUuid)`.
- `FloraPreloadTtl`: `DEFAULT_MS = 15_000`, `NOTIFICATIONS_MS = 30_000`,
  `THREAD_SCREEN_MS = 60_000`, `THREAD_PREFETCH_REFRESH_MS = 15_000`,
  `GROUP_DETAIL_PREFETCH_REFRESH_MS = 30_000`.
- `IdleTabPreload.kt` pure port of `apps/mobile/lib/idle_tab_preload.ts`:
  `IDLE_TAB_PRELOAD_QUIET_MS = 400`, `IDLE_TAB_PRELOAD_SERIAL_GAP_MS = 120`,
  `enum class IdleTabStage { MESSAGES, NOTIFICATIONS, PROFILE, MUSIC, PEOPLE, COMMUNITIES, SETTINGS, CONTRIBUTE }`
  with RN prefix chain order, `canPrefetchIdleTab(gate)`, `canRunQueuedIdleTabPrefetch(gate)`,
  `IdleTabPreloadController` (`evaluate/onScrollSettled/onAppActive/dispose/hasPendingTimer/hasPrefetched/unlatch/quietForMs`),
  `IdleTabPreloadSerializer` (single-flight queue, gap, shouldRun/onAbort, release/dropQueued, dispose),
  stage epoch/complete stamps (`beginIdleTabPreloadEpoch`, `markIdleTabPreloadComplete`,
  `getIdleTabPreloadCompleteAt`, `subscribeIdleTabPreloadComplete`). Injected `now` clock for tests.
- `ChatThreadsPrefetchPolicy.kt` pure port of `apps/mobile/lib/chat_prefetch_policy.ts` (caps
  `CHAT_PREFETCH_MAX_DM = 12`, `CHAT_PREFETCH_MAX_GROUPS = 6`, min refresh age `20_000`,
  candidate selection/sort/unread priority/exclude active, staleness probe, media warm budget
  constants for future parity — no media pipeline calls).
- `FeedPrefetchPolicy.kt` pure port of `apps/mobile/lib/feed_prefetch_policy.ts`:
  `PREFETCH_END_THRESHOLD_VIEWPORTS = 2.5`, `shouldStartPrefetch`, `shouldAttachStaged`,
  `canAttachToTail`, `shouldPrewarmStagedPage`.
- `FloraPreloadRuntime.kt`:
  `val LocalFloraDataCache = staticCompositionLocalOf<FloraDataCache?> { null }`,
  `val LocalFloraPreloadController = staticCompositionLocalOf<FloraPreloadController?> { null }`,
  `interface FloraPreloadController { fun setActiveThread(conversationUuid: String?); fun activeThreadUuid(): String?; fun requestThreadPrefetch() }`,
  `interface PreloadSettledSource { fun isSettled(): Boolean; fun subscribe(listener: (Boolean) -> Unit): () -> Unit }`,
  `@Composable fun FloraPreloadHost(runtime: FloraRuntime, enabled: Boolean, settledSource: PreloadSettledSource, content: @Composable () -> Unit)`
  (part 4 passes an adapter over `FloraActivity`; part 2 must not import `FloraActivity` directly).
  Host: observes `runtime.sessionStore.state`, `runtime.network` (`ConnectivityLogic.canWarmNetwork`),
  foreground lifecycle (`LocalLifecycleOwner` RESUMED) and `settledSource`;
  clears cache on sign-out/account change; runs the ordered idle tab sequence with
  `IdleTabPreloadSerializer` (one at a time, 120 ms gap, 400 ms quiet, skip active tab via
  `runtime.navigator.route` stack key, cancel on offline/background); preloads into the frozen keys
  using existing APIs (`MessagesApi.loadConversations/listGroups/getOverlay`,
  `NotificationsApi.list("all", "", 100)`, `ProfileApi.getMe` → `AUTH_ME`, then profile/posts,
  `MusicApi.library/playlists`, `PeopleApi.recommended/followers/following` with username from
  cached `AUTH_ME` via `ProfileApi.getMe`, `CommunitiesApi.recommended/owned/subscriptions`,
  `SettingsApi.getMe/getSecurityStatus/getFeedSettings/getPrivacySettings`); `CONTRIBUTE` completes
  instantly (no data); after messages stage starts `ChatThreadsPrefetcher` (debounced 400 ms,
  `MessagesApi.loadMessages` first page for selected top threads into `threadFirst` with prefetch
  refresh TTL, skips active thread, re-evaluates on route change/thread close, pauses on
  background/not settled, respects network gate; no media/decrypt warm). `enabled=false` (fixture)
  provides a no-op cache without network.
  `FloraPreloadHost` must be safe to compose in tests? only compile-checked; pure logic tested.
- Do not modify any screen/root files in this part.

DoD: unit tests for cache (TTL, force, dedupe concurrent, null not cached, exception safety, clear,
LRU bound), idle controller (gate matrix, quiet timer, predecessor serial gap, skip latch, abort,
unlatch, serializer gap/single-flight), thread selection policy (unread/sort/exclude/caps/staleness),
feed policy. Gate: `./gradlew --offline --console=plain :app:compileDebugKotlin :app:testDebugUnitTest --tests social.flora.mobile.preload.*`.

### Part 3 — Core UI motion (overlays, chips, theme)

Zone:
- `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraOverlays.kt`
- `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/RnTabHeader.kt`
- `apps/mobile/android/core/ui/src/main/kotlin/social/flora/ui/FloraTheme.kt` (only if token/reduce-motion
  parity requires; keep resting palette exact)
- new `core/ui/src/main/kotlin/social/flora/ui/FloraChipMotion.kt` (optional pure/compose helpers)
- new `core/ui/src/test/kotlin/social/flora/ui/*Test.kt` for pure helpers if extracted

Tasks:
- `FloraBottomSheet`: implement RN `useEnergeticSheetMotion` exactly — open/close `OPEN_MS` +
  `FloraEasing.Open` (both directions per RN), `translateY = (1 - progress) * windowHeight`,
  backdrop `bg` alpha `progress * SHEET_DIM_ALPHA` (0.32), remains presented through close
  animation, interrupted close + reopen restarts open, drag-to-dismiss settles via `FloraSettle`
  (velocity/distance, clamp 150…450, `OPEN_MS`/Open easing, snap if <0.5 px) and commits dismiss only
  on completion, reduce-motion (`LocalFloraReduceMotion`, skip → instant) and
  `FloraActivity`? (sheet itself is overlay; publish optional `TOUCH` while dragging so idle
  preloader does not mount during a sheet gesture — do it with `FloraActivity.set(owner, TOUCH, ...)`).
- `FloraConfirmDialog` / `FloraMenuSheet`: apply token motion consistent with RN reference
  (layers open/close per `FloraMotion`; do not change resting geometry/semantics). Check RN
  `settings_confirm_modal.tsx` / `dropdown_menu_overlay.tsx` (`Modal animationType="fade"`) and match
  closest token semantics; document choice in code comment.
- `RnChipTabs`: animate active indicator/label state with tokens (RN `flora_tab_chip_strip.tsx` /
  `flora_tab_label.tsx` / `tab_indicator_bridge.tsx`; no pager gesture in this component — tap
  transition uses the RN timing; horizontal scroll still works), keep a11y/semantics.
- Keep `FloraTheme` palette crossfade tokens; ensure reduce-motion skips interpolation where RN
  `shouldSkipFloraMotion` does (root theme crossfade controller already handles its own).
- Do not touch `FloraOverlays` public signatures used by screens.

DoD: core UI compiles, existing tests green; pure helpers tested. Gate:
`./gradlew --offline --console=plain :core:ui:testDebugUnitTest`.

### Part 4 — Shell/root route motion + wire preload host

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/app/FloraRootApp.kt`
- new `app/src/main/java/social/flora/mobile/app/FloraRouteMotion.kt`
- `app/src/main/java/social/flora/mobile/feature/shell/FloraShellChrome.kt`
- new tests `app/src/testDebug/java/social/flora/mobile/app/FloraRouteMotionTest.kt`,
  `feature/shell/FloraShellMotionTest.kt` (pure parts)
- Do NOT edit `FloraShellActivity.kt`, `FloraShellRouting.kt`, `FloraRuntime.kt`.

Tasks:
- Wrap the app content in `FloraPreloadHost(runtime, enabled = !fixtureMode) { ... }` (contract from
  part 2) and provide `LocalFloraReduceMotion` via `rememberFloraReduceMotionState()` (part 1).
- Tab/drawer route transition: RN `tab_route_transition.tsx` — cover overlay (`palette.bg`, above
  content, bottom = tab bar height + bottom inset) → `TAB_TRANSITION_DELAY_MS` (20) →
  reveal fade `TAB_TRANSITION_DURATION_MS` (450) with `FloraEasing.Open`; busy lock publishes
  `FloraActivityReason.ROUTE`; safety reset `ROUTE_TRANSITION_CLEAR_MS` (520); skip on
  reduce-motion; switching only when the route stack/section key changes (not within a tab stack);
  same section tap does nothing; interrupted switches re-cover. First frame of the new route must
  be covered (no flash of new content before the cover commits).
- Chat/compose push: RN `lib/chat_push_transition.ts` — list → `messages_thread` and feed →
  `feed_compose` slide incoming screen from right (`translateX = (1-p) * width`) over the outgoing
  list with parallax `CHAT_PUSH_PARALLAX * width * p` and dim `CHAT_PUSH_DIM * p`; enter and exit
  both `CHAT_PUSH_MS = OPEN_MS` + `FloraEasing.Open`; claim timeout `CHAT_CLAIM_TIMEOUT_MS` safety
  resets a stalled pending transition; deep-link/back without matching parent or reduce-motion skips
  instantly; outgoing screen stays composed only for the transition duration; publish `ROUTE`
  activity during the animation; destroy cleanly on route change during animation.
- Drawer (`FloraShellMenuOverlay`): open with `FloraDrawerTiming.openMs`/`FloraEasing.Open`, close
  with `FloraDrawerTiming.closeMs`/`FloraEasing.Close` (distance-scaled, min `BASE_MS`), remain
  presented through close, interruptible reopen, backdrop alpha tracks progress (existing scrim
  color/alpha), drag-to-close on the panel using the same timing formula (gesture axis thresholds
  from RN `feed_hamburger_menu.tsx`; publish `TOUCH` activity while dragging); keep existing
  navigation/account semantics and a11y.
- Keep fixture deterministic behaviour (`FeedMenuSheet` snap) and all existing semantics/back
  handlers.

DoD: route motion pure state tests (tab cover/reveal timings, busy/safety, push direction/claim,
drawer durations); app compiles; existing root/shell tests green. Gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.app.* --tests social.flora.mobile.shell.*`.

### Part 5 — Auth motion tokens

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/auth/AuthComponents.kt`
- new `app/src/main/java/social/flora/mobile/feature/auth/AuthMotion.kt` (pure toast state machine if extracted)
- new test `app/src/testDebug/java/social/flora/mobile/feature/auth/AuthMotionTest.kt`

Tasks: replace hardcoded timings/curves with `FloraMotion`/`FloraEasing` tokens:
`AuthPanelTransition` exit `AUTH_EXIT_MS`/`AuthExit`, enter `AUTH_ENTER_MS`/`AuthEnter`, translate and
opacity run in parallel (currently sequential — fix with `coroutineScope` + `launch`), 26/22 `sPx`
slopes unchanged; `AuthErrorToast` enter `AUTH_TOAST_ENTER_MS`/`CubicOut`, exit
`AUTH_TOAST_EXIT_MS`/`CubicIn`, auto-dismiss `AUTH_TOAST_DURATION_MS`, slide 28 `sPx`, interruptible
state machine matching RN `auth_error_toast.tsx` (new message replaces, tap dismisses, parent null
animates out without notify, timer cancellation, no concurrent Animatable races); busy spinner
`AUTH_LAYOUT_MS` linear; `AuthField` focus `AUTH_FIELD_FOCUS_MS` with RN focus easing; keep RN
motion behaviour (auth components in RN do not skip on reduce motion — match reference).
Do not change copy/layout/accessibility.

DoD: token grep shows no hardcoded 150/850/260/180/4500/700 motion numbers in these components;
toast state machine tests; app tests green. Gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.auth.*`.

### Part 6 — Messages clean UI motion

Zone (only clean files):
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/ThreadComposer.kt`
- `.../messages/ThreadMenus.kt`
- `.../messages/ThreadChrome.kt`
- `.../messages/MessagesChrome.kt`
- `.../messages/MessagesSheets.kt` (only if needed for shared sheet/token usage)
- new tests under `app/src/testDebug/java/social/flora/mobile/feature/messages/` for pure helpers
- Do NOT touch `MessagesScreen.kt`, `MessagesThreadScreen.kt`, `MessagesApi.kt`, `ThreadLogic.kt`,
  `Fscp*.kt`, `MessagesThreadRoute.kt`.

Tasks:
- `ThreadComposer`: animate input zone/pill height growth/shrink over `COMPOSE_GROW_MS` (180) with
  `FloraEasing.Open` (RN `chat_compose_field.tsx` `COMPOSE_GROW_TIMING`), keeping field min height,
  line height cap, caret stability and existing fixtures; no new dependencies.
- `ThreadMenus`: bubble menu (`ThreadBubbleMenuOverlay`) open/close `MENU_MOTION_MS` (150) with
  `AuthEnter` in / `Close` out, scale from `MENU_SCALE_FROM` (0.92), transform origin per RN
  `resolveMenuPanelMotion`, present through exit, reduce-motion instant (`LocalFloraReduceMotion`);
  keep menu placement/a11y. Top ⋮ menu: check RN `chat_more_menu`/dropdown reference and apply
  token motion only if RN animates it.
- `MessagesChrome` / `ThreadChrome`: online dot fade+scale over `ONLINE_DOT_FADE_MS` (220) with RN
  default timing (`AnimatedDefault`), snap on identity change / reduce-motion; search chrome fade
  between idle and search headers via `FloraSearchSwap` (part 1); keep all existing semantics.
- Check `MessagesSheets` custom overlays: route to `FloraBottomSheet` (part 3) where RN uses the
  energetic sheet; do not change public signatures.

DoD: compile + messages tests green (do not touch hot files). Gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.messages.MessagesLogicTest --tests social.flora.mobile.feature.messages.MessagesThreadLogicTest`
(compile covers all).

### Part 7 — Feed: staged prefetch + cache + motion

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/feed/FeedScreen.kt`
- new `.../feed/FeedPaginationLogic.kt`
- new test `app/src/testDebug/java/social/flora/mobile/feature/feed/FeedPaginationLogicTest.kt`

Tasks:
- Integrate `FloraDataCache` (part 2 keys `feed(recommendations/subscriptions)`, default TTL 15 s):
  seed first frame from `peek`, fetch via cache, persist `FeedListState` after first page/load-more/
  refresh/mutations (like/repost/delete/comment count) so tab switches reuse data; force refresh
  bypasses cache; keep fixture mode untouched.
- Staged next-page pagination per `FeedPrefetchPolicy` (part 2) / RN `use_staged_feed_pagination.ts`:
  request next page near end only when active pane, not searching, hasNext, not fetching/staging,
  no staged page for current tail, network allows prefetch; store staged page off-list; attach only
  when scroll is settled (via `FloraListScrollActivity` + `FloraActivity.isSettled()` or a scroll
  settled observer) or force at the very end; verify tail cursor with `canAttachToTail`; clear
  staged + invalidate on refresh/generatedAt/kind change; failed stage resets for retry. List must
  never grow mid-scroll.
- Scroll activity reporters for recommendations/subscriptions lists and search list.
- Lightbox: fade in over `LIGHTBOX_FADE_MS` (300) with `ReanimatedDefault` (RN withTiming default)
  via `Animatable`; keep backdrop/geometry/back behavior; no new dependencies.
- Search chrome fade via `FloraSearchSwap` (part 1) in the feed header; keep semantics.
- Update existing `Feed*Test`s only additively if needed; add pure pagination tests.

DoD: feed logic tests green; app compiles; no mid-scroll attach (pure logic tests cover); gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.feed.*`.

### Part 8 — Notifications + Profile cache/motion

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/notifications/NotificationsScreen.kt`
- `.../feature/profile/ProfileScreen.kt`
- `.../feature/profile/ProfileHeader.kt`
- new tests in `app/src/testDebug/java/social/flora/mobile/feature/{notifications,profile}/` if pure helpers added

Tasks:
- Notifications: use `LocalFloraDataCache` (keys `notifications(category, search)`, all key
  `NOTIFICATIONS_ALL`; TTL 30 s). Seed initial list from `peek`; `fetch` in the existing load
  effect; keep previous data while a new category/search loads (`keepPreviousData` parity); force
  fetch on pull/refresh; after `markAllRead` patch cached entries to read; after `markRead` patch
  the item; after `deleteAll` put empty; update cache after fetch; add scroll activity reporter;
  search header swap with `FloraSearchSwap`.
- Profile: use cache for `AUTH_ME` (`ProfileApi.getMe`, shared with preload/people/communities),
  `profile(username)`, `profile-posts(username)` TTL 15 s; seed first frame from `peek`; fetch via
  cache; force refresh; update/invalidate cache after post delete/update; add scroll activity
  reporter; profile online dot in `ProfileHeader` fades opacity+scale over `ONLINE_DOT_FADE_MS`
  (220) with `AnimatedDefault`, initial state 1/0.55, reduce-motion snap (part 1); keep resting
  geometry/a11y.
- Do not touch `FeedLightboxOverlay` (owned by part 7); Profile already calls it.

DoD: compile + notifications/profile tests green (existing logic tests + new pure ones if any).
Gate: `./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.notifications.* --tests social.flora.mobile.feature.profile.*`.

### Part 9 — Settings cache + pager/strip motion

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/settings/SettingsScreen.kt`
- `.../settings/SettingsChrome.kt`
- new `.../settings/SettingsPagerMotion.kt` (pure helpers) + test
  `app/src/testDebug/java/social/flora/mobile/feature/settings/SettingsPagerMotionTest.kt`

Tasks:
- Cache consumption: `SETTINGS_ME`, `SETTINGS_SECURITY`, `SETTINGS_FEED`, `SETTINGS_PRIVACY` via
  `LocalFloraDataCache` (TTL 15 s; seed from `peek`); preserve dirty-guard semantics (don't
  overwrite dirty drafts); update/invalidate cache after successful saves; add scroll activity
  reporters for content scroll states.
- Replace plain `horizontalScroll` settings pager with RN-equivalent motion
  (`apps/mobile/app/(tabs)/settings/index.tsx`, `lib/energetic_settle.ts`,
  `lib/energetic_pager_snap.ts`, `components/chrome/flora_tab_chip_strip.tsx`): horizontal pan
  axis 10 px / vertical fail 20 px, track translate follows drag, release snaps to
  `FloraPagerSnap.snapPagerOffset` (threshold 220 px/s), settle via `FloraSettle` duration (150…450)
  with `OPEN_MS`/Open easing, commit active section on settle; programmatic select animates to page;
  strip follows pager via interpolated typical offsets, free pan + decay when |velocity| ≥
  `CHIP_GRAB_VELOCITY_PX_PER_SEC` (320 px/s), handoff only after both settle; no new dependencies;
  keep section content/state/semantics/fixtures.
- Pure `SettingsPagerMotion` helpers (interpolation/typical offset/target page/decay decision)
  covered by tests.

DoD: settings tests green; compile; gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.settings.*`.

### Part 10 — Messages hot wiring (cache + activity)

Zone (only these hot files; preserve all existing uncommitted changes):
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/MessagesScreen.kt`
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/messages/MessagesThreadScreen.kt`
- new test file only if needed (existing message tests must stay green)

Tasks:
- Read the current files and `git diff` for them before editing; keep every security change intact
  (FSCP bootstrap/preview/encryption paths, bounds, owner checks). Do not change existing logic
  beyond cache/activity/active-thread wiring.
- `MessagesScreen`: seed `conversations/groups/overlay` from `LocalFloraDataCache.peek` if present
  (first frame without spinner), load via `cache.fetch` with keys `MESSAGES_CONVERSATIONS`,
  `MESSAGES_GROUPS`, `MESSAGES_OVERLAY` (TTL 15 s; force on pull refresh/retry); write results back
  through cache; invalidate/update these keys after list mutations (create/delete folder, group
  mutations, archive/mute/bulk/delete conversation) so a revisit doesn't show stale data; add
  `FloraListScrollActivity` on the conversation LazyColumn; optionally cache `viewerUserUuid`
  (`MESSAGES_VIEWER_UUID`).
- `MessagesThreadScreen`: use `THREAD_FIRST(conversationUuid)` via cache for the first messages page
  (peek for instant, fetch with `THREAD_SCREEN_MS` 60 s; loader falls back to
  `api.loadMessages` as today); reuse cached conversations for peer lookup; invalidate/update the
  thread cache after send/delete/load so reopening is accurate; mark active thread with
  `LocalFloraPreloadController.current?.setActiveThread(conversationUuid)` in a `DisposableEffect`
  (clear on dispose); add `FloraListScrollActivity` on the thread LazyColumn; keep FSCP decryption
  and receive flow untouched.
- Do not alter behavior in fixture mode; do not touch FSCP files/APIs.

DoD: all existing messages tests green + any new cache tests; FSCP tests untouched green. Gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.messages.*`.

### Part 11a — Music cache + motion

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/music/MusicHubScreen.kt`
- `.../music/MusicChrome.kt` (only if tab strip/chrome helpers live here)
- new tests if pure helpers extracted.

Tasks: cache `MUSIC_LIBRARY` / `MUSIC_PLAYLISTS` (TTL 15 s) with `peek` first frame + `fetch`;
update in cache after fetch and after delete track/playlist mutations (invalidate/update); force on
refresh; add scroll activity reporter; search chrome fade via `FloraSearchSwap`; animate chip/tab
indicator with tokens consistent with RN music (inspect RN `music/index.tsx` / `flora_tab_label` for
explicit timing; use `settleEnergetic`/`BASE_MS` tokens, no invented numbers). Keep fixtures/a11y.

DoD: compile + music tests green; gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.music.*`.

### Part 11b — People + Communities cache + motion

Zone:
- `apps/mobile/android/app/src/main/java/social/flora/mobile/feature/people/PeopleScreen.kt`
- `.../communities/CommunitiesScreen.kt`
- new tests if pure helpers extracted.

Tasks: use `LocalFloraDataCache` for `AUTH_ME` username (via cached `ProfileApi.getMe`),
`PEOPLE_RECOMMENDED`, `peopleFollowers/peopleFollowing`, `COMMUNITIES_RECOMMENDED`,
`COMMUNITIES_OWNED`, `communitiesSubscriptions` (TTL 15 s; seed from `peek`; `fetch` in existing
effects; force on reload/refresh; update/invalidate after follow/unfollow/join/leave/create so
revisits are fresh); add scroll activity reporters; search chrome fade via `FloraSearchSwap`; keep
existing logic/fixtures/a11y (test filters etc.).

DoD: compile + people/communities tests green; gate:
`./gradlew --offline --console=plain :app:testDebugUnitTest --tests social.flora.mobile.feature.people.* --tests social.flora.mobile.feature.communities.*`.

## Final verification (orchestrator)

- `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest :core:platform:testDebugUnitTest :app:testDebugUnitTest`
  (baseline before changes: design 34, ui 42, app 440; platform baseline green before our changes —
  re-check; platform is not edited by us).
- `git --no-optional-locks status --short` / `git diff --stat`: no edits outside part zones; hot files
  changed only by part 10 and all pre-existing vulnerability diffs preserved (compare before/after
  diff for those files).
- Grep changed UI files for hardcoded motion durations/curves that should be tokens.
- Report: changed files, gates, divergences, needs-human/device list, pre-existing foreign tree edits.

## Needs a human / device (not closed by JVM gates)

- Device visual/motion parity recordings (`artifacts/visual_parity/motion/`) for tab/drawer reveal,
  sheets, auth, lightbox, chat/compose push, settings pager/strip, bubble menu, compose grow,
  online dot, search chrome, reduce-motion on/off.
- Perf check (cold start / frame jank during route transition and idle preload) on a device.
- Real-image media warm (FRC) remains pending the P5-2 image pipeline.

## Model routing

Routing date: 2026-12-27. Environment: Zed Agent native models (`list_agents_and_models`).

| # | Part | Scope | Depends on | Wave | Model (slug) | Thinking | Rationale |
|---|------|-------|------------|------|--------------|----------|-----------|
| 0 | Orchestrator | whole plan | — | — | teamorouter-claude/claude-opus-5-5 | high | 11 parts, 4 waves, foreign uncommitted tree + hot security zone — near-frontier reconciliation |
| 1 | Motion tokens + pure motion math + core UI infra | core/design + new core/ui files | — | 1 | teamorouter-claude/claude-sonnet-5-5 | high | Algorithm/formula ports with tests; standard mid-tier workhorse, high thinking for parity math |
| 2 | Preload core + host contract | new app preload package | — | 1 | teamorouter-claude/claude-opus-5-5 | high | Tier A: concurrency/in-flight dedupe, multi-state-machine scheduler, app-wide host wiring |
| 3 | Core UI motion (overlays/chips) | core/ui existing files | 1 | 2 | teamorouter-claude/claude-sonnet-5-5 | medium | Standard Compose implementation against frozen tokens; risks covered by compile/tests |
| 4 | Shell/root route motion + preload host wiring | app root + shell chrome | 1, 2 | 2 | teamorouter-claude/claude-opus-5-5 | high | Tier A: non-trivial Compose choreography, dual-screen transitions, performance-sensitive |
| 5 | Auth motion tokens | feature/auth/AuthComponents | 1 | 2 | teamorouter-claude/claude-sonnet-5-5 | medium | Focused token replacement + toast state machine fix |
| 6 | Messages clean UI motion | clean feature/messages UI files | 1 | 2 | teamorouter-claude/claude-sonnet-5-5 | medium | Focused Compose motion against RN reference; hot files excluded |
| 7 | Feed staged prefetch + cache + motion | FeedScreen + new logic | 1, 2 | 3 | teamorouter-claude/claude-sonnet-5-5 | high | Staging/cache state machine + list behaviour; tests catch |
| 8 | Notifications + Profile cache/motion | two feature screens + header | 1, 2 | 3 | teamorouter-claude/claude-sonnet-5-5 | medium | Mechanical cache adoption + small motion parity |
| 9 | Settings pager/strip motion + cache | settings screen/chrome | 1, 2 | 3 | teamorouter-claude/claude-sonnet-5-5 | high | Gesture math (snap/settle/follow/decay) and UI state |
| 10 | Messages hot wiring | MessagesScreen/ThreadScreen only | 1, 2 | 3 | teamorouter-claude/claude-opus-5-5 | high | Tier A: security-adjacent hot zone with uncommitted fixes; surgical preservation |
| 11a | Music cache + motion | MusicHubScreen/MusicChrome | 1, 2 | 4 | teamorouter-claude/claude-sonnet-5-5 | medium | Cache adoption + focused motion |
| 11b | People + Communities cache + motion | two feature screens | 1, 2 | 4 | teamorouter-claude/claude-sonnet-5-5 | medium | Repetitive cache wiring by example; isolated zones |

Budget summary: 3 Opus parts (preload core concurrency, root choreography, hot-zone messages),
the rest Sonnet; no Fable. Wave 1 foundations unblock four parallel feature waves; final
verification is done by the orchestrator.

## Execution log

Baseline (2026-12-27, before changes): gradle `--offline` gates green —
`:core:design:testDebugUnitTest` 34 tests, `:core:ui:testDebugUnitTest` 42 tests,
`:app:testDebugUnitTest` 440 tests. Foreign uncommitted tree edits from the parallel vulnerability
agent are present in `apps/mobile/android` (Fscp*, Messages*, FloraRuntime, FloraShellActivity,
core/ffi, core/platform, res/xml, etc.); not touched by this plan except the minimal part-10 hot
wiring. Orchestrator model note: routed table row 0 is Opus for reconciliation; this session runs
`opencode/go/deepseek-v4.1-flash` per the user's request and delegates the hard parts to the
assigned Opus/Sonnet subagents without restarting.

Model substitution (2026-12-27): `teamorouter-claude/*` returns 402
`enterprise_insufficient_balance` (probe `teamorouter-claude/claude-sonnet-5-5`; wallet recharge
required at teamorouter.com). Working substitutes verified by probe: Sonnet-tier rows →
`teamorouter/gpt-5.6-terra`, Opus-tier rows → `teamorouter/gpt-6.1-sol`. Routing table left
unchanged; every wave log row records the slug actually used.

Wave 1 (2026-12-27):
- 1 | 1 | teamorouter/gpt-5.6-terra (sub for claude-sonnet-5-5) | 81c59b73-5cfd-4081-b88d-941b28f67441 | done | `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest` → pass (design 34→38, ui 42→47; test diffs additive only) | +11 tokens / 4 easings, FloraMotionLogic (FloraSettle, FloraPagerSnap, FloraDrawerTiming, FloraSheetMotion), FloraReduceMotion, FloraActivity, FloraSearchSwap + JVM tests.
- 1 | 2 | teamorouter/gpt-6.1-sol (sub for claude-opus-5-5) | f51e522c-8d5a-4b50-9c38-f0908874bbdf | done | `:app:compileDebugKotlin :app:testDebugUnitTest --tests social.flora.mobile.preload.*` → pass (preload 41 tests, app suite 481) | new `social.flora.mobile.preload`: FloraDataCache (LRU 64, single-flight, detach on invalidate), keys/TTL, IdleTabPreload port, ChatThreadsPrefetchPolicy (+ChatThreadsPrefetcher), FeedPrefetchPolicy, FloraPreloadHost/controller/settled contracts.
- 1 | 2b (acceptance follow-up, added part) | teamorouter/gpt-5.6-terra | bb24364a-81cb-48d7-b820-0327d34b7dff | done | preload gate → pass (preload 42 tests) | host efficiency fixes: session/cache reset only on Authenticated boundary; no `/me` once all 8 stages complete; force `/me` only on first owner resolve (TTL after); identityReady survives gate close.

Frozen invariants after wave 1 (wave 2+ must not displace): `FloraMotion`/`FloraEasing`/`FloraMotionLogic` names in `social.flora.design`; `LocalFloraReduceMotion`/`shouldSkipFloraMotion`/`rememberFloraReduceMotionState`, `FloraActivity` (`set/clearOwner/setPagerBusy/isSettled/subscribeSettled`, `FloraListScrollActivity`, `FloraScrollActivity`), `FloraSearchSwap` in `social.flora.ui`; preload contract `FloraDataCache.fetch/peek/put/invalidate/invalidatePrefix/clear/ageMs`, `FloraPreloadKeys`/`FloraPreloadTtl`, `LocalFloraDataCache`, `LocalFloraPreloadController`, `FloraPreloadController`, `PreloadSettledSource`, `FloraPreloadHost(runtime, enabled, settledSource, content)`; `FloraPreloadHost` stays free of `core/ui` imports (settled source injected by part 4).
Open from wave 1: `FloraSessionState.Authenticated` has no stable owner UUID (account switch while staying Authenticated is detected only via TTL `/me` recheck); `groupDetail` prefetch is not populated (API `getBySlug` needs a slug not present in conversation/group candidates).

Wave 2 attempt 1 (2026-12-27) — aborted, nothing accepted:
- 2 | 3 | teamorouter/gpt-5.6-terra | f756e1f5-d125-4c2b-9cae-725896d72780 | failed | provider flagged the prompt (usage policy) mid-run; partial `FloraOverlays.kt` edit reverted to HEAD.
- 2 | 4 | teamorouter/gpt-6.1-sol | 9354d937-8538-42cd-85bf-07eb7ddfe408 | failed | user canceled; partial new `FloraRouteMotion.kt` deleted, no tracked file changed.
- 2 | 5 | teamorouter/gpt-5.6-terra | 8b1b9eb4-621b-4550-819c-f295ae3638b8 | failed | teamorouter `insufficient_balance`; no files written.
- 2 | 6 | teamorouter/gpt-5.6-terra | 07c146ba-d8c9-472a-a291-e797fc950501 | failed | teamorouter `insufficient_balance`; no files written.
User directive (2026-12-27): use ONLY `opencode/go/deepseek-v4.1-flash` for all subagents from now on (substitutes every remaining routing-table slug). Wave 2 relaunched on `opencode/go/deepseek-v4.1-flash`.

Wave 2 (2026-12-27, all on `opencode/go/deepseek-v4.1-flash`):
- 2 | 3 | a42fa0f6-f53d-4841-a99e-36301c539aa3 | done | `:core:ui:testDebugUnitTest :app:compileDebugKotlin` → pass (ui 47→56, +9 tests; hardcoded motion grep empty) | FloraBottomSheet RN energetic motion + drag settle + TOUCH activity, dialog fade, RnChipTabs + FloraChipMotion, FloraTheme reduce-motion skip.
- 2 | 4 | 8eabf35d-319e-4a33-876c-40a5571c50d1 | done | `:app:testDebugUnitTest --tests social.flora.mobile.app.* --tests social.flora.mobile.shell.*` → pass (+23 tests) | FloraRouteMotion (tab cover/reveal, chat/compose push enter/exit, claim/safety), drawer timing/drag-close, wired FloraPreloadHost + LocalFloraReduceMotion in FloraRootApp.
- 2 | 5 | 5fec2a43-f613-4d5b-baf2-8007794744eb | done | `:app:testDebugUnitTest --tests social.flora.mobile.feature.auth.*` → pass (AuthLogicTest 19, AuthMotionTest 11) | AuthComponents tokens, parallel translate+opacity, AuthToastMachine port, spinner/focus tokens.
- 2 | 6 | ae4928ef-b329-4a4c-87ff-d612281f297a | done | `:app:testDebugUnitTest --tests ...MessagesLogicTest ...MessagesThreadLogicTest` → pass (24+44, new MessagesMotionTest 3) | composer grow, bubble menu motion, online dot fade+scale, FloraSearchSwap in messages headers.
Orchestrator gate after wave 2: `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest :app:testDebugUnitTest` → BUILD SUCCESSFUL; XML totals design 38, ui 56, app 519, 0 failures/errors.
Frozen invariants after wave 2: `FloraTheme(themeId, animatePalette)` signature unchanged; `FloraConfirmDialog`/`ThreadBubbleMenuOverlay` callbacks fire after the close animation (or instantly on reduce-motion); `FloraBottomSheet`/`FloraConfirmDialog`/`FloraMenuSheet`/`RnChipTabs` public signatures unchanged; `FloraRouteMotionHost`/`FloraTabRouteRevealOverlay`/`floraTabBarRouteOverlayBottomPadding` live in `social.flora.mobile.app` / `feature.shell`; `FloraRootApp` provides `LocalFloraReduceMotion` and wraps content in `FloraPreloadHost` with a remembered `FloraActivity` settled adapter; fixture mode disables route motion and preload (`enabled = !fixtureMode`).
Open/compromises from wave 2: root push transitions unmount the outgoing list after the animation (RN keeps it mounted under transparentModal); drawer close uses plan tokens (`closeMs`/Close, RN reference uses `OPEN_MS`/Open — plan wins); bubble-menu system-back path exits without exit animation (hot file owns back handler); device visual/motion checks remain human/device.

Wave 3 (2026-12-27, all on `opencode/go/deepseek-v4.1-flash`):
- 3 | 7 | 4de78aae-55f8-4947-8ac4-c49bb5c39dff | done | `:app:compileDebugKotlin :app:testDebugUnitTest --tests social.flora.mobile.feature.feed.*` → pass (feed 88 incl. FeedPaginationLogicTest 11) | Feed cache (peek/fetch/force/persist), staged next-page pagination per FeedPrefetchPolicy (attach settled-only, tail cursor check), scroll activity, lightbox fade (LIGHTBOX_FADE_MS/ReanimatedDefault), FloraSearchSwap.
- 3 | 8 | 8818f5f1-154b-4761-be3e-59c2841f03a8 | done | `:app:testDebugUnitTest --tests ...notifications.* --tests ...profile.*` → pass (27: NotificationsCache 4, ProfileCache 5, ProfileMotion 2 + existing) | notifications cache keepPrevious/patch-on-read/deleteAll/scroll/search swap; profile AUTH_ME/profile/posts cache + online dot (ONLINE_DOT_FADE_MS/AnimatedDefault, reduce-motion snap).
- 3 | 9 | add432c2-5713-41ce-adde-c3a35f70ef4d | done | `:app:testDebugUnitTest --tests ...settings.*` → pass (25: SettingsLogic 12, SettingsPagerMotion 13) | settings cache with dirty guard; RN-equivalent pager+strip (drag 10/20, snap PAGER_SNAP_VX, settle 150..450, follow/decay at CHIP_GRAB_VELOCITY, FloraActivity.setPagerBusy); scroll activity via NestedScrollConnection.
- 3 | 10 | cbedcf3a-3597-463c-bf0c-5dc749ccda08 | done | `:app:testDebugUnitTest --tests ...messages.*` → pass (249 incl. all FSCP tests) | hot wiring MessagesScreen/MessagesThreadScreen: cache peek/fetch/force, mutation invalidation, threadFirst 60 s, active-thread marker, scroll activity; security diffs preserved, other hot files mtime-untouched.
Orchestrator gate after wave 3: `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest :app:testDebugUnitTest` → BUILD SUCCESSFUL; XML totals design 38, ui 56, app 554, 0 failures/errors. Hardcoded-duration grep on changed files: only pre-existing non-motion timers (search debounce 250 ms, hasNew polling 30 s, fixture/lock delays).
Frozen invariants after wave 3: cache value types are shared between preload host and screens (`feed(kind)` → `FeedListState`; notifications list; profile me/profile/posts; settings payload types; `threadFirst(uuid)` → `ThreadMessagesPage`); screens fall back to direct API calls when `LocalFloraDataCache.current == null`; fixture mode never writes cache; `LocalFloraPreloadController.setActiveThread` cleared on thread dispose.
Open/compromises from wave 3: feed `generatedAt`/kind reset staged state only (invalidate on explicit refresh); notifications gained PullToRefreshBox in non-fixture mode (RN RefreshControl parity); settings scroll reporting via NestedScrollConnection (ScrollState owned by Settings*Tab outside zone); `FloraPagerSnap` uses Kotlin banker's `round` on exact .5 page edge and Compose `exponentialDecay()` stands in for RN `withDecay(0.998)`; messages cache active only when `fixture == FloraShellFixture.None`, thread FSCP owner still via `api.viewerUserUuid()`.

Wave 4 (2026-12-27, both on `opencode/go/deepseek-v4.1-flash`):
- 4 | 11a | 0ca64924-e7e7-43e0-bcd9-42f9f3b803f4 | done | `:app:compileDebugKotlin :app:testDebugUnitTest --tests social.flora.mobile.feature.music.*` → pass (MusicLogicTest 14, MusicCacheTest 4) | MusicHubScreen cache MUSIC_LIBRARY/MUSIC_PLAYLISTS (peek/fetch/force on reloadToken, patch after track delete), scroll activity on 3 scrolls, FloraSearchSwap header; tab indicator already RnChipTabs token timing (450 ms OPEN_MS/Open via FloraChipMotion).
- 4 | 11b | 2a7721d8-a657-43bf-b649-c824510315dd | done | `:app:compileDebugKotlin :app:testDebugUnitTest --tests ...people.* --tests ...communities.*` → pass (30: PeopleCache 5, PeopleLogic 4, CommunitiesCache 2, CommunitiesLogic 19) | People/Communities cache AUTH_ME/people:*/communities:* (peek/fetch/force, follow/unfollow/join/leave/create invalidation, AUTH_ME followingCount patch), scroll activity, FloraSearchSwap.

Final verification (2026-12-27, orchestrator): `./gradlew --offline --console=plain :core:design:testDebugUnitTest :core:ui:testDebugUnitTest :core:platform:testDebugUnitTest :app:testDebugUnitTest` → BUILD SUCCESSFUL; XML totals design 38 (was 34), ui 56 (was 42), platform 310 (untouched by plan, green), app 565 (was 440), 0 failures/errors. Hardcoded-duration grep on all changed UI files: no added motion magic numbers (only pre-existing non-motion timers: search debounce 250 ms, hasNew polling 30 s, fixture/lock delays). `git status`/`git diff --stat`: plan edits stay inside part zones; foreign vulnerability-agent diff stats unchanged for FloraRuntime/Fscp*/MessagesApi/ThreadLogic/shell/ffi/platform/xml/foreign tests; MessagesScreen/MessagesThreadScreen changed by part 10 on top of the foreign diff with security lines (sessionAuthenticated gate, FscpController paths, owner checks, newFscpV2UuidV7, messageKeyId) preserved.
Open follow-ups after full plan: (1) MusicDetailScreens.kt delete mutations (outside part zone) do not invalidate MUSIC_LIBRARY/MUSIC_PLAYLISTS; (2) CommunityScreen join/leave (outside zone) does not invalidate hub communities:* cache; (3) feed generatedAt/kind reset staged only (invalidate on explicit refresh); (4) notifications PullToRefreshBox added in non-fixture mode; (5) settings scroll reporting via NestedScrollConnection; FloraPagerSnap banker's round on exact .5; exponentialDecay() stands in for RN withDecay(0.998); (6) messages cache active only when fixture == FloraShellFixture.None; thread FSCP owner still api.viewerUserUuid(); (7) root push transitions unmount outgoing list after animation; (8) drawer close uses plan tokens closeMs/Close (RN reference OPEN_MS/Open); (9) AuthComponents/ThreadComposer keep RN non-reduce-motion behaviour; (10) Authenticated has no stable owner UUID (TTL /me recheck), groupDetail prefetch not populated.
Needs a human / device (unchanged from plan): motion parity recordings on device/emulator (tab/drawer reveal, sheets, auth, lightbox, chat/compose push, settings pager/strip, bubble menu, compose grow, online dot, search chrome, reduce-motion on/off), cold-start/frame-jank check during route transition and idle preload, real FRC image prewarm pending P5-2 image pipeline. Build steps before device check: none beyond the standard Gradle Android debug build (no new deps, no schemas).
