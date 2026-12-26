package social.flora.mobile.feature.music

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

internal const val MUSIC_TRACK_ICON_DARK_ALPHA: Float = 0.82f
internal val MUSIC_TRACK_ICON_DARK: Color = Color(0x0C0C0C)

@Composable
internal fun Modifier.musicPressable(
    enabled: Boolean = true,
    disabledAlpha: Float = 0.5f,
    role: Role = Role.Button,
    onClick: () -> Unit,
): Modifier {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val alpha = when {
        !enabled -> disabledAlpha
        pressed -> 0.72f
        else -> 1f
    }
    return this
        .graphicsLayer { this.alpha = alpha }
        .clickable(
            interactionSource = interaction,
            indication = null,
            enabled = enabled,
            role = role,
            onClick = onClick,
        )
}

/** RN `HeaderIconButton` (45 dp slot, Ionicons 22/24 sp). */
@Composable
internal fun MusicHeaderIconButton(
    icon: String,
    iconSize: Int,
    color: Color,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val density = androidx.compose.ui.platform.LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .clickable(
                interactionSource = interaction,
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

/** RN `SectionHeader` of `music_sections.tsx` (18 sp Light, tracking 0.54). */
@Composable
internal fun MusicSectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    letterSpacing: Double = 0.54,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = title,
            style = rnTextStyle(
                fontSize = 18,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
                letterSpacing = letterSpacing,
            ),
        )
    }
}

/**
 * RN `styles.emptyHint` of `music_sections.tsx` («Треков пока нет.»).
 * Compose collapses an explicit 22 dp line box to font metrics (61 px); the
 * layout below keeps the RN `lineCount * 22 dp` box and the +1 px glyph nudge.
 */
@Composable
internal fun MusicEmptyHint(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    val lineHeightPx = with(density) { sPx(22).sp.toPx() }
    val hintShiftPx = with(density) { (1f / 3f).dp.toPx() }
    var lineCount by remember(text) { mutableIntStateOf(1) }
    Text(
        text = text,
        modifier = modifier
            .fillMaxWidth()
            .padding(start = sPx(30).dp, end = sPx(30).dp)
            .padding(top = sPx(45).dp)
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = (lineCount * lineHeightPx).roundToInt()
                layout(placeable.width, exactHeight) { placeable.place(0, 0) }
            }
            .graphicsLayer { translationY = hintShiftPx },
        style = rnTextStyle(
            fontSize = 15,
            weight = FontWeight.Light,
            color = palette.gray,
            letterSpacing = 0.45,
            lineHeight = 22,
            textAlign = TextAlign.Center,
            lineHeightStyle = LineHeightStyle(
                alignment = LineHeightStyle.Alignment.Center,
                trim = LineHeightStyle.Trim.None,
            ),
        ),
        textAlign = TextAlign.Center,
        onTextLayout = { result -> lineCount = result.lineCount },
    )
}

/** RN `styles.emptyHint` of genre/subgenre/artist/playlist screens (14 sp regular). */
@Composable
internal fun MusicLoadErrorHint(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    Text(
        text = text,
        modifier = modifier
            .fillMaxWidth()
            .padding(top = sPx(45).dp),
        style = rnTextStyle(
            fontSize = 14,
            weight = FontWeight.Normal,
            color = palette.gray,
            textAlign = TextAlign.Center,
        ),
        textAlign = TextAlign.Center,
    )
}

/** Centered spinner of loading states (ActivityIndicator greenLight). */
@Composable
internal fun MusicLoadingCenter(modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    Box(modifier = modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(
            color = palette.greenLight,
            strokeWidth = 2.dp,
            modifier = Modifier.size(sPx(20).dp),
        )
    }
}

