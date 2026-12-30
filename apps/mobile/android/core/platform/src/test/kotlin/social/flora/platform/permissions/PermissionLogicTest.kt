package social.flora.platform.permissions

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PermissionLogicTest {
    @Test
    fun `camera and microphone use stable manifest names`() {
        assertEquals(listOf("android.permission.CAMERA"), PermissionLogic.manifestPermissions(PlatformPermission.CAMERA, 34))
        assertEquals(
            listOf("android.permission.RECORD_AUDIO"),
            PermissionLogic.manifestPermissions(PlatformPermission.RECORD_AUDIO, 34),
        )
    }

    @Test
    fun `media permissions switch at android 13`() {
        assertEquals(
            listOf("android.permission.READ_EXTERNAL_STORAGE"),
            PermissionLogic.manifestPermissions(PlatformPermission.READ_MEDIA_IMAGES, 32),
        )
        assertEquals(
            listOf("android.permission.READ_MEDIA_IMAGES"),
            PermissionLogic.manifestPermissions(PlatformPermission.READ_MEDIA_IMAGES, 33),
        )
        assertEquals(
            listOf("android.permission.READ_EXTERNAL_STORAGE"),
            PermissionLogic.manifestPermissions(PlatformPermission.READ_MEDIA_VIDEO, 32),
        )
        assertEquals(
            listOf("android.permission.READ_MEDIA_VIDEO"),
            PermissionLogic.manifestPermissions(PlatformPermission.READ_MEDIA_VIDEO, 33),
        )
    }

    @Test
    fun `notifications are implicit before android 13`() {
        assertTrue(PermissionLogic.manifestPermissions(PlatformPermission.POST_NOTIFICATIONS, 32).isEmpty())
        assertEquals(
            listOf("android.permission.POST_NOTIFICATIONS"),
            PermissionLogic.manifestPermissions(PlatformPermission.POST_NOTIFICATIONS, 33),
        )
    }

    @Test
    fun `all manifest permissions are sdk aware and deduped`() {
        val legacy = PermissionLogic.allManifestPermissions(32)
        assertTrue(legacy.contains(PermissionLogic.CAMERA))
        assertTrue(legacy.contains(PermissionLogic.RECORD_AUDIO))
        assertTrue(legacy.contains(PermissionLogic.READ_EXTERNAL_STORAGE))
        assertFalse(legacy.contains(PermissionLogic.READ_MEDIA_IMAGES))
        assertFalse(legacy.contains(PermissionLogic.POST_NOTIFICATIONS))
        assertEquals(legacy.size, legacy.distinct().size)

        val modern = PermissionLogic.allManifestPermissions(34)
        assertTrue(modern.contains(PermissionLogic.READ_MEDIA_IMAGES))
        assertTrue(modern.contains(PermissionLogic.READ_MEDIA_VIDEO))
        assertTrue(modern.contains(PermissionLogic.POST_NOTIFICATIONS))
        assertFalse(modern.contains(PermissionLogic.READ_EXTERNAL_STORAGE))
        assertEquals(modern.size, modern.distinct().size)
    }

    @Test
    fun `permissions to request filters already granted names`() {
        assertEquals(
            listOf(PermissionLogic.RECORD_AUDIO),
            PermissionLogic.permissionsToRequest(PlatformPermission.RECORD_AUDIO, 34) { false },
        )
        assertTrue(
            PermissionLogic.permissionsToRequest(PlatformPermission.READ_MEDIA_IMAGES, 33) { true }.isEmpty(),
        )
        assertTrue(
            PermissionLogic.permissionsToRequest(PlatformPermission.POST_NOTIFICATIONS, 32) { false }.isEmpty(),
        )
    }

    @Test
    fun `request result marks partial grants as denied`() {
        val granted = PermissionLogic.requestResult(
            PlatformPermission.RECORD_AUDIO,
            34,
            mapOf(PermissionLogic.RECORD_AUDIO to true),
        )
        assertEquals(PermissionSnapshot(granted = true, canAskAgain = false), granted)
        val denied = PermissionLogic.requestResult(
            PlatformPermission.RECORD_AUDIO,
            34,
            emptyMap(),
        )
        assertEquals(PermissionSnapshot(granted = false, canAskAgain = true), denied)
        val implicit = PermissionLogic.requestResult(
            PlatformPermission.POST_NOTIFICATIONS,
            32,
            emptyMap(),
        )
        assertEquals(PermissionSnapshot(granted = true, canAskAgain = false), implicit)
    }

    @Test
    fun `snapshot helper keeps granted and rationale flags`() {
        assertEquals(PermissionSnapshot(true, true), PermissionLogic.snapshot(true, true))
        assertEquals(PermissionSnapshot(false, false), PermissionLogic.snapshot(false, false))
    }
}
