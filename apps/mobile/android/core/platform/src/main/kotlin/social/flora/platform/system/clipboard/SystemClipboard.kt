package social.flora.platform.system.clipboard

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle

/**
 * Android [ClipboardManager] adapter for [ClipboardPolicy].
 *
 * Mirrors `copyTextToClipboard(text): Promise<boolean>`: returns `true` once
 * the clip is set, `false` on an empty payload or any platform failure.
 * Private messages set `ClipDescription.EXTRA_IS_SENSITIVE` on Android 13+.
 */
class SystemClipboard(context: Context) {
    private val appContext: Context = context.applicationContext ?: context

    private val manager: ClipboardManager?
        get() = appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    fun copy(text: String?, kind: ClipboardKind = ClipboardKind.TEXT): Boolean {
        val entry = ClipboardPolicy.prepare(text, kind) ?: return false
        return try {
            val clipboard = manager ?: return false
            val clip = ClipData.newPlainText(entry.label, entry.text)
            if (entry.sensitive && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                val extras = PersistableBundle()
                extras.putBoolean(ClipboardPolicy.EXTRA_IS_SENSITIVE, true)
                clip.description.extras = extras
            }
            clipboard.setPrimaryClip(clip)
            true
        } catch (_: Exception) {
            false
        }
    }

    /**
     * Primary clip text if present; `null` when the clipboard is empty or denied, or when the
     * clip is marked sensitive (`ClipDescription.EXTRA_IS_SENSITIVE`, API 33+) so private text
     * copied by another app — or by Flora's own message copy — is never read back.
     */
    fun readPrimaryText(): String? {
        return try {
            val clipboard = manager ?: return null
            if (!clipboard.hasPrimaryClip()) return null
            val clip = clipboard.primaryClip ?: return null
            if (!ClipboardPolicy.allowRead(
                    hasText = clip.itemCount > 0,
                    sensitive = isSensitive(clip.description),
                )
            ) {
                return null
            }
            clip.getItemAt(0).coerceToText(appContext)?.toString()
        } catch (_: Exception) {
            null
        }
    }

    companion object {
        fun isSensitive(clip: ClipDescription): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
            val extras = clip.extras ?: return false
            return extras.getBoolean(ClipboardPolicy.EXTRA_IS_SENSITIVE, false)
        }
    }
}