/** RN `MusicTrackRow` (64 dp row, 42 dp cover, duration and optional delete). */
@Composable
internal fun MusicTrackRow(
    track: MusicTrack,
    playing: Boolean,
    strings: FloraStrings,
    onPress: () -> Unit,
    modifier: Modifier = Modifier,
    onDelete: (() -> Unit)? = null,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = sPx(64).dp)
            .drawBehind {
                val stroke = 1.dp.toPx()
                drawLine(
                    color = palette.overlay(0.08f),
                    start = Offset(0f, size.height - stroke / 2f),
                    end = Offset(size.width, size.height - stroke / 2f),
                    strokeWidth = stroke,
                )
            }
            .musicPressable(onClick = onPress)
            .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(42).dp)
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(track.coverColor),
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = if (playing) "pause" else "musical-note",
                    size = sPx(18).sp,
                    color = if (playing) {
                        palette.greenDark
                    } else {
                        MUSIC_TRACK_ICON_DARK.copy(alpha = MUSIC_TRACK_ICON_DARK_ALPHA)
                    },
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.title,
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.45,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(sPx(3).dp))
                Text(
                    text = track.artist,
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.36,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = formatMusicDuration(track.durationMs),
                modifier = Modifier.width(sPx(38).dp),
                style = rnTextStyle(
                    fontSize = 12,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    textAlign = TextAlign.End,
                ),
                textAlign = TextAlign.End,
                maxLines = 1,
            )
            if (onDelete != null) {
                Box(
                    modifier = Modifier
                        .size(sPx(28).dp)
                        .musicPressable(onClick = onDelete)
                        .semantics { contentDescription = strings.get("mobile.music.track_delete_title") },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = "trash-outline",
                        size = sPx(17).sp,
                        color = palette.gray,
                    )
                }
            }
        }
    }
}

/**
 * RN `MusicTracksList`: renders «Треков пока нет.» when empty or a section
 * header plus the bordered surface list of [MusicTrackRow]s.
 */
@Composable
internal fun MusicTracksList(
    title: String,
    tracks: List<MusicTrack>,
    strings: FloraStrings,
    playingId: String?,
    playing: Boolean,
    onPlayIndex: (Int) -> Unit,
    modifier: Modifier = Modifier,
    onDelete: ((MusicTrack) -> Unit)? = null,
) {
    if (tracks.isEmpty()) {
        MusicEmptyHint(strings.get("mobile.music.tracks_empty"), modifier)
        return
    }
    val palette = LocalFloraPalette.current
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        MusicSectionHeader(title = title)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surface),
        ) {
            Column(modifier = Modifier.fillMaxWidth()) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(1.dp)
                        .background(palette.overlay(0.08f)),
                )
                tracks.forEachIndexed { index, track ->
                    MusicTrackRow(
                        track = track,
                        playing = playing && playingId == track.id,
                        strings = strings,
                        onPress = { onPlayIndex(index) },
                        onDelete = onDelete?.let { delete -> { delete(track) } },
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(1.dp)
                        .background(palette.overlay(0.08f)),
                )
            }
        }
    }
}

/**
 * RN `MusicFlowCard` including the wave loader, `Поток пока пуст.` and
 * `Не удалось запустить поток.` states.
 */
