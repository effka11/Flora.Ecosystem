package social.flora.i18n

import android.content.Context
import android.content.res.AssetManager
import java.io.File
import java.io.IOException
import java.math.BigDecimal
import java.math.BigInteger
import kotlin.math.abs
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Supported pilot locales (`en`, `ru`, `ar`). */
enum class FloraLocale(
    val lang: String,
    val isRtl: Boolean,
    val fallback: FloraLocale?,
) {
    En("en", false, null),
    Ru("ru", false, En),
    Ar("ar", true, null);

    companion object {
        /** Maps a language tag (`ru-RU`, `ar_EG`, `en`) to a supported locale. */
        fun fromLanguageTag(tag: String?): FloraLocale {
            val primary = tag
                ?.trim()
                ?.substringBefore(';')
                ?.trim()
                ?.split('-', '_')
                ?.firstOrNull()
                ?.lowercase()
            return when (primary) {
                "ru" -> Ru
                "ar" -> Ar
                else -> En
            }
        }

        /**
         * Picks the best supported locale from an `Accept-Language` header with
         * the same rules as `flora_ui::i18n::Locale::negotiate`: highest quality
         * wins, ties keep header order, and English is the fallback.
         */
        fun negotiate(header: String?): FloraLocale {
            if (header == null) return En
            var best: FloraLocale? = null
            var bestQuality = 0.0
            header.split(',').forEach { item ->
                val parts = item.trim().split(';')
                val tag = parts.firstOrNull().orEmpty().trim().lowercase()
                var quality = 1.0
                parts.drop(1).forEach { parameter ->
                    val trimmed = parameter.trim()
                    if (trimmed.startsWith("q=")) {
                        quality = trimmed.substring(2).toDoubleOrNull() ?: 0.0
                    }
                }
                if (quality <= 0.0) return@forEach
                val primary = tag.substringBefore('-')
                val locale = when (primary) {
                    "en", "*" -> En
                    "ru" -> Ru
                    "ar" -> Ar
                    else -> null
                } ?: return@forEach
                if (quality > bestQuality) {
                    best = locale
                    bestQuality = quality
                }
            }
            return best ?: En
        }
    }
}

/** Returns `true` for right-to-left locales (`ar`). */
fun isRtl(locale: String): Boolean = FloraLocale.fromLanguageTag(locale) == FloraLocale.Ar

/** Returns `true` for right-to-left locales. */
fun isRtl(locale: FloraLocale): Boolean = locale.isRtl

/** Message lookup/rendering failure. Thrown instead of degrading to empty text. */
sealed class FloraI18nError(message: String, cause: Throwable? = null) : Exception(message, cause) {
    /** Catalog JSON or a message outside the closed MF1 subset. */
    class Catalog(message: String, cause: Throwable? = null) : FloraI18nError(message, cause)
    /** The key is absent from the locale catalog. */
    class MissingKey(val key: String) : FloraI18nError("missing i18n key \"$key\"")
    /** A placeholder or plural variable has no value. */
    class MissingPlaceholder(val name: String, val key: String) :
        FloraI18nError("missing placeholder \"$name\" in \"$key\"")
    /** A plural/selectordinal argument is not numeric. */
    class InvalidNumber(val name: String, val key: String) :
        FloraI18nError("invalid number for \"$name\" in \"$key\"")
    /** `#` appeared outside a plural case (a parser invariant violation). */
    class PoundOutsidePlural(val key: String) : FloraI18nError("'#' outside plural in \"$key\"")
}

/** One parsed message part (mirrors `flora_tokens::MessagePart`). */
sealed interface FloraMessagePart {
    /** Literal text. */
    data class Text(val text: String) : FloraMessagePart
    /** `{name}` placeholder. */
    data class Placeholder(val name: String) : FloraMessagePart
    /** `#` inside a plural/selectordinal case body. */
    data object Pound : FloraMessagePart
    /** `plural` / `selectordinal` argument. */
    data class Plural(
        val varName: String,
        val ordinal: Boolean,
        val offset: Long,
        val cases: Map<String, List<FloraMessagePart>>,
    ) : FloraMessagePart
}

/** Structural facts of one message: placeholder names and plural categories. */
data class FloraMessageFacts(
    val placeholders: Set<String> = emptySet(),
    val pluralCategories: Map<String, Set<String>> = emptyMap(),
)

/** Parsed catalog: flat `key -> message parts`. */
typealias FloraCatalog = Map<String, List<FloraMessagePart>>

