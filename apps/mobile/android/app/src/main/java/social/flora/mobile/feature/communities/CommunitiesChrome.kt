package social.flora.mobile.feature.communities

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedCommunityInitials
import social.flora.ui.Ionicon
import social.flora.ui.FloraTabPagerState
import social.flora.ui.RnChipTabs
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN centers 13/18 text metrics in the 54 px line box; Compose draws glyphs 2 px lower. */
@Composable
internal fun Modifier.rnSmallLineShift(): Modifier {
    val density = LocalDensity.current
    val shiftPx = with(density) { (-2f / 3f).dp.toPx() }
    return graphicsLayer { translationY = shiftPx }
}

/** RN `Text` line box for 15/20 rows: exact `lineCount * 20 dp`, glyphs 2 px above Compose leading. */
@Composable
internal fun CommunityRowText(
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

/**
 * RN Android `Switch` replica: 140x81 px hit box (46.67x27 dp), 32x14 dp
 * track pill at x +11.33 dp / y +6.33 dp and a 20 dp thumb circle centred on
 * y +13.33 dp, travelling between 21.5 dp and 32.83 dp.
 */
@Composable
internal fun RnSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    trackChecked: Color,
    trackUnchecked: Color,
    thumbChecked: Color,
    thumbUnchecked: Color,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier = modifier
            .size(width = 46.67.dp, height = 27.dp)
            .toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                interactionSource = interaction,
                indication = null,
                onValueChange = onCheckedChange,
            ),
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val trackLeft = (if (checked) 11.33f else 3.33f).dp.toPx()
            val trackTop = 6.dp.toPx()
            val trackWidth = 31.82.dp.toPx()
            val trackHeight = 14.dp.toPx()
            drawRoundRect(
                color = if (checked) trackChecked else trackUnchecked,
                topLeft = Offset(trackLeft, trackTop),
                size = Size(trackWidth, trackHeight),
                cornerRadius = CornerRadius(7.dp.toPx()),
            )
            val centerX = (if (checked) 33.16f else 13.5f).dp.toPx()
            val centerY = 13.17.dp.toPx()
            val thumbRadius = 10.dp.toPx()
            // SwitchCompat draws the thumb under a soft elevation shadow and
            // multiplies it by the visually darker material thumb drawable (250/255).
            val shadowCenter = Offset(centerX + 0.33.dp.toPx(), centerY + 0.67.dp.toPx())
            val shadowRadius = thumbRadius + 1.4.dp.toPx()
            drawCircle(
                brush = Brush.radialGradient(
                    colorStops = arrayOf(
                        0f to Color.Black.copy(alpha = 0f),
                        0.84f to Color.Black.copy(alpha = 0.17f),
                        1f to Color.Black.copy(alpha = 0f),
                    ),
                    center = shadowCenter,
                    radius = shadowRadius,
                ),
                radius = shadowRadius,
                center = shadowCenter,
            )
            val thumbBase = if (checked) thumbChecked else thumbUnchecked
            drawCircle(
                color = Color(
                    red = thumbBase.red * (250f / 255f),
                    green = thumbBase.green * (250f / 255f),
                    blue = thumbBase.blue * (250f / 255f),
                    alpha = thumbBase.alpha,
                ),
                radius = thumbRadius,
                center = Offset(centerX, centerY),
            )
        }
    }
}

