package social.flora.mobile.feature.notifications

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.BuildConfig
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraSearchSwap
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.Ionicon
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

private val UpdateInstalledLabelColor = Color(0xFFF6A8A8)

/**
 * RN `(tabs)/notifications/index.tsx` replica: header with search button,
 * category picker + clear row, real list from `/api/auth/notifications` via
 * the FFI API proxy, read/clear actions and the clear-all modal.
 */
@Composable
fun NotificationsScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val scope = rememberCoroutineScope()
    val api = remember(runtime) { NotificationsApi(runtime.apiClient) }
    val locale by runtime.locale.collectAsState()
    val fixture = LocalFloraShellFixture.current == FloraShellFixture.Notifications
    val cache = if (fixture) null else LocalFloraDataCache.current
    val listState = rememberLazyListState()
    val scrollOwner = remember { Any() }
    FloraListScrollActivity(listState, scrollOwner)

    var activeTab by rememberSaveable { mutableIntStateOf(0) }
    var search by rememberSaveable { mutableStateOf("") }
    var searchActive by rememberSaveable { mutableStateOf(false) }
    var filterOpen by remember { mutableStateOf(false) }
    val categories = listOf(
        strings.get("mobile.notifications.category.all"),
        strings.get("mobile.notifications.category.social"),
        strings.get("mobile.notifications.category.developer"),
    )
    val categoryParam = when (activeTab) {
        1 -> "social"
        2 -> "developer"
        else -> "all"
    }
    val searchQuery = search.trim()
    val cacheKey = FloraPreloadKeys.notifications(categoryParam, searchQuery)
    val initialCached = cache?.peek<List<NotificationItem>>(cacheKey)
    var items by remember { mutableStateOf(initialCached.orEmpty()) }
    var loading by remember { mutableStateOf(initialCached == null) }
    var fetched by remember { mutableStateOf(initialCached != null) }
    var failed by remember { mutableStateOf(false) }
    var refreshing by remember { mutableStateOf(false) }
    var clearOpen by remember { mutableStateOf(false) }
    var clearing by remember { mutableStateOf(false) }
    var clearError by remember { mutableStateOf<String?>(null) }
    var markedAll by remember { mutableStateOf(false) }
    var reloadToken by remember { mutableIntStateOf(0) }
    var lastAppliedReload by remember { mutableIntStateOf(0) }
    val seenNotificationKeys = remember { linkedSetOf<String>() }
    var pickerBounds by remember { mutableStateOf<Rect?>(null) }

    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val bottomInset = maxOf(navBottom, sPx(8).dp)
    val listPaddingBottom = sPx(59).dp + bottomInset + sPx(15).dp
    val nowMs = remember { System.currentTimeMillis() }

    fun notificationCacheKeys(): List<String> = buildList {
        add(cacheKey)
        add(FloraPreloadKeys.NOTIFICATIONS_ALL)
        addAll(seenNotificationKeys)
    }.distinct()

    LaunchedEffect(activeTab, searchQuery, reloadToken, fixture) {
        if (fixture) {
            loading = true
            failed = false
            items = NotificationsFixture.list(categoryParam, searchQuery)
            loading = false
            fetched = true
            refreshing = false
            return@LaunchedEffect
        }
        val force = reloadToken != lastAppliedReload
        lastAppliedReload = reloadToken
        seenNotificationKeys += cacheKey
        val cached = cache?.peek<List<NotificationItem>>(cacheKey)
        if (cached != null) {
            items = cached
            fetched = true
        }
        failed = false
        val result = if (cache != null) {
            cache.fetch(
                key = cacheKey,
                ttlMs = FloraPreloadTtl.NOTIFICATIONS_MS,
                force = force,
                loader = { api.list(categoryParam, searchQuery) },
            )
        } else {
            api.list(categoryParam, searchQuery)
        }
        if (result == null) {
            if (items.isEmpty()) failed = true
        } else {
            items = result
            failed = false
            cache?.put(cacheKey, result)
        }
        loading = false
        fetched = true
        refreshing = false
    }

    LaunchedEffect(fetched, items.size) {
        if (fetched && !markedAll && items.isNotEmpty() && items.any { !it.isRead }) {
            markedAll = true
            if (api.markAllRead()) {
                items = notificationsAllRead(items)
                if (!fixture) {
                    patchNotificationsCache(cache, notificationCacheKeys(), ::notificationsAllRead)
                }
            }
        }
    }

    fun selectCategory(index: Int) {
        if (index == activeTab) return
        activeTab = index
        markedAll = false
    }

    fun markRead(item: NotificationItem) {
        if (item.isRead) return
        items = notificationsMarkRead(items, item.uuid)
        if (!fixture) {
            patchNotificationsCache(cache, notificationCacheKeys()) { list ->
                notificationsMarkRead(list, item.uuid)
            }
        }
        scope.launch { api.markRead(item.uuid) }
    }

    fun confirmClear() {
        if (clearing) return
        clearing = true
        clearError = null
        scope.launch {
            val cleared = if (fixture) true else api.deleteAll()
            if (cleared) {
                items = emptyList()
                fetched = true
                failed = false
                clearOpen = false
                if (!fixture) {
                    clearNotificationsCache(cache, notificationCacheKeys())
                }
            } else {
                clearError = strings.get("mobile.notifications.clear_error")
            }
            clearing = false
        }
    }

    fun refreshNotifications() {
        if (fixture || refreshing) return
        refreshing = true
        reloadToken++
    }

    val listContent: @Composable () -> Unit = {
        when {
            items.isEmpty() -> {
                NotificationsEmptyState(
                    loading = loading && !fetched,
                    failed = failed,
                    message = emptyMessage(activeTab, searchQuery.isNotEmpty(), strings),
                )
            }

            else -> {
                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = listPaddingBottom),
                ) {
                    items(items, key = { it.uuid }) { item ->
                        NotificationRow(
                            item = item,
                            nowMs = nowMs,
                            locale = Locale.forLanguageTag(locale.lang),
                            onClick = { markRead(item) },
                        )
                    }
                }
            }
        }
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.NOTIFICATIONS,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                FloraSearchSwap(
                    searchActive = searchActive,
                    modifier = Modifier.fillMaxWidth(),
                    idle = {
                        RnTabScreenHeader(
                            title = strings.get("mobile.notifications.title"),
                            onMenu = menu?.let { state -> { state.open() } },
                            trailing = {
                                HeaderIconButton(
                                    icon = "search-outline",
                                    iconSize = 22,
                                    label = strings.get("mobile.common.search"),
                                    shiftXDp = -1f / 3f,
                                    shiftYDp = 0f,
                                    onClick = {
                                        filterOpen = false
                                        searchActive = true
                                    },
                                )
                            },
                            tabs = {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = sPx(15).dp),
                                    verticalAlignment = Alignment.Bottom,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    CategoryPicker(
                                        labels = categories,
                                        activeTab = activeTab,
                                        open = filterOpen,
                                        onOpenChange = { filterOpen = it },
                                        onAnchor = { pickerBounds = it },
                                    )
                                    ClearButton(
                                        enabled = fetched && !loading,
                                        onClick = {
                                            filterOpen = false
                                            clearError = null
                                            clearOpen = true
                                        },
                                    )
                                }
                            },
                        )
                    },
                    search = {
                        NotificationsSearchHeader(
                            value = search,
                            onValueChange = { search = it },
                            onClose = {
                                search = ""
                                searchActive = false
                            },
                        )
                    },
                )

                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) {
                    if (fixture) {
                        listContent()
                    } else {
                        NotificationsPullToRefresh(
                            refreshing = refreshing,
                            onRefresh = { refreshNotifications() },
                        ) {
                            listContent()
                        }
                    }
                }
            }

            FloraTabBar(
                selected = FloraTab.NOTIFICATIONS,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            val anchor = pickerBounds
            if (filterOpen && anchor != null) {
                CategoryMenuOverlay(
                    labels = categories,
                    activeTab = activeTab,
                    anchor = anchor,
                    onSelect = { selectCategory(it) },
                    onDismiss = { filterOpen = false },
                )
            }

            if (clearOpen) {
                ClearNotificationsModal(
                    busy = clearing,
                    error = clearError,
                    onDismiss = {
                        if (!clearing) {
                            clearOpen = false
                            clearError = null
                        }
                    },
                    onConfirm = { confirmClear() },
                )
            }
        }
    }
}