/**
 * Runtime ICU MessageFormat 1 subset formatter for en/ru/ar.
 *
 * Matches the Rust renderer in `apps/_shared/ui/src/i18n.rs`:
 * plain text, `{name}`, `plural`/`selectordinal` with `offset` and exact `=N`
 * cases, CLDR categories, `#` as the effective number, and the documented
 * `ru -> en` fallback rendered with English rules. Unsupported constructs are
 * rejected at parse time; missing keys/arguments are errors.
 */
class FloraI18n(
    catalogs: Map<String, Map<String, List<FloraMessagePart>>>,
) {
    private val catalogs: Map<FloraLocale, FloraCatalog> = buildMap {
        for ((locale, catalog) in catalogs) {
            put(FloraLocale.fromLanguageTag(locale), catalog)
        }
    }

    /** Renders [key] for [locale]; falls back `ru -> en` when the key is absent. */
    fun format(locale: String, key: String, args: Map<String, String> = emptyMap()): String =
        format(FloraLocale.fromLanguageTag(locale), key, args)

    /** Renders [key] for [locale]; falls back `ru -> en` when the key is absent. */
    fun format(locale: FloraLocale, key: String, args: Map<String, String> = emptyMap()): String {
        return try {
            val catalog = catalogs[locale] ?: throw FloraI18nError.MissingKey(key)
            render(locale, catalog, key, args)
        } catch (error: FloraI18nError.MissingKey) {
            val fallback = locale.fallback
            val fallbackCatalog = fallback?.let { catalogs[it] }
            if (fallback != null && fallbackCatalog != null) {
                render(fallback, fallbackCatalog, key, args)
            } else {
                throw error
            }
        }
    }

    companion object {
        private val SUPPORTED_LOCALES = listOf("en", "ru", "ar")

        /** Parses one catalog file into message parts. */
        fun parseCatalog(json: String): FloraCatalog =
            parseCatalogs(listOf(json))

        /** Parses and merges several catalog files of one locale. */
        fun parseCatalogs(jsonDocs: List<String>): FloraCatalog {
            val merged = sortedMapOf<String, List<FloraMessagePart>>()
            for (json in jsonDocs) {
                for ((key, source) in parseJsonCatalog(json)) {
                    if (merged.put(key, parseMessage(key, source)) != null) {
                        throw FloraI18nError.Catalog(
                            "duplicate i18n key \"$key\" across catalog files",
                        )
                    }
                }
            }
            return merged
        }

        /** Parses one message inside the closed MF1 subset. */
        fun parseMessage(key: String, source: String): List<FloraMessagePart> =
            FloraMessageParser(key, source).parseTop()

        /** Collects placeholder names and plural categories of a message. */
        fun facts(parts: List<FloraMessagePart>): FloraMessageFacts =
            collectFacts(parts)

        /** Loads all shipped locale catalogs from a directory (`i18n/<locale>/mobile.json` and `common.json`). */
        fun fromDirectory(
            directory: File,
            locales: List<String> = SUPPORTED_LOCALES,
        ): FloraI18n = FloraI18nLoader.fromDirectory(directory, locales)

        /** Loads all shipped locale catalogs from Android assets. */
        fun fromAssets(
            context: Context,
            locales: List<String> = SUPPORTED_LOCALES,
        ): FloraI18n = FloraI18nLoader.fromAssets(context, locales)

        /** Builds a formatter from JSON catalog documents keyed by locale tag. */
        fun fromJsonCatalogs(documents: Map<String, List<String>>): FloraI18n {
            val parsed = documents.mapValues { (locale, docs) ->
                try {
                    parseCatalogs(docs)
                } catch (error: FloraI18nError) {
                    throw FloraI18nError.Catalog("${locale} catalog: ${error.message}", error)
                }
            }
            return FloraI18n(parsed)
        }

        private fun parseJsonCatalog(json: String): Map<String, String> {
            val element = try {
                Json.parseToJsonElement(json)
            } catch (error: Exception) {
                throw FloraI18nError.Catalog("i18n json: ${error.message}", error)
            }
            val obj = element as? JsonObject
                ?: throw FloraI18nError.Catalog("i18n json: expected a flat JSON object")
            val out = sortedMapOf<String, String>()
            for ((key, value) in obj) {
                if (value !is JsonPrimitive || value is JsonNull || !value.isString) {
                    throw FloraI18nError.Catalog("i18n json: \"$key\" must be a string")
                }
                out[key] = value.content
            }
            return out
        }

        private fun collectFacts(parts: List<FloraMessagePart>): FloraMessageFacts {
            val placeholders = linkedSetOf<String>()
            val pluralCategories = linkedMapOf<String, MutableSet<String>>()
            fun visit(list: List<FloraMessagePart>) {
                for (part in list) {
                    when (part) {
                        is FloraMessagePart.Text -> Unit
                        FloraMessagePart.Pound -> Unit
                        is FloraMessagePart.Placeholder -> placeholders.add(part.name)
                        is FloraMessagePart.Plural -> {
                            placeholders.add(part.varName)
                            val categories = pluralCategories.getOrPut(part.varName) {
                                linkedSetOf()
                            }
                            for (selector in part.cases.keys) {
                                if (!selector.startsWith("=")) categories.add(selector)
                            }
                            for (body in part.cases.values) visit(body)
                        }
                    }
                }
            }
            visit(parts)
            return FloraMessageFacts(
                placeholders = placeholders.toSet(),
                pluralCategories = pluralCategories.mapValues { it.value.toSet() },
            )
        }
    }
}

