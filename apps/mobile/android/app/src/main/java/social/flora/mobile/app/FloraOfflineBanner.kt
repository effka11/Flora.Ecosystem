package social.flora.mobile.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.ui.rnTextStyle

/**
 * RN `components/offline_banner.tsx`: error-colored strip with the
 * «Нет подключения к интернету» text shown in flow above the app content.
 * `mobile.shell.offline` already exists in the shipped ru/en/ar catalogs.
 */
@Composable
fun FloraOfflineBanner(
    text: String,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.error)
            .padding(vertical = sPx(6).dp, horizontal = sPx(12).dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            modifier = Modifier.fillMaxWidth(),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Normal,
                color = palette.bg,
                textAlign = TextAlign.Center,
            ),
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
    }
}
