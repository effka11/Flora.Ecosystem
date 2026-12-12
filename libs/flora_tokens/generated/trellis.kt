// Generated from design/layout SoT by flora-tokens; do not edit.

package social.flora.tokens

object FloraTrellis {
    data class Box(
        val platform: String,
        val surface: String,
        val id: String,
        val kind: String,
        val anchorLeft: Int?,
        val anchorTop: Int?,
        val anchorRight: Int?,
        val anchorBottom: Int?,
        val sizeWidth: Int?,
        val sizeHeight: Int?,
        val gap: Int,
        val repeatAxis: String?,
        val repeatItem: String?,
        val repeatItemH: Int?,
        val repeatGap: Int?,
        val repeatFill: Boolean?,
        val nudgeLeft: Int,
        val nudgeTop: Int,
        val nudgeRight: Int,
        val nudgeBottom: Int,
        val cellsLeft: Int?,
        val cellsTop: Int?,
        val cellsRight: Int?,
        val cellsBottom: Int?,
    )

    val boxes: List<Box> = listOf(
        Box("web", "feed", "title", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "feed", "intro", "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "feed", "compose", "content", 48, 23, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 23, 335, 27),
        Box("web", "feed", "list", "container", 48, 31, 48, null, null, 148, 0, "y", "post", 28, 2, false, 0, 0, 0, 0, 48, 31, 335, 178),
        Box("web", "feed", "post", "content", 0, null, 0, null, null, 28, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "feed", "pagination", "content", 48, 181, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 181, 335, 186),
        Box("web", "profile_username", "avatar", "content", 48, 3, null, null, 24, 12, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 71, 14),
        Box("web", "profile_username", "title", "content", 48, 18, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 18, 335, 26),
        Box("web", "profile_username", "handle", "content", 48, 30, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 30, 335, 34),
        Box("web", "profile_username", "bio", "content", 48, 38, 48, null, null, 7, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 38, 335, 44),
        Box("web", "profile_username", "posts_heading", "content", 48, 48, 48, null, null, 8, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 48, 335, 55),
        Box("web", "profile_username", "list", "container", 48, 59, 48, null, null, 88, 0, "y", "profile_post", 16, 2, false, 0, 0, 0, 0, 48, 59, 335, 146),
        Box("web", "profile_username", "profile_post", "content", 0, null, 0, null, null, 16, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
        Box("web", "profile_username", "back", "content", 48, 159, 48, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 159, 335, 164),
        Box("web", "rules", "title", "content", 48, 3, 48, null, null, 9, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 3, 335, 11),
        Box("web", "rules", "intro", "content", 48, 15, 48, null, null, 5, 0, null, null, null, null, null, 0, 0, 0, 0, 48, 15, 335, 19),
        Box("web", "rules", "list", "container", 48, 23, 48, null, null, 156, 0, "y", "rule", 6, 1, false, 0, 0, 0, 0, 48, 23, 335, 178),
        Box("web", "rules", "rule", "content", 0, null, 0, null, null, 6, 0, null, null, null, null, null, 0, 0, 0, 0, null, null, null, null),
    )
}
