package social.flora.ui

import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

/**
 * Flora icon set: standard Material core icons plus custom stroke/fill vectors
 * for the remaining app glyphs (music, chat, media, visibility, ...). All
 * icons share a 24x24 viewport and are tinted by [FloraIcon].
 */
object FloraIcons {
    val menu: ImageVector = Icons.Filled.Menu
    val arrowBack: ImageVector = Icons.AutoMirrored.Filled.ArrowBack
    val close: ImageVector = Icons.Filled.Close
    val search: ImageVector = Icons.Filled.Search
    val edit: ImageVector = Icons.Filled.Edit
    val compose: ImageVector get() = edit
    val moreVert: ImageVector = Icons.Filled.MoreVert
    val home: ImageVector = Icons.Filled.Home
    val feed: ImageVector get() = home
    val notifications: ImageVector = Icons.Filled.Notifications
    val person: ImageVector = Icons.Filled.Person
    val profile: ImageVector get() = person
    val settings: ImageVector = Icons.Filled.Settings
    val favorite: ImageVector = Icons.Filled.Favorite
    val help: ImageVector get() = favorite
    val send: ImageVector = Icons.AutoMirrored.Filled.Send
    val play: ImageVector = Icons.Filled.PlayArrow
    val check: ImageVector = Icons.Filled.Check
    val delete: ImageVector = Icons.Filled.Delete
    val refresh: ImageVector = Icons.Filled.Refresh
    val lock: ImageVector = Icons.Filled.Lock
    val list: ImageVector = Icons.AutoMirrored.Filled.List
    val sort: ImageVector get() = list
    val add: ImageVector = Icons.Filled.Add
    val star: ImageVector = Icons.Filled.Star
    val share: ImageVector = Icons.Filled.Share
    val warning: ImageVector = Icons.Filled.Warning
    val info: ImageVector = Icons.Filled.Info
    val mail: ImageVector = buildVector("Mail") {
        strokePath {
            moveTo(3f, 6f)
            lineTo(21f, 6f)
            lineTo(21f, 18f)
            lineTo(3f, 18f)
            close()
        }
        strokePath {
            moveTo(3f, 6f)
            lineTo(12f, 13f)
            lineTo(21f, 6f)
        }
    }

    val at: ImageVector = buildVector("At") {
        strokePath {
            circle(12f, 12f, 4f)
        }
        strokePath {
            moveTo(16f, 12f)
            lineTo(16f, 13.5f)
            curveTo(16f, 15f, 17f, 16f, 18.5f, 16f)
            curveTo(20.2f, 16f, 21f, 14.5f, 21f, 12f)
            curveTo(21f, 7.6f, 17.4f, 4f, 12f, 4f)
            curveTo(7.6f, 4f, 4f, 7.6f, 4f, 12f)
            curveTo(4f, 16.4f, 7.6f, 20f, 12f, 20f)
            curveTo(14.4f, 20f, 16.2f, 19.2f, 17.4f, 18f)
        }
    }

    val chevronRight: ImageVector = buildVector("ChevronRight") {
        strokePath {
            moveTo(9f, 6f)
            lineTo(15f, 12f)
            lineTo(9f, 18f)
        }
    }

    val chevronDown: ImageVector = buildVector("ChevronDown") {
        strokePath {
            moveTo(6f, 9f)
            lineTo(12f, 15f)
            lineTo(18f, 9f)
        }
    }

    val musicNote: ImageVector = buildVector("MusicNote") {
        strokePath {
            moveTo(9f, 18f)
            lineTo(9f, 4f)
            lineTo(19f, 2f)
            lineTo(19f, 15f)
        }
        fillPath {
            circle(6.5f, 18f, 2.8f)
            circle(16.5f, 15f, 2.8f)
        }
    }

    val chat: ImageVector = buildVector("Chat") {
        fillPath {
            moveTo(4f, 4f)
            lineTo(20f, 4f)
            lineTo(20f, 16f)
            lineTo(12.5f, 16f)
            lineTo(8.5f, 20f)
            lineTo(8.5f, 16f)
            lineTo(4f, 16f)
            close()
        }
    }

    val message: ImageVector get() = chat

    val people: ImageVector = buildVector("People") {
        fillPath {
            circle(9f, 8f, 3.2f)
            moveTo(3f, 19.5f)
            lineTo(3f, 17.5f)
            curveTo(3f, 15.5f, 5.5f, 14.2f, 9f, 14.2f)
            curveTo(12.5f, 14.2f, 15f, 15.5f, 15f, 17.5f)
            lineTo(15f, 19.5f)
            close()
            circle(17f, 9f, 2.4f)
            moveTo(16f, 14.6f)
            curveTo(18.8f, 14.9f, 21f, 16f, 21f, 17.5f)
            lineTo(21f, 19.5f)
            lineTo(17.5f, 19.5f)
            lineTo(17.5f, 17.5f)
            curveTo(17.5f, 16.3f, 17f, 15.2f, 16f, 14.6f)
            close()
        }
    }

