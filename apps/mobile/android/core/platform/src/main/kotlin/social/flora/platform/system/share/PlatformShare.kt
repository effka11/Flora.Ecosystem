package social.flora.platform.system.share

import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.FileProvider
import androidx.core.content.IntentCompat
import java.io.File

/** Dedicated FileProvider for files shared out of the app (`flora_share/` cache). */
class PlatformShareFileProvider : FileProvider()

/**
 * Android adapter for outgoing share intents and inbound share parsing.
 *
 * `Intent.ACTION_SEND` carries one text or one stream; two or more streams
 * switch to `Intent.ACTION_SEND_MULTIPLEX`; both are wrapped in
 * `Intent.createChooser`. File URIs come from [FileProvider] and are granted
 * read permission through both flags and `ClipData`. Every failure returns
 * `false` instead of throwing, mirroring the RN `try/catch` clipboard/share
 * boundary.
 */
class PlatformShare(context: Context) {
    private val hostContext: Context = context
    private val appContext: Context = context.applicationContext ?: context

    private val authority: String
        get() = appContext.packageName + AUTHORITY_SUFFIX

    /** Builds the send intent for [payload], or `null` when it is not shareable. */
    fun buildIntent(payload: SharePayload, chooserTitle: String? = null): Intent? {
        val spec = ShareLogic.buildIntentSpec(payload) ?: return null
        return buildSendIntent(spec)
    }

    /** Starts the system chooser. Returns `false` when no target can be opened. */
    fun share(payload: SharePayload, chooserTitle: String? = null): Boolean {
        val spec = ShareLogic.buildIntentSpec(payload) ?: return false
        val send = buildSendIntent(spec)
        val chooser = Intent.createChooser(send, chooserTitle ?: spec.title)
        if (spec.streamUris.isNotEmpty()) {
            chooser.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        val launcher = if (hostContext is Activity) hostContext else appContext
        if (launcher !is Activity) {
            chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return runCatching {
            launcher.startActivity(chooser)
            true
        }.getOrDefault(false)
    }

    /** Shares a file from the app's share cache through [FileProvider]. */
    fun shareFile(
        file: File,
        mimeType: String,
        text: String? = null,
        chooserTitle: String? = null,
    ): Boolean {
        val uri = runCatching { FileProvider.getUriForFile(appContext, authority, file) }
            .getOrNull() ?: return false
        val payload = ShareLogic.filePayload(
            files = listOf(ShareFile(uri.toString(), mimeType, file.name)),
            text = text,
            title = file.name,
        ) ?: return false
        return share(payload, chooserTitle)
    }

    /** Parses an inbound share intent; `null` for non-share or empty intents. */
    fun parseIncoming(intent: Intent?): IncomingShare? {
        if (intent == null) return null
        val uris = when (intent.action) {
            Intent.ACTION_SEND -> {
                val stream = IntentCompat.getParcelableExtra(
                    intent,
                    Intent.EXTRA_STREAM,
                    Uri::class.java,
                )
                listOfNotNull(stream?.toString())
            }

            Intent.ACTION_SEND_MULTIPLE -> {
                val streams = IntentCompat.getParcelableArrayListExtra(
                    intent,
                    Intent.EXTRA_STREAM,
                    Uri::class.java,
                )
                streams?.mapNotNull { it?.toString() }.orEmpty()
            }

            else -> return null
        }
        return ShareLogic.parseIncoming(
            action = intent.action,
            type = intent.type,
            text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString(),
            subject = intent.getStringExtra(Intent.EXTRA_SUBJECT),
            streamUris = uris,
            title = intent.getStringExtra(Intent.EXTRA_TITLE),
        )
    }

    private fun buildSendIntent(spec: ShareIntentSpec): Intent {
        val intent = Intent(spec.action.androidAction).apply {
            type = spec.mimeType
            spec.title?.let { putExtra(Intent.EXTRA_SUBJECT, it) }
            spec.text?.let { putExtra(Intent.EXTRA_TEXT, it) }
        }
        if (spec.streamUris.isEmpty()) return intent
        val uris = spec.streamUris.map { Uri.parse(it) }
        if (spec.action == ShareAction.SEND_MULTIPLEX) {
            intent.putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        } else {
            intent.putExtra(Intent.EXTRA_STREAM, uris.first())
        }
        val clip = ClipData.newUri(
            appContext.contentResolver,
            spec.title ?: "Flora",
            uris.first(),
        )
        for (index in 1 until uris.size) {
            clip.addItem(ClipData.Item(uris[index]))
        }
        intent.clipData = clip
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return intent
    }

    companion object {
        const val AUTHORITY_SUFFIX = ".flora_platform_share"
    }
}
