package social.flora.mobile.feature.notifications

import java.util.Locale
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraStrings

class NotificationsLogicTest {

    private val ruStrings = object : FloraStrings {
        private val values = mapOf(
            "mobile.notifications.time.now" to "сейчас",
            "mobile.notifications.time.minutes_ago" to "{count} мин назад",
            "mobile.notifications.time.hours_ago" to "{count} ч назад",
            "mobile.notifications.time.yesterday" to "вчера",
            "mobile.notifications.time.days_ago" to "{count} д назад",
        )

        override fun get(key: String, args: Map<String, String>): String {
            val template = values[key] ?: return key
            return args.entries.fold(template) { acc, (name, value) ->
                acc.replace("{$name}", value)
            }
        }
    }

    @Test
    fun `parseNotifications reads arrays and object wrappers with pascal case fallback`() {
        val array = Json.parseToJsonElement(
            """
            [
              {"notificationUuid":"u1","type":"like","category":"social","text":"liked",
               "createdAt":"2025-11-16T12:00:00Z","isRead":false,"postUuid":"p1"},
              {"text":"missing uuid"},
              {"NotificationUuid":"u2","Type":"app_update","Category":"Developer",
               "Text":"Новая версия Android - 0.15.0-alpha","CreatedAt":"2025-11-08T12:00:00Z",
               "IsRead":true}
            ]
            """.trimIndent(),
        )
        val items = parseNotifications(array)
        assertEquals(2, items.size)
        assertEquals(
            NotificationItem(
                uuid = "u1",
                type = "like",
                category = "social",
                text = "liked",
                createdAt = "2025-11-16T12:00:00Z",
                isRead = false,
                postUuid = "p1",
                commentUuid = null,
            ),
            items[0],
        )
        assertEquals("app_update", items[1].type)
        assertEquals("developer", items[1].category)
        assertTrue(items[1].isRead)

        val wrapped = parseNotifications(
            Json.parseToJsonElement("""{"items":[{"notificationUuid":"u3"}]}"""),
        )
        assertEquals(listOf("u3"), wrapped.map { it.uuid })
        val pascalWrapped = parseNotifications(
            Json.parseToJsonElement("""{"Items":[{"notificationUuid":"u4"}]}"""),
        )
        assertEquals(listOf("u4"), pascalWrapped.map { it.uuid })
        assertTrue(parseNotifications(null).isEmpty())
        assertTrue(parseNotifications(Json.parseToJsonElement("\"text\"")).isEmpty())
    }

    @Test
    fun `parseIsoMillis accepts utc and offset timestamps and rejects garbage`() {
        val utc = parseIsoMillis("2025-11-16T12:00:00Z")
        val offset = parseIsoMillis("2025-11-16T15:00:00+03:00")
        val millis = parseIsoMillis("2025-11-16T12:00:00.000Z")
        assertEquals(utc, offset)
        assertEquals(utc, millis)
        assertNull(parseIsoMillis(""))
        assertNull(parseIsoMillis("not-a-date"))
    }

    @Test
    fun `formatNotificationTime follows RN thresholds in russian`() {
        val ru = Locale.forLanguageTag("ru")
        val now = parseIsoMillis("2026-12-24T12:00:00Z")!!
        assertEquals(
            "сейчас",
            formatNotificationTime("2026-12-24T11:59:40Z", now, ruStrings, ru),
        )
        assertEquals(
            "5 мин назад",
            formatNotificationTime("2026-12-24T11:55:00Z", now, ruStrings, ru),
        )
        assertEquals(
            "2 ч назад",
            formatNotificationTime("2026-12-24T10:00:00Z", now, ruStrings, ru),
        )
        assertEquals(
            "вчера",
            formatNotificationTime("2026-12-23T08:00:00Z", now, ruStrings, ru),
        )
        assertEquals(
            "3 д назад",
            formatNotificationTime("2026-12-21T10:00:00Z", now, ruStrings, ru),
        )
        assertEquals(
            "16 нояб.",
            formatNotificationTime("2025-11-16T12:00:00Z", now, ruStrings, ru),
        )
        assertEquals("", formatNotificationTime("garbage", now, ruStrings, ru))
    }

    @Test
    fun `isUpdateInstalled compares core and prerelease like RN app links`() {
        assertTrue(isUpdateInstalled("Новая версия Android - 0.15.0-alpha", "0.16.0-alpha"))
        assertTrue(isUpdateInstalled("Новая версия Android - 0.16.0-alpha", "0.16.0-alpha"))
        assertFalse(isUpdateInstalled("Новая версия Android - 0.17.0-alpha", "0.16.0-alpha"))
        assertTrue(isUpdateInstalled("Новая версия Android - 0.6.0-test", "0.6.0"))
        assertFalse(isUpdateInstalled("Новая версия Android - 0.6.0", "0.6.0-test"))
        assertTrue(isUpdateInstalled("Новая версия Android - 0.6.0-test", "0.6.0-test2"))
        assertFalse(isUpdateInstalled("Обновление без версии", "0.16.0-alpha"))
        assertEquals("0.15.0-alpha", parseAppUpdateVersion("Новая версия Android - 0.15.0-alpha"))
        assertNull(parseAppUpdateVersion("Android без дефиса"))
    }

    @Test
    fun `fixture list filters by category and search and is fully read`() {
        val all = NotificationsFixture.list("all", "")
        assertEquals(6, all.size)
        assertTrue(all.all { it.isRead })
        assertEquals(3, NotificationsFixture.list("developer", "").size)
        assertEquals(3, NotificationsFixture.list("social", "").size)
        assertEquals(
            listOf("Mike ответил(а) в обсуждении"),
            NotificationsFixture.list("social", "  mike ").map { it.text },
        )
        assertTrue(NotificationsFixture.list("developer", "Void").isEmpty())
    }
}
