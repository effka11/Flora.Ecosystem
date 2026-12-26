package social.flora.platform.camera

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.MediaStore
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.FileProvider
import java.io.File
import social.flora.platform.permissions.PlatformPermission
import social.flora.platform.permissions.PlatformPermissions

/** Dedicated FileProvider so the platform camera authority stays distinct from other providers. */
class PlatformCameraFileProvider : FileProvider()

data class CameraCaptureTarget(
    val file: File,
    val uri: Uri,
)

/** Android adapter over [ActivityResultContracts] and [FileProvider] for gallery/camera picks. */
class PlatformCamera(context: Context) {
    private val appContext: Context = context.applicationContext ?: context
    private val assets = PlatformCameraAssets(appContext)

    companion object {
        const val AUTHORITY_SUFFIX = ".flora_platform_camera"
    }

    fun assets(): PlatformCameraAssets = assets

    fun captureContract(): ActivityResultContracts.TakePicture = ActivityResultContracts.TakePicture()

    fun visualMediaRequest(mediaType: String): PickVisualMediaRequest {
        val type = when (mediaType) {
            CameraLogic.MEDIA_IMAGES -> ActivityResultContracts.PickVisualMedia.ImageOnly
            CameraLogic.MEDIA_VIDEOS -> ActivityResultContracts.PickVisualMedia.VideoOnly
            else -> ActivityResultContracts.PickVisualMedia.ImageAndVideo
        }
        return PickVisualMediaRequest.Builder()
            .setMediaType(type)
            .build()
    }

    fun isCameraPermissionDeclared(): Boolean {
        return try {
            val info = appContext.packageManager.getPackageInfo(
                appContext.packageName,
                PackageManager.GET_PERMISSIONS,
            )
            info.requestedPermissions?.contains(Manifest.permission.CAMERA) == true
        } catch (_: PackageManager.NameNotFoundException) {
            false
        }
    }

    fun hasCameraPermission(): Boolean =
        PlatformPermissions.isGranted(appContext, PlatformPermission.CAMERA)

    fun canHandleImageCapture(): Boolean {
        val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
        return intent.resolveActivity(appContext.packageManager) != null
    }

    /** Mirrors the legacy check before launching the capture intent. */
    fun ensureCameraPermission() {
        if (isCameraPermissionDeclared() && !hasCameraPermission()) {
            throw FloraCameraException(
                CameraLogic.ERROR_PERMISSION_DENIED,
                "Camera permission is not granted.",
            )
        }
    }

    fun newCaptureTarget(): CameraCaptureTarget {
        ensureCameraPermission()
        if (!canHandleImageCapture()) {
            throw FloraCameraException(
                CameraLogic.ERROR_CAMERA_UNAVAILABLE,
                "No camera app can handle an image capture.",
            )
        }
        val capture = File(assets.cacheDirectory(), "IMG_${System.currentTimeMillis()}.jpg")
        val authority = appContext.packageName + AUTHORITY_SUFFIX
        val uri = try {
            FileProvider.getUriForFile(appContext, authority, capture)
        } catch (error: IllegalArgumentException) {
            capture.delete()
            throw FloraCameraException(
                CameraLogic.ERROR_CAMERA_UNAVAILABLE,
                "The camera capture provider is unavailable.",
                error,
            )
        }
        return CameraCaptureTarget(file = capture, uri = uri)
    }

    fun resolveCapture(captured: Boolean, target: CameraCaptureTarget): CameraAsset? {
        if (!captured) {
            target.file.delete()
            return null
        }
        return assets.copyCapturedFile(target.file)
    }
}
