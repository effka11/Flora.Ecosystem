package social.flora.mobile.feature.feed

import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for `feed_compose` (profile mode Эфа/@effka) and
 * `feed_compose_menu` (community mode Flora Studio with the header menu open).
 * Any other debug fixture renders the same offline data when compose is opened
 * from a fixture feed; avatars stay D7 placeholders.
 */
object ComposeFixture {
    const val ViewerName: String = "Эфа"
    const val ViewerUsername: String = "effka"

    val FloraStudio = ComposeCommunity(
        communityId = "00000000-0000-4000-8000-000000000401",
        name = "Flora Studio",
        slug = "flora-studio",
    )

    val Aesthetics = ComposeCommunity(
        communityId = "00000000-0000-4000-8000-000000000402",
        name = "Aesthetics",
        slug = "aesthetics",
    )

    val viewer: ComposeViewer = ComposeViewer(
        displayName = ViewerName,
        username = ViewerUsername,
    )

    val ownedCommunities: List<ComposeCommunity> = listOf(FloraStudio, Aesthetics)

    /** Debug fixtures always render offline compose data. */
    fun isFixtureMode(fixture: FloraShellFixture): Boolean = fixture != FloraShellFixture.None

    /**
     * `feed_compose_menu` starts in the Flora Studio community mode with the
     * header menu open on the first frame; every other fixture starts on the
     * profile mode with the menu closed.
     */
    fun initialState(fixture: FloraShellFixture): ComposeUiState =
        if (fixture == FloraShellFixture.FeedComposeMenu) {
            ComposeUiState(
                modeId = composeCommunityModeId(FloraStudio.communityId),
                headerMenuOpen = true,
            )
        } else {
            ComposeUiState()
        }
}
