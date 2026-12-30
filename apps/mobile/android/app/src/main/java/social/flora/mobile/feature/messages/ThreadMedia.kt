package social.flora.mobile.feature.messages

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import social.flora.mobile.media.FloraImageStore
import social.flora.ui.Ionicon
import social.flora.ui.floraClickable
import social.flora.ui.rnTextStyle

private val ThreadReplyPreviewColor: Color = Color(0xFFF2F4F6).copy(alpha = 0.72f)

/** RN `ChatMessageReplyQuote`: quote block inside a bubble (55 dp inner height). */
@Composable
internal fun ThreadReplyQuote(
    reply: ThreadReplyRef,
    isFromMe: Boolean,
    strings: FloraStrings,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val label = strings.format("mobile.chat.composer.reply_label", "name" to reply.authorName)
    val shape = RoundedCornerShape(sPx(8).dp)
    Box(
        modifier = modifier
            .height(THREAD_REPLY_QUOTE_INNER_HEIGHT_DP.dp)
            .clip(shape)
            .background(
                if (isFromMe) {
                    Color.Black.copy(alpha = 0.14f)
                } else {
                    Color.Black.copy(alpha = 0.20f)
                },
            )
            .semantics { contentDescription = label },
    ) {
        Box(
            modifier = Modifier
                .offset(x = sPx(10).dp, y = sPx(10).dp)
                .width(sPx(3).dp)
                .height((THREAD_REPLY_QUOTE_INNER_HEIGHT_DP - 20f).dp)
                .background(palette.greenLight, RoundedCornerShape(sPx(2).dp)),
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = sPx(18).dp,
                    end = sPx(10).dp,
                    top = sPx(10).dp,
                    bottom = sPx(10).dp,
                ),
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            Text(
                text = reply.authorName,
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Medium,
                    color = palette.greenLight,
                    letterSpacing = 0.26,
                    lineHeight = 17,
                    includeFontPadding = false,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = reply.text,
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Normal,
                    color = ThreadReplyPreviewColor,
                    letterSpacing = 0.26,
                    lineHeight = 17,
                    includeFontPadding = false,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** RN `ChatComposeReplyBar` strip: shared by reply and edit banners above the composer. */
@Composable
internal fun ThreadComposeBanner(
    author: String,
    preview: String,
    dismissLabel: String,
    accessibilityLabel: String,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.bg)
            .semantics { contentDescription = accessibilityLabel },
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(0.5.dp)
                .background(palette.greenDark),
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Box(
                modifier = Modifier
                    .width(sPx(3).dp)
                    .height(sPx(43).dp)
                    .background(palette.greenLight, RoundedCornerShape(sPx(2).dp)),
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
            ) {
                Text(
                    text = author,
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Medium,
                        color = palette.greenLight,
                        includeFontPadding = false,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = preview,
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Normal,
                        color = palette.gray,
                        lineHeight = 18,
                        includeFontPadding = false,
                    ),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Box(
                modifier = Modifier
                    .size(sPx(32).dp)
                    .clip(RoundedCornerShape(sPx(16).dp))
                    .floraClickable(
                        role = Role.Button,
                        onClick = onDismiss
                    )
                    .semantics { contentDescription = dismissLabel },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "close",
                    size = sPx(20).sp,
                    color = palette.gray,
                )
            }
        }
    }
}

/** RN `ChatComposeReplyBar` over a reply draft. */
@Composable
internal fun ThreadComposeReplyBar(
    reply: ThreadReplyRef,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    ThreadComposeBanner(
        author = reply.authorName,
        preview = reply.text,
        dismissLabel = strings.get("mobile.chat.composer.reply_cancel"),
        accessibilityLabel = strings.format(
            "mobile.chat.composer.reply_label",
            "name" to reply.authorName,
        ),
        onDismiss = onDismiss,
        modifier = modifier,
    )
}

/** Edit banner above the composer (local edit flow on top of the reply-strip chrome). */
@Composable
internal fun ThreadComposeEditBar(
    preview: String,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    ThreadComposeBanner(
        author = strings.get("mobile.chat.message.editing"),
        preview = preview,
        dismissLabel = strings.get("mobile.chat.message.edit_cancel"),
        accessibilityLabel = strings.get("mobile.chat.message.editing"),
        onDismiss = onDismiss,
        modifier = modifier,
    )
}

/** Dismissible inline notice above the composer (photo/voice preparation or playback failures). */
@Composable
internal fun ThreadMediaNotice(
    text: String,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.bg)
            .floraClickable(
                role = Role.Button,
                onClick = onDismiss,
            )
            .padding(horizontal = sPx(15).dp, vertical = sPx(8).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = text,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Normal,
                color = palette.gray,
                lineHeight = 18,
                includeFontPadding = false,
            ),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** RN `ChatComposeImageStrip`: horizontal 56 dp thumbnails with remove buttons. */
