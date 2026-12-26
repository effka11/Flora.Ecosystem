package social.flora.mobile.feature.auth

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraText

private val NotFoundLinkColor = Color(0xFF2E78B7)
private val NotFoundTextColor = Color(0xFFFFFFFF)

/**
 * Expo Router `+not-found.tsx` replica: "Oops!" stack header, black body with
 * centered bold title and the blue 49 dp link block.
 */
@Composable
fun NotFoundScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current

    AuthScreenScaffold(
        surface = FloraSurface.NOT_FOUND,
        modifier = Modifier.fillMaxSize(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black),
        ) {
            RnStackHeader(
                title = strings.get("mobile.not_found.title"),
                onBack = { runtime.navigator.back() },
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .background(Color.Black)
                    .padding(sPx(20).dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.graphicsLayer { translationX = -1f },
                ) {
                    FloraText(
                        text = strings.get("mobile.not_found.message"),
                        style = authTextStyle(
                            fontSize = 20,
                            weight = FontWeight.Bold,
                            color = NotFoundTextColor,
                            textAlign = TextAlign.Center,
                        ),
                        color = NotFoundTextColor,
                        textAlign = TextAlign.Center,
                    )
                    FloraText(
                        text = strings.get("mobile.not_found.home"),
                        style = authTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = NotFoundLinkColor,
                        ),
                        color = NotFoundLinkColor,
                        modifier = Modifier
                            .padding(top = sPx(15).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                            ) {
                                runtime.navigator.navigate(FloraRoute(FloraSurface.FEED))
                            }
                            .padding(vertical = sPx(15).dp),
                    )
                }
            }
        }
    }
}
