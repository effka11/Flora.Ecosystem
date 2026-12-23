package expo.modules.floracamera

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.MediaStore
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import expo.modules.interfaces.permissions.PermissionsResponse
import expo.modules.interfaces.permissions.PermissionsStatus
import expo.modules.kotlin.activityresult.AppContextActivityResultLauncher
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.io.File
import java.util.UUID
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

class FloraCameraModule : Module() {
  private lateinit var pickSingleLauncher: AppContextActivityResultLauncher<String, Uri?>
  private lateinit var pickMultipleLauncher: AppContextActivityResultLauncher<String, List<Uri>>
  private lateinit var takePictureLauncher: AppContextActivityResultLauncher<String, Boolean>

  override fun definition() = ModuleDefinition {
    Name("FloraCamera")

    RegisterActivityContracts {
      pickSingleLauncher = registerForActivityResult(PickSingleVisualMediaContract())
      pickMultipleLauncher = registerForActivityResult(PickMultipleVisualMediaContract())
      takePictureLauncher = registerForActivityResult(TakePictureContract())
    }

    AsyncFunction("pickImage") Coroutine { options: FloraCameraPickOptions ->
      val validated = options.validated()
      if (validated.source == SOURCE_CAMERA) {
        pickFromCamera()
      } else {
        pickFromGallery(validated.mediaType, validated.allowsMultiple)
      }
    }

    AsyncFunction("getCameraPermissions") Coroutine { ->
      cameraPermissionSnapshot()
    }

    AsyncFunction("requestCameraPermissions") Coroutine { ->
      requestCameraPermission()
    }
  }

  private val context: Context
    get() = appContext.reactContext?.applicationContext
      ?: throw FloraCameraException(ERROR_NATIVE_FAILURE, "React context is unavailable.")

  private suspend fun pickFromGallery(
    mediaType: String,
    allowsMultiple: Boolean,
  ): List<Map<String, Any>> {
    val uris = withContext(Dispatchers.Main) {
      if (allowsMultiple) {
        pickMultipleLauncher.launch(mediaType)
      } else {
        listOfNotNull(pickSingleLauncher.launch(mediaType))
      }
    }
    if (uris.isEmpty()) return emptyList()
    return withContext(Dispatchers.IO) {
      val assets = mutableListOf<Map<String, Any>>()
      try {
        for (uri in uris) {
          assets.add(copyContentUri(context, uri))
        }
        assets
      } catch (error: Exception) {
        assets.forEach(::deleteAssetFile)
        throw error
      }
    }
  }

  private suspend fun pickFromCamera(): List<Map<String, Any>> {
    if (isCameraPermissionDeclared()) {
      val granted = ContextCompat.checkSelfPermission(
        context,
        Manifest.permission.CAMERA,
      ) == PackageManager.PERMISSION_GRANTED
      if (!granted) {
        throw FloraCameraException(
          ERROR_PERMISSION_DENIED,
          "Camera permission is not granted.",
        )
      }
    }

    if (!canHandleImageCapture()) {
      throw FloraCameraException(
        ERROR_CAMERA_UNAVAILABLE,
        "No camera app can handle an image capture.",
      )
    }

    val capture = File(cameraCacheDirectory(context), "IMG_${System.currentTimeMillis()}.jpg")
    // Must match the FileProvider authority declared in AndroidManifest.xml.
    val authority = "${context.packageName}.flora_camera"
    val outputUri = try {
      FileProvider.getUriForFile(context, authority, capture)
    } catch (error: IllegalArgumentException) {
      capture.delete()
      throw FloraCameraException(
        ERROR_CAMERA_UNAVAILABLE,
        "The camera capture provider is unavailable.",
        error,
      )
    }

    val captured = try {
      withContext(Dispatchers.Main) {
        takePictureLauncher.launch(outputUri.toString())
      }
    } catch (error: Exception) {
      capture.delete()
      throw FloraCameraException(
        ERROR_CAMERA_UNAVAILABLE,
        "The camera app could not be opened.",
        error,
      )
    }

    if (!captured) {
      capture.delete()
      return emptyList()
    }

    return withContext(Dispatchers.IO) {
      listOf(copyCapturedFile(context, capture))
    }
  }

  /**
   * No android.permission.CAMERA is declared by this module: TakePicture sends
   * MediaStore.ACTION_IMAGE_CAPTURE, and an app that does not declare CAMERA
   * needs no runtime grant for that intent. When another linked module adds
   * CAMERA to the merged manifest, the permission is enforced by the system and
   * is checked here before launching.
   */
  private fun isCameraPermissionDeclared(): Boolean {
    val manager = appContext.permissions
    if (manager != null) {
      return manager.isPermissionPresentInManifest(Manifest.permission.CAMERA)
    }
    return try {
      val info = context.packageManager.getPackageInfo(
        context.packageName,
        PackageManager.GET_PERMISSIONS,
      )
      info.requestedPermissions?.contains(Manifest.permission.CAMERA) == true
    } catch (_: PackageManager.NameNotFoundException) {
      false
    }
  }

  private fun canHandleImageCapture(): Boolean {
    val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE)
    return intent.resolveActivity(context.packageManager) != null
  }

  private suspend fun cameraPermissionSnapshot(): Map<String, Any> {
    // No CAMERA in the merged manifest means there is no runtime permission to
    // grant; TakePicture still works because this module does not declare it.
    if (!isCameraPermissionDeclared()) {
      return mapOf("granted" to true, "canAskAgain" to false)
    }
    val manager = appContext.permissions ?: return fallbackCameraPermissionSnapshot()
    val response = suspendCancellableCoroutine<PermissionsResponse> { continuation ->
      manager.getPermissions(
        { responses ->
          continuation.resume(
            responses[Manifest.permission.CAMERA]
              ?: PermissionsResponse(PermissionsStatus.DENIED, false),
          )
        },
        Manifest.permission.CAMERA,
      )
    }
    return permissionMap(response)
  }

  private suspend fun requestCameraPermission(): Map<String, Any> {
    if (!isCameraPermissionDeclared()) {
      return mapOf("granted" to true, "canAskAgain" to false)
    }
    val manager = appContext.permissions ?: return fallbackCameraPermissionSnapshot()
    val response = withContext(Dispatchers.Main) {
      suspendCancellableCoroutine<PermissionsResponse> { continuation ->
        manager.askForPermissions(
          { responses ->
            continuation.resume(
              responses[Manifest.permission.CAMERA]
                ?: PermissionsResponse(PermissionsStatus.DENIED, false),
            )
          },
          Manifest.permission.CAMERA,
        )
      }
    }
    return permissionMap(response)
  }

  private fun fallbackCameraPermissionSnapshot(): Map<String, Any> {
    val granted = ContextCompat.checkSelfPermission(
      context,
      Manifest.permission.CAMERA,
    ) == PackageManager.PERMISSION_GRANTED
    return mapOf("granted" to granted, "canAskAgain" to !granted)
  }

  private fun permissionMap(response: PermissionsResponse): Map<String, Any> =
    mapOf(
      "granted" to (response.status == PermissionsStatus.GRANTED),
      "canAskAgain" to response.canAskAgain,
    )
}
