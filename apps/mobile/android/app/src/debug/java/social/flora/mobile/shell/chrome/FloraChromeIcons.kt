package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Flora glyphs drawn on the Compose classpath, so the chrome needs no icon
 * dependency beyond `material-icons-core`.
 *
 * Tab and sidebar paths are copied verbatim from the source:
 * `apps/mobile/components/tabbar/tab_bar_nav_icons.tsx` (feed, messages,
 * notifications, profile on a 24 viewport; music on 512) and
 * `apps/mobile/components/sidebar/sidebar_nav_icons.tsx` (people, communities,
 * settings). Menu, search, add, close and chevron are outline strokes that
 * approximate the Ionicons glyphs used by `tab_screen_search_header.tsx` on a
 * 24 viewport. The heart is Material's filled favorite glyph (Ionicons heart in
 * the source drawer). Comment, repost and the outlined heart are Feather-style
 * strokes that approximate the `chatbubble-outline`, `repeat-outline` and
 * `heart-outline` action glyphs of `components/post_card.tsx` (`18 dp`).
 */
internal object FloraChromeIcons {

    val Feed: ImageVector = filled("FloraTabFeed", FEED_HOME)

    val Music: ImageVector = filled("FloraTabMusic", MUSIC, viewport = 512f, fillType = PathFillType.EvenOdd)

    val Messages: ImageVector = filled("FloraTabMessages", MESSAGES)

    val Notifications: ImageVector = filled("FloraTabNotifications", NOTIFICATIONS)

    val Profile: ImageVector = filled("FloraTabProfile", PROFILE)

    val Menu: ImageVector = outlined("FloraMenu", "M4 7h16M4 12h16M4 17h16")

    val Search: ImageVector = outlined(
        "FloraSearch",
        "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14z",
        "M20.5 20.5l-4.2-4.2",
    )

    val Add: ImageVector = outlined("FloraAdd", "M12 5v14M5 12h14")

    val Close: ImageVector = outlined("FloraClose", "M6 6l12 12M18 6L6 18")

    val ChevronDown: ImageVector = outlined("FloraChevronDown", "M5 9l7 7 7-7")

    val People: ImageVector = filled("FloraDrawerPeople", PEOPLE_PIN)

    val Communities: ImageVector = filled(
        "FloraDrawerCommunities",
        COMMUNITIES_A,
        COMMUNITIES_B,
        viewport = 512f,
    )

    val Settings: ImageVector = filled("FloraDrawerSettings", SETTINGS_GEAR)

    val Heart: ImageVector = filled("FloraDrawerContribute", HEART)

    val Comment: ImageVector = outlined(
        "FloraFeedComment",
        "M21 11.5a8.5 8.5 0 0 1-8.5 8.5 8.4 8.4 0 0 1-3.8-.9L3 21l1.9-5.7a8.4 8.4 0 0 1-.9-3.8 8.5 8.5 0 0 1 8.5-8.5h.5a8.5 8.5 0 0 1 8 8v.5z",
    )

    val Repost: ImageVector = outlined(
        "FloraFeedRepost",
        "M17 1l4 4-4 4",
        "M3 11V9a4 4 0 0 1 4-4h14",
        "M7 23l-4-4 4-4",
        "M21 13v2a4 4 0 0 1-4 4H3",
    )

    val HeartOutline: ImageVector = outlined(
        "FloraFeedHeart",
        "M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z",
    )

    val Check: ImageVector = outlined("FloraCheck", "M5 13l4 4L19 7")

    private fun filled(
        name: String,
        vararg pathData: String,
        viewport: Float = 24f,
        fillType: PathFillType = PathFillType.NonZero,
    ): ImageVector {
        val builder = ImageVector.Builder(name, 24.dp, 24.dp, viewport, viewport)
        pathData.forEach { data ->
            builder.addPath(
                pathData = addPathNodes(data),
                pathFillType = fillType,
                fill = SolidColor(Color.Black),
            )
        }
        return builder.build()
    }