private val NotificationsCachePrefix: String =
    FloraPreloadKeys.NOTIFICATIONS_ALL.substringBefore(":") + ":"

internal fun notificationsAllRead(items: List<NotificationItem>): List<NotificationItem> =
    items.map { if (it.isRead) it else it.copy(isRead = true) }

internal fun notificationsMarkRead(
    items: List<NotificationItem>,
    uuid: String,
): List<NotificationItem> =
    items.map { if (it.uuid == uuid && !it.isRead) it.copy(isRead = true) else it }

internal fun patchNotificationsCache(
    cache: FloraDataCache?,
    keys: Collection<String>,
    transform: (List<NotificationItem>) -> List<NotificationItem>,
) {
    if (cache == null) return
    keys.distinct().forEach { key ->
        val current = cache.peek<List<NotificationItem>>(key) ?: return@forEach
        cache.put(key, transform(current))
    }
}

internal fun clearNotificationsCache(
    cache: FloraDataCache?,
    keys: Collection<String>,
) {
    if (cache == null) return
    cache.invalidatePrefix(NotificationsCachePrefix)
    keys.distinct().forEach { key -> cache.put(key, emptyList<NotificationItem>()) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun NotificationsPullToRefresh(
    refreshing: Boolean,
    onRefresh: () -> Unit,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val state = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = onRefresh,
        modifier = Modifier.fillMaxSize(),
        state = state,
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = state,
                isRefreshing = refreshing,
                modifier = Modifier.align(Alignment.TopCenter),
                color = palette.greenLight,
            )
        },
    ) {
        content()
    }
}