@Composable
internal fun MusicFlowCard(
    genreId: String?,
    subgenreId: String?,
    title: String,
    subtitle: String,
    strings: FloraStrings,
    loadWave: suspend (excludeTrackUuids: List<String>) -> List<MusicTrack>?,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    val state = MusicPlayback.state
    val scopedSourceId = remember(genreId, subgenreId) {
        musicFlowScopedSource(genreId, subgenreId)
    }
    val active = state.sourceId == scopedSourceId && state.current != null
    var starting by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val playedIds = remember { linkedSetOf<String>() }

    fun startFlow() {
        if (active) {
            MusicPlayback.togglePlay()
            return
        }
        if (starting) return
        starting = true
        error = null
        scope.launch {
            playedIds.clear()
            val tracks = runCatching { loadWave(emptyList()) }.getOrNull()
            if (tracks == null) {
                error = strings.get("mobile.music.flow.start_error")
                starting = false
                return@launch
            }
            if (tracks.isEmpty()) {
                error = strings.get("mobile.music.flow.empty")
                starting = false
                return@launch
            }
            tracks.forEach { playedIds.add(it.id) }
            MusicPlayback.playQueue(
                tracks = musicTracksToPlayerTracks(tracks),
                startIndex = 0,
                sourceId = scopedSourceId,
                loadMore = {
                    val wave = runCatching { loadWave(playedIds.toList()) }.getOrNull()
                    if (wave.isNullOrEmpty()) {
                        playedIds.clear()
                        val retry = runCatching { loadWave(emptyList()) }.getOrNull().orEmpty()
                        retry.forEach { playedIds.add(it.id) }
                        musicTracksToPlayerTracks(retry)
                    } else {
                        wave.forEach { playedIds.add(it.id) }
                        musicTracksToPlayerTracks(wave)
                    }
                },
            )
            starting = false
        }
    }

    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp)
            .clip(RoundedCornerShape(sPx(18).dp))
            .background(palette.overlay(0.1f))
            .border(1.dp, palette.overlay(0.26f), RoundedCornerShape(sPx(18).dp))
            .padding(sPx(16).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(
            modifier = Modifier
                .size(sPx(54).dp)
                .clip(RoundedCornerShape(sPx(18).dp))
                .background(palette.greenLight),
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "sparkles",
                size = sPx(26).sp,
                color = palette.greenDark,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = rnTextStyle(
                    fontSize = 19,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.57,
                ),
            )
            Spacer(Modifier.height(sPx(3).dp))
            Text(
                text = if (active && state.current != null) state.current!!.title else subtitle,
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.39,
                ),
            )
            error?.let { message ->
                Spacer(Modifier.height(sPx(3).dp))
                Text(
                    text = message,
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Normal,
                        color = palette.error,
                    ),
                )
            }
        }
        Box(
            modifier = Modifier
                .size(sPx(44).dp)
                .clip(CircleShape)
                .background(palette.greenLight)
                .musicPressable { startFlow() },
            contentAlignment = Alignment.Center,
        ) {
            if (starting) {
                CircularProgressIndicator(
                    color = palette.greenDark,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(sPx(20).dp),
                )
            } else {
                Ionicon(
                    name = if (active && state.playing) "pause" else "play",
                    size = sPx(20).sp,
                    color = palette.greenDark,
                )
            }
        }
    }
}

