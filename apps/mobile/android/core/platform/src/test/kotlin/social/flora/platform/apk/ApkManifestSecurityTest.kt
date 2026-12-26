package social.flora.platform.apk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ApkManifestSecurityTest {
    @Test
    fun `normalizes trusted sha256 and rejects malformed values`() {
        assertEquals(ApkFixtures.SHA, ApkManifestSecurity.normalizeTrustedSha256(" ${ApkFixtures.SHA.uppercase()} "))
        assertNull(ApkManifestSecurity.normalizeTrustedSha256("abc"))
        assertNull(ApkManifestSecurity.normalizeTrustedSha256("z".repeat(64)))
        assertNull(ApkManifestSecurity.normalizeTrustedSha256("g".repeat(64)))
        assertNull(ApkManifestSecurity.normalizeTrustedSha256(null))
        assertNull(ApkManifestSecurity.normalizeTrustedSha256(42))
    }

    @Test
    fun `validates safe release version syntax`() {
        assertTrue(ApkManifestSecurity.isSafeReleaseVersion("1.2.3"))
        assertTrue(ApkManifestSecurity.isSafeReleaseVersion("0.16.0-alpha"))
        assertTrue(ApkManifestSecurity.isSafeReleaseVersion("v2+beta_1"))
        assertFalse(ApkManifestSecurity.isSafeReleaseVersion(""))
        assertFalse(ApkManifestSecurity.isSafeReleaseVersion(".1"))
        assertFalse(ApkManifestSecurity.isSafeReleaseVersion("1/2"))
        assertFalse(ApkManifestSecurity.isSafeReleaseVersion("1 2"))
        assertFalse(ApkManifestSecurity.isSafeReleaseVersion("a".repeat(129)))
    }

    @Test
    fun `extracts version only from trusted channel apk urls`() {
        assertEquals("1.2.3", ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertEquals("0.16.0-alpha", ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net/apk/flora.social-v0.16.0-alpha-android.apk"))
        assertEquals("0.16.0", ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net/apk/flora.social-v0.16.0-android-abcdef12.apk"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("http://social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("https://evil.example/apk/flora-v1.2.3.apk"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net:8443/apk/flora-v1.2.3.apk"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("https://user@social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net/apk/flora-v1.2.3.apk?x=1"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl("https://social.flora-s.net/apk/flora.social-android-update.json"))
        assertNull(ApkManifestSecurity.trustedApkVersionFromUrl(null))
        assertTrue(ApkManifestSecurity.isTrustedApkUrl("https://social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertFalse(ApkManifestSecurity.isTrustedApkUrl(42))
    }

    @Test
    fun `officiality requires matching version and versionCode in catalog`() {
        val release = ApkChannelRelease(
            version = "1.2.3",
            versionCode = 1203,
            apkFileName = "flora-v1.2.3.apk",
            apkUrl = ApkFixtures.APK_URL,
            sha256 = ApkFixtures.SHA,
            sizeBytes = 1000L,
            publishedAt = "2026-01-01T00:00:00.000Z",
        )
        assertTrue(ApkManifestSecurity.isOfficialChannelRelease("1.2.3", 1203, listOf(release)))
        assertFalse(ApkManifestSecurity.isOfficialChannelRelease("1.2.3", 1204, listOf(release)))
        assertFalse(ApkManifestSecurity.isOfficialChannelRelease("1.2.4", 1203, listOf(release)))
        assertFalse(ApkManifestSecurity.isOfficialChannelRelease("1.2.3", 1203, emptyList()))
        assertFalse(ApkManifestSecurity.isOfficialChannelRelease("", 1203, listOf(release)))
        assertFalse(ApkManifestSecurity.isOfficialChannelRelease("1.2.3", 0, listOf(release)))
    }

    @Test
    fun `parses latest manifest with BOM size and sha normalization`() {
        val body = "\uFEFF" + ApkFixtures.latestJson(sha256 = ApkFixtures.SHA.uppercase())
        val manifest = ApkChannelParser.parseLatestManifest(body)
        assertNotNull(manifest)
        manifest!!
        assertEquals("1.2.3", manifest.version)
        assertEquals(1203, manifest.versionCode)
        assertEquals(ApkFixtures.APK_URL, manifest.apkUrl)
        assertEquals(ApkFixtures.SHA, manifest.sha256)
        assertEquals(5000L, manifest.sizeBytes)
    }

    @Test
    fun `rejects latest manifest with mismatched url bad sha or bad fields`() {
        assertNull(ApkChannelParser.parseLatestManifest(""))
        assertNull(ApkChannelParser.parseLatestManifest("[]"))
        assertNull(ApkChannelParser.parseLatestManifest("not json"))
        assertNull(ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(apkUrl = "https://social.flora-s.net/apk/flora-v1.2.4.apk")))
        assertNull(ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(sha256 = "abc")))
        assertNull(ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(versionCode = 0)))
        assertNull(ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(version = "bad version")))
        assertNull(ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(apkUrl = "http://social.flora-s.net/apk/flora-v1.2.3.apk")))
        assertNull(ApkChannelParser.parseLatestManifest("""{"version":"1.2.3","versionCode":1203,"apkUrl":"https://social.flora-s.net/apk/flora-v1.2.3.apk"}"""))
        val negativeSize = ApkChannelParser.parseLatestManifest(ApkFixtures.latestJson(sizeBytes = -5))
        assertNotNull(negativeSize)
        assertNull(negativeSize!!.sizeBytes)
    }

    @Test
    fun `parses catalog and skips invalid releases`() {
        val body = """{"releases":[
            {"version":"1.2.3","versionCode":1203,"apkUrl":"${ApkFixtures.APK_URL}","sha256":"${ApkFixtures.SHA}","sizeBytes":5000},
            {"version":"1.2.4","versionCode":0,"apkUrl":"https://social.flora-s.net/apk/flora-v1.2.4.apk","sha256":"${ApkFixtures.SHA}"},
            {"version":"1.2.5","versionCode":1205,"apkUrl":"https://social.flora-s.net/apk/flora-v9.9.9.apk","sha256":"${ApkFixtures.SHA}"},
            {"version":"1.2.6","versionCode":1206,"apkUrl":"https://social.flora-s.net/apk/flora-v1.2.6.apk","sha256":"xyz"},
            "junk"
        ]}"""
        val catalog = ApkChannelParser.parseCatalog(body)
        assertNotNull(catalog)
        catalog!!
        assertEquals(1, catalog.releases.size)
        val release = catalog.releases.first()
        assertEquals("1.2.3", release.version)
        assertEquals("flora-v1.2.3.apk", release.apkFileName)
        assertEquals("1970-01-01T00:00:00.000Z", release.publishedAt)
        assertEquals("1970-01-01T00:00:00.000Z", catalog.updatedAt)
    }

    @Test
    fun `rejects catalog without releases array`() {
        assertNull(ApkChannelParser.parseCatalog("{}"))
        assertNull(ApkChannelParser.parseCatalog("""{"releases":{}}"""))
        assertNull(ApkChannelParser.parseCatalog("broken"))
        assertNull(ApkChannelParser.parseCatalog(""))
        val empty = ApkChannelParser.parseCatalog("""{"releases":[]}""")
        assertNotNull(empty)
        assertEquals(0, empty!!.releases.size)
    }

    @Test
    fun `converts validated release to manifest`() {
        val release = ApkChannelRelease(
            version = "1.2.3",
            versionCode = 1203,
            apkFileName = "flora-v1.2.3.apk",
            apkUrl = ApkFixtures.APK_URL,
            sha256 = ApkFixtures.SHA,
            sizeBytes = 5000L,
            publishedAt = "2026-01-01T00:00:00.000Z",
        )
        val manifest = ApkChannelParser.releaseToManifest(release)
        assertNotNull(manifest)
        assertEquals(ApkFixtures.SHA, manifest!!.sha256)
        assertEquals(5000L, manifest.sizeBytes)
        assertNull(ApkChannelParser.releaseToManifest(release.copy(sha256 = "bad")))
        assertNull(ApkChannelParser.releaseToManifest(release.copy(version = "1.2.4")))
        assertNull(ApkChannelParser.releaseToManifest(release.copy(versionCode = 0)))
    }
}
