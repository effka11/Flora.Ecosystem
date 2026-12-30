package social.flora.ui

import android.animation.ValueAnimator
import android.database.ContentObserver
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext

val LocalFloraReduceMotion = compositionLocalOf<Boolean?> { null }

fun shouldSkipFloraMotion(reduceMotion: Boolean?): Boolean = reduceMotion != false

@Composable
fun rememberFloraReduceMotionState(): Boolean? {
    val context = LocalContext.current
    var reduceMotion by remember(context) { mutableStateOf(readReduceMotion(context)) }

    DisposableEffect(context) {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                reduceMotion = readReduceMotion(context)
            }
        }
        context.contentResolver.registerContentObserver(
            Settings.Global.getUriFor(Settings.Global.TRANSITION_ANIMATION_SCALE),
            false,
            observer,
        )
        onDispose {
            context.contentResolver.unregisterContentObserver(observer)
        }
    }
    return reduceMotion
}

private fun readReduceMotion(context: android.content.Context): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !ValueAnimator.areAnimatorsEnabled()) {
        return true
    }
    return runCatching {
        Settings.Global.getString(
            context.contentResolver,
            Settings.Global.TRANSITION_ANIMATION_SCALE,
        )?.trim()?.replace(',', '.')?.toFloatOrNull() == 0f
    }.getOrDefault(false)
}
