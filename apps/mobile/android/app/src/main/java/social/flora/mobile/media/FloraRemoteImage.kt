package social.flora.mobile.media

import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState

/** Loads one public post image for Compose; `null` until the bitmap is ready. */
@Composable
fun rememberPostImageBitmap(
    imageStore: FloraImageStore?,
    imageUuid: String?,
): Bitmap? {
    if (imageStore == null || imageUuid.isNullOrBlank()) return null
    val bitmap by produceState(
        initialValue = imageStore.cachedPostImage(imageUuid),
        key1 = imageStore,
        key2 = imageUuid,
    ) {
        if (value == null) {
            value = imageStore.loadPostImage(imageUuid)
        }
    }
    return bitmap
}
