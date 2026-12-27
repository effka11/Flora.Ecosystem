package social.flora.mobile.feature.people

import android.widget.Toast
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.text.NumberFormat
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraSearchSwap
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.Ionicon
import social.flora.ui.RnChipTabs
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rememberFloraTabPagerState
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `resolveDefaultAvatarColor` resolves to the same substrate circle in every theme. */
private val DefaultAvatarColor = Color(0xFF303132)

private val PeopleTabKeys = listOf("recommended", "friends", "followers", "following")

private data class PeopleListState(
    val items: List<PeopleUser> = emptyList(),
    val loading: Boolean = true,
    val error: Boolean = false,
)

/**
 * RN `(tabs)/people.tsx` replica: header with the scrolled chip strip
 * (recommendations/friends/followers/following), people rows with avatars,
 * follow toggle and search overlay. Rows come from the users endpoints via
 * the FFI API proxy; the debug fixture mirrors the RN visual baseline.
 */
@Composable
fun PeopleScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current == FloraShellFixture.People
    val api = remember(runtime) { PeopleApi(runtime.apiClient) }
    val profileApi = remember(runtime) { ProfileApi(runtime.apiClient) }
    val dataCache = if (fixture) null else LocalFloraDataCache.current
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    var activeTab by rememberSaveable { mutableIntStateOf(0) }
    val initialTab = remember { activeTab }
    val pager = rememberFloraTabPagerState(
        pageCount = PeopleTabKeys.size,
        initialIndex = initialTab.coerceIn(0, PeopleTabKeys.lastIndex),
        onCommitIndex = { index ->
            if (index in PeopleTabKeys.indices) activeTab = index
        },
    )
    var search by rememberSaveable { mutableStateOf("") }
    var searchActive by rememberSaveable { mutableStateOf(false) }
    val searchQuery = search.trim()
    val searching = searchQuery.isNotEmpty()
    val tabKey = PeopleTabKeys[activeTab]
    val viewKey = if (searching) "search:$searchQuery" else tabKey

    val seededMe = dataCache?.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
    var myUsername by remember {
        mutableStateOf(if (fixture) null else seededMe?.username?.takeIf { it.isNotEmpty() })
    }
    var meResolved by remember { mutableStateOf(fixture || seededMe != null) }
    var reloadToken by remember { mutableIntStateOf(0) }
    var lastAppliedReload by remember { mutableIntStateOf(0) }
    val cache = remember { mutableStateMapOf<String, PeopleListState>() }
    var serverFollowing by remember { mutableStateOf<Set<String>>(emptySet()) }
    var localFollowing by remember { mutableStateOf<Map<String, Boolean>>(emptyMap()) }
    var busyUsers by remember { mutableStateOf<Set<String>>(emptySet()) }

    fun seededList(): List<PeopleUser>? =
        if (fixture) {
            null
        } else {
            peopleSeededList(
                tabKey = tabKey,
                searching = searching,
                seeds = readPeopleCacheSeeds(dataCache, myUsername),
            )
        }

    fun seededState(): PeopleListState? =
        seededList()?.let { PeopleListState(items = it, loading = false, error = false) }

    fun seededStateFor(key: String): PeopleListState? =
        if (fixture) {
            null
        } else {
            peopleSeededList(
                tabKey = key,
                searching = false,
                seeds = readPeopleCacheSeeds(dataCache, myUsername),
            )?.let { PeopleListState(items = it, loading = false, error = false) }
        }

    val listPaddingBottom = sPx(59).dp +
        maxOf(WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding(), sPx(8).dp) +
        sPx(15).dp

    LaunchedEffect(fixture) {
        if (fixture) {
            myUsername = "enalskiy"
        } else {
            myUsername = loadPeopleMe(profileApi, dataCache)?.username?.takeIf { it.isNotEmpty() }
        }
        meResolved = true
    }

    LaunchedEffect(viewKey, reloadToken, myUsername, meResolved, fixture) {
        if (fixture) {
            val list = when {
                searching -> PeopleFixture.search(searchQuery)
                tabKey == "recommended" -> PeopleFixture.recommended()
                else -> emptyList()
            }
            cache[viewKey] = PeopleListState(items = list, loading = false, error = false)
            return@LaunchedEffect
        }
        val cached = cache[viewKey] ?: seededState()
        val needsUsername = searching.not() && tabKey != "recommended"
        if (needsUsername && !meResolved) {
            cache[viewKey] = PeopleListState(items = cached?.items.orEmpty(), loading = true)
            return@LaunchedEffect
        }
        if (needsUsername && myUsername.isNullOrEmpty()) {
            // RN disables the owned-profile queries while no username is known.
            cache[viewKey] = PeopleListState(items = emptyList(), loading = false, error = false)
            return@LaunchedEffect
        }
        val force = reloadToken != lastAppliedReload
        lastAppliedReload = reloadToken
        val showLoading = cached == null || cached.items.isEmpty()
        cache[viewKey] = PeopleListState(items = cached?.items.orEmpty(), loading = showLoading)
        val username = myUsername.orEmpty()
        val result: List<PeopleUser>? = when {
            searching -> api.search(searchQuery, 40)
            tabKey == "recommended" -> loadPeopleList(
                dataCache,
                FloraPreloadKeys.PEOPLE_RECOMMENDED,
                force,
            ) { api.recommended(40) }
            tabKey == "followers" -> loadPeopleList(
                dataCache,
                FloraPreloadKeys.peopleFollowers(username),
                force,
            ) { api.followers(username, 50) }
            tabKey == "following" -> {
                val list = loadPeopleList(
                    dataCache,
                    FloraPreloadKeys.peopleFollowing(username),
                    force,
                ) { api.following(username, 50) }
                if (list != null) serverFollowing = serverFollowing + list.map { it.username }
                list
            }

            else -> {
                val followers = loadPeopleList(
                    dataCache,
                    FloraPreloadKeys.peopleFollowers(username),
                    force,
                ) { api.followers(username, 50) }
                val following = loadPeopleList(
                    dataCache,
                    FloraPreloadKeys.peopleFollowing(username),
                    force,
                ) { api.following(username, 50) }
                if (followers != null && following != null) {
                    serverFollowing = serverFollowing + following.map { it.username }
                    peopleFriends(followers, following)
                } else {
                    null
                }
            }
        }
        if (result == null) {
            cache[viewKey] = PeopleListState(items = cached?.items.orEmpty(), loading = false, error = true)
        } else {
            if (searching || tabKey == "recommended") {
                serverFollowing = serverFollowing + result.filter { it.isFollowing }.map { it.username }
            }
            cache[viewKey] = PeopleListState(items = result, loading = false, error = false)
        }
    }

    fun isFollowing(user: PeopleUser): Boolean =
        localFollowing[user.username] ?: (user.isFollowing || user.username in serverFollowing)

    fun toggleFollow(user: PeopleUser) {
        if (user.username in busyUsers) return
        val nextFollowing = !isFollowing(user)
        val previous = localFollowing
        busyUsers = busyUsers + user.username
        localFollowing = previous + (user.username to nextFollowing)
        scope.launch {
            val ok = if (fixture) {
                true
            } else if (nextFollowing) {
                api.follow(user.username)
            } else {
                api.unfollow(user.username)
            }
            if (ok) {
                if (!fixture) {
                    invalidatePeopleCache(dataCache, user.username)
                    patchCachedMeFollowingCount(dataCache, if (nextFollowing) 1 else -1)
                    reloadToken += 1
                }
            } else {
                localFollowing = previous
                Toast.makeText(
                    context,
                    strings.get("mobile.people.follow_error"),
                    Toast.LENGTH_SHORT,
                ).show()
            }
            busyUsers = busyUsers - user.username
        }
    }

    val lazyListState = rememberLazyListState()
    val scrollOwner = remember { Any() }
    FloraListScrollActivity(lazyListState, scrollOwner)

    val listState = cache[viewKey] ?: seededState() ?: PeopleListState()
    val users = listState.items
    val tabLabels = listOf(
        strings.get("mobile.people.tab.recommendations"),
        strings.get("mobile.people.tab.friends"),
        strings.get("mobile.people.tab.followers"),
        strings.get("mobile.people.tab.following"),
    )

    FloraSurfaceScaffold(
        surface = FloraSurface.PEOPLE,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                FloraSearchSwap(
                    searchActive = searchActive,
                    modifier = Modifier.fillMaxWidth(),
                    idle = {
                        RnTabScreenHeader(
                            title = strings.get("mobile.people.title"),
                            onMenu = menu?.let { state -> { state.open() } },
                            trailing = {
                                PeopleHeaderButton(
                                    icon = "search-outline",
                                    iconSize = 22,
                                    label = strings.get("mobile.common.search"),
                                    shiftXDp = -1f / 3f,
                                    shiftYDp = 0f,
                                    onClick = { searchActive = true },
                                )
                            },
                            tabs = {
                                RnChipTabs(
                                    labels = tabLabels,
                                    selectedIndex = activeTab,
                                    onSelect = { index ->
                                        if (index != activeTab) {
                                            search = ""
                                            searchActive = false
                                            pager.selectIndex(index)
                                        }
                                    },
                                    pager = pager,
                                )
                            },
                        )
                    },
                    search = {
                        PeopleSearchHeader(
                            value = search,
                            placeholder = strings.get("mobile.people.search_placeholder"),
                            onValueChange = { search = it },
                            onClose = {
                                search = ""
                                searchActive = false
                            },
                        )
                    },
                )

                if (searching) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) {
                        when {
                            users.isEmpty() -> PeopleEmptyState(
                                loading = listState.loading,
                                failed = listState.error && !listState.loading,
                                message = strings.get("mobile.common.empty_search"),
                            )

                            else -> LazyColumn(
                                state = lazyListState,
                                modifier = Modifier.fillMaxSize(),
                                contentPadding = PaddingValues(bottom = listPaddingBottom),
                            ) {
                                items(users, key = { it.username }) { user ->
                                    PeopleRow(
                                        user = user,
                                        following = isFollowing(user),
                                        actionBusy = user.username in busyUsers,
                                        onToggleFollow = { toggleFollow(user) },
                                        onOpen = {
                                            runtime.navigator.navigate(
                                                FloraRoute(
                                                    FloraSurface.PROFILE_USERNAME,
                                                    mapOf(FloraDeepLinks.PARAM_USERNAME to user.username),
                                                ),
                                            )
                                        },
                                    )
                                }
                            }
                        }
                    }
                } else {
                    FloraTabPager(
                        state = pager,
                        enabled = !searching && !searchActive,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) { index ->
                        val pageKey = PeopleTabKeys.getOrNull(index) ?: PeopleTabKeys.first()
                        val pageState = cache[pageKey] ?: seededStateFor(pageKey) ?: PeopleListState()
                        val pageEmptyText = when (index) {
                            1 -> strings.get("mobile.people.empty_friends")
                            2 -> strings.get("mobile.people.empty_followers")
                            3 -> strings.get("mobile.people.empty_following")
                            else -> strings.get("mobile.people.empty_recommendations")
                        }
                        if (pageState.items.isEmpty()) {
                            PeopleEmptyState(
                                loading = pageState.loading,
                                failed = pageState.error && !pageState.loading,
                                message = pageEmptyText,
                            )
                        } else {
                            val pageListState = rememberLazyListState()
                            val pageScrollOwner = remember { Any() }
                            FloraListScrollActivity(pageListState, pageScrollOwner)
                            LazyColumn(
                                state = pageListState,
                                modifier = Modifier.fillMaxSize(),
                                contentPadding = PaddingValues(bottom = listPaddingBottom),
                            ) {
                                items(pageState.items, key = { it.username }) { user ->
                                    PeopleRow(
                                        user = user,
                                        following = isFollowing(user),
                                        actionBusy = user.username in busyUsers,
                                        onToggleFollow = { toggleFollow(user) },
                                        onOpen = {
                                            runtime.navigator.navigate(
                                                FloraRoute(
                                                    FloraSurface.PROFILE_USERNAME,
                                                    mapOf(FloraDeepLinks.PARAM_USERNAME to user.username),
                                                ),
                                            )
                                        },
                                    )
                                }
                            }
                        }
                    }
                }
            }

            FloraTabBar(
                selected = null,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )
        }
    }
}