/** Loads shipped catalogs from Android assets or a filesystem directory. */
object FloraI18nLoader {
    private val DEFAULT_LOCALES = listOf("en", "ru", "ar")

    /**
     * Loads `<locale>/mobile.json` and `<locale>/common.json` from Android assets.
     * The Gradle module adds the repository `i18n/` directory as an assets
     * source root, so the files live at `en/mobile.json`; the `i18n/` prefixed
     * path is accepted as well.
     */
    fun fromAssets(
        context: Context,
        locales: List<String> = DEFAULT_LOCALES,
    ): FloraI18n {
        val assets = context.applicationContext.assets
        val documents = locales.associateWith { locale ->
            listOf("common.json", "mobile.json").map { file ->
                readAsset(assets, locale, file)
            }
        }
        return FloraI18n.fromJsonCatalogs(documents)
    }

    /** Loads every sorted `*.json` file from `<directory>/<locale>/`. */
    fun fromDirectory(
        directory: File,
        locales: List<String> = DEFAULT_LOCALES,
    ): FloraI18n {
        val documents = locales.associateWith { locale ->
            readLocaleDirectory(directory, locale)
        }
        return FloraI18n.fromJsonCatalogs(documents)
    }

    /**
     * Reads every sorted `*.json` file of one locale directory. Used by the
     * parity tests (`floraI18nDir` system property) and available for tools.
     */
    fun readLocaleDirectory(directory: File, locale: String): List<String> {
        val localeDir = File(directory, locale)
        val files = localeDir.listFiles { file ->
            file.isFile && file.extension == "json"
        }?.sortedBy { it.name }.orEmpty()
        if (files.isEmpty()) {
            throw FloraI18nError.Catalog("${localeDir.path}: no catalog files")
        }
        return files.map { file ->
            try {
                file.readText(Charsets.UTF_8)
            } catch (error: IOException) {
                throw FloraI18nError.Catalog("${file.path}: ${error.message}", error)
            }
        }
    }

    private fun readAsset(assets: AssetManager, locale: String, file: String): String {
        val candidates = listOf("$locale/$file", "i18n/$locale/$file")
        var lastError: IOException? = null
        for (path in candidates) {
            try {
                return assets.open(path).bufferedReader(Charsets.UTF_8).use { it.readText() }
            } catch (error: IOException) {
                lastError = error
            }
        }
        throw FloraI18nError.Catalog(
            "asset $locale/$file is unavailable",
            lastError,
        )
    }
}

