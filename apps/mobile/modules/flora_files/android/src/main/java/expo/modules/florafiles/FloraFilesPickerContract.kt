package expo.modules.florafiles

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.result.contract.ActivityResultContracts
import expo.modules.kotlin.activityresult.AppContextActivityResultContract
import java.io.Serializable

/**
 * Picker input persisted by the Expo activity result registry across activity recreation.
 * MIME filters are an ArrayList because the registry stores the input as a Serializable.
 */
internal data class FloraFilesPickInput(
  val multiple: Boolean,
  val mimeTypes: ArrayList<String>,
) : Serializable

internal class FloraFilesPickResult(val uris: List<Uri>)

/**
 * Delegates to the platform storage access framework. A single pick uses
 * `OpenDocument`; multiple selection uses `OpenMultipleDocuments`. Both receive the
 * MIME filters through `Intent.EXTRA_MIME_TYPES`.
 */
internal class FloraFilesPickContract :
  AppContextActivityResultContract<FloraFilesPickInput, FloraFilesPickResult> {
  private val multipleContract = ActivityResultContracts.OpenMultipleDocuments()
  private val singleContract = ActivityResultContracts.OpenDocument()

  override fun createIntent(context: Context, input: FloraFilesPickInput): Intent {
    val mimeTypes = input.mimeTypes.ifEmpty { arrayListOf("*/*") }.toTypedArray()
    return if (input.multiple) {
      multipleContract.createIntent(context, mimeTypes)
    } else {
      singleContract.createIntent(context, mimeTypes)
    }
  }

  override fun parseResult(
    input: FloraFilesPickInput,
    resultCode: Int,
    intent: Intent?,
  ): FloraFilesPickResult {
    val uris = if (input.multiple) {
      multipleContract.parseResult(resultCode, intent)
    } else {
      listOfNotNull(singleContract.parseResult(resultCode, intent))
    }
    return FloraFilesPickResult(uris)
  }
}
