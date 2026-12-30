package expo.modules.florafiles

import android.content.Context
import expo.modules.kotlin.activityresult.AppContextActivityResultLauncher
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.records.Field
import expo.modules.kotlin.records.Record
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Document picker and cache importer for the native mobile shell.
 *
 * The platform picker runs on the main thread; copying and cache inspection run on the IO
 * dispatcher. No path or document content is logged. The module owns only its own cache
 * directory and rejects every URI outside it.
 */
class FloraFilesModule : Module() {
  private val picking = AtomicBoolean(false)
  private lateinit var pickerLauncher:
    AppContextActivityResultLauncher<FloraFilesPickInput, FloraFilesPickResult>
  private val store: FloraFilesStore by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
    val context: Context = appContext.reactContext?.applicationContext
      ?: throw FloraFilesException(
        "module_unavailable",
        "The React context is unavailable.",
      )
    FloraFilesStore(context)
  }

  override fun definition() = ModuleDefinition {
    Name("FloraFiles")

    RegisterActivityContracts {
      pickerLauncher = registerForActivityResult(FloraFilesPickContract())
    }

    AsyncFunction("pickDocuments") Coroutine { options: FloraFilesPickOptions ->
      if (!picking.compareAndSet(false, true)) {
        throw FloraFilesException(
          "pick_in_progress",
          "Another document picking session is already in progress.",
        )
      }

      try {
        val input = FloraFilesPickInput(options.multiple, ArrayList(options.mimeTypes))
        val selection = withContext(Dispatchers.Main) {
          pickerLauncher.launch(input)
        }
        withContext(Dispatchers.IO) {
          store.importPicked(selection.uris)
        }
      } finally {
        picking.set(false)
      }
    }

    AsyncFunction("getInfo") Coroutine { uri: String ->
      withContext(Dispatchers.IO) {
        store.getInfo(uri)
      }
    }

    AsyncFunction("deleteCacheFile") Coroutine { uri: String ->
      withContext(Dispatchers.IO) {
        store.deleteCacheFile(uri)
      }
    }

    AsyncFunction("clearCache") Coroutine { ->
      withContext(Dispatchers.IO) {
        store.clearCache()
      }
    }
  }
}

/**
 * JS-facing options. Defaults apply when the key is absent; the TypeScript wrapper always
 * sends both fields.
 */
internal class FloraFilesPickOptions : Record {
  @Field
  var multiple: Boolean = false

  @Field
  var mimeTypes: List<String> = emptyList()
}
