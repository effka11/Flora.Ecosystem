package expo.modules.floracamera

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import expo.modules.kotlin.activityresult.AppContextActivityResultContract
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record

/**
 * Wraps the AndroidX [ActivityResultContracts.PickVisualMedia] contract so it can
 * be registered through the Expo activity-result registry. The input is the
 * media-type token because launcher inputs must be [java.io.Serializable].
 */
internal class PickSingleVisualMediaContract :
  AppContextActivityResultContract<String, Uri?> {
  private val delegate = ActivityResultContracts.PickVisualMedia()

  override fun createIntent(context: Context, input: String): Intent =
    delegate.createIntent(context, visualMediaRequest(input))

  override fun parseResult(input: String, resultCode: Int, intent: Intent?): Uri? =
    delegate.parseResult(resultCode, intent)
}

/**
 * Multi-selection counterpart of [PickSingleVisualMediaContract]. The default
 * AndroidX limit is the system picker maximum.
 */
internal class PickMultipleVisualMediaContract :
  AppContextActivityResultContract<String, List<Uri>> {
  private val delegate = ActivityResultContracts.PickMultipleVisualMedia()

  override fun createIntent(context: Context, input: String): Intent =
    delegate.createIntent(context, visualMediaRequest(input))

  override fun parseResult(
    input: String,
    resultCode: Int,
    intent: Intent?,
  ): List<Uri> = delegate.parseResult(resultCode, intent)
}

/**
 * Camera capture through [ActivityResultContracts.TakePicture]. The string input
 * is the FileProvider content URI that the camera app writes into.
 */
internal class TakePictureContract :
  AppContextActivityResultContract<String, Boolean> {
  private val delegate = ActivityResultContracts.TakePicture()

  override fun createIntent(context: Context, input: String): Intent =
    delegate.createIntent(context, Uri.parse(input))

  override fun parseResult(
    input: String,
    resultCode: Int,
    intent: Intent?,
  ): Boolean = delegate.parseResult(resultCode, intent)
}

internal class FloraCameraPickOptions : Record {
  @Field
  var source: String = SOURCE_GALLERY

  @Field
  var allowsMultiple: Boolean = false

  @Field
  var mediaType: String = MEDIA_IMAGES

  fun validated(): FloraCameraPickOptions {
    if (source != SOURCE_CAMERA && source != SOURCE_GALLERY) {
      throw FloraCameraException(ERROR_INVALID_OPTIONS, "Unknown camera source.")
    }
    if (mediaType != MEDIA_IMAGES && mediaType != MEDIA_VIDEOS && mediaType != MEDIA_ALL) {
      throw FloraCameraException(ERROR_INVALID_OPTIONS, "Unknown media type.")
    }
    // TakePicture captures a single photo on Android.
    if (source == SOURCE_CAMERA && mediaType == MEDIA_VIDEOS) {
      throw FloraCameraException(ERROR_INVALID_OPTIONS, "The camera path captures photos only.")
    }
    return this
  }
}

internal class FloraCameraException(
  code: String,
  message: String,
  cause: Throwable? = null,
) : CodedException(code, message, cause)

private fun visualMediaRequest(mediaType: String): PickVisualMediaRequest {
  val type = when (mediaType) {
    MEDIA_IMAGES -> ActivityResultContracts.PickVisualMedia.ImageOnly
    MEDIA_VIDEOS -> ActivityResultContracts.PickVisualMedia.VideoOnly
    else -> ActivityResultContracts.PickVisualMedia.ImageAndVideo
  }
  return PickVisualMediaRequest.Builder()
    .setMediaType(type)
    .build()
}
