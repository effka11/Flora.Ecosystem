package social.flora.mobile.feature.contribute

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.Ionicon
import social.flora.ui.RnChipTabs
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rememberFloraTabPagerState
import social.flora.ui.rnTextStyle

private const val GITHUB_REPO_URL = "https://github.com/effka11/Flora.Ecosystem"
private const val BOOSTY_DONATE_URL = "https://boosty.to/flora_studio/donate"

/**
 * RN `(tabs)/contribute.tsx` replica: `Помощь проекту` header with two chip
 * tabs (development / donations), 15 dp padded scroll copy and the outlined
 * pill action that opens GitHub or Boosty.
 */
@Composable
fun ContributeScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val context = LocalContext.current
    val menu = LocalFloraShellMenu.current
    var selected by rememberSaveable { mutableIntStateOf(0) }
    val initialSelected = remember { selected }
    val tabs = listOf(
        strings.get("mobile.contribute.tab.development"),
        strings.get("mobile.contribute.tab.donations"),
    )
    val pager = rememberFloraTabPagerState(
        pageCount = 2,
        initialIndex = initialSelected,
        onCommitIndex = { selected = it },
    )
    val openUrl: (String) -> Unit = { url ->
        runCatching {
            context.startActivity(
                Intent(Intent.ACTION_VIEW, Uri.parse(url))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.CONTRIBUTE,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                RnTabScreenHeader(
                    title = strings.get("mobile.contribute.title"),
                    onMenu = menu?.let { state -> { state.open() } },
                    tabs = {
                        RnChipTabs(
                            labels = tabs,
                            selectedIndex = selected,
                            onSelect = { pager.selectIndex(it) },
                            pager = pager,
                        )
                    },
                )
                FloraTabPager(
                    state = pager,
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) { index ->
                    ContributePane(
                        tab = index,
                        onOpen = openUrl,
                    )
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
private fun ContributePane(
    tab: Int,
    onOpen: (String) -> Unit,
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val development = tab == 0
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val bottomInset = maxOf(navBottom, sPx(8).dp)
    val listPaddingBottom = sPx(59).dp + bottomInset + sPx(15).dp
    val descriptionStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 22,
    )
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(
                start = sPx(15).dp,
                end = sPx(15).dp,
                top = sPx(30).dp,
                bottom = listPaddingBottom,
            ),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(sPx(15).dp)) {
            RnDescription(
                text = strings.get(
                    if (development) "mobile.contribute.development.lead"
                    else "mobile.contribute.donations.lead",
                ),
                style = descriptionStyle,
            )
            RnDescription(
                text = strings.get(
                    if (development) "mobile.contribute.development.note"
                    else "mobile.contribute.donations.note",
                ),
                style = descriptionStyle,
            )
        }
        Spacer(Modifier.height(sPx(30).dp))
        ContributeButton(
            icon = if (development) "logo-github" else "heart",
            label = strings.get(
                if (development) "mobile.contribute.github_button"
                else "mobile.contribute.boosty_button",
            ),
            accessibleLabel = strings.get(
                if (development) "mobile.contribute.a11y.github"
                else "mobile.contribute.a11y.boosty",
            ),
            onClick = {
                onOpen(if (development) GITHUB_REPO_URL else BOOSTY_DONATE_URL)
            },
        )
    }
}

/** RN paragraph: exact 22 dp line boxes with the 1 px glyph lift of RN text. */
@Composable
private fun RnDescription(
    text: String,
    style: TextStyle,
) {
    var lineCount by remember { mutableIntStateOf(0) }
    val lineHeightPx = with(LocalDensity.current) { sPx(22).dp.toPx() }
    val glyphShiftPx = with(LocalDensity.current) { (1f / 3f).dp.toPx() }
    Text(
        text = text,
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { translationY = glyphShiftPx }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = maxOf(placeable.height, (lineCount * lineHeightPx).toInt())
                layout(placeable.width, exactHeight) { placeable.place(0, 0) }
            },
        style = style,
        onTextLayout = { result -> lineCount = result.lineCount },
    )
}

@Composable
private fun ContributeButton(
    icon: String,
    label: String,
    accessibleLabel: String,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp)
            .clip(RoundedCornerShape(sPx(12).dp))
            .background(palette.greenLight)
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = accessibleLabel }
            .padding(horizontal = sPx(30).dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Ionicon(icon, size = sPx(20).sp, color = palette.bg)
        Spacer(Modifier.width(sPx(10).dp))
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Normal,
                color = palette.bg,
                letterSpacing = 0.45,
                subpixel = true,
            ),
        )
    }
}

/** Registers the contribute surface on [registry]. */
fun registerContributeScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.CONTRIBUTE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                ContributeScreen(runtime)
            }
        },
    )
}
