package social.flora.mobile.feature.people

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraStrings

class PeopleLogicTest {

    private val ruStrings = object : FloraStrings {
        override fun get(key: String, args: Map<String, String>): String = when (key) {
            "mobile.people.followers" -> "${args["count"]} подписчиков"
            else -> key
        }
    }

    @Test
    fun `parsePeopleUsersList reads arrays, wrappers, pascal fallbacks and handles`() {
        val array = Json.parseToJsonElement(
            """
            [
              {"username":"@enalskiy","displayName":"Алексей","avatarUuid":"a1","followerCount":3,
               "isFollowing":true,"accountBlocked":false,"userUuid":"u1","isOnline":true},
              {"Username":"271476","followersCount":7},
              {"userUuid":"no-handle"},
              {"username":"@@exen","displayName":"","followerCount":0}
            ]
            """.trimIndent(),
        )
        val items = parsePeopleUsersList(array)
        assertEquals(3, items.size)
        assertEquals(
            PeopleUser(
                username = "enalskiy",
                displayName = "Алексей",
                avatarUuid = "a1",
                followerCount = 3,
                isFollowing = true,
                accountBlocked = false,
                userUuid = "u1",
                isOnline = true,
            ),
            items[0],
        )
        assertEquals("271476", items[1].username)
        assertEquals("271476", items[1].displayName)
        assertEquals(7, items[1].followerCount)
        assertFalse(items[1].isFollowing)
        assertNull(items[1].avatarUuid)
        assertEquals("exen", items[2].username)
        assertEquals("exen", items[2].displayName)

        val wrapped = parsePeopleUsersList(
            Json.parseToJsonElement("""{"items":[{"username":"alice"}]}"""),
        )
        assertEquals(listOf("alice"), wrapped.map { it.username })
        val pascalWrapped = parsePeopleUsersList(
            Json.parseToJsonElement("""{"Items":[{"username":"bob"}]}"""),
            fallbackFollowing = true,
        )
        assertEquals(listOf("bob"), pascalWrapped.map { it.username })
        assertTrue(pascalWrapped.single().isFollowing)
        assertTrue(parsePeopleUsersList(null).isEmpty())
        assertTrue(parsePeopleUsersList(Json.parseToJsonElement("\"text\"")).isEmpty())
    }

    @Test
    fun `profileInitials follows the RN display name and handle rules`() {
        assertEquals("АЛ", profileInitials("Алексей", "enalskiy"))
        assertEquals("27", profileInitials("271476", "271476"))
        assertEquals("AL", profileInitials("Alex", "omnyx"))
        assertEquals("DA", profileInitials("Danila Gornushko", "okhsunrog"))
        assertEquals("EX", profileInitials("exen", "exen"))
        assertEquals("A?", profileInitials("A", "___"))
        assertEquals("AE", profileInitials("A", "enalskiy"))
        assertEquals("AB", profileInitials("", "@@ab"))
        assertEquals("?", profileInitials(" ", "x"))
        assertEquals("?", profileInitials("", "___"))
        assertEquals("?", profileInitials("", ""))
    }

    @Test
    fun `formatFollowers keeps the russian grouping and wording`() {
        assertEquals("0 подписчиков", formatFollowers(0, ruStrings))
        assertEquals("1 подписчиков", formatFollowers(1, ruStrings))
        val grouped = formatFollowers(1234, ruStrings).replace('\u00A0', ' ').replace('\u202F', ' ')
        assertEquals("1 234 подписчиков", grouped)
    }

    @Test
    fun `fixture mirrors the baseline rows and searches by name or handle`() {
        val rows = PeopleFixture.recommended()
        assertEquals(6, rows.size)
        assertEquals(
            listOf("Алексей", "271476", "Alex", "Danila Gornushko", "exen", "Hellizart"),
            rows.map { it.displayName },
        )
        assertEquals(
            listOf("enalskiy", "271476", "omnyx", "okhsunrog", "exen", "hellizart"),
            rows.map { it.username },
        )
        assertTrue(rows.all { it.followerCount == 0 && !it.isFollowing && !it.accountBlocked })
        assertEquals(listOf("omnyx"), PeopleFixture.search("  ALEX ").map { it.username })
        assertEquals(listOf("omnyx"), PeopleFixture.search("omny").map { it.username })
        assertEquals(listOf("271476"), PeopleFixture.search("271").map { it.username })
        assertTrue(PeopleFixture.search("").isEmpty())
        assertTrue(PeopleFixture.search("nobody").isEmpty())
    }
}