@Composable
internal fun ThreadComposeImageStrip(
    images: List<ThreadDraftImage>,
    strings: FloraStrings,
    onRemove: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    if (images.isEmpty()) return
    val palette = LocalFloraPalette.current
    val removeLabel = strings.get("mobile.chat.composer.remove_photo")
    val shape = RoundedCornerShape(sPx(THREAD_COMPOSE_IMAGE_RADIUS_DP.toInt()).dp)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(bottom = sPx(15).dp),
        horizontalArrangement = Arrangement.spacedBy(sPx(THREAD_COMPOSE_IMAGE_GAP_DP.toInt()).dp),
    ) {
        images.forEachIndexed { index, image ->
            Box(
                modifier = Modifier
                    .size(sPx(THREAD_COMPOSE_IMAGE_SIZE_DP.toInt()).dp)
                    .clip(shape)
                    .background(palette.surfaceElevated),
            ) {
                Box(
                    modifier = Modifier
                        .matchParentSize()
                        .background(palette.overlay(0.05f)),
                )
                val thumbnail = rememberDraftThumbnail(image.previewPath)
                if (thumbnail != null) {
                    Image(
                        bitmap = thumbnail.asImageBitmap(),
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.matchParentSize(),
                    )
                }
                if (image.preparing) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .background(Color.Black.copy(alpha = 0.55f))
                            .padding(vertical = sPx(2).dp),
                    ) {
                        Text(
                            text = strings.get("mobile.chat.composer.preparing"),
                            modifier = Modifier.align(Alignment.Center),
                            style = rnTextStyle(
                                fontSize = 10,
                                weight = FontWeight.Normal,
                                color = palette.whiteTemplate,
                                includeFontPadding = false,
                            ),
                            maxLines = 1,
                        )
                    }
                }
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(top = sPx(2).dp, end = sPx(2).dp)
                        .size(sPx(THREAD_COMPOSE_IMAGE_REMOVE_DP.toInt()).dp)
                        .clip(RoundedCornerShape(sPx(THREAD_COMPOSE_IMAGE_REMOVE_DP.toInt() / 2).dp))
                        .background(Color.Black.copy(alpha = 0.55f))
                        .floraClickable(
                            role = Role.Button,
                            onClick = { onRemove(index) }
                        )
                        .semantics { contentDescription = removeLabel },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "×",
                        modifier = Modifier.graphicsLayer { translationY = (-0.5f) },
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = palette.whiteTemplate,
                            lineHeight = 16,
                            includeFontPadding = false,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/**
 * RN `FeedPostImages` message-mode collage: D7 placeholders sized by the
 * shared [threadCollageCells] geometry (75 dp rows, 5 dp gaps, 10 items cap).
 */
@Composable
internal fun ThreadImageCollage(
    widthDp: Float,
    imageCount: Int,
    modifier: Modifier = Modifier,
    images: List<ThreadImageBlock> = emptyList(),
    imageStore: FloraImageStore? = null,
    contentDescription: String? = null,
) {
    val palette = LocalFloraPalette.current
    val heightDp = threadCollageHeightDp(imageCount)
    val cells = remember(widthDp, imageCount) { threadCollageCells(widthDp, imageCount) }
    Box(
        modifier = modifier
            .width(widthDp.dp)
            .height(heightDp.dp),
    ) {
        cells.forEachIndexed { index, cell ->
            val block = images.getOrNull(index)
            val bitmap = rememberThreadImageBitmap(imageStore, block)
            val cellModifier = Modifier
                .offset(x = cell.xDp.dp, y = cell.yDp.dp)
                .size(width = cell.widthDp.dp, height = cell.heightDp.dp)
            if (bitmap != null) {
                Image(
                    bitmap = bitmap.asImageBitmap(),
                    contentDescription = contentDescription,
                    contentScale = ContentScale.Crop,
                    modifier = cellModifier,
                )
            } else {
                Box(modifier = cellModifier.background(palette.overlay(0.05f)))
            }
        }
    }
}

/** Decoded bitmap of one encrypted message image block; `null` keeps the placeholder. */
@Composable
internal fun rememberThreadImageBitmap(
    imageStore: FloraImageStore?,
    block: ThreadImageBlock?,
): Bitmap? {
    if (imageStore == null || block == null) return null
    val localPath = block.localPath?.takeIf { it.isNotBlank() }
    if (localPath != null) {
        val localBitmap by produceState(
            initialValue = imageStore.cachedLocalImage(localPath),
            key1 = imageStore,
            key2 = localPath,
        ) {
            if (value == null) {
                value = imageStore.loadLocalImage(localPath)
            }
        }
        return localBitmap
    }
    val assetUuid = block.assetUuid
    val encryption = block.encryption
    if (assetUuid.isNullOrBlank() || encryption == null) {
        return null
    }
    val bitmap by produceState(
        initialValue = imageStore.cachedMessageImage(assetUuid),
        key1 = imageStore,
        key2 = block,
    ) {
        if (value == null) {
            value = imageStore.loadMessageImage(
                assetUuid = assetUuid,
                contentType = block.contentType,
                encryption = encryption,
            )
        }
    }
    return bitmap
}

/** Small decoded preview of a picked composer photo (56 dp tile); `null` keeps the box. */
@Composable
private fun rememberDraftThumbnail(path: String?): Bitmap? {
    if (path.isNullOrBlank()) return null
    val bitmap by produceState<Bitmap?>(initialValue = null, key1 = path) {
        if (value == null) {
            value = withContext(Dispatchers.IO) {
                runCatching {
                    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    BitmapFactory.decodeFile(path, bounds)
                    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                        return@runCatching null
                    }
                    var sample = 1
                    val target = 160
                    while (
                        bounds.outWidth / (sample * 2) >= target &&
                        bounds.outHeight / (sample * 2) >= target
                    ) {
                        sample *= 2
                    }
                    val options = BitmapFactory.Options().apply { inSampleSize = sample }
                    BitmapFactory.decodeFile(path, options)
                }.getOrNull()
            }
        }
    }
    return bitmap
}
