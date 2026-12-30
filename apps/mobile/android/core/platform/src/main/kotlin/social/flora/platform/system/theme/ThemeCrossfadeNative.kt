package social.flora.platform.system.theme

import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup

/**
 * Android side of the theme crossfade port (`FloraThemeCrossfadeModule.kt`):
 * window snapshot capture (PixelCopy with software-draw fallback) and the
 * system reduce-motion probe. The overlay lifecycle and Compose animation live
 * in the app shell (`FloraThemeCrossfadeController`), driven by
 * [ThemeCrossfadeLogic].
 */
object ThemeCrossfadeNative {
    private const val TAG = "FloraThemeCrossfade"
    private val mainHandler = Handler(Looper.getMainLooper())

    /** System animation scale == 0 or animators disabled (API 26+). */
    fun isReduceMotionEnabled(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !ValueAnimator.areAnimatorsEnabled()) {
            return true
        }
        val raw = runCatching {
            Settings.Global.getString(
                context.contentResolver,
                Settings.Global.TRANSITION_ANIMATION_SCALE,
            )
        }.getOrNull()
        return ReduceMotionPolicy.isReduceMotionEnabled(raw, null)
    }

    fun contentRoot(activity: Activity): ViewGroup? {
        val content = activity.findViewById<ViewGroup>(android.R.id.content) ?: return null
        if (content.width <= 0 || content.height <= 0) return null
        return content
    }

    /**
     * Captures [content] into an ARGB_8888 bitmap. On API 26+ uses PixelCopy
     * (GPU readback including SurfaceViews); falls back to software `draw`.
     * Calls [onDone] on the main thread with `null` on failure.
     */
    fun capture(activity: Activity, content: View, onDone: (Bitmap?) -> Unit) {
        if (content.width <= 0 || content.height <= 0) {
            onDone(null)
            return
        }
        val bitmap = try {
            Bitmap.createBitmap(content.width, content.height, Bitmap.Config.ARGB_8888)
        } catch (error: OutOfMemoryError) {
            Log.w(TAG, "snapshot bitmap allocation failed", error)
            onDone(null)
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val location = IntArray(2)
            content.getLocationInWindow(location)
            val source = Rect(
                location[0],
                location[1],
                location[0] + content.width,
                location[1] + content.height,
            )
            try {
                PixelCopy.request(
                    activity.window,
                    source,
                    bitmap,
                    { result ->
                        if (result == PixelCopy.SUCCESS) {
                            onDone(bitmap)
                        } else {
                            Log.w(TAG, "PixelCopy failed ($result); falling back to software draw")
                            onDone(drawInto(content, bitmap))
                        }
                    },
                    mainHandler,
                )
                return
            } catch (error: IllegalArgumentException) {
                Log.w(TAG, "PixelCopy rejected the window; falling back to software draw", error)
            }
        }
        onDone(drawInto(content, bitmap))
    }

    private fun drawInto(content: View, bitmap: Bitmap): Bitmap? = try {
        content.draw(Canvas(bitmap))
        bitmap
    } catch (error: Throwable) {
        Log.w(TAG, "software snapshot failed", error)
        null
    }
}