    private fun outlined(name: String, vararg pathData: String): ImageVector {
        val builder = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        pathData.forEach { data ->
            builder.addPath(
                pathData = addPathNodes(data),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        return builder.build()
    }
}

private const val FEED_HOME = "M12 2L2 10v12h7v-6h6v6h7V10L12 2z"

private const val MESSAGES =
    "M19 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h3l2.5 4.5 2.5-4.5H19a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2z"

private const val NOTIFICATIONS =
    "M12 22c1.1 0 2-.9 2-2h-4c0 1.1.89 2 2 2zm6-6v-5c0-3.07-1.64-5.64-4.5-6.32V4c0-.83-.67-1.5-1.5-1.5s-1.5.67-1.5 1.5v.68C7.63 5.36 6 7.92 6 11v5l-2 2v1h16v-1l-2-2z"

private const val PROFILE =
    "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z"

private const val MUSIC =
    "M 429.5,-0.5 C 433.5,-0.5 437.5,-0.5 441.5,-0.5C 445.479,1.31481 448.312,4.31481 450,8.5C 450.667,125.167 450.667,241.833 450,358.5C 445.141,385.385 430.307,404.552 405.5,416C 370.58,428.312 340.746,420.812 316,393.5C 299.166,369.676 295.833,344.01 306,316.5C 325.33,279.588 355.497,265.421 396.5,274C 404.672,276.669 412.172,280.502 419,285.5C 419.833,232.83 419.667,180.164 418.5,127.5C 349.539,153.765 280.539,179.932 211.5,206C 210.988,288.466 210.154,370.966 209,453.5C 199.92,485.083 179.42,504.417 147.5,511.5C 139.5,511.5 131.5,511.5 123.5,511.5C 92.018,504.523 71.518,485.523 62,454.5C 55.3383,414.657 69.8383,385.49 105.5,367C 131.726,357.28 156.392,360.113 179.5,375.5C 180.005,282.421 180.838,189.421 182,96.5C 183.765,93.527 186.265,91.3604 189.5,90C 269.715,60.0993 349.715,29.9326 429.5,-0.5 Z"

private const val PEOPLE_PIN =
    "M12 2C8.13 2 5 5.13 5 9c0 5.25 7 13 7 13s7-7.75 7-13c0-3.87-3.13-7-7-7zm0 9.5a2.5 2.5 0 1 1 0-5 2.5 2.5 0 0 1 0 5z"

private const val COMMUNITIES_A =
    "m 468.5,-0.5 c 10.182,15.7071 17.682,32.7071 22.5,51 14.82,49.839 18.82,100.505 12,152 -6.136,38.781 -23.636,71.281 -52.5,97.5 -9.791,8.726 -20.125,16.726 -31,24 -20.012,11.674 -40.346,22.841 -61,33.5 -5.047,-17.639 -8.68359,-31.79237 -16.30359,-48.48637 C 339.86777,303.31115 331.667,290.833 331.5,290.5 c 9.47518,-15.50394 38.41171,-12.81385 111.45787,-132.58612 0.50434,-0.89875 1.00561,-1.7994 1.5038,-2.70195 4.03394,-7.30798 7.86648,-14.74043 11.4962,-22.29805 0.671,-5.644 -1.829,-8.977 -7.5,-10 -2.714,0.44 -4.88,1.774 -6.5,4 -15.271,29.414 -33.105,57.081 -53.5,83 -25.19441,31.18979 -32.32882,38.7519 -66.95787,66.58612 -13.701,-16.698 -29.367,-31.365 -47,-44 7.594,-19.09 18.927,-35.59 34,-49.5 28.25,-22.246 55.917,-45.246 83,-69 20.072,-18.7261 37.906,-39.2261 53.5,-61.5 10.063,-16.3586 23.5,-53 23.5,-53 z"

private const val COMMUNITIES_B =
    "m 343.5,511.5 c -0.131,-0.003 -6.05445,-1.45517 -7,-6.5 C 341.493,447.648 320.74463,394.69938 282.62548,352.56801 257.38782,325.52523 224.85509,308.94062 194.5,286 159.954,259.123 115.91525,238.95695 87.128253,205.83395 c -8.9478,-4.274 -13.1145,-1.44 -12.5,8.5 1.6667,2.333 3.3333,4.667 5,7 C 111.66125,256.37295 158.867,278.373 196.5,307 c 28.6749,21.53576 43.3548,27.8791 70.21437,54.93494 C 307.44723,410.21666 322.915,454.58 322.5,491.5 305.571,477.862 286.904,467.029 266.5,459 232.891,448.514 199.224,438.181 165.5,428 132.779,416.312 102.779,399.979 75.5,379 59.1627,363.179 46.6627,344.679 38,323.5 23.0021,285.508 13.3355,246.175 9,205.5 4.93041,170.273 3.59708,134.939 5,99.5 c 0.54659,-14.4663 2.21326,-28.7997 5,-43 6.712144,-32.483659 -7.5907512,-10.117391 49,58 30.49,30.814 64.657,56.647 102.5,77.5 33.657,17.829 67.657,35.162 102,52 42.174,28.24 68.674,67.407 79.5,117.5 11.123,49.974 11.29,99.974 0.5,150 z"

private const val SETTINGS_GEAR =
    "M19.14 12.94c.04-.31.06-.63.06-.94 0-.31-.02-.63-.06-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.04.31-.06.63-.06.94s.02.63.06.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.04.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"

private const val HEART =
    "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z"
