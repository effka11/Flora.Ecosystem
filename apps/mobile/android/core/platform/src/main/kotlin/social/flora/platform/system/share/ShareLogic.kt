package social.flora.platform.system.share

import java.util.Locale
import social.flora.platform.DeepLinkRouter
import social.flora.platform.DeepLinkValidator

/** One file attached to an outgoing share (content or file URI string). */
data class ShareFile(
    val uri: String,
    val mimeType: String,
    val name: String? = null,
)

/** Platform-neutral description of an outgoing share. */
data class SharePayload(
    val title: String? = null,
    val text: String? = null,
    val mimeType: String = ShareLogic.MIME_TEXT,
    val files: List<ShareFile> = emptyList(),
)

/** Android `Intent` action chosen for a share payload. */
enum class ShareAction(val androidAction: String) {
    SEND(ShareLogic.ACTION_SEND),
    SEND_MULTIPLEX(ShareLogic.ACTION_SEND_MULTIPLEX),
}

/**
 * Resolved shape of the outgoing `Intent`: action, MIME type, extras and
 * stream URIs. Kept free of Android types so the chooser contract is testable
 * on the JVM.
 */
data class ShareIntentSpec(
    val action: ShareAction,
    val mimeType: String,
    val title: String?,
    val text: String?,
    val streamUris: List<String>,
)

/** Validated payload of an inbound `ACTION_SEND` / `ACTION_SEND_MULTIPLEX`. */
data class IncomingShare(
    val title: String? = null,
    val text: String? = null,
    val mimeType: String? = null,
    val streamUris: List<String> = emptyList(),
)

/**
 * Pure share contract (P5-5).
 *
 * The RN client only rendered the «Поделиться» row of `post_more_menu.tsx`
 * (its `onPress` closed the menu); there is no share module under
 * `apps/mobile/lib` to port. Links follow the app-link allowlist already owned by
 * [DeepLinkRouter] (`https://flora.social/post/<uuid>`,
 * `https://flora.social/profile/<username>`).
 */
object ShareLogic {
    const val ACTION_SEND = "android.intent.action.SEND"
    /** Android's `Intent.ACTION_SEND_MULTIPLE` (the platform spelling). */
    const val ACTION_SEND_MULTIPLEX = "android.intent.action.SEND_MULTIPLE"
    const val MIME_TEXT = "text/plain"
    const val MIME_ANY = "*/*"
    const val MAX_TEXT_LENGTH = 100_000
    const val MAX_FIELD_LENGTH = 4096
    const val MAX_FILES = 64

    const val POST_LINK_PREFIX = "https://flora.social/post/"
    const val PROFILE_LINK_PREFIX = "https://flora.social/profile/"

    private val USERNAME_PATTERN = Regex("^[a-z0-9_]{3,50}$")

    /** Builds the validated public post link, or `null` for a malformed uuid. */
    fun postLink(postUuid: String?): String? {
        val uuid = DeepLinkValidator.normalizeUuid(postUuid) ?: return null
        return POST_LINK_PREFIX + uuid
    }

    /** Builds the validated public profile link, or `null` for a malformed handle. */
    fun profileLink(rawUsername: String?): String? {
        val candidate = rawUsername
            ?.trim()
            ?.removePrefix("@")
            ?.lowercase(Locale.ROOT)
            ?: return null
        if (!USERNAME_PATTERN.matches(candidate)) return null
        return PROFILE_LINK_PREFIX + candidate
    }

    /** Share payload for a link inside the Flora allowlist. */
    fun linkPayload(url: String?, title: String? = null): SharePayload? {
        val trimmed = url?.trim().orEmpty()
        if (trimmed.isEmpty() || trimmed.length > DeepLinkValidator.MAX_LINK_LENGTH) return null
        if (DeepLinkRouter.resolve(trimmed) == null &&
            !DeepLinkValidator.isAllowedExternalUrl(trimmed)
        ) {
            return null
        }
        val subject = sanitizeField(title)
        val text = if (subject != null) "$subject\n$trimmed" else trimmed
        return SharePayload(title = subject, text = text)
    }

    /** Share payload for a feed/profile post: author, text and the public link. */
    fun postPayload(
        postUuid: String?,
        content: String?,
        authorHandle: String? = null,
    ): SharePayload? {
        val link = postLink(postUuid) ?: return null
        val body = sanitizeBody(content)
        val author = sanitizeField(authorHandle)?.let {
            if (it.startsWith("@")) it else "@$it"
        }
        val text = when {
            body.isNotEmpty() && author != null -> "$author\n$body\n\n$link"
            body.isNotEmpty() -> "$body\n\n$link"
            author != null -> "$author\n$link"
            else -> link
        }
        if (text.length > MAX_TEXT_LENGTH) return null
        return SharePayload(title = author, text = text)
    }

    /** Share payload for a public profile: display name and the public link. */
    fun profilePayload(username: String?, displayName: String? = null): SharePayload? {
        val link = profileLink(username) ?: return null
        val name = sanitizeField(displayName)
        val text = if (name != null) "$name\n$link" else link
        return SharePayload(title = name ?: "@${normalizeHandle(username)}", text = text)
    }

    /** Share payload for plain text. */
    fun textPayload(text: String?, title: String? = null): SharePayload? {
        val trimmed = text?.trim().orEmpty()
        if (trimmed.isEmpty() || trimmed.length > MAX_TEXT_LENGTH) return null
        return SharePayload(title = sanitizeField(title), text = trimmed)
    }