private fun emptyMessage(activeTab: Int, hasSearch: Boolean, strings: social.flora.i18n.FloraStrings): String = when {
    hasSearch -> strings.get("mobile.common.empty_search")
    activeTab == 1 -> strings.get("mobile.notifications.empty_social")
    activeTab == 2 -> strings.get("mobile.notifications.empty_developer")
    else -> strings.get("mobile.notifications.empty")
}

@Composable
private fun HeaderIconButton(
    icon: String,
    iconSize: Int,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(
            name = icon,
            size = sPx(iconSize).sp,
            color = palette.gray,
            modifier = Modifier.graphicsLayer {
                translationX = shiftX
                translationY = shiftY
            },
        )
    }
}

@Composable
private fun CategoryPicker(
    labels: List<String>,
    activeTab: Int,
    open: Boolean,
    onOpenChange: (Boolean) -> Unit,
    onAnchor: (Rect) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val iconShiftYPx = with(density) { (-1f / 3f).dp.toPx() }
    val labelShiftYPx = with(density) { (-2f / 3f).dp.toPx() }
    val activeLabel = labels.getOrElse(activeTab) { labels.first() }

    Box(modifier = Modifier.wrapContentWidth()) {
        Row(
            modifier = Modifier
                .height(sPx(35).dp)
                .onGloballyPositioned { coordinates -> onAnchor(coordinates.boundsInRoot()) }
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = { onOpenChange(!open) },
                )
                .semantics {
                    contentDescription = strings.format(
                        "mobile.notifications.filter_a11y",
                        "label" to activeLabel,
                    )
                }
                .padding(horizontal = sPx(30).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Box(
                modifier = Modifier
                    .height(sPx(15).dp)
                    .clipToBounds(),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = activeLabel,
                    modifier = Modifier
                        .wrapContentHeight(
                            unbounded = true,
                            align = Alignment.CenterVertically,
                        )
                        .graphicsLayer { translationY = labelShiftYPx }
                        .rnTrimTrailingTrackingPx(),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = if (open) palette.greenLight else palette.gray,
                        letterSpacing = 0.45,
                        lineHeight = 15,
                    ),
                    maxLines = 1,
                )
            }
            Ionicon(
                name = "chevron-down",
                size = sPx(16).sp,
                color = palette.greenLight,
                modifier = Modifier.graphicsLayer {
                    translationY = iconShiftYPx
                    rotationZ = if (open) 180f else 0f
                },
            )
        }
        if (open) {
            Box(
                modifier = Modifier.matchParentSize(),
                contentAlignment = Alignment.BottomStart,
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(2).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.greenLight),
                )
            }
        }
    }
}