@Composable
private fun PeopleHeaderButton(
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
private fun PeopleRow(
    user: PeopleUser,
    following: Boolean,
    actionBusy: Boolean,
    onToggleFollow: () -> Unit,
    onOpen: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val buttonInteraction = remember { MutableInteractionSource() }
    val buttonPressed by buttonInteraction.collectIsPressedAsState()
    val rowBg = if (pressed) palette.overlay(0.04f) else Color.Transparent
    val buttonAlpha = when {
        actionBusy -> 0.45f
        buttonPressed -> 0.72f
        else -> 1f
    }
    val nameStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val secondaryStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 20,
    )

    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(sPx(102).dp),
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .background(rowBg)
                    .clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onOpen,
                    )
                    .semantics {
                        contentDescription = strings.format(
                            "mobile.common.open_profile",
                            "name" to user.displayName,
                        )
                    }
                    .padding(
                        start = sPx(15).dp,
                        end = sPx(5).dp,
                        top = sPx(29).dp,
                        bottom = sPx(28).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                PeopleAvatar(user)
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    Row(verticalAlignment = Alignment.Top) {
                        RnRowText(
                            text = user.displayName,
                            style = nameStyle,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .weight(1f, fill = false)
                                .rnTrimTrailingTrackingPx(),
                        )
                        Spacer(Modifier.width(sPx(10).dp))
                        RnRowText(
                            text = "@${user.username}",
                            style = secondaryStyle,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    RnRowText(
                        text = formatFollowers(user.followerCount, strings),
                        style = secondaryStyle,
                        maxLines = 1,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
            Row(
                modifier = Modifier
                    .fillMaxHeight()
                    .padding(
                        top = sPx(29).dp,
                        bottom = sPx(28).dp,
                        end = sPx(15).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(sPx(34).dp)
                        .graphicsLayer { alpha = buttonAlpha }
                        .clip(CircleShape)
                        .background(palette.overlay(0.08f))
                        .clickable(
                            enabled = !actionBusy,
                            interactionSource = buttonInteraction,
                            indication = null,
                            role = Role.Button,
                            onClick = onToggleFollow,
                        )
                        .semantics {
                            contentDescription = strings.get(
                                if (following) "mobile.common.unfollow" else "mobile.common.follow",
                            )
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = if (following) "person-remove-outline" else "person-add-outline",
                        size = sPx(18).sp,
                        color = palette.greenLight,
                    )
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

@Composable
private fun PeopleAvatar(user: PeopleUser) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val sizeDp = sPx(45)
    val borderPx = with(density) { 1.dp.toPx() }
    val blockedStrokePx = with(density) {
        maxOf(sPx(2), (sizeDp * 0.055f).roundToInt()).dp.toPx()
    }
    val initials = remember(user.displayName, user.username) {
        profileInitials(user.displayName, user.username)
    }
    var textWidth by remember(initials) { mutableIntStateOf(-1) }
    Box(modifier = Modifier.size(sizeDp.dp)) {
        Box(
            modifier = Modifier
                .size(sizeDp.dp)
                .drawBehind {
                    val outerRadius = size.minDimension / 2f - 0.5f
                    drawCircle(color = DefaultAvatarColor, radius = outerRadius)
                    drawCircle(
                        color = palette.overlay(0.08f),
                        radius = outerRadius - borderPx / 2f,
                        style = Stroke(width = borderPx),
                    )
                },
        ) {
            Text(
                text = initials,
                modifier = Modifier.layout { measurable, constraints ->
                    val placeable = measurable.measure(constraints)
                    val boxWidth = constraints.maxWidth
                    val boxHeight = constraints.maxHeight
                    // RN centers the glyph box on integer pixels: floor((box - width) / 2).
                    val measuredWidth = if (textWidth < 0) placeable.width else textWidth
                    layout(boxWidth, boxHeight) {
                        placeable.place(
                            (boxWidth - measuredWidth) / 2,
                            (boxHeight - placeable.height) / 2,
                        )
                    }
                },
                style = rnTextStyle(
                    fontSize = maxOf(kegl(12), (sizeDp * 0.36f).roundToInt()),
                    weight = FontWeight.Light,
                    color = palette.greenLight,
                    letterSpacing = 0.48,
                ),
                maxLines = 1,
                onTextLayout = { result ->
                    val width = result.getLineRight(0).roundToInt().coerceAtLeast(0)
                    if (width != textWidth) textWidth = width
                },
            )
        }
        if (user.userUuid != null && user.isOnline) {
            OnlineDot(
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .offset(x = sPx(36).dp, y = sPx(36).dp),
                fill = palette.greenLight,
                ring = palette.bg,
            )
        }
        if (user.accountBlocked) {
            Canvas(
                modifier = Modifier
                    .matchParentSize()
                    .clip(CircleShape),
            ) {
                drawLine(
                    color = palette.signalSolid,
                    start = Offset.Zero,
                    end = Offset(size.width, size.height),
                    strokeWidth = blockedStrokePx,
                )
            }
        }
    }
}

/** RN `OnlineStatusDot` for people: 10 dp on the 45 dp avatar, inset −1 dp. */
@Composable
private fun OnlineDot(
    fill: Color,
    ring: Color,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val ringPx = with(density) { (2f * 3.5f / 3f).dp.toPx() }
    Canvas(modifier = modifier.size(sPx(10).dp)) {
        val radius = size.minDimension / 2f
        drawCircle(color = fill, radius = radius)
        drawCircle(
            color = ring,
            radius = radius - ringPx / 2f,
            style = Stroke(width = ringPx),
        )
    }
}

@Composable
private fun PeopleEmptyState(
    loading: Boolean,
    failed: Boolean,
    message: String,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val hint = when {
        loading -> strings.get("mobile.people.loading")
        failed -> strings.get("mobile.people.load_error")
        else -> message
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .then(if (loading) Modifier.padding(vertical = sPx(45).dp) else Modifier)
            .padding(horizontal = sPx(30).dp)
            .padding(top = if (loading) 0.dp else sPx(45).dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        if (loading) {
            CircularProgressIndicator(
                color = palette.greenLight,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        }
        Text(
            text = hint,
            modifier = Modifier
                .fillMaxWidth()
                .then(if (loading) Modifier.padding(top = sPx(45).dp) else Modifier),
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

/**
 * RN `Text` line box for 15/20 rows: exactly `lineCount * 20 dp` tall and
 * glyphs 2 px above Compose's leading split (same correction as notifications).
 */
@Composable
private fun RnRowText(
    text: String,
    style: TextStyle,
    maxLines: Int,
    modifier: Modifier = Modifier,
    overflow: TextOverflow = TextOverflow.Clip,
) {
    var lineCount by remember(text) { mutableIntStateOf(maxLines) }
    val density = LocalDensity.current
    val lineHeightPx = with(density) { sPx(20).sp.toPx() }
    val shiftPx = with(density) { (-2f / 3f).dp.toPx() }
    Text(
        text = text,
        modifier = modifier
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

@Composable
private fun PeopleSearchHeader(
    value: String,
    placeholder: String,
    onValueChange: (String) -> Unit,
    onClose: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val focusRequester = remember { FocusRequester() }
    val interaction = remember { MutableInteractionSource() }
    LaunchedEffect(Unit) {
        runCatching { focusRequester.requestFocus() }
    }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.bg),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(45).dp)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(45).dp)
                        .border(1.dp, palette.accentDark, RoundedCornerShape(sPx(12).dp))
                        .padding(horizontal = sPx(14).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                ) {
                    Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
                    Box(
                        modifier = Modifier.weight(1f),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (value.isEmpty()) {
                            Text(
                                text = placeholder,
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
                            modifier = Modifier
                                .fillMaxWidth()
                                .focusRequester(focusRequester),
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
            }
            Spacer(Modifier.height(sPx(5).dp))
            // RN swaps the chip strip for search suggestion tags; keep its slot height.
            Spacer(Modifier.height(sPx(35).dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.hairline),
            )
        }
    }
}

private val PeopleCachePrefix: String =
    FloraPreloadKeys.PEOPLE_RECOMMENDED.substringBefore(":") + ":"

/** Cache entries the people screen can seed from; value types match `FloraPreloadRuntime.kt` loaders. */
internal data class PeopleCacheSeeds(
    val recommended: List<PeopleUser>? = null,
    val followers: List<PeopleUser>? = null,
    val following: List<PeopleUser>? = null,
)

internal fun readPeopleCacheSeeds(cache: FloraDataCache?, username: String?): PeopleCacheSeeds {
    if (cache == null) return PeopleCacheSeeds()
    val handle = username?.takeIf { it.isNotBlank() }
    return PeopleCacheSeeds(
        recommended = cache.peek<List<PeopleUser>>(FloraPreloadKeys.PEOPLE_RECOMMENDED),
        followers = handle?.let {
            cache.peek<List<PeopleUser>>(FloraPreloadKeys.peopleFollowers(it))
        },
        following = handle?.let {
            cache.peek<List<PeopleUser>>(FloraPreloadKeys.peopleFollowing(it))
        },
    )
}

internal fun peopleSeededList(
    tabKey: String,
    searching: Boolean,
    seeds: PeopleCacheSeeds,
): List<PeopleUser>? {
    if (searching) return null
    return when (tabKey) {
        "recommended" -> seeds.recommended
        "followers" -> seeds.followers
        "following" -> seeds.following
        "friends" -> if (seeds.followers != null && seeds.following != null) {
            peopleFriends(seeds.followers, seeds.following)
        } else {
            null
        }

        else -> null
    }
}

/** RN friends tab: followers that the viewer also follows. */
internal fun peopleFriends(
    followers: List<PeopleUser>,
    following: List<PeopleUser>,
): List<PeopleUser> {
    val followingNames = following.map { it.username }.toSet()
    return followers.filter { it.username in followingNames }
}

internal fun invalidatePeopleCache(cache: FloraDataCache?, targetUsername: String? = null) {
    if (cache == null) return
    cache.invalidatePrefix(PeopleCachePrefix)
    if (!targetUsername.isNullOrBlank()) {
        cache.invalidate(FloraPreloadKeys.profile(targetUsername))
    }
}

internal fun patchCachedMeFollowingCount(cache: FloraDataCache?, delta: Int) {
    if (cache == null || delta == 0) return
    val me = cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME) ?: return
    val next = (me.followingCount + delta).coerceAtLeast(0)
    if (next != me.followingCount) {
        cache.put(FloraPreloadKeys.AUTH_ME, me.copy(followingCount = next))
    }
}

private suspend fun loadPeopleMe(
    api: ProfileApi,
    cache: FloraDataCache?,
): ProfileMe? {
    if (cache == null) return api.getMe()
    return cache.fetch(
        key = FloraPreloadKeys.AUTH_ME,
        ttlMs = FloraPreloadTtl.DEFAULT_MS,
        loader = { api.getMe() },
    ) ?: cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
}

private suspend fun loadPeopleList(
    cache: FloraDataCache?,
    key: String,
    force: Boolean,
    loader: suspend () -> List<PeopleUser>?,
): List<PeopleUser>? =
    if (cache == null) {
        loader()
    } else {
        cache.fetch(
            key = key,
            ttlMs = FloraPreloadTtl.DEFAULT_MS,
            force = force,
            loader = loader,
        )
    }

private val RuIntegerFormat: NumberFormat = NumberFormat.getIntegerInstance(Locale.forLanguageTag("ru-RU"))

/** RN `formatFollowers`: ru-RU grouping and the hardcoded "N подписчиков" wording. */
internal fun formatFollowers(count: Int, strings: FloraStrings): String {
    val formatted = synchronized(RuIntegerFormat) { RuIntegerFormat.format(count.toLong()) }
    return strings.format("mobile.people.followers", "count" to formatted)
}

/** Registers the people surface on [registry]. */
fun registerPeopleScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.PEOPLE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                PeopleScreen(runtime)
            }
        },
    )
}
