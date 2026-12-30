package social.flora.i18n

import androidx.compose.runtime.staticCompositionLocalOf

/**
 * String lookup for core/ui primitives and chrome. Implementations:
 * - [FloraI18nStrings] in the app/tests (backed by [FloraI18n]);
 * - [FloraFallbackStrings] returns the key so previews never crash.
 */
interface FloraStrings {
    fun get(key: String, args: Map<String, String> = emptyMap()): String
}

/** Default stub: returns the key unchanged. */
object FloraFallbackStrings : FloraStrings {
    override fun get(key: String, args: Map<String, String>): String = key
}

/** Compose-local strings; defaults to [FloraFallbackStrings]. */
val LocalFloraStrings = staticCompositionLocalOf<FloraStrings> { FloraFallbackStrings }

/** Formats [key] with positional `name to value` pairs. */
fun FloraStrings.format(key: String, vararg args: Pair<String, String>): String =
    get(key, args.toMap())

/** [FloraStrings] backed by the runtime [FloraI18n] formatter. */
class FloraI18nStrings(
    private val i18n: FloraI18n,
    private val locale: String,
) : FloraStrings {
    override fun get(key: String, args: Map<String, String>): String =
        i18n.format(locale, key, args)
}
