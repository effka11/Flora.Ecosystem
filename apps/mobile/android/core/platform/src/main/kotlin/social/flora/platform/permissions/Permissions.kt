package social.flora.platform.permissions

/** Runtime permission families surfaced by the native shell. */
enum class PlatformPermission {
    CAMERA,
    RECORD_AUDIO,
    READ_MEDIA_IMAGES,
    READ_MEDIA_VIDEO,
    POST_NOTIFICATIONS,
}

data class PermissionSnapshot(
    val granted: Boolean,
    val canAskAgain: Boolean,
)

/**
 * Pure SDK-aware permission mapping (Android 13 media permissions, Android 13
 * notification runtime grant, legacy storage below 33). No Android imports.
 */
object PermissionLogic {
    const val CAMERA = "android.permission.CAMERA"
    const val RECORD_AUDIO = "android.permission.RECORD_AUDIO"
    const val READ_MEDIA_IMAGES = "android.permission.READ_MEDIA_IMAGES"
    const val READ_MEDIA_VIDEO = "android.permission.READ_MEDIA_VIDEO"
    const val READ_EXTERNAL_STORAGE = "android.permission.READ_EXTERNAL_STORAGE"
    const val POST_NOTIFICATIONS = "android.permission.POST_NOTIFICATIONS"

    const val ANDROID_13 = 33

    fun manifestPermissions(permission: PlatformPermission, sdkInt: Int): List<String> = when (permission) {
        PlatformPermission.CAMERA -> listOf(CAMERA)
        PlatformPermission.RECORD_AUDIO -> listOf(RECORD_AUDIO)
        PlatformPermission.READ_MEDIA_IMAGES -> if (sdkInt >= ANDROID_13) {
            listOf(READ_MEDIA_IMAGES)
        } else {
            listOf(READ_EXTERNAL_STORAGE)
        }
        PlatformPermission.READ_MEDIA_VIDEO -> if (sdkInt >= ANDROID_13) {
            listOf(READ_MEDIA_VIDEO)
        } else {
            listOf(READ_EXTERNAL_STORAGE)
        }
        PlatformPermission.POST_NOTIFICATIONS -> if (sdkInt >= ANDROID_13) {
            listOf(POST_NOTIFICATIONS)
        } else {
            emptyList()
        }
    }

    fun allManifestPermissions(sdkInt: Int): List<String> =
        PlatformPermission.entries
            .flatMap { manifestPermissions(it, sdkInt) }
            .distinct()

    fun permissionsToRequest(
        permission: PlatformPermission,
        sdkInt: Int,
        granted: (String) -> Boolean,
    ): List<String> = manifestPermissions(permission, sdkInt).filterNot(granted)

    fun requestResult(
        permission: PlatformPermission,
        sdkInt: Int,
        results: Map<String, Boolean>,
    ): PermissionSnapshot {
        val required = manifestPermissions(permission, sdkInt)
        if (required.isEmpty()) return PermissionSnapshot(granted = true, canAskAgain = false)
        val granted = required.all { results[it] == true }
        return PermissionSnapshot(granted = granted, canAskAgain = !granted)
    }

    fun snapshot(granted: Boolean, canAskAgain: Boolean): PermissionSnapshot =
        PermissionSnapshot(granted = granted, canAskAgain = canAskAgain)
}

/** Android permission check/request helper. */
object PlatformPermissions {
    fun manifestPermissions(permission: PlatformPermission): List<String> =
        PermissionLogic.manifestPermissions(permission, android.os.Build.VERSION.SDK_INT)

    fun requestArray(permission: PlatformPermission): Array<String> =
        manifestPermissions(permission).toTypedArray()

    fun isNameGranted(context: android.content.Context, permissionName: String): Boolean {
        val app = context.applicationContext ?: context
        return androidx.core.content.ContextCompat.checkSelfPermission(
            app,
            permissionName,
        ) == android.content.pm.PackageManager.PERMISSION_GRANTED
    }

    fun isGranted(context: android.content.Context, permission: PlatformPermission): Boolean =
        manifestPermissions(permission).all { isNameGranted(context, it) }

    fun pending(context: android.content.Context, permission: PlatformPermission): List<String> =
        manifestPermissions(permission).filterNot { isNameGranted(context, it) }

    fun requestSnapshot(
        permission: PlatformPermission,
        results: Map<String, Boolean>,
    ): PermissionSnapshot = PermissionLogic.requestResult(
        permission = permission,
        sdkInt = android.os.Build.VERSION.SDK_INT,
        results = results,
    )

    fun snapshot(
        context: android.content.Context,
        permission: PlatformPermission,
        activity: android.app.Activity? = null,
    ): PermissionSnapshot {
        val required = manifestPermissions(permission)
        if (required.isEmpty()) return PermissionSnapshot(granted = true, canAskAgain = false)
        if (isGranted(context, permission)) return PermissionSnapshot(granted = true, canAskAgain = true)
        val canAskAgain = activity == null || required.any { name ->
            androidx.core.app.ActivityCompat.shouldShowRequestPermissionRationale(activity, name)
        }
        return PermissionSnapshot(granted = false, canAskAgain = canAskAgain)
    }
}