    val communities: ImageVector = buildVector("Communities") {
        fillPath {
            circle(12f, 8f, 2.8f)
            circle(4.5f, 10f, 2.2f)
            circle(19.5f, 10f, 2.2f)
            moveTo(7f, 19.5f)
            lineTo(7f, 17.5f)
            curveTo(7f, 15.7f, 9.2f, 14.5f, 12f, 14.5f)
            curveTo(14.8f, 14.5f, 17f, 15.7f, 17f, 17.5f)
            lineTo(17f, 19.5f)
            close()
            moveTo(1f, 19.5f)
            lineTo(1f, 18f)
            curveTo(1f, 16.4f, 2.4f, 15.4f, 4.5f, 15.1f)
            curveTo(4f, 15.8f, 3.8f, 16.6f, 3.8f, 17.5f)
            lineTo(3.8f, 19.5f)
            close()
            moveTo(23f, 19.5f)
            lineTo(23f, 18f)
            curveTo(23f, 16.4f, 21.6f, 15.4f, 19.5f, 15.1f)
            curveTo(20f, 15.8f, 20.2f, 16.6f, 20.2f, 17.5f)
            lineTo(20.2f, 19.5f)
            close()
        }
    }

    val groups: ImageVector get() = communities

    val attach: ImageVector = buildVector("Attach") {
        strokePath {
            moveTo(16f, 6f)
            lineTo(7f, 15f)
            curveTo(5.8f, 16.2f, 5.8f, 17.8f, 7f, 19f)
            curveTo(8.2f, 20.2f, 9.8f, 20.2f, 11f, 19f)
            lineTo(18f, 12f)
            curveTo(19.6f, 10.4f, 19.6f, 8f, 18f, 6.4f)
            curveTo(16.4f, 4.8f, 14f, 4.8f, 12.4f, 6.4f)
            lineTo(4.8f, 13.6f)
            curveTo(4f, 14.4f, 4f, 15.6f, 4.8f, 16.4f)
        }
    }

    val mic: ImageVector = buildVector("Mic") {
        strokePath {
            moveTo(12f, 3f)
            curveTo(10.3f, 3f, 9f, 4.3f, 9f, 6f)
            lineTo(9f, 12f)
            curveTo(9f, 13.7f, 10.3f, 15f, 12f, 15f)
            curveTo(13.7f, 15f, 15f, 13.7f, 15f, 12f)
            lineTo(15f, 6f)
            curveTo(15f, 4.3f, 13.7f, 3f, 12f, 3f)
            close()
        }
        strokePath {
            moveTo(5f, 11f)
            lineTo(5f, 12f)
            curveTo(5f, 15.9f, 8.1f, 19f, 12f, 19f)
            curveTo(15.9f, 19f, 19f, 15.9f, 19f, 12f)
            lineTo(19f, 11f)
        }
        strokePath {
            moveTo(12f, 19f)
            lineTo(12f, 22f)
            moveTo(8f, 22f)
            lineTo(16f, 22f)
        }
    }

    val pause: ImageVector = buildVector("Pause") {
        fillPath {
            rect(6f, 5f, 4f, 14f)
            rect(14f, 5f, 4f, 14f)
        }
    }

    val stop: ImageVector = buildVector("Stop") {
        fillPath {
            rect(6f, 6f, 12f, 12f)
        }
    }

    val camera: ImageVector = buildVector("Camera") {
        strokePath {
            moveTo(4f, 7f)
            lineTo(8f, 7f)
            lineTo(9.5f, 5f)
            lineTo(14.5f, 5f)
            lineTo(16f, 7f)
            lineTo(20f, 7f)
            lineTo(20f, 19f)
            lineTo(4f, 19f)
            close()
        }
        strokePath {
            circle(12f, 13f, 3.5f)
        }
    }

    val image: ImageVector = buildVector("Image") {
        strokePath {
            rect(3f, 5f, 18f, 14f)
        }
        fillPath {
            circle(8f, 10f, 1.8f)
        }
        strokePath {
            moveTo(5f, 17f)
            lineTo(9.5f, 12.5f)
            lineTo(13f, 16f)
            lineTo(15f, 14f)
            lineTo(19f, 18f)
        }
    }

    val visibility: ImageVector = buildVector("Visibility") {
        strokePath {
            moveTo(2f, 12f)
            curveTo(5f, 7f, 8.5f, 5f, 12f, 5f)
            curveTo(15.5f, 5f, 19f, 7f, 22f, 12f)
            curveTo(19f, 17f, 15.5f, 19f, 12f, 19f)
            curveTo(8.5f, 19f, 5f, 17f, 2f, 12f)
            close()
        }
        fillPath {
            circle(12f, 12f, 3f)
        }
    }

