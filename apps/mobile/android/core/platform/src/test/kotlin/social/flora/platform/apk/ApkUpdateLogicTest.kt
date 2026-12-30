package social.flora.platform.apk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ApkUpdateLogicTest {
    private fun validData(): MutableMap<String, String> = mutableMapOf(
        "version" to " 1.2.3 ",
        "versionCode" to "1203",
        "apkUrl" to " ${ApkFixtures.APK_URL} ",
        "sha256" to " ${ApkFixtures.SHA.uppercase()} ",
        "sizeBytes" to "5000",
        "notificationUuid" to " notif-1 ",
        "text" to " text ",
    )

    @Test
    fun `parses string data map with trimming and lowercase sha`() {
        val manifest = ApkUpdateLogic.parseManifestFromData(validData())
        assertNotNull(manifest)
        manifest!!
        assertEquals("1.2.3", manifest.version)
        assertEquals(1203, manifest.versionCode)
        assertEquals(ApkFixtures.APK_URL, manifest.apkUrl)
        assertEquals(ApkFixtures.SHA, manifest.sha256)
        assertEquals(5000L, manifest.sizeBytes)
        assertEquals("notif-1", manifest.notificationUuid)
        assertEquals("text", manifest.text)
    }

    @Test
    fun `rejects string data missing required fields or bad sha length`() {
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { remove("version") }))
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { remove("versionCode") }))
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { put("versionCode", "0") }))
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { remove("apkUrl") }))
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { put("sha256", "abc") }))
        assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { put("sha256", "z".repeat(64)) }))
        val noSize = ApkUpdateLogic.parseManifestFromData(validData().apply {
            put("sizeBytes", "-1")
            remove("notificationUuid")
            remove("text")
        })
        assertNotNull(noSize)
        assertNull(noSize!!.sizeBytes)
        assertNull(noSize.notificationUuid)
        assertNull(noSize.text)
    }

    @Test
    fun `rejects manifests whose apk url is untrusted or disagrees with version`() {
        for (url in listOf(
            "http://social.flora-s.net/apk/flora-v1.2.3.apk",
            "https://evil.example/apk/flora-v1.2.3.apk",
            "https://social.flora-s.net/apk/flora-v1.2.4.apk",
            "https://social.flora-s.net/apk/flora-v1.2.3.apk?x=1",
        )) {
            assertNull(ApkUpdateLogic.parseManifestFromData(validData().apply { put("apkUrl", url) }))
        }
        val base: Map<String, Any?> = mapOf(
            "version" to "1.2.3",
            "versionCode" to 1203,
            "apkUrl" to "https://evil.example/apk/flora-v1.2.3.apk",
            "sha256" to ApkFixtures.SHA,
        )
        assertNull(ApkUpdateLogic.parseManifestFromJs(base))
        assertNull(
            ApkUpdateLogic.parseManifestFromJs(
                base + ("apkUrl" to "https://social.flora-s.net/apk/flora-v1.2.3.apk") +
                    ("versionCode" to 1203.5),
            ),
        )
    }

    @Test
    fun `bounds manifest size and rejects fractional or oversized numerics`() {
        assertNull(
            ApkUpdateLogic.parseManifestFromData(
                validData().apply { put("sizeBytes", (ApkUpdateLogic.MAX_APK_SIZE_BYTES + 1).toString()) },
            ),
        )
        val base: Map<String, Any?> = mapOf(
            "version" to "1.2.3",
            "versionCode" to 1203,
            "apkUrl" to ApkFixtures.APK_URL,
            "sha256" to ApkFixtures.SHA,
        )
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("sizeBytes" to 1.5)))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("sizeBytes" to Double.POSITIVE_INFINITY)))
        assertNull(
            ApkUpdateLogic.parseManifestFromJs(base + ("sizeBytes" to ApkUpdateLogic.MAX_APK_SIZE_BYTES + 1)),
        )
        assertNull(
            ApkUpdateLogic.parseManifestFromJs(
                base + ("sizeBytes" to (ApkUpdateLogic.MAX_APK_SIZE_BYTES + 1).toString()),
            ),
        )
        val max = ApkUpdateLogic.parseManifestFromJs(
            base + ("sizeBytes" to ApkUpdateLogic.MAX_APK_SIZE_BYTES),
        )
        assertNotNull(max)
        assertEquals(ApkUpdateLogic.MAX_APK_SIZE_BYTES, max!!.sizeBytes)
        for (invalid in listOf("abc", "1.5", "999999999999999999999")) {
            assertNull(
                invalid,
                ApkUpdateLogic.parseManifestFromData(validData().apply { put("sizeBytes", invalid) }),
            )
            assertNull(
                invalid,
                ApkUpdateLogic.parseManifestFromJs(base + ("sizeBytes" to invalid)),
            )
        }
    }

    @Test
    fun `staging promotion and signing helpers are deterministic`() {
        assertTrue(ApkUpdateLogic.shouldPromoteStaging(null))
        assertTrue(ApkUpdateLogic.shouldPromoteStaging(android.app.DownloadManager.STATUS_SUCCESSFUL))
        assertFalse(ApkUpdateLogic.shouldPromoteStaging(android.app.DownloadManager.STATUS_RUNNING))
        assertFalse(ApkUpdateLogic.shouldPromoteStaging(android.app.DownloadManager.STATUS_PENDING))
        assertFalse(ApkUpdateLogic.shouldPromoteStaging(android.app.DownloadManager.STATUS_PAUSED))
        assertFalse(ApkUpdateLogic.shouldPromoteStaging(android.app.DownloadManager.STATUS_FAILED))
        assertEquals(
            android.content.pm.PackageManager.GET_SIGNATURES,
            ApkUpdateLogic.signingFlagForApi(27),
        )
        assertEquals(
            android.content.pm.PackageManager.GET_SIGNING_CERTIFICATES,
            ApkUpdateLogic.signingFlagForApi(28),
        )
        assertEquals(
            listOf("apk"),
            ApkUpdateLogic.chooseSignerSource(true, listOf("apk"), listOf("hist")),
        )
        assertEquals(
            listOf("hist"),
            ApkUpdateLogic.chooseSignerSource(false, listOf("apk"), listOf("hist")),
        )
    }

    @Test
    fun `signature pin requires a non-empty identical signer set`() {
        assertTrue(ApkUpdateLogic.signersMatch(setOf("aa"), setOf("aa")))
        assertFalse(ApkUpdateLogic.signersMatch(setOf("aa"), setOf("bb")))
        assertFalse(ApkUpdateLogic.signersMatch(setOf("aa"), setOf("aa", "bb")))
        assertFalse(ApkUpdateLogic.signersMatch(emptySet(), emptySet()))
        assertFalse(ApkUpdateLogic.signersMatch(setOf("aa"), emptySet()))
    }

    @Test
    fun `parses js map with number or string numeric fields`() {
        val numberMap: Map<String, Any?> = mapOf(
            "version" to "1.2.3",
            "versionCode" to 1203,
            "apkUrl" to ApkFixtures.APK_URL,
            "sha256" to ApkFixtures.SHA.uppercase(),
            "sizeBytes" to 5000,
            "notificationUuid" to "n-1",
            "text" to "hi",
        )
        val fromNumbers = ApkUpdateLogic.parseManifestFromJs(numberMap)
        assertNotNull(fromNumbers)
        assertEquals(1203, fromNumbers!!.versionCode)
        assertEquals(5000L, fromNumbers.sizeBytes)
        assertEquals(ApkFixtures.SHA, fromNumbers.sha256)

        val stringMap = numberMap + mapOf("versionCode" to "1204", "sizeBytes" to "7000")
        val fromStrings = ApkUpdateLogic.parseManifestFromJs(stringMap)
        assertEquals(1204, fromStrings!!.versionCode)
        assertEquals(7000L, fromStrings.sizeBytes)
    }

    @Test
    fun `rejects js map with bad fields or non positive values`() {
        val base: Map<String, Any?> = mapOf(
            "version" to "1.2.3",
            "versionCode" to 1203,
            "apkUrl" to ApkFixtures.APK_URL,
            "sha256" to ApkFixtures.SHA,
        )
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("version" to "")))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("versionCode" to 0)))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("versionCode" to "abc")))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("apkUrl" to "")))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("sha256" to "short")))
        assertNull(ApkUpdateLogic.parseManifestFromJs(base + ("sha256" to "z".repeat(64))))
        val zeroSize = ApkUpdateLogic.parseManifestFromJs(base + ("sizeBytes" to 0))
        assertNotNull(zeroSize)
        assertNull(zeroSize!!.sizeBytes)
        val noNonStringMeta = ApkUpdateLogic.parseManifestFromJs(
            base + mapOf("notificationUuid" to 42, "text" to mapOf("x" to 1)),
        )
        assertNotNull(noNonStringMeta)
        assertNull(noNonStringMeta!!.notificationUuid)
        assertNull(noNonStringMeta.text)
    }

    @Test
    fun `incomplete download compares against positive channel size only`() {
        val manifest = ApkFixtures.manifest(sizeBytes = 1000L)
        assertTrue(ApkUpdateLogic.isIncompleteDownload(999L, manifest))
        assertFalse(ApkUpdateLogic.isIncompleteDownload(1000L, manifest))
        assertFalse(ApkUpdateLogic.isIncompleteDownload(1001L, manifest))
        assertFalse(ApkUpdateLogic.isIncompleteDownload(0L, ApkFixtures.manifest(sizeBytes = null)))
        assertFalse(ApkUpdateLogic.isIncompleteDownload(0L, ApkFixtures.manifest(sizeBytes = 0L)))
        assertFalse(ApkUpdateLogic.isIncompleteDownload(-5L, ApkFixtures.manifest(sizeBytes = -10L)))
    }

    @Test
    fun `recognizes permission denied installer failures`() {
        assertTrue(ApkUpdateLogic.isPermissionDeniedInstallError("Permission Denied"))
        assertTrue(ApkUpdateLogic.isPermissionDeniedInstallError("status: permission denied"))
        assertTrue(ApkUpdateLogic.isPermissionDeniedInstallError("INSTALL_FAILED_INTERNAL_ERROR"))
        assertTrue(ApkUpdateLogic.isPermissionDeniedInstallError("install_failed_internal_error: foo"))
        assertFalse(ApkUpdateLogic.isPermissionDeniedInstallError("INSTALL_FAILED_VERSION_DOWNGRADE"))
        assertFalse(ApkUpdateLogic.isPermissionDeniedInstallError(""))
    }

    @Test
    fun `version comparison selects only strictly newer builds`() {
        assertTrue(ApkUpdateLogic.isNewerVersion(1204, 1203))
        assertFalse(ApkUpdateLogic.isNewerVersion(1203, 1203))
        assertFalse(ApkUpdateLogic.isNewerVersion(1202, 1203))
    }

    @Test
    fun `download fraction is clamped and null when total unknown`() {
        assertEquals(0.5f, ApkUpdateLogic.downloadFraction(50L, 100L)!!, 0.0001f)
        assertEquals(0f, ApkUpdateLogic.downloadFraction(-1L, 100L) ?: 0f, 0.0001f)
        assertEquals(1f, ApkUpdateLogic.downloadFraction(150L, 100L)!!, 0.0001f)
        assertNull(ApkUpdateLogic.downloadFraction(10L, 0L))
        assertNull(ApkUpdateLogic.downloadFraction(10L, -1L))
        assertNull(ApkUpdateLogic.downloadFraction(-5L, 100L))
    }
}