@Composable
private fun CategoryMenuOverlay(
    labels: List<String>,
    activeTab: Int,
    anchor: Rect,
    onSelect: (Int) -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val gapPx = with(density) { sPx(8).dp.toPx() }
    val radiusPx = with(density) { sPx(12).dp.toPx() }
    val shape = RoundedCornerShape(sPx(12).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = strings.get("mobile.common.close_menu") },
        )
        Column(
            modifier = Modifier
                .offset {
                    IntOffset(
                        anchor.left.roundToInt(),
                        (anchor.bottom + gapPx).roundToInt(),
                    )
                }
                .widthIn(min = sPx(220).dp)
                .width(IntrinsicSize.Max)
                .shadow(
                    elevation = 16.dp,
                    shape = shape,
                    clip = false,
                    ambientColor = Color.Black,
                    spotColor = Color.Black,
                )
                // RN's 1 dp border AA: outer 1/3 composites over the shadow, inner 2/3 over surface.
                .drawBehind {
                    val borderColor = palette.overlay(0.12f)
                    val borderPx = 1.dp.toPx()
                    val outerPx = borderPx / 3f
                    drawRoundRect(
                        color = borderColor,
                        size = size,
                        cornerRadius = CornerRadius(radiusPx),
                    )
                    val ringInset = outerPx
                    val ringSize = Size(size.width - 2 * ringInset, size.height - 2 * ringInset)
                    drawRoundRect(
                        color = palette.surface,
                        topLeft = Offset(ringInset, ringInset),
                        size = ringSize,
                        cornerRadius = CornerRadius(radiusPx - ringInset),
                    )
                    drawRoundRect(
                        color = borderColor,
                        topLeft = Offset(ringInset, ringInset),
                        size = ringSize,
                        cornerRadius = CornerRadius(radiusPx - ringInset),
                    )
                    val innerInset = borderPx
                    drawRoundRect(
                        color = palette.surface,
                        topLeft = Offset(innerInset, innerInset),
                        size = Size(size.width - 2 * innerInset, size.height - 2 * innerInset),
                        cornerRadius = CornerRadius(radiusPx - innerInset),
                    )
                }
                .clip(shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(1.dp),
        ) {
            labels.forEachIndexed { index, label ->
                val selected = index == activeTab
                val itemShape = when (index) {
                    0 -> RoundedCornerShape(
                        topStart = sPx(12).dp,
                        topEnd = sPx(12).dp,
                    )
                    labels.lastIndex -> RoundedCornerShape(
                        bottomStart = sPx(12).dp,
                        bottomEnd = sPx(12).dp,
                    )
                    else -> RoundedCornerShape(0.dp)
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(
                            color = if (selected) palette.overlay(0.08f) else Color.Transparent,
                            shape = itemShape,
                        )
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = {
                                onSelect(index)
                                onDismiss()
                            },
                        )
                        .padding(
                            horizontal = sPx(15).dp,
                            vertical = sPx(10).dp,
                        ),
                ) {
                    RnRowText(
                        text = label,
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = if (selected) palette.greenLight else palette.gray,
                            letterSpacing = 0.45,
                            lineHeight = 20,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
private fun ClearButton(
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val iconShiftYPx = with(density) { (-1f / 3f).dp.toPx() }
    Row(
        modifier = Modifier
            .height(sPx(35).dp)
            .clickable(
                enabled = enabled,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = strings.get("mobile.notifications.action.clear") }
            .padding(horizontal = sPx(15).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
    ) {
        Text(
            text = strings.get("mobile.notifications.action.clear"),
            modifier = Modifier.rnTrimTrailingTrackingPx(),
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.gray,
                letterSpacing = 0.45,
            ),
            maxLines = 1,
        )
        Ionicon(
            name = "close",
            size = sPx(16).sp,
            color = palette.greenLight,
            modifier = Modifier.graphicsLayer {
                translationY = iconShiftYPx
            },
        )
    }
}

@Composable
private fun NotificationsEmptyState(
    loading: Boolean,
    failed: Boolean,
    message: String,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val hint = when {
        loading -> strings.get("mobile.notifications.loading")
        failed -> strings.get("mobile.notifications.load_error")
        else -> message
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(top = sPx(45).dp, start = sPx(30).dp, end = sPx(30).dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        if (loading) {
            CircularProgressIndicator(
                color = palette.greenLight,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(24).dp),
            )
        }
        Text(
            text = hint,
            modifier = Modifier.fillMaxWidth(),
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.gray,
                letterSpacing = 0.45,
                lineHeight = 22,
                textAlign = TextAlign.Center,
            ),
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun NotificationRow(
    item: NotificationItem,
    nowMs: Long,
    locale: Locale,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val iconNudgeX = with(density) { (-1f / 3f).dp.toPx() }
    val labelNudgeY = with(density) { (-1f / 3f).dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val isUpdate = item.type == "app_update"
    val installed = remember(item.text) { isUpdate && isUpdateInstalled(item.text, BuildConfig.VERSION_NAME) }
    val rowBg = when {
        pressed -> palette.overlay(0.04f)
        !item.isRead -> palette.overlay(0.06f)
        else -> Color.Transparent
    }
    val (iconName, iconBg, iconColor) = notificationIcon(item.type, palette)
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = if (item.isRead) FontWeight.Light else FontWeight.Medium,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .background(rowBg)
                    .clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onClick,
                    )
                    .padding(
                        start = sPx(15).dp,
                        top = sPx(29).dp,
                        bottom = sPx(28).dp,
                        end = if (isUpdate) sPx(5).dp else sPx(25).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(sPx(45).dp)
                        .background(iconBg, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = iconName,
                        size = sPx(20).sp,
                        color = iconColor,
                        modifier = Modifier.graphicsLayer {
                            translationX = iconNudgeX
                        },
                    )
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    RnRowText(
                        text = item.text,
                        style = textStyle,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    RnRowText(
                        text = formatNotificationTime(item.createdAt, nowMs, strings, locale),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.45,
                            lineHeight = 20,
                        ),
                        maxLines = 1,
                    )
                }
            }
            when {
                isUpdate && installed -> {
                    Text(
                        text = strings.get("mobile.notifications.updated"),
                        modifier = Modifier
                            .padding(end = sPx(15).dp)
                            .widthIn(min = sPx(88).dp)
                            .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp)
                            .graphicsLayer { translationY = labelNudgeY },
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Normal,
                            color = palette.gray,
                            letterSpacing = 0.39,
                            textAlign = TextAlign.Center,
                            subpixel = true,
                        ),
                        textAlign = TextAlign.Center,
                    )
                }

                isUpdate -> {
                    Box(
                        modifier = Modifier
                            .padding(end = sPx(15).dp)
                            .heightIn(min = sPx(35).dp)
                            .widthIn(min = sPx(88).dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(palette.greenLight)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                            ) {
                                // APK updater flow is wired in P5; the row stays visible.
                            }
                            .semantics {
                                contentDescription = strings.get("mobile.notifications.action.update_a11y")
                            }
                            .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = strings.get("mobile.notifications.action.update"),
                            style = rnTextStyle(
                                fontSize = 13,
                                weight = FontWeight.Normal,
                                color = palette.bg,
                                letterSpacing = 0.39,
                                subpixel = true,
                            ),
                        )
                    }
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.06f)),
        )
    }
}

