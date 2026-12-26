package social.flora.platform.files

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import java.io.Serializable
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * SAF picker port. [multiple] is bound to the contract instance because
 * AndroidX [ActivityResultContract.parseResult] does not receive the input;
 * the Dart-style Expo wrapper passed the input to both hooks.
 */
class PlatformFilesPickContract(
    private val multiple: Boolean,
) : ActivityResultContract<ArrayList<String>, List<Uri>>() {
    private val multipleContract = ActivityResultContracts.OpenMultipleDocuments()
    private val singleContract = ActivityResultContracts.OpenDocument()

    override fun createIntent(context: Context, input: ArrayList<String>): Intent {
        val mimeTypes = input.ifEmpty { arrayListOf(FilesLogic.DEFAULT_MIME_FILTER) }.toTypedArray()
        return if (multiple) {
            multipleContract.createIntent(context, mimeTypes)
        } else {
            singleContract.createIntent(context, mimeTypes)
        }
    }

    override fun parseResult(resultCode: Int, intent: Intent?): List<Uri> =
        if (multiple) {
            multipleContract.parseResult(resultCode, intent).toList()
        } else {
            listOfNotNull(singleContract.parseResult(resultCode, intent))
        }
}

/** Serializable pick input retained across activity recreation, like the legacy contract. */
data class PlatformFilesPickInput(
    val multiple: Boolean,
    val mimeTypes: ArrayList<String>,
) : Serializable

/** Facade combining picker guard and cache importer shared by future native flows. */
class PlatformFiles(context: Context) {
    private val store = PlatformFilesStore(context)
    private val picking = AtomicBoolean(false)

    fun pickContract(multiple: Boolean): PlatformFilesPickContract =
        PlatformFilesPickContract(multiple)

    fun importPicked(uris: List<Uri>): List<FilesAsset> = store.importPicked(uris)

    fun getInfo(uri: String): FilesInfo = store.getInfo(uri)

    fun deleteCacheFile(uri: String) = store.deleteCacheFile(uri)

    fun clearCache() = store.clearCache()

    suspend fun pickAndImport(
        request: FilesPickRequest,
        launch: suspend (ArrayList<String>) -> List<Uri>,
    ): List<FilesAsset> {
        if (!picking.compareAndSet(false, true)) {
            throw FloraFilesException(
                "pick_in_progress",
                "Another document picking session is already in progress.",
            )
        }
        try {
            val selection = launch(ArrayList(request.mimeTypes))
            return withContext(Dispatchers.IO) { store.importPicked(selection) }
        } finally {
            picking.set(false)
        }
    }
}