/** RN `MusicGenresCarousel`: static genre cards opening the genre page. */
@Composable
internal fun MusicGenresCarousel(
    strings: FloraStrings,
    onOpenGenre: (MusicGenreOption) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scroll = rememberScrollState()
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        MusicSectionHeader(title = strings.get("mobile.music.genres"))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scroll)
                .padding(horizontal = sPx(15).dp),
            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            MusicCatalog.genres.forEach { genre ->
                Column(
                    modifier = Modifier
                        .width(sPx(132).dp)
                        .heightIn(min = sPx(91).dp)
                        .clip(RoundedCornerShape(sPx(18).dp))
                        .background(palette.surface)
                        .border(1.dp, palette.overlay(0.08f), RoundedCornerShape(sPx(18).dp))
                        .musicPressable { onOpenGenre(genre) }
                        .padding(sPx(16).dp),
                    verticalArrangement = Arrangement.SpaceBetween,
                ) {
                    Ionicon(
                        name = "radio-outline",
                        size = sPx(20).sp,
                        color = palette.greenLight,
                    )
                    Text(
                        text = genre.title,
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** RN `MusicPlaylistsCarousel` with the «Создать» card and inline form. */
@Composable
internal fun MusicPlaylistsCarousel(
    playlists: List<MusicPlaylist>,
    strings: FloraStrings,
    onCreate: suspend (String) -> Boolean,
    onOpenPlaylist: (MusicPlaylist) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    val scroll = rememberScrollState()
    var creating by remember { mutableStateOf(false) }
    var title by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf(false) }

    fun submit() {
        val value = title.trim()
        if (value.isEmpty() || busy) return
        busy = true
        error = false
        scope.launch {
            val ok = runCatching { onCreate(value) }.getOrDefault(false)
            if (ok) {
                title = ""
                creating = false
            } else {
                error = true
            }
            busy = false
        }
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        MusicSectionHeader(title = strings.get("mobile.music.playlists"))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scroll)
                .padding(horizontal = sPx(15).dp),
            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .width(sPx(132).dp)
                    .heightIn(min = sPx(150).dp)
                    .clip(RoundedCornerShape(sPx(18).dp))
                    .background(palette.surface)
                    .border(1.dp, palette.overlay(0.08f), RoundedCornerShape(sPx(18).dp))
                    .musicPressable { creating = !creating }
                    .padding(sPx(16).dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    Ionicon(
                        name = "add",
                        size = sPx(24).sp,
                        color = palette.greenLight,
                    )
                    Text(
                        text = strings.get("mobile.music.create"),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                        ),
                    )
                }
            }
            playlists.forEach { playlist ->
                Column(
                    modifier = Modifier
                        .width(sPx(132).dp)
                        .heightIn(min = sPx(150).dp)
                        .clip(RoundedCornerShape(sPx(18).dp))
                        .background(palette.surface)
                        .border(1.dp, palette.overlay(0.08f), RoundedCornerShape(sPx(18).dp))
                        .musicPressable { onOpenPlaylist(playlist) }
                        .padding(sPx(16).dp),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    Box(modifier = Modifier.padding(bottom = sPx(5).dp)) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(sPx(78).dp)
                                .clip(RoundedCornerShape(sPx(16).dp))
                                .background(playlist.coverColor),
                        )
                    }
                    Text(
                        text = playlist.title,
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                        ),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = musicTrackCountShort(playlist.trackCount, strings),
                        style = rnTextStyle(
                            fontSize = 12,
                            weight = FontWeight.Normal,
                            color = palette.gray,
                        ),
                    )
                }
            }
        }
        if (creating) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
            ) {
                androidx.compose.foundation.text.BasicTextField(
                    value = title,
                    onValueChange = { title = it },
                    singleLine = true,
                    textStyle = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.45,
                    ),
                    cursorBrush = androidx.compose.ui.graphics.SolidColor(palette.greenLight),
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(45).dp)
                        .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
                        .padding(horizontal = sPx(15).dp),
                    decorationBox = { inner ->
                        Box(contentAlignment = Alignment.CenterStart) {
                            if (title.isEmpty()) {
                                Text(
                                    text = strings.get("mobile.music.playlist_name_placeholder"),
                                    style = rnTextStyle(
                                        fontSize = 15,
                                        weight = FontWeight.Light,
                                        color = palette.gray,
                                        letterSpacing = 0.45,
                                    ),
                                    maxLines = 1,
                                )
                            }
                            inner()
                        }
                    },
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(44).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.greenLight)
                        .musicPressable(enabled = !busy) { submit() },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.get(
                            if (busy) "mobile.music.creating" else "mobile.music.create",
                        ),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.greenDark,
                        ),
                    )
                }
                if (error) {
                    Text(
                        text = strings.get("mobile.music.playlist_create_error"),
                        style = rnTextStyle(
                            fontSize = 12,
                            weight = FontWeight.Normal,
                            color = palette.error,
                        ),
                    )
                }
            }
        }
    }
}

/** RN `MusicDetailLayout`: 38 dp bordered back button, title/subtitle, hairline. */
@Composable
internal fun MusicDetailLayout(
    title: String,
    subtitle: String?,
    strings: FloraStrings,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    Column(
        modifier = modifier
            .fillMaxSize()
            .background(palette.bg),
    ) {
        Box(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        start = sPx(15).dp,
                        end = sPx(15).dp,
                        top = statusTop + sPx(15).dp,
                        bottom = sPx(11).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(sPx(38).dp)
                        .clip(CircleShape)
                        .border(1.dp, palette.greenDark, CircleShape)
                        .musicPressable(onClick = onBack)
                        .semantics { contentDescription = strings.get("mobile.common.back") },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = "chevron-back",
                        size = sPx(24).sp,
                        color = palette.greenLight,
                    )
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title,
                        style = rnTextStyle(
                            fontSize = 19,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.57,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!subtitle.isNullOrEmpty()) {
                        Spacer(Modifier.height(sPx(2).dp))
                        Text(
                            text = subtitle,
                            style = rnTextStyle(
                                fontSize = 12,
                                weight = FontWeight.Normal,
                                color = palette.gray,
                            ),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                action?.invoke()
            }
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
            content = content,
        )
    }
}