/**
 * RN `Text` line box: exactly `lineCount * 20 dp` tall (Compose adds one
 * pixel and places glyphs 2 px lower than RN's leading split for Roboto 15).
 */
@Composable
private fun RnRowText(
    text: String,
    style: TextStyle,
    maxLines: Int,
    overflow: TextOverflow = TextOverflow.Clip,
) {
    var lineCount by remember(text) { mutableIntStateOf(maxLines) }
    val density = LocalDensity.current
    val lineHeightPx = with(density) { sPx(20).sp.toPx() }
    val shiftPx = with(density) { (-2f / 3f).dp.toPx() }
    Text(
        text = text,
        modifier = Modifier
            .graphicsLayer { translationY = shiftPx }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = (lineCount * lineHeightPx).toInt().coerceAtLeast(0)
                layout(placeable.width, exactHeight) { placeable.place(0, 0) }
            },
        style = style,
        maxLines = maxLines,
        overflow = overflow,
        onTextLayout = { result -> lineCount = result.lineCount },
    )
}

private fun notificationIcon(
    type: String,
    palette: social.flora.design.FloraPalette,
): Triple<String, Color, Color> = when (type) {
    "like" -> Triple(
        "heart",
        Color(0x26F91880),
        Color(0xFFF91880),
    )

    "reply", "follow" -> Triple(
        "arrow-undo",
        palette.accentGreenOverlay20,
        palette.greenLight,
    )

    "app_update" -> Triple(
        "cloud-download-outline",
        palette.accentGreenOverlay20,
        palette.greenLight,
    )

    "login_alert" -> Triple(
        "log-in-outline",
        Color(0x261D9BF0),
        Color(0xFF1D9BF0),
    )

    "developer" -> Triple(
        "globe-outline",
        Color(0x261D9BF0),
        Color(0xFF1D9BF0),
    )

    else -> Triple(
        "notifications-outline",
        palette.overlay(0.08f),
        palette.overlay(0.7f),
    )
}