private class FloraMessageParser(
    private val key: String,
    source: String,
) {
    private val chars = source.toCharArray()
    private var pos = 0

    fun parseTop(): List<FloraMessagePart> {
        val parts = parseParts(inPlural = false, stopAtBrace = false)
        if (peek() != null) {
            fail("unexpected trailing input at $pos")
        }
        return parts
    }

    private fun fail(message: String): Nothing {
        throw FloraI18nError.Catalog("i18n message \"$key\": $message")
    }

    private fun peek(): Char? = if (pos < chars.size) chars[pos] else null

    private fun bump(): Char? {
        val ch = peek()
        if (ch != null) pos += 1
        return ch
    }

    private fun skipWs() {
        while (peek()?.isWhitespace() == true) pos += 1
    }

    private fun expect(expected: Char) {
        val ch = bump()
        if (ch != expected) {
            if (ch == null) {
                fail("expected '$expected', got end of message")
            }
            fail("expected '$expected', got '$ch'")
        }
    }

    private fun pushText(parts: MutableList<FloraMessagePart>, text: StringBuilder) {
        if (text.isNotEmpty()) {
            parts.add(FloraMessagePart.Text(text.toString()))
            text.setLength(0)
        }
    }

    private fun parseParts(inPlural: Boolean, stopAtBrace: Boolean): List<FloraMessagePart> {
        val parts = mutableListOf<FloraMessagePart>()
        val text = StringBuilder()
        while (true) {
            val ch = peek()
            if (ch == null) {
                if (stopAtBrace) fail("unclosed case body")
                pushText(parts, text)
                return parts
            }
            when (ch) {
                '}' -> {
                    if (!stopAtBrace) fail("unexpected '}'")
                    bump()
                    pushText(parts, text)
                    return parts
                }
                '{' -> {
                    pushText(parts, text)
                    bump()
                    parts.add(parseArgument())
                }
                '<', '>' -> fail("markup is not allowed in messages")
                '#' -> {
                    if (!inPlural) fail("'#' is only allowed inside plural cases")
                    pushText(parts, text)
                    parts.add(FloraMessagePart.Pound)
                    bump()
                }
                else -> {
                    text.append(ch)
                    bump()
                }
            }
        }
    }

    private fun parseArgument(): FloraMessagePart {
        skipWs()
        val name = parseIdentifier()
        skipWs()
        if (peek() == '}') {
            bump()
            return FloraMessagePart.Placeholder(name)
        }
        expect(',')
        skipWs()
        val kind = parseIdentifier()
        val ordinal = when (kind) {
            "plural" -> false
            "selectordinal" -> true
            else -> fail(
                "unsupported argument type \"$kind\"; only plural/selectordinal are allowed",
            )
        }
        expect(',')
        skipWs()
        var offset = 0L
        if (startsWithKeyword("offset")) {
            parseIdentifier()
            expect(':')
            skipWs()
            offset = parseNumber()
            skipWs()
            if (peek() == ',') {
                bump()
                skipWs()
            }
        }
        val cases = sortedMapOf<String, List<FloraMessagePart>>()
        while (true) {
            skipWs()
            if (peek() == null) fail("unclosed plural argument")
            if (peek() == '}') {
                bump()
                break
            }
            val selector = parseSelector()
            skipWs()
            expect('{')
            val body = parseParts(inPlural = true, stopAtBrace = true)
            if (cases.put(selector, body) != null) {
                fail("duplicate selector \"$selector\"")
            }
        }
        if (!cases.containsKey("other")) {
            fail("plural/selectordinal requires an 'other' case")
        }
        return FloraMessagePart.Plural(name, ordinal, offset, cases)
    }

    private fun startsWithKeyword(keyword: String): Boolean {
        var index = pos
        for (expected in keyword) {
            if (index >= chars.size || chars[index] != expected) return false
            index += 1
        }
        val next = if (index < chars.size) chars[index] else null
        return next == null || !(next.isAsciiAlphanumeric() || next == '_')
    }

    private fun parseSelector(): String {
        if (peek() == '=') {
            bump()
            return "=${parseNumber()}"
        }
        val category = parseIdentifier()
        if (category !in ALLOWED_CATEGORIES) {
            fail(
                "unknown category \"$category\"; allowed: " +
                    ALLOWED_CATEGORIES.joinToString(", ", "[", "]") { "\"$it\"" },
            )
        }
        return category
    }

    private fun parseNumber(): Long {
        var value = 0L
        var digits = 0
        while (true) {
            val ch = peek() ?: break
            if (ch !in '0'..'9') break
            val digit = ch.digitToInt()
            value = value * 10 + digit
            if (value > UINT_MAX_VALUE) fail("number overflow")
            digits += 1
            pos += 1
        }
        if (digits == 0) fail("expected a number")
        return value
    }

    private fun parseIdentifier(): String {
        val first = peek() ?: fail("expected an identifier, got end of message")
        if (!(first.isAsciiLetter() || first == '_')) {
            fail("identifier must start with an ASCII letter or '_', got '$first'")
        }
        val name = StringBuilder()
        while (true) {
            val ch = peek() ?: break
            if (ch.isAsciiAlphanumeric() || ch == '_') {
                name.append(ch)
                pos += 1
            } else {
                break
            }
        }
        return name.toString()
    }

    private fun Char.isAsciiLetter(): Boolean = this in 'a'..'z' || this in 'A'..'Z'

    private fun Char.isAsciiAlphanumeric(): Boolean =
        isAsciiLetter() || this in '0'..'9'

    private companion object {
        val ALLOWED_CATEGORIES = listOf("zero", "one", "two", "few", "many", "other")
        const val UINT_MAX_VALUE = 4_294_967_295L
    }
}

private fun render(
    locale: FloraLocale,
    catalog: FloraCatalog,
    key: String,
    args: Map<String, String>,
): String {
    val parts = catalog[key] ?: throw FloraI18nError.MissingKey(key)
    val out = StringBuilder()
    renderParts(locale, parts, key, args, null, out)
    return out.toString()
}

