package social.flora.mobile.feature.people

/**
 * Deterministic preview rows matching the RN visual-parity baseline for the
 * `people` surface. Used only with the debug extra `flora_shell_fixture=people`;
 * the real API path stays default. Avatars render as initials in the fixture
 * (the RN baseline photo is declared dynamic content, D7).
 */
object PeopleFixture {
    private val recommended: List<PeopleUser> = listOf(
        PeopleUser(
            username = "enalskiy",
            displayName = "Алексей",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001001",
            isOnline = false,
        ),
        PeopleUser(
            username = "271476",
            displayName = "271476",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001002",
            isOnline = false,
        ),
        PeopleUser(
            username = "omnyx",
            displayName = "Alex",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001003",
            isOnline = false,
        ),
        PeopleUser(
            username = "okhsunrog",
            displayName = "Danila Gornushko",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001004",
            isOnline = false,
        ),
        PeopleUser(
            username = "exen",
            displayName = "exen",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001005",
            isOnline = false,
        ),
        PeopleUser(
            username = "hellizart",
            displayName = "Hellizart",
            avatarUuid = null,
            followerCount = 0,
            isFollowing = false,
            accountBlocked = false,
            userUuid = "00000000-0000-4000-8000-000000001006",
            isOnline = false,
        ),
    )

    fun recommended(): List<PeopleUser> = recommended

    /** Applies the search query the same way the API does. */
    fun search(query: String): List<PeopleUser> {
        val needle = query.trim().lowercase()
        if (needle.isEmpty()) return emptyList()
        return recommended.filter { user ->
            user.displayName.lowercase().contains(needle) ||
                user.username.lowercase().contains(needle)
        }
    }
}