/** RN hero card shared by the artist and playlist screens. */
@Composable
internal fun MusicHeroCard(
    title: String,
    subtitle: String,
    playLabel: String,
    playEnabled: Boolean,
    onPlay: () -> Unit,
    cover: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp)
            .clip(RoundedCornerShape(sPx(18).dp))
            .background(palette.surface)
            .border(1.dp, palette.overlay(0.08f), RoundedCornerShape(sPx(18).dp))
            .padding(sPx(15).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        cover()
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Text(
                text = title,
                style = rnTextStyle(
                    fontSize = 20,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                ),
            )
            Text(
                text = subtitle,
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Normal,
                    color = palette.gray,
                ),
            )
            Row(
                modifier = Modifier
                    .padding(top = sPx(5).dp)
                    .heightIn(min = sPx(36).dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(palette.greenLight)
                    .musicPressable(enabled = playEnabled, onClick = onPlay)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                Ionicon(
                    name = "play",
                    size = sPx(16).sp,
                    color = palette.greenDark,
                )
                Text(
                    text = playLabel,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = palette.greenDark,
                    ),
                )
            }
        }
    }
}

/** RN `MusicMiniPlayer`: absolute bar above the tab bar while a track is current. */
@Composable
internal fun MusicMiniPlayerOverlay(modifier: Modifier = Modifier) {
    val state = MusicPlayback.state
    val current = state.current ?: return
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val scope = rememberCoroutineScope()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val bottomOffset = sPx(59).dp + maxOf(navBottom, sPx(8).dp)
    val durationMs = if (state.durationMs > 0L) state.durationMs else current.durationMs
    val progress = if (durationMs > 0L) {
        (state.positionMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .padding(bottom = bottomOffset),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surfaceElevated)
                .drawBehind {
                    val stroke = 1.dp.toPx()
                    drawLine(
                        color = palette.border,
                        start = Offset(0f, stroke / 2f),
                        end = Offset(size.width, stroke / 2f),
                        strokeWidth = stroke,
                    )
                }
                .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(38).dp)
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(current.coverColor),
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "musical-notes",
                    size = sPx(18).sp,
                    color = palette.greenDark,
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = current.title,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.42,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(sPx(2).dp))
                Text(
                    text = current.artist,
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = palette.textMuted,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(sPx(5).dp))
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(sPx(3).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.overlay(0.13f))
                        .pointerInput(durationMs) {
                            detectTapGestures { offset ->
                                val ratio = if (size.width > 0) {
                                    (offset.x / size.width).coerceIn(0f, 1f)
                                } else {
                                    0f
                                }
                                MusicPlayback.seek((ratio * durationMs).toLong())
                            }
                        },
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth(progress)
                            .height(sPx(3).dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(palette.greenLight),
                    )
                }
            }
            Text(
                text = formatMusicDuration(state.positionMs),
                modifier = Modifier.width(sPx(34).dp),
                style = rnTextStyle(
                    fontSize = 11,
                    weight = FontWeight.Normal,
                    color = palette.gray,
                    textAlign = TextAlign.End,
                ),
                textAlign = TextAlign.End,
                maxLines = 1,
            )
            Box(
                modifier = Modifier
                    .size(sPx(28).dp)
                    .musicPressable { MusicPlayback.prev() },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "play-skip-back",
                    size = sPx(18).sp,
                    color = palette.greenLight,
                )
            }
            Box(
                modifier = Modifier
                    .size(sPx(34).dp)
                    .clip(CircleShape)
                    .background(palette.greenLight)
                    .musicPressable { MusicPlayback.togglePlay() },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = if (state.playing) "pause" else "play",
                    size = sPx(18).sp,
                    color = palette.greenDark,
                )
            }
            Box(
                modifier = Modifier
                    .size(sPx(28).dp)
                    .musicPressable { scope.launch { MusicPlayback.next() } },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "play-skip-forward",
                    size = sPx(18).sp,
                    color = palette.greenLight,
                )
            }
            Box(
                modifier = Modifier
                    .padding(start = sPx(5).dp)
                    .size(sPx(28).dp)
                    .musicPressable { MusicPlayback.stop() }
                    .semantics { contentDescription = strings.get("mobile.music.mini_player.hide") },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "close",
                    size = sPx(20).sp,
                    color = palette.gray,
                )
            }
        }
    }
}
