package social.flora.mobile.feature.auth

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.BuildConfig
import social.flora.mobile.app.FloraRuntime
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraText

/**
 * Unsupported-version wall matching `apps/mobile/app/upgrade-required.tsx`:
 * native stack header, centered 24 dp padded body with 22 sp bold title,
 * muted 14/22 body copy and the 12 dp spaced store link.
 */
@Composable
fun UpgradeRequiredScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val context = LocalContext.current
    val link = remember {
        UpgradeLinks.resolve(
            platform = "android",
            playStoreBuild = !BuildConfig.DEBUG,
            androidPackage = BuildConfig.APPLICATION_ID,
        )
    }
    val openLink = {
        if (UpgradeLinks.isAllowedUrl(link.url)) {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(link.url))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching { context.startActivity(intent) }
        }
    }

    val bodyShiftPx = with(LocalDensity.current) { (1f).dp.toPx() }
    AuthScreenScaffold(
        surface = FloraSurface.UPGRADE_REQUIRED,
        modifier = Modifier.fillMaxSize(),
    ) {
        Column(
            modifier = Modifier.fillMaxSize(),
        ) {
            RnStackHeader(
                title = strings.get("mobile.shell.title.update"),
                onBack = { runtime.navigator.back() },
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(horizontal = sPx(24).dp),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .align(Alignment.Center),
                    verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(
                        sPx(12).dp,
                    ),
                ) {
                    FloraText(
                        text = strings.get("mobile.upgrade_required.title"),
                        style = authTextStyle(
                            fontSize = 22,
                            weight = FontWeight.Bold,
                            color = palette.textPrimary,
                        ),
                        color = palette.textPrimary,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    FloraText(
                        text = strings.get("mobile.upgrade_required.body"),
                        style = authTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = palette.textMuted,
                            lineHeight = 22,
                        ).copy(
                            lineHeightStyle = LineHeightStyle(
                                alignment = LineHeightStyle.Alignment.Center,
                                trim = LineHeightStyle.Trim.None,
                            ),
                        ),
                        color = palette.textMuted,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(66.dp)
                            .graphicsLayer { translationY = bodyShiftPx },
                    )
                    FloraText(
                        text = strings.get(link.labelKey),
                        style = authTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = palette.accent,
                        ),
                        color = palette.accent,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = sPx(12).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = { openLink() },
                            ),
                    )
                }
            }
        }
    }
}
