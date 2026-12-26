package social.flora.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraThemeId
import social.flora.i18n.FloraFallbackStrings
import social.flora.i18n.FloraI18nLoader
import social.flora.i18n.FloraI18nStrings
import social.flora.i18n.FloraStrings
import social.flora.i18n.format

class FloraStringsTest {

    private val i18nDir: File
        get() {
            val path = System.getProperty("floraI18nDir")
                ?: error("floraI18nDir system property is not set")
            return File(path)
        }

    private fun i18nStrings(locale: String): FloraStrings {
        val i18n = FloraI18nLoader.fromDirectory(i18nDir)
        return FloraI18nStrings(i18n, locale)
    }

    @Test
    fun `fallback strings return the key unchanged`() {
        assertEquals("mobile.shell.tab.feed", FloraFallbackStrings.get("mobile.shell.tab.feed"))
        assertEquals(
            "mobile.does.not.exist",
            FloraFallbackStrings.get("mobile.does.not.exist", mapOf("a" to "b")),
        )
        assertEquals("plain.key", FloraFallbackStrings.format("plain.key", "a" to "b"))
    }

    @Test
    fun `i18n backed strings format tab drawer and theme keys`() {
        val ru = i18nStrings("ru")
        val en = i18nStrings("en")
        val ar = i18nStrings("ar")

        assertEquals("Лента", ru.get("mobile.shell.tab.feed"))
        assertEquals("Feed", en.get("mobile.shell.tab.feed"))
        assertEquals("الخلاصة", ar.get("mobile.shell.tab.feed"))
        assertEquals("Сообщения", ru.get("mobile.shell.tab.messages"))
        assertEquals("Люди", ru.get("mobile.people.title"))
        assertEquals("Сообщества", ru.get("mobile.communities.title"))
        assertEquals("Настройки", ru.get("mobile.settings.title"))
        assertEquals("Помощь проекту", ru.get("mobile.contribute.title"))
        assertEquals("Аккаунт", ru.get("mobile.settings.section.account"))

        assertEquals("41 участник", ru.get("mobile.messages.members_count", mapOf("count" to "41")))
        assertEquals("41 участник", ru.format("mobile.messages.members_count", "count" to "41"))
    }

    @Test
    fun `theme ids resolve localized labels and descriptions`() {
        val ru = i18nStrings("ru")
        val en = i18nStrings("en")
        for (themeId in FloraThemeId.entries) {
            assertTrue(ru.get(themeId.labelKey).isNotBlank())
            assertTrue(ru.get(themeId.descriptionKey).isNotBlank())
            assertTrue(en.get(themeId.labelKey).isNotBlank())
            assertTrue(en.get(themeId.descriptionKey).isNotBlank())
        }
        assertEquals("Тёмная", ru.get(FloraThemeId.DARK.labelKey))
        assertEquals(
            "Нейтральный чёрный и холодное серебро",
            ru.get(FloraThemeId.DARK.descriptionKey),
        )
        assertEquals("Светлая", ru.get(FloraThemeId.LIGHT.labelKey))
        assertEquals("Flora (старая)", ru.get(FloraThemeId.FLORA.labelKey))
    }

    @Test
    fun `missing keys do not degrade to empty strings`() {
        val ru = i18nStrings("ru")
        assertThrows(Throwable::class.java) {
            ru.get("mobile.does.not.exist")
        }
    }

    @Test
    fun `tab and drawer label records route by tab and item`() {
        val tabLabels = FloraTabLabels(
            feed = "Feed",
            music = "Music",
            messages = "Messages",
            notifications = "Notifications",
            profile = "Profile",
        )
        assertEquals("Feed", tabLabels.labelFor(FloraTab.FEED))
        assertEquals("Music", tabLabels.labelFor(FloraTab.MUSIC))
        assertEquals("Messages", tabLabels.labelFor(FloraTab.MESSAGES))
        assertEquals("Notifications", tabLabels.labelFor(FloraTab.NOTIFICATIONS))
        assertEquals("Profile", tabLabels.labelFor(FloraTab.PROFILE))

        val drawerLabels = FloraDrawerLabels(
            people = "People",
            communities = "Communities",
            settings = "Settings",
            contribute = "Contribute",
            account = "Account",
        )
        assertEquals("People", drawerLabels.labelFor(FloraDrawerItem.PEOPLE))
        assertEquals("Communities", drawerLabels.labelFor(FloraDrawerItem.COMMUNITIES))
        assertEquals("Settings", drawerLabels.labelFor(FloraDrawerItem.SETTINGS))
        assertEquals("Contribute", drawerLabels.labelFor(FloraDrawerItem.CONTRIBUTE))
    }
}
