package social.flora.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

/** Centered inline spinner for a list body that is still loading. */
@Composable
fun FloraListLoading(modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(vertical = sPx(45).dp),
        contentAlignment = Alignment.Center,
    ) {
        FloraCircularProgress()
    }
}

/** Secondary-color message line shown inside an empty/error list. */
@Composable
fun FloraListMessage(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    Text(
        text = text,
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp, vertical = sPx(30).dp),
        style = rnBodyGrayStyle(palette),
    )
}