/** RN `TabScreenHeader` + `TabScreenSearchHeader` for the communities hub. */
@Composable
internal fun CommunitiesHeader(
    search: String,
    onSearchChange: (String) -> Unit,
    searchActive: Boolean,
    onSearchOpen: () -> Unit,
    onSearchClose: () -> Unit,
    focusToken: Int,
    searchTagIndex: Int,
    onSearchTagSelect: (Int) -> Unit,
    activeTab: CommunityTab,
    onSelectTab: (CommunityTab) -> Unit,
    onMenu: (() -> Unit)?,
    onCreate: () -> Unit,
    strings: FloraStrings,
    pager: FloraTabPagerState? = null,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val focusRequester = remember { FocusRequester() }
    val searchInteraction = remember { MutableInteractionSource() }
    val titleShiftPx = with(density) { (-1).dp.toPx() }
    val iconShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    val hasSavedQuery = search.trim().isNotEmpty()
    val searchLabel = strings.get(
        if (hasSavedQuery) "mobile.common.search_saved" else "mobile.common.search",
    )
    val placeholder = strings.get("mobile.communities.search_placeholder")

    LaunchedEffect(focusToken) {
        if (focusToken > 0 && searchActive) {
            runCatching { focusRequester.requestFocus() }
        }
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
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(45).dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = sPx(15).dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    HeaderIconButton(
                        icon = "menu-outline",
                        iconSize = 24,
                        color = palette.gray,
                        label = strings.get("mobile.common.menu"),
                        shiftXDp = -1f / 3f,
                        shiftYDp = -1f / 3f,
                        onClick = { onMenu?.invoke() },
                    )
                    Text(
                        text = strings.get("mobile.communities.title"),
                        modifier = Modifier
                            .padding(start = sPx(15).dp)
                            .weight(1f)
                            .graphicsLayer { translationY = titleShiftPx },
                        style = rnTextStyle(
                            fontSize = 22,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.88,
                            lineHeight = 28,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        modifier = Modifier.padding(start = sPx(5).dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(sPx(4).dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(sPx(45).dp)
                                .clickable(
                                    interactionSource = searchInteraction,
                                    indication = null,
                                    role = Role.Button,
                                    onClick = onSearchOpen,
                                )
                                .semantics { contentDescription = searchLabel },
                            contentAlignment = Alignment.Center,
                        ) {
                            if (hasSavedQuery) {
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.BottomStart)
                                        .padding(start = sPx(2).dp, bottom = sPx(10).dp),
                                ) {
                                    Ionicon(
                                        name = "checkmark",
                                        size = sPx(13).sp,
                                        color = palette.greenLight,
                                    )
                                }
                            }
                            Ionicon(
                                name = "search-outline",
                                size = sPx(22).sp,
                                color = palette.gray,
                                modifier = Modifier.graphicsLayer {
                                    translationX = iconShiftPx
                                    translationY = 0f
                                },
                            )
                        }
                        HeaderIconButton(
                            icon = "add",
                            iconSize = 24,
                            color = palette.greenLight,
                            label = strings.get("mobile.communities.create"),
                            shiftXDp = -1f / 3f,
                            shiftYDp = -1f / 3f,
                            onClick = onCreate,
                        )
                    }
                }

                if (searchActive) {
                    Row(
                        modifier = Modifier
                            .matchParentSize()
                            .background(palette.bg)
                            .padding(horizontal = sPx(15).dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = sPx(45).dp)
                                .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
                                // RN border-box: border + 14 dp horizontal, 1 dp vertical inset.
                                .padding(horizontal = sPx(14).dp + 1.dp, vertical = 1.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                        ) {
                            Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
                            Box(
                                // Android EditText theme padding on the RN search input.
                                modifier = Modifier.weight(1f).padding(start = 4.dp),
                                contentAlignment = Alignment.CenterStart,
                            ) {
                                if (search.isEmpty()) {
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
                                    value = search,
                                    onValueChange = onSearchChange,
                                    singleLine = true,
                                    interactionSource = remember { MutableInteractionSource() },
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
                                        onClick = onSearchClose,
                                    )
                                    .semantics {
                                        contentDescription = strings.get("mobile.common.search_clear")
                                    },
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
                }
            }
            Spacer(Modifier.height(sPx(5).dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(35).dp),
            ) {
                val tabLabels = listOf(
                    strings.get(communityTabLabelKey(CommunityTab.RECOMMENDED)),
                    strings.get(communityTabLabelKey(CommunityTab.SUBSCRIPTIONS)),
                )
                RnChipTabs(
                    labels = tabLabels,
                    selectedIndex = communityTabIndex(activeTab),
                    onSelect = { index ->
                        onSelectTab(if (index == 0) CommunityTab.RECOMMENDED else CommunityTab.SUBSCRIPTIONS)
                    },
                    modifier = Modifier.fillMaxSize(),
                    pager = pager,
                )
                if (searchActive) {
                    val tagLabels = CommunitySearchTags.map { strings.get(it.second) }
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .background(palette.bg),
                    ) {
                        RnChipTabs(
                            labels = tagLabels,
                            selectedIndex = searchTagIndex.coerceIn(tagLabels.indices),
                            onSelect = onSearchTagSelect,
                            modifier = Modifier.fillMaxSize(),
                        )
                    }
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.hairline),
        )
    }
}