@Composable
private fun NotificationsSearchHeader(
    value: String,
    onValueChange: (String) -> Unit,
    onClose: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.bg),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp, start = sPx(15).dp, end = sPx(15).dp)
                .heightIn(min = sPx(45).dp)
                .border(1.dp, palette.accentDark, RoundedCornerShape(sPx(12).dp))
                .padding(horizontal = sPx(14).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
            Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                if (value.isEmpty()) {
                    Text(
                        text = strings.get("mobile.notifications.search_placeholder"),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.45,
                        ),
                        maxLines = 1,
                    )
                }
                BasicTextField(
                    value = value,
                    onValueChange = onValueChange,
                    singleLine = true,
                    interactionSource = interaction,
                    textStyle = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.45,
                    ),
                    cursorBrush = SolidColor(palette.greenLight),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Box(
                modifier = Modifier
                    .size(sPx(28).dp)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onClose,
                    )
                    .semantics { contentDescription = strings.get("mobile.common.close") },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "add",
                    size = sPx(24).sp,
                    color = palette.greenLight,
                    modifier = Modifier.graphicsLayer { rotationZ = 45f },
                )
            }
        }
        Box(
            modifier = Modifier
                .padding(top = sPx(10).dp)
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.hairline),
        )
    }
}

@Composable
private fun ClearNotificationsModal(
    busy: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val cancelLabel = strings.get("mobile.common.cancel")
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black.copy(alpha = 0.55f))
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .padding(horizontal = sPx(30).dp)
                .fillMaxWidth()
                .widthIn(max = sPx(320).dp)
                .clip(RoundedCornerShape(sPx(15).dp))
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, RoundedCornerShape(sPx(15).dp))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(
                    start = sPx(30).dp,
                    end = sPx(30).dp,
                    top = sPx(30).dp,
                    bottom = sPx(25).dp,
                ),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(45).dp)
                    .background(UpdateInstalledLabelColor.copy(alpha = 0.15f), CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                if (busy) {
                    CircularProgressIndicator(
                        color = UpdateInstalledLabelColor,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(sPx(24).dp),
                    )
                } else {
                    Ionicon("trash-outline", size = sPx(28).sp, color = UpdateInstalledLabelColor)
                }
            }
            Text(
                text = strings.get("mobile.notifications.clear_title"),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Medium,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.34,
                    lineHeight = 22,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            Text(
                text = strings.get("mobile.notifications.clear_body"),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.42,
                    lineHeight = 20,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            if (error != null) {
                Text(
                    text = error,
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = UpdateInstalledLabelColor,
                        lineHeight = 17,
                        textAlign = TextAlign.Center,
                    ),
                    textAlign = TextAlign.Center,
                )
            }
            Box(
                modifier = Modifier
                    .padding(top = sPx(5).dp)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(999.dp))
                    .background(UpdateInstalledLabelColor.copy(alpha = 0.18f))
                    .clickable(
                        enabled = !busy,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onConfirm,
                    )
                    .semantics {
                        contentDescription = strings.get("mobile.notifications.clear_confirm")
                    }
                    .padding(vertical = sPx(12).dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = if (busy) strings.get("mobile.notifications.clear_busy")
                    else strings.get("mobile.notifications.clear_confirm"),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = UpdateInstalledLabelColor,
                        letterSpacing = 0.42,
                        subpixel = true,
                    ),
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(999.dp))
                    .clickable(
                        enabled = !busy,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onDismiss,
                    )
                    .semantics { contentDescription = cancelLabel }
                    .padding(vertical = sPx(10).dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = cancelLabel,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.42,
                    ),
                )
            }
        }
    }
}

/** Registers the notifications surface on [registry]. */
fun registerNotificationsScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.NOTIFICATIONS,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                NotificationsScreen(runtime)
            }
        },
    )
}
