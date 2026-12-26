package social.flora.mobile.feature.profile

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.platform.camera.PlatformCameraAssets
import social.flora.platform.media.ImageAssetInput
import social.flora.platform.media.MediaLogic
import social.flora.platform.media.PlatformImageCodec
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.rnTextStyle

/**
 * RN `ProfileAvatarEditorModal` (`components/profile/profile_avatar_editor_modal.tsx`):
 * 158 dp avatar preview, «Выбрать фото» through the system `PickVisualMedia`
 * picker and «Удалить аватар» with the confirm dialog and DELETE
 * `/api/auth/profile/avatar`. The selected photo is decoded into a local
 * preview; multipart upload stays with the media pipeline (P4/P5-2).
 */
@Composable
internal fun ProfileAvatarEditorModal(
    displayName: String,
    username: String,
    avatarUuid: String?,
    strings: FloraStrings,
    isFixture: Boolean,
    onDeleteAvatar: suspend () -> Boolean,
    onAvatarChanged: () -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = sPx(15).dp
    val gridFine = sPx(5).dp
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val cameraAssets = remember(context) { PlatformCameraAssets(context) }
    val imageCodec = remember(context) { PlatformImageCodec(context) }

    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var pickedBitmap by remember { mutableStateOf<ImageBitmap?>(null) }
    var localDeleted by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val hasAvatar = avatarUuid != null && !localDeleted
    val previewSize = profileAvatarOuterDp(LocalFloraGrid.current.s).dp + grid * 4
    val initials = remember(displayName, username) { feedProfileInitials(displayName, username) }
    val closeLabel = strings.get("mobile.common.close")
    val title = strings.get("mobile.profile.avatar")

    fun close() {
        if (!busy) onDismiss()
    }

    val picker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        error = null
        scope.launch {
            val bitmap = withContext(Dispatchers.IO) {
                val asset = runCatching { cameraAssets.copyContentUri(uri) }.getOrNull()
                val decoded = asset?.let { copied ->
                    if (isFixture) {
                        decodeAvatarBitmap(context, Uri.parse(copied.uri))
                    } else {
                        runCatching {
                            val prepared = imageCodec.prepareAvatar(
                                ImageAssetInput(
                                    path = copied.uri,
                                    mimeType = copied.mimeType,
                                    fileName = copied.fileName,
                                    sizeBytes = copied.sizeBytes,
                                    width = copied.width.takeIf { it > 0 },
                                    height = copied.height.takeIf { it > 0 },
                                ),
                            )
                            val preview = imageCodec.decodeScaledBitmap(
                                prepared.path,
                                MediaLogic.AVATAR_MAX_DIMENSION,
                            )
                            if (prepared.processed) File(prepared.path).delete()
                            preview
                        }.getOrElse { decodeAvatarBitmap(context, Uri.parse(copied.uri)) }
                    }
                }
                asset?.let(cameraAssets::deleteAssetFile)
                decoded
            }
            if (bitmap == null) {
                error = strings.get("mobile.profile.avatar_upload_error")
            } else {
                pickedBitmap = bitmap.asImageBitmap()
            }
        }
    }

    fun launchPicker() {
        error = null
        runCatching {
            picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }.onFailure {
            error = strings.get("mobile.profile.avatar_pick_error")
        }
    }

    fun deleteAvatar() {
        confirmDelete = false
        if (busy) return
        error = null
        busy = true
        scope.launch {
            val ok = runCatching { onDeleteAvatar() }.getOrDefault(false)
            if (ok) {
                localDeleted = true
                pickedBitmap = null
                onAvatarChanged()
            } else {
                error = strings.get("mobile.profile.avatar_delete_error")
            }
            busy = false
        }
    }

    BackHandler(onBack = { close() })
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(ProfileModalBackdrop)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = { close() },
            ),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .padding(horizontal = grid * 2)
                .fillMaxWidth()
                .widthIn(max = sPx(360).dp)
                .profileDialogFrame(grid, palette.surface, ProfileModalBorder)
                .padding(1.dp)
                .pointerInput(Unit) { detectTapGestures { } },
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = grid, vertical = grid),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = title,
                    style = rnTextStyle(
                        fontSize = 18,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                    ),
                    maxLines = 1,
                )
                Box(
                    modifier = Modifier
                        .clickable(
                            enabled = !busy,
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = { close() },
                        )
                        .semantics { contentDescription = closeLabel },
                ) {
                    Text(
                        text = "×",
                        style = rnTextStyle(
                            fontSize = 28,
                            weight = FontWeight.Normal,
                            color = palette.gray,
                            lineHeight = 28,
                            subpixel = false,
                        ),
                        maxLines = 1,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = grid, vertical = grid * 2),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(grid),
            ) {
                val bitmap = pickedBitmap
                if (bitmap != null) {
                    Image(
                        bitmap = bitmap,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier
                            .size(previewSize)
                            .clip(CircleShape),
                    )
                } else {
                    FeedAvatar(
                        initials = initials,
                        avatarSizeDp = previewSize.value.toInt(),
                    )
                }
                if (error != null) {
                    Text(
                        text = error.orEmpty(),
                        modifier = Modifier.fillMaxWidth(),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.error,
                            textAlign = TextAlign.Center,
                        ),
                        textAlign = TextAlign.Center,
                    )
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(gridFine * 2),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .widthIn(min = sPx(120).dp)
                            .clip(RoundedCornerShape(sPx(8).dp))
                            .background(palette.accentDark)
                            .clickable(
                                enabled = !busy,
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = { launchPicker() },
                            )
                            .padding(horizontal = sPx(16).dp, vertical = sPx(12).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (busy) {
                            CircularProgressIndicator(
                                color = palette.text,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(sPx(20).dp),
                            )
                        } else {
                            Text(
                                text = strings.get("mobile.profile.avatar_pick"),
                                style = rnTextStyle(
                                    fontSize = 14,
                                    weight = FontWeight.SemiBold,
                                    color = palette.text,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                    Box(
                        modifier = Modifier
                            .widthIn(min = sPx(120).dp)
                            .clip(RoundedCornerShape(sPx(8).dp))
                            .background(palette.surface)
                            .border(1.dp, palette.border, RoundedCornerShape(sPx(8).dp))
                            .clickable(
                                enabled = !busy && hasAvatar,
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = { confirmDelete = true },
                            )
                            .padding(horizontal = sPx(16).dp, vertical = sPx(12).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = strings.get("mobile.profile.avatar_delete"),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.SemiBold,
                                color = palette.text,
                            ),
                            maxLines = 1,
                        )
                    }
                }
            }
        }
    }

    if (confirmDelete) {
        FloraConfirmDialog(
            title = strings.get("mobile.profile.avatar_delete_title"),
            message = strings.get("mobile.profile.avatar_delete_body"),
            confirmLabel = strings.get("mobile.common.delete"),
            onConfirm = { deleteAvatar() },
            onDismiss = { confirmDelete = false },
            cancelLabel = strings.get("mobile.common.cancel"),
            destructive = true,
        )
    }
}

/** Decodes a picked photo into a software bitmap no larger than 512 px for the avatar preview. */
private fun decodeAvatarBitmap(context: Context, uri: Uri): Bitmap? = runCatching {
    fun openStream(): java.io.InputStream? =
        if (uri.scheme == "file") {
            uri.path?.let { File(it).inputStream() }
        } else {
            context.contentResolver.openInputStream(uri)
        }
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    openStream()?.use { BitmapFactory.decodeStream(it, null, bounds) }
    var sample = 1
    val maxSide = maxOf(bounds.outWidth, bounds.outHeight)
    while (maxSide / sample > 512) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    openStream()?.use { BitmapFactory.decodeStream(it, null, options) }
}.getOrNull()