@Composable
private fun HeaderIconButton(
    icon: String,
    iconSize: Int,
    color: Color,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
) {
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
            color = color,
            modifier = Modifier.graphicsLayer {
                translationX = shiftX
                translationY = shiftY
            },
        )
    }
}

/** One community row of the hub lists (RN `CommunityRow`). */
@Composable
internal fun CommunityRow(
    community: CommunityItem,
    showLeave: Boolean,
    showJoin: Boolean,
    actionBusy: Boolean,
    strings: FloraStrings,
    onOpen: () -> Unit,
    onJoin: () -> Unit,
    onLeave: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val nameStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val membersStyle = rnTextStyle(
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
                    .background(if (pressed) palette.overlay(0.04f) else Color.Transparent)
                    .clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onOpen,
                    )
                    .semantics {
                        contentDescription = strings.format(
                            "mobile.common.open_community",
                            "name" to community.name,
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
                FeedAvatar(
                    initials = remember(community.name) { feedCommunityInitials(community.name) },
                    avatarSizeDp = sPx(45),
                )
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    CommunityRowText(
                        text = community.name,
                        style = nameStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .fillMaxWidth()
                            .rnTrimTrailingTrackingPx(),
                    )
                    CommunityRowText(
                        text = formatCommunityMembers(community.memberCount, strings),
                        style = membersStyle,
                        maxLines = 1,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
            Row(
                modifier = Modifier
                    .widthIn(min = sPx(49).dp)
                    .fillMaxHeight()
                    .padding(
                        top = sPx(29).dp,
                        bottom = sPx(28).dp,
                        end = sPx(15).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                if (showLeave) {
                    CommunityRowActionButton(
                        icon = "person-remove-outline",
                        label = strings.get("mobile.common.unfollow"),
                        actionBusy = actionBusy,
                        onClick = onLeave,
                    )
                }
                if (showJoin) {
                    CommunityRowActionButton(
                        icon = "person-add-outline",
                        label = strings.get("mobile.common.follow"),
                        actionBusy = actionBusy,
                        onClick = onJoin,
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
private fun CommunityRowActionButton(
    icon: String,
    label: String,
    actionBusy: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val alpha = when {
        actionBusy -> 0.45f
        pressed -> 0.72f
        else -> 1f
    }
    Box(
        modifier = Modifier
            .size(sPx(34).dp)
            .graphicsLayer { this.alpha = alpha }
            .clip(CircleShape)
            .background(palette.overlay(0.08f))
            .clickable(
                enabled = !actionBusy,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(name = icon, size = sPx(18).sp, color = palette.greenLight)
    }
}

/** RN `CommunityPane` `ListEmptyComponent` (loading / error / empty hint). */
@Composable
internal fun CommunityPaneEmpty(
    tab: CommunityTab,
    loading: Boolean,
    error: Boolean,
    searching: Boolean,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val hintShiftPx = with(density) { (1f / 3f).dp.toPx() }
    val hintStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 22,
        textAlign = TextAlign.Center,
    )
    when {
        loading -> Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = sPx(45).dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            CircularProgressIndicator(
                color = palette.greenLight,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
            Text(
                text = strings.get("mobile.shell.loading_communities"),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(45).dp, start = sPx(30).dp, end = sPx(30).dp)
                    .graphicsLayer { translationY = hintShiftPx },
                style = hintStyle,
                textAlign = TextAlign.Center,
            )
        }

        error -> Text(
            text = strings.get("mobile.shell.load_failed_list"),
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(45).dp, start = sPx(30).dp, end = sPx(30).dp)
                .graphicsLayer { translationY = hintShiftPx },
            style = hintStyle,
            textAlign = TextAlign.Center,
        )

        else -> Text(
            text = strings.get(communityEmptyMessageKey(tab, searching)),
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(45).dp, start = sPx(30).dp, end = sPx(30).dp)
                .graphicsLayer { translationY = hintShiftPx },
            style = hintStyle,
            textAlign = TextAlign.Center,
        )
    }
}

/** RN `CreateCommunitySheet` modal content. */
@Composable
internal fun CreateCommunitySheet(
    visible: Boolean,
    strings: FloraStrings,
    onClose: () -> Unit,
    onCreated: (CommunityItem) -> Unit,
    create: suspend (name: String, slug: String?, isPrivate: Boolean) -> CommunityCreateResult,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val scope = rememberCoroutineScope()
    val nameInteraction = remember { MutableInteractionSource() }
    val slugInteraction = remember { MutableInteractionSource() }
    var name by remember { mutableStateOf("") }
    var slug by remember { mutableStateOf("") }
    var slugTouched by remember { mutableStateOf(false) }
    var isPublic by remember { mutableStateOf(false) }
    var submitting by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(visible) {
        name = ""
        slug = ""
        slugTouched = false
        isPublic = false
        submitting = false
        error = null
    }
    BackHandler(enabled = !submitting) { onClose() }

    fun submit() {
        if (submitting) return
        when (val validation = validateCreateCommunityInput(name, slug, slugTouched)) {
            is CreateCommunityValidation.Invalid -> {
                error = strings.get(validation.errorKey)
            }

            is CreateCommunityValidation.Valid -> {
                submitting = true
                error = null
                scope.launch {
                    val result = create(
                        validation.name,
                        if (slugTouched) validation.slug else null,
                        !isPublic,
                    )
                    when (result) {
                        is CommunityCreateResult.Created -> {
                            submitting = false
                            onCreated(result.community)
                            onClose()
                        }

                        CommunityCreateResult.BadResponse -> {
                            submitting = false
                            error = strings.get("mobile.communities.create_sheet.bad_response")
                        }

                        CommunityCreateResult.Failed -> {
                            submitting = false
                            error = strings.get("mobile.communities.create_sheet.error")
                        }
                    }
                }
            }
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = {},
            )
            .padding(
                start = sPx(15).dp,
                end = sPx(15).dp,
                top = statusTop + sPx(15).dp,
                bottom = navBottom + sPx(15).dp,
            ),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = sPx(30).dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Box(
                    modifier = Modifier
                        .width(sPx(72).dp)
                        .heightIn(min = sPx(36).dp)
                        .clickable(
                            enabled = !submitting,
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onClose,
                        )
                        .semantics { contentDescription = strings.get("mobile.common.close") },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Ionicon(
                        name = "close",
                        size = sPx(24).sp,
                        color = palette.gray,
                    )
                }
                Text(
                    text = strings.get("mobile.communities.create_sheet.title"),
                    style = rnTextStyle(
                        fontSize = 16,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.48,
                    ),
                    maxLines = 1,
                )
                Box(
                    modifier = Modifier
                        .width(sPx(72).dp)
                        .heightIn(min = sPx(36).dp)
                        .clickable(
                            enabled = !submitting,
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = { submit() },
                        )
                        .semantics {
                            contentDescription = strings.get("mobile.communities.create_sheet.submit")
                        },
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    if (submitting) {
                        CircularProgressIndicator(
                            color = palette.greenLight,
                            strokeWidth = 2.dp,
                            modifier = Modifier.size(sPx(18).dp),
                        )
                    } else {
                        Text(
                            text = strings.get("mobile.communities.create_sheet.submit"),
                            style = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.greenLight,
                                letterSpacing = 0.45,
                            ),
                            maxLines = 1,
                        )
                    }
                }
            }
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                    Text(
                        text = strings.get("mobile.communities.create_sheet.name_label"),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.39,
                        ),
                        maxLines = 1,
                    )
                    CreateSheetFieldBox {
                        BasicTextField(
                            value = name,
                            onValueChange = { value ->
                                name = value
                                error = null
                                if (!slugTouched) slug = normalizeCommunitySlug(value)
                            },
                            singleLine = true,
                            enabled = !submitting,
                            interactionSource = nameInteraction,
                            textStyle = createSheetInputStyle(palette.whiteTemplate),
                            cursorBrush = SolidColor(palette.greenLight),
                            modifier = Modifier.fillMaxWidth(),
                            decorationBox = { inner ->
                                CreateSheetFieldDecoration(
                                    placeholder = strings.get("mobile.communities.create_sheet.name_placeholder"),
                                    value = name,
                                    inner = inner,
                                )
                            },
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                    Text(
                        text = strings.get("mobile.communities.create_sheet.slug_label"),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.39,
                        ),
                        maxLines = 1,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
                    ) {
                        Text(
                            text = strings.get("mobile.communities.create_sheet.slug_prefix"),
                            style = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.gray,
                                letterSpacing = 0.45,
                            ),
                            maxLines = 1,
                        )
                        CreateSheetFieldBox(modifier = Modifier.weight(1f)) {
                            BasicTextField(
                                value = slug,
                                onValueChange = { value ->
                                    slugTouched = true
                                    slug = normalizeCommunitySlug(value)
                                    error = null
                                },
                                singleLine = true,
                                enabled = !submitting,
                                interactionSource = slugInteraction,
                                textStyle = createSheetInputStyle(palette.whiteTemplate),
                                cursorBrush = SolidColor(palette.greenLight),
                                modifier = Modifier.fillMaxWidth(),
                                decorationBox = { inner ->
                                    CreateSheetFieldDecoration(
                                        placeholder = strings.get("mobile.communities.create_sheet.slug_placeholder"),
                                        value = slug,
                                        inner = inner,
                                    )
                                },
                            )
                        }
                    }
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = sPx(5).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                    ) {
                        Text(
                            text = strings.get("mobile.communities.create_sheet.public"),
                            style = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.whiteTemplate,
                                letterSpacing = 0.45,
                            ),
                            maxLines = 1,
                        )
                        Text(
                            text = strings.get("mobile.communities.create_sheet.public_hint"),
                            modifier = Modifier.rnSmallLineShift(),
                            style = rnTextStyle(
                                fontSize = 13,
                                weight = FontWeight.Light,
                                color = palette.gray,
                                letterSpacing = 0.39,
                                lineHeight = 18,
                            ).copy(lineBreak = LineBreak.Paragraph),
                        )
                    }
                    RnSwitch(
                        checked = isPublic,
                        onCheckedChange = { value ->
                            if (!submitting) isPublic = value
                        },
                        enabled = !submitting,
                        trackChecked = palette.overlay(0.45f),
                        trackUnchecked = palette.greenDark,
                        thumbChecked = palette.greenLight,
                        thumbUnchecked = palette.gray,
                    )
                }
                error?.let { message ->
                    Text(
                        text = message,
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.error,
                            letterSpacing = 0.42,
                            lineHeight = 20,
                        ),
                    )
                }
            }
        }
    }
}

@Composable
private fun createSheetInputStyle(color: Color): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = color,
    letterSpacing = 0.45,
)

@Composable
private fun CreateSheetFieldBox(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp)
            .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
            .padding(horizontal = sPx(14).dp + 1.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        content()
    }
}

@Composable
private fun CreateSheetFieldDecoration(
    placeholder: String,
    value: String,
    inner: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Box(contentAlignment = Alignment.CenterStart) {
        if (value.isEmpty()) {
            Text(
                text = placeholder,
                style = createSheetInputStyle(palette.gray),
                maxLines = 1,
            )
        }
        inner()
    }
}
