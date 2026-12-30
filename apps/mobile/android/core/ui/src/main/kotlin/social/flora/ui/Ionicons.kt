package social.flora.ui

import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp

/**
 * Ionicons glyph map and font bundled from the Expo/RN client so native icons
 * match the RN `@expo/vector-icons` glyphs 1:1 (generated from Ionicons.ttf).
 */
object Ionicons {
    val FontFamily: FontFamily = FontFamily(
        Font(resId = R.font.ionicons, weight = FontWeight.Normal),
    )

    val glyphs: Map<String, Int> = mapOf(
        "add" to 61699,
        "add-circle-outline" to 61701,
        "airplane-outline" to 61706,
        "alert" to 61714,
        "alert-circle-outline" to 61716,
        "analytics" to 61723,
        "archive" to 61732,
        "archive-outline" to 61733,
        "arrow-redo-outline" to 61757,
        "arrow-undo" to 61759,
        "arrow-undo-outline" to 61763,
        "arrow-up-outline" to 61769,
        "at" to 61771,
        "attach-outline" to 61778,
        "ban" to 61801,
        "body" to 61855,
        "book-outline" to 61862,
        "bookmark-outline" to 61865,
        "briefcase-outline" to 61874,
        "browsers" to 61876,
        "business" to 61894,
        "cafe-outline" to 61898,
        "calendar" to 61903,
        "camera" to 61915,
        "chatbox-outline" to 61967,
        "checkmark" to 61981,
        "checkmark-circle" to 61982,
        "checkmark-circle-outline" to 61983,
        "chevron-back" to 61993,
        "chevron-down" to 62002,
        "chevron-forward" to 62011,
        "close" to 62026,
        "close-circle-outline" to 62028,
        "close-outline" to 62030,
        "cloud-download-outline" to 62040,
        "code" to 62056,
        "construct-outline" to 62087,
        "copy-outline" to 62096,
        "create" to 62098,
        "create-outline" to 62099,
        "desktop" to 62110,
        "documents-outline" to 62135,
        "download" to 62137,
        "ellipse-outline" to 62156,
        "ellipsis-vertical" to 62164,
        "exit-outline" to 62174,
        "eye-off-outline" to 62184,
        "eye-outline" to 62186,
        "flag" to 62224,
        "flag-outline" to 62225,
        "flash-outline" to 62234,
        "folder" to 62245,
        "folder-outline" to 62249,
        "game-controller-outline" to 62261,
        "globe-outline" to 62288,
        "grid" to 62293,
        "happy-outline" to 62306,
        "heart" to 62314,
        "heart-outline" to 62327,
        "help" to 62329,
        "home" to 62338,
        "home-outline" to 62339,
        "image" to 62350,
        "image-outline" to 62351,
        "images" to 62353,
        "images-outline" to 62354,
        "key" to 62371,
        "keypad-outline" to 62375,
        "language" to 62377,
        "library" to 62389,
        "link" to 62392,
        "list" to 62395,
        "lock-closed-outline" to 62408,
        "log-in-outline" to 62414,
        "logo-github" to 62451,
        "mail" to 62512,
        "mail-outline" to 62516,
        "menu-outline" to 62546,
        "mic" to 62548,
        "mic-outline" to 62558,
        "musical-note" to 62566,
        "musical-notes" to 62569,
        "musical-notes-outline" to 62570,
        "notifications" to 62581,
        "notifications-outline" to 62591,
        "open-outline" to 62600,
        "pause" to 62611,
        "people" to 62623,
        "people-outline" to 62627,
        "person" to 62629,
        "person-add-outline" to 62631,
        "person-outline" to 62636,
        "person-remove-outline" to 62638,
        "pin-outline" to 62651,
        "play" to 62662,
        "play-circle-outline" to 62670,
        "play-skip-back" to 62680,
        "play-skip-forward" to 62686,
        "push" to 62713,
        "radio-button-off" to 62720,
        "radio-button-on" to 62723,
        "radio-outline" to 62726,
        "reader" to 62731,
        "receipt" to 62734,
        "recording" to 62737,
        "refresh" to 62740,
        "save-outline" to 62801,
        "search" to 62815,
        "search-outline" to 62819,
        "send" to 62821,
        "server" to 62824,
        "settings" to 62827,
        "share" to 62833,
        "share-outline" to 62834,
        "shield-checkmark-outline" to 62841,
        "sparkles" to 62860,
        "star-outline" to 62873,
        "stop" to 62878,
        "text" to 62923,
        "ticket" to 62938,
        "time-outline" to 62942,
        "trash" to 62962,
        "trash-outline" to 62966,
        "videocam" to 62989,
        "videocam-outline" to 62993,
        "volume-mute-outline" to 63005,
        "wallet" to 63013,
        "wine" to 63028,
    )

    fun glyph(name: String): String {
        val code = glyphs[name] ?: error("Unknown Ionicons glyph: $name")
        return code.toChar().toString()
    }
}

/** Text-drawn Ionicons glyph; RN sizes are `sp(n)` / `sPx(n)`. */
@Composable
fun Ionicon(
    name: String,
    size: TextUnit,
    color: Color,
    modifier: Modifier = Modifier,
) {
    Text(
        text = Ionicons.glyph(name),
        modifier = modifier,
        color = color,
        maxLines = 1,
        softWrap = false,
        style = TextStyle(
            fontFamily = Ionicons.FontFamily,
            fontSize = size,
            color = color,
            platformStyle = PlatformTextStyle(includeFontPadding = true),
        ),
    )
}
