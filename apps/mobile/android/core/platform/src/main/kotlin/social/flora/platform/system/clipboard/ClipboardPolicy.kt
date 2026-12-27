package social.flora.platform.system.clipboard

/** Clipboard purpose of a copy request. */
enum class ClipboardKind(val label: String, val sensitive: Boolean) {
    /** Private chat message text: hidden from Android 13 clipboard previews. */
    MESSAGE("Flora message", true),
    POST("Flora post", false),
    LINK("Flora link", false),
    TEXT("Flora", false),
}

/** Validated clipboard entry ready for `ClipData`. */
data class ClipboardEntry(
    val text: String,
    val label: String,
    val sensitive: Boolean,
)

/**
 * Pure clipboard policy (P5-5), a port of the RN `copy_to_clipboard.ts`
 * try/catch contract (`expo-clipboard` `setStringAsync` returns success or
 * failure, copies the exact string). Android 13 adds the sensitive flag so
 * private message text is not shown in the system clipboard preview.
 */
object ClipboardPolicy {
    const val MAX_TEXT_LENGTH = 100_000

    /** `ClipDescription.EXTRA_IS_SENSITIVE` (API 33); the literal keeps JVM tests Android-free. */
    const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"

    fun prepare(raw: String?, kind: ClipboardKind): ClipboardEntry? {
        if (raw == null || raw.isEmpty()) return null
        if (raw.length > MAX_TEXT_LENGTH) return null
        return ClipboardEntry(
            text = raw,
            label = kind.label,
            sensitive = kind.sensitive,
        )
    }

    fun isCopyable(raw: String?): Boolean =
        raw != null && raw.isNotEmpty() && raw.length <= MAX_TEXT_LENGTH

    /**
     * Whether a primary clip may be read back into the app.
     *
     * A clip whose description carries `EXTRA_IS_SENSITIVE` (Android 13+, including private
     * texts copied by Flora itself) is refused, and an empty clip has nothing to read.
     */
    fun allowRead(hasText: Boolean, sensitive: Boolean): Boolean = hasText && !sensitive

    fun shouldMarkSensitive(kind: ClipboardKind): Boolean = kind.sensitive
}