    val visibilityOff: ImageVector = buildVector("VisibilityOff") {
        strokePath {
            moveTo(2f, 12f)
            curveTo(5f, 7f, 8.5f, 5f, 12f, 5f)
            curveTo(15.5f, 5f, 19f, 7f, 22f, 12f)
            curveTo(19f, 17f, 15.5f, 19f, 12f, 19f)
            curveTo(8.5f, 19f, 5f, 17f, 2f, 12f)
            close()
        }
        strokePath {
            moveTo(3f, 3f)
            lineTo(21f, 21f)
        }
    }

    val shield: ImageVector = buildVector("Shield") {
        fillPath {
            moveTo(12f, 2f)
            lineTo(20f, 5f)
            lineTo(20f, 11f)
            curveTo(20f, 16.5f, 16.6f, 20.4f, 12f, 22f)
            curveTo(7.4f, 20.4f, 4f, 16.5f, 4f, 11f)
            lineTo(4f, 5f)
            close()
        }
    }

    val filter: ImageVector = buildVector("Filter") {
        strokePath {
            moveTo(3f, 6f)
            lineTo(21f, 6f)
            moveTo(6f, 12f)
            lineTo(18f, 12f)
            moveTo(10f, 18f)
            lineTo(14f, 18f)
        }
    }

    val bookmark: ImageVector = buildVector("Bookmark") {
        fillPath {
            moveTo(6f, 3f)
            lineTo(18f, 3f)
            lineTo(18f, 21f)
            lineTo(12f, 17f)
            lineTo(6f, 21f)
            close()
        }
    }

    val download: ImageVector = buildVector("Download") {
        strokePath {
            moveTo(12f, 3f)
            lineTo(12f, 15f)
            moveTo(7f, 10f)
            lineTo(12f, 15f)
            lineTo(17f, 10f)
            moveTo(5f, 17f)
            lineTo(5f, 20f)
            lineTo(19f, 20f)
            lineTo(19f, 17f)
        }
    }

    val upload: ImageVector = buildVector("Upload") {
        strokePath {
            moveTo(12f, 16f)
            lineTo(12f, 4f)
            moveTo(7f, 9f)
            lineTo(12f, 4f)
            lineTo(17f, 9f)
            moveTo(5f, 17f)
            lineTo(5f, 20f)
            lineTo(19f, 20f)
            lineTo(19f, 17f)
        }
    }

    val volume: ImageVector = buildVector("Volume") {
        fillPath {
            moveTo(3f, 9f)
            lineTo(7f, 9f)
            lineTo(12f, 5f)
            lineTo(12f, 19f)
            lineTo(7f, 15f)
            lineTo(3f, 15f)
            close()
        }
        strokePath {
            moveTo(15f, 9f)
            curveTo(16f, 10.2f, 16f, 13.8f, 15f, 15f)
            moveTo(17.5f, 6.5f)
            curveTo(19.5f, 9f, 19.5f, 15f, 17.5f, 17.5f)
        }
    }

    val record: ImageVector = buildVector("Record") {
        strokePath {
            circle(12f, 12f, 8f)
        }
        fillPath {
            circle(12f, 12f, 3.5f)
        }
    }

    val remove: ImageVector = buildVector("Remove") {
        strokePath {
            moveTo(5f, 12f)
            lineTo(19f, 12f)
        }
    }
}

/** Icon with palette tint, grid-scaled size and optional RTL mirroring. */
@Composable
fun FloraIcon(
    icon: ImageVector,
    contentDescription: String?,
    modifier: Modifier = Modifier,
    tint: Color = LocalFloraPalette.current.textPrimary,
    size: Dp = sPx(24).dp,
    autoMirror: Boolean = false,
) {
    val mirror = autoMirror && LocalLayoutDirection.current == LayoutDirection.Rtl
    Icon(
        imageVector = icon,
        contentDescription = contentDescription,
        modifier = modifier
            .size(size)
            .then(if (mirror) Modifier.graphicsLayer { scaleX = -1f } else Modifier),
        tint = tint,
    )
}

private fun buildVector(name: String, block: ImageVector.Builder.() -> Unit): ImageVector =
    ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply(block).build()

private fun ImageVector.Builder.fillPath(
    fillType: PathFillType = PathFillType.NonZero,
    block: PathBuilder.() -> Unit,
) {
    path(
        fill = SolidColor(Color.Black),
        pathFillType = fillType,
        pathBuilder = block,
    )
}

private fun ImageVector.Builder.strokePath(block: PathBuilder.() -> Unit) {
    path(
        fill = null,
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 2f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
        pathBuilder = block,
    )
}

private fun PathBuilder.circle(cx: Float, cy: Float, r: Float) {
    val k = r * 0.5522848f
    moveTo(cx + r, cy)
    curveTo(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
    curveTo(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
    curveTo(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
    curveTo(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
    close()
}

private fun PathBuilder.rect(x: Float, y: Float, w: Float, h: Float) {
    moveTo(x, y)
    lineTo(x + w, y)
    lineTo(x + w, y + h)
    lineTo(x, y + h)
    close()
}
