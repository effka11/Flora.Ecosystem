package social.flora.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette

fun floraSearchChromeProgress(searchActive: Boolean): Float = if (searchActive) 1f else 0f

@Composable
fun FloraSearchSwap(
    searchActive: Boolean,
    modifier: Modifier = Modifier,
    idle: @Composable () -> Unit,
    search: @Composable () -> Unit,
) {
    Box(modifier) {
        idle()
        AnimatedVisibility(
            visible = searchActive,
            enter = EnterTransition.None + fadeIn(
                animationSpec = tween(
                    durationMillis = FloraMotion.SEARCH_CHROME_MS,
                    easing = FloraEasing.Open,
                ),
            ),
            exit = ExitTransition.None + fadeOut(
                animationSpec = tween(
                    durationMillis = FloraMotion.SEARCH_CHROME_MS,
                    easing = FloraEasing.Open,
                ),
            ),
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(LocalFloraPalette.current.bg),
            ) {
                search()
            }
        }
    }
}