    /** Share payload for one or more files with an optional caption. */
    fun filePayload(
        files: List<ShareFile>,
        text: String? = null,
        title: String? = null,
    ): SharePayload? {
        val valid = files
            .filter { it.uri.isNotBlank() && it.mimeType.isNotBlank() }
            .take(MAX_FILES)
        if (valid.isEmpty()) return null
        val caption = sanitizeBody(text).takeIf { it.isNotEmpty() }?.take(MAX_TEXT_LENGTH)
        val mimeType = commonMime(valid) ?: MIME_ANY
        return SharePayload(
            title = sanitizeField(title),
            text = caption,
            mimeType = mimeType,
            files = valid,
        )
    }

    /**
     * Resolves the outgoing intent shape: single text/file uses `ACTION_SEND`,
     * two or more files use `ACTION_SEND_MULTIPLEX`. Returns `null` when there
     * is nothing to share or the payload exceeds the bridge-safe text limit.
     */
    fun buildIntentSpec(payload: SharePayload): ShareIntentSpec? {
        val text = sanitizeBody(payload.text).takeIf { it.isNotEmpty() }
        if (text != null && text.length > MAX_TEXT_LENGTH) return null
        val files = payload.files
            .filter { it.uri.isNotBlank() && it.mimeType.isNotBlank() }
            .take(MAX_FILES)
        if (text == null && files.isEmpty()) return null
        val title = sanitizeField(payload.title)
        return when {
            files.size > 1 -> ShareIntentSpec(
                action = ShareAction.SEND_MULTIPLEX,
                mimeType = commonMime(files) ?: MIME_ANY,
                title = title,
                text = text,
                streamUris = files.map { it.uri },
            )

            files.size == 1 -> ShareIntentSpec(
                action = ShareAction.SEND,
                mimeType = files.first().mimeType,
                title = title,
                text = text,
                streamUris = listOf(files.first().uri),
            )

            else -> ShareIntentSpec(
                action = ShareAction.SEND,
                mimeType = payload.mimeType.trim().ifEmpty { MIME_TEXT },
                title = title,
                text = text,
                streamUris = emptyList(),
            )
        }
    }

    /**
     * Validates an inbound share intent. Unsupported actions, blank payloads
     * and oversized fields are rejected; control characters in the subject are
     * stripped like the outgoing sanitizer.
     */
    fun parseIncoming(
        action: String?,
        type: String?,
        text: String?,
        subject: String?,
        streamUris: List<String>,
        title: String? = null,
    ): IncomingShare? {
        if (action != ACTION_SEND && action != ACTION_SEND_MULTIPLEX) return null
        val body = text
            ?.replace("\r\n", "\n")
            ?.replace('\r', '\n')
            ?.let { stripControlNoise(it) }
            ?.trim()
            ?.take(MAX_TEXT_LENGTH)
            ?.takeIf { it.isNotEmpty() }
        val uris = streamUris
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .take(MAX_FILES)
        val heading = sanitizeField(title ?: subject)
        if (body == null && uris.isEmpty() && heading == null) return null
        val mime = type
            ?.substringBefore(';')
            ?.trim()
            ?.lowercase(Locale.ROOT)
            ?.takeIf { it.isNotEmpty() }
        return IncomingShare(
            title = heading,
            text = body,
            mimeType = mime,
            streamUris = uris,
        )
    }

    private fun sanitizeBody(raw: String?): String {
        val source = raw
            ?.replace("\r\n", "\n")
            ?.replace('\r', '\n')
            ?: return ""
        val out = StringBuilder(source.length)
        var index = 0
        while (index < source.length) {
            val codePoint = source.codePointAt(index)
            index += Character.charCount(codePoint)
            when {
                codePoint == 0x200B || codePoint == 0xFEFF -> Unit
                codePoint >= 0x20 || codePoint == '\n'.code || codePoint == '\t'.code ->
                    out.appendCodePoint(codePoint)

                else -> Unit
            }
        }
        return out.toString().trim()
    }

    private fun stripControlNoise(value: String): String {
        val out = StringBuilder(value.length)
        var index = 0
        while (index < value.length) {
            val codePoint = value.codePointAt(index)
            index += Character.charCount(codePoint)
            when {
                codePoint == 0x200B || codePoint == 0xFEFF -> Unit
                codePoint == '\n'.code || codePoint == '\t'.code -> out.appendCodePoint(codePoint)
                codePoint < 0x20 || codePoint == 0x7F -> Unit
                else -> out.appendCodePoint(codePoint)
            }
        }
        return out.toString()
    }

    private fun sanitizeField(raw: String?): String? {
        val source = raw?.trim().orEmpty()
        if (source.isEmpty()) return null
        val singleLine = source
            .replace('\r', ' ')
            .replace('\n', ' ')
            .filter { !it.isISOControl() }
            .replace(Regex("\\s+"), " ")
            .trim()
        if (singleLine.isEmpty()) return null
        return singleLine.take(MAX_FIELD_LENGTH)
    }

    private fun normalizeHandle(raw: String?): String =
        raw?.trim()?.removePrefix("@")?.lowercase(Locale.ROOT).orEmpty()

    private fun commonMime(files: List<ShareFile>): String? {
        val distinct = files.map { it.mimeType.trim() }.distinct()
        return distinct.singleOrNull()
    }
}
