package social.flora.mobile.shell

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import social.flora.mobile.R

/**
 * Debug `not_found` surface (source: `apps/mobile/app/+not-found.tsx`).
 *
 * Geometry is the declared trellis surface `design/layout/mobile/not_found.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. The link returns to
 * the shell Welcome screen, mirroring `Link href="/"` in the Expo screen.
 */
@Composable
internal fun NotFoundScreen(modifier: Modifier, onHome: () -> Unit) {
    val boxes = FloraShellGrid.NotFound
    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TITLE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TITLE_HEIGHT))
                .testTag("title"),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_not_found_title),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
                textAlign = TextAlign.Center,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LINK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LINK_HEIGHT))
                .testTag("link")
                .clickable(onClick = onHome),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_not_found_home),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.primary,
                textAlign = TextAlign.Center,
                textDecoration = TextDecoration.Underline,
            )
        }
    }
}
