package social.flora.i18n

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraI18nTest {
    private val i18nDir: File
        get() {
            val path = System.getProperty("floraI18nDir")
                ?: error("floraI18nDir system property is not set")
            return File(path)
        }

    private val shippedLocales = listOf("en", "ru", "ar")

    private fun loadShippedCatalogs(): MutableMap<String, MutableMap<String, List<FloraMessagePart>>> {
        val catalogs = mutableMapOf<String, MutableMap<String, List<FloraMessagePart>>>()
        for (locale in shippedLocales) {
            val docs = FloraI18nLoader.readLocaleDirectory(i18nDir, locale)
            catalogs[locale] = FloraI18n.parseCatalogs(docs).toMutableMap()
        }
        return catalogs
    }

    private fun errorName(error: FloraI18nError): String = when (error) {
        is FloraI18nError.Catalog -> "Catalog"
        is FloraI18nError.MissingKey -> "MissingKey"
        is FloraI18nError.MissingPlaceholder -> "MissingPlaceholder"
        is FloraI18nError.InvalidNumber -> "InvalidNumber"
        is FloraI18nError.PoundOutsidePlural -> "PoundOutsidePlural"
    }

    @Test
    fun formatterMatchesRustParityFixture() {
        val fixture = Json.parseToJsonElement(
            File(i18nDir, "parity_samples.json").readText(Charsets.UTF_8),
        ).jsonObject
        val fixtureMessages = fixture.getValue("messages").jsonObject
        val catalogs = loadShippedCatalogs()
        for ((key, byLocaleElement) in fixtureMessages) {
            val byLocale = byLocaleElement.jsonObject
            for ((locale, sourceElement) in byLocale) {
                val source = sourceElement.jsonPrimitive.contentOrNull ?: continue
                val target = catalogs[locale]
                    ?: error("fixture references unsupported locale $locale")
                val parts = FloraI18n.parseMessage(key, source)
                check(target.put(key, parts) == null) { "fixture key $key collides with shipped key" }
            }
        }
        val i18n = FloraI18n(catalogs)

        for (element in fixture.getValue("samples").jsonArray) {
            val sample = element.jsonObject
            val locale = sample.getValue("locale").jsonPrimitive.content
            val key = sample.getValue("key").jsonPrimitive.content
            val expected = sample.getValue("expected").jsonPrimitive.content
            val args = sample["args"]?.jsonObject?.mapValues { (_, value) ->
                value.jsonPrimitive.content
            }.orEmpty()
            val actual = i18n.format(locale, key, args)
            assertEquals("$locale $key $args", expected, actual)
        }

        for (element in fixture.getValue("errors").jsonArray) {
            val sample = element.jsonObject
            val locale = sample.getValue("locale").jsonPrimitive.content
            val key = sample.getValue("key").jsonPrimitive.content
            val expected = sample.getValue("error").jsonPrimitive.content
            val args = sample["args"]?.jsonObject?.mapValues { (_, value) ->
                value.jsonPrimitive.content
            }.orEmpty()
            val error = assertThrows(FloraI18nError::class.java) {
                i18n.format(locale, key, args)
            }
            assertEquals("$locale $key $args", expected, errorName(error))
        }
    }

    @Test
    fun shippedDirectoryLoadsAndRendersAllLocales() {
        val i18n = FloraI18nLoader.fromDirectory(i18nDir)
        assertEquals("Feed", i18n.format("en", "mobile.shell.tab.feed"))
        assertEquals("Лента", i18n.format("ru", "mobile.shell.tab.feed"))
        assertEquals("الخلاصة", i18n.format("ar", "mobile.shell.tab.feed"))
        assertEquals("41 участник", i18n.format("ru", "mobile.messages.members_count", mapOf("count" to "41")))
        assertThrows(FloraI18nError.MissingKey::class.java) {
            i18n.format("ru", "mobile.does.not.exist")
        }
    }

    @Test
    fun mobileCatalogsShareKeysPlaceholdersAndCldrCategories() {
        val parsed = shippedLocales.associateWith { locale ->
            FloraI18n.parseCatalog(
                File(i18nDir, "$locale/mobile.json").readText(Charsets.UTF_8),
            )
        }
        val reference = parsed.getValue("en")
        assertTrue(reference.isNotEmpty())

        for (locale in listOf("ru", "ar")) {
            val localized = parsed.getValue(locale)
            assertEquals("$locale key set", reference.keys, localized.keys)
            for ((key, enParts) in reference) {
                val enFacts = FloraI18n.facts(enParts)
                val facts = FloraI18n.facts(localized.getValue(key))
                assertEquals("$locale $key placeholders", enFacts.placeholders, facts.placeholders)
            }
        }

        val requiredCategories = mapOf(
            "en" to setOf("one", "other"),
            "ru" to setOf("one", "few", "many", "other"),
            "ar" to setOf("zero", "one", "two", "few", "many", "other"),
        )
        for ((locale, catalog) in parsed) {
            val required = requiredCategories.getValue(locale)
            for ((key, parts) in catalog) {
                val facts = FloraI18n.facts(parts)
                for ((variable, categories) in facts.pluralCategories) {
                    assertTrue(
                        "$locale $key plural $variable: $categories missing ${required - categories}",
                        categories.containsAll(required),
                    )
                }
            }
        }
    }

    @Test
    fun rejectsConstructsOutsideTheClosedMf1Subset() {
        val rejected = listOf(
            "{kind, select, a {A} other {B}}" to "unsupported argument type",
            "{count, number}" to "unsupported argument type",
            "{d, date}" to "unsupported argument type",
            "{t, time}" to "unsupported argument type",
            "<b>bold</b>" to "markup",
            "text # text" to "only allowed inside plural",
            "{count, plural, one {# one}}" to "'other' case",
            "{count, plural, lots {# many} other {#}}" to "unknown category",
            "{count, plural, one {#} other {#}" to "unclosed plural argument",
            "{count, plural, one {#} one {#} other {#}}" to "duplicate selector",
        )
        for ((message, needle) in rejected) {
            val error = assertThrows(FloraI18nError.Catalog::class.java) {
                FloraI18n.parseMessage("k", message)
            }
            assertTrue(
                "$message: ${error.message}",
                error.message.orEmpty().contains(needle),
            )
        }
    }

    @Test
    fun missingArgumentsAndBadNumbersAreErrors() {
        val plural = FloraI18n.parseMessage(
            "k",
            "{count, plural, one {# item} other {# items}}",
        )
        val i18n = FloraI18n(mapOf("en" to mapOf("k" to plural)))
        assertThrows(FloraI18nError.MissingKey::class.java) {
            i18n.format("en", "absent")
        }
        assertThrows(FloraI18nError.MissingPlaceholder::class.java) {
            i18n.format("en", "k")
        }
        assertThrows(FloraI18nError.InvalidNumber::class.java) {
            i18n.format("en", "k", mapOf("count" to "many"))
        }

        val stray = FloraI18n(
            mapOf("en" to mapOf("k" to listOf(FloraMessagePart.Pound))),
        )
        assertThrows(FloraI18nError.PoundOutsidePlural::class.java) {
            stray.format("en", "k")
        }

        assertThrows(FloraI18nError.Catalog::class.java) {
            FloraI18n.parseCatalogs(listOf("""{"a":"A"}""", """{"a":"B"}"""))
        }
        assertThrows(FloraI18nError.Catalog::class.java) {
            FloraI18n.parseCatalog("""{"a": 1}""")
        }
    }

    @Test
    fun fallbackIsLimitedToRussianAndUsesEnglishRules() {
        val en = FloraI18n.parseMessage(
            "k",
            "{count, plural, one {# item} other {# items}}",
        )
        val i18n = FloraI18n(
            mapOf(
                "en" to mapOf("k" to en),
                "ru" to emptyMap(),
                "ar" to emptyMap(),
            ),
        )
        assertEquals("1 item", i18n.format("ru", "k", mapOf("count" to "1")))
        assertEquals("2 items", i18n.format("ru", "k", mapOf("count" to "2")))
        assertThrows(FloraI18nError.MissingKey::class.java) {
            i18n.format("ar", "k", mapOf("count" to "1"))
        }
    }

    @Test
    fun localeMetadataMatchesRust() {
        assertEquals(FloraLocale.En, FloraLocale.fromLanguageTag("en-US"))
        assertEquals(FloraLocale.Ru, FloraLocale.fromLanguageTag("ru-RU"))
        assertEquals(FloraLocale.Ar, FloraLocale.fromLanguageTag("ar_EG"))
        assertTrue(isRtl("ar"))
        assertFalse(isRtl("ru"))
        assertEquals(FloraLocale.Ru, FloraLocale.negotiate("ru-RU,ru;q=0.9,en;q=0.8"))
        assertEquals(FloraLocale.Ar, FloraLocale.negotiate("ar;q=0.9,ru;q=0.8"))
        assertEquals(FloraLocale.En, FloraLocale.negotiate("de-DE,fr;q=0.5"))
        assertEquals(FloraLocale.En, FloraLocale.negotiate("ru;q=0,en;q=0.1"))
    }
}