private fun renderParts(
    locale: FloraLocale,
    parts: List<FloraMessagePart>,
    key: String,
    args: Map<String, String>,
    pluralValue: Double?,
    out: StringBuilder,
) {
    for (part in parts) {
        when (part) {
            is FloraMessagePart.Text -> out.append(part.text)
            FloraMessagePart.Pound -> {
                val value = pluralValue
                    ?: throw FloraI18nError.PoundOutsidePlural(key)
                out.append(formatFloraNumber(value))
            }
            is FloraMessagePart.Placeholder -> {
                val value = args[part.name]
                    ?: throw FloraI18nError.MissingPlaceholder(part.name, key)
                out.append(value)
            }
            is FloraMessagePart.Plural -> {
                val raw = args[part.varName]
                    ?: throw FloraI18nError.MissingPlaceholder(part.varName, key)
                val value = parseFloraNumber(raw)
                    ?: throw FloraI18nError.InvalidNumber(part.varName, key)
                val effective = value - part.offset.toDouble()
                val exactSelector = part.cases.keys.firstOrNull { selector ->
                    selector.startsWith("=") &&
                        selector.substring(1).toDoubleOrNull() == value
                }
                val body = exactSelector?.let { part.cases[it] }
                    ?: part.cases[floraPluralCategory(locale, part.ordinal, effective)]
                    ?: part.cases["other"]
                    ?: throw FloraI18nError.MissingKey(key)
                renderParts(locale, body, key, args, effective, out)
            }
        }
    }
}

private fun parseFloraNumber(raw: String): Double? {
    if (raw.isEmpty() || raw.any { it.isWhitespace() }) return null
    return raw.toDoubleOrNull()
}

/** Formats the effective `#` number like Rust `format_number`. */
internal fun formatFloraNumber(value: Double): String {
    if (value == 0.0) return "0"
    if (value.isNaN()) return "NaN"
    if (value.isInfinite()) return if (value > 0.0) "inf" else "-inf"
    if (value % 1.0 == 0.0 && abs(value) < 1e15) {
        return value.toLong().toString()
    }
    return BigDecimal.valueOf(value).stripTrailingZeros().toPlainString()
}

/** CLDR plural/ordinal category for the closed `en`/`ru`/`ar` set (mirrors Rust). */
internal fun floraPluralCategory(locale: FloraLocale, ordinal: Boolean, value: Double): String {
    val magnitude = abs(value)
    if (!magnitude.isFinite()) return "other"
    val integral = magnitude % 1.0 == 0.0
    if (ordinal) return ordinalCategory(locale, magnitude, integral)
    if (!integral) return "other"
    return when (locale) {
        FloraLocale.En -> if (magnitude == 1.0) "one" else "other"
        FloraLocale.Ru -> russianCategory(magnitude)
        FloraLocale.Ar -> arabicCategory(magnitude)
    }
}

private const val U64_MAX_AS_DOUBLE = 18_446_744_073_709_551_616.0

private fun mod10And100(value: Double): Pair<Int, Int> {
    if (value >= U64_MAX_AS_DOUBLE) {
        // Rust casts f64 to u64 with saturation: u64::MAX mod 10/100.
        return 5 to 15
    }
    val count = BigDecimal.valueOf(value).toBigInteger()
    return count.mod(BigInteger.TEN).toInt() to count.mod(BigInteger.valueOf(100)).toInt()
}

private fun russianCategory(value: Double): String {
    val (mod10, mod100) = mod10And100(value)
    return when {
        mod10 == 1 && mod100 != 11 -> "one"
        mod10 in 2..4 && mod100 !in 12..14 -> "few"
        mod10 == 0 || mod10 in 5..9 || mod100 in 11..14 -> "many"
        else -> "other"
    }
}

private fun arabicCategory(value: Double): String {
    if (value == 0.0) return "zero"
    if (value == 1.0) return "one"
    if (value == 2.0) return "two"
    val mod100 = mod10And100(value).second
    return when {
        mod100 in 3..10 -> "few"
        mod100 in 11..99 -> "many"
        else -> "other"
    }
}

private fun ordinalCategory(locale: FloraLocale, value: Double, integral: Boolean): String {
    if (locale != FloraLocale.En || !integral) return "other"
    val (mod10, mod100) = mod10And100(value)
    return when {
        mod10 == 1 && mod100 != 11 -> "one"
        mod10 == 2 && mod100 != 12 -> "two"
        mod10 == 3 && mod100 != 13 -> "few"
        else -> "other"
    }
}
