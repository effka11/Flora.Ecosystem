package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StoreLinksTest {
    private val playStore = "https://play.google.com/store/apps/details?id="
    private val fallback = UpgradeLink("https://flora.social", "Открыть flora.social")

    @Test
    fun `play build points to the configured package listing`() {
        assertEquals(
            UpgradeLink("${playStore}social.flora.mobile", "Открыть Google Play"),
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(
                    platform = "android",
                    playStoreBuild = true,
                    androidPackage = "social.flora.mobile",
                ),
            ),
        )
    }

    @Test
    fun `play build falls back to the production package when package is missing or blank`() {
        assertEquals(
            UpgradeLink("${playStore}social.flora.mobile", "Открыть Google Play"),
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(platform = "android", playStoreBuild = true),
            ),
        )
        assertEquals(
            UpgradeLink("${playStore}social.flora.mobile", "Открыть Google Play"),
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(
                    platform = "android",
                    playStoreBuild = true,
                    androidPackage = "   ",
                ),
            ),
        )
    }

    @Test
    fun `dev and sideload android builds use the website fallback`() {
        assertEquals(
            fallback,
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(
                    platform = "android",
                    playStoreBuild = false,
                    androidPackage = "social.flora.mobile",
                ),
            ),
        )
        assertEquals(fallback, StoreLinks.resolveUpgradeLink(UpgradeLinkInput(platform = "android")))
    }

    @Test
    fun `ios store url is trimmed and labels the link`() {
        assertEquals(
            UpgradeLink("https://apps.apple.com/app/id123456789", "Открыть App Store"),
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(
                    platform = "ios",
                    iosStoreUrl = "  https://apps.apple.com/app/id123456789 \n",
                ),
            ),
        )
    }

    @Test
    fun `ios falls back until a trusted store url is configured`() {
        assertEquals(fallback, StoreLinks.resolveUpgradeLink(UpgradeLinkInput(platform = "ios")))
        assertEquals(
            fallback,
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(platform = "ios", iosStoreUrl = "   "),
            ),
        )
        assertEquals(
            fallback,
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(platform = "ios", iosStoreUrl = "https://evil.example/app/id1"),
            ),
        )
    }

    @Test
    fun `web and unknown platforms fall back`() {
        assertEquals(
            fallback,
            StoreLinks.resolveUpgradeLink(
                UpgradeLinkInput(
                    platform = "web",
                    playStoreBuild = true,
                    iosStoreUrl = "https://apps.apple.com/app/id123456789",
                ),
            ),
        )
        assertEquals(
            fallback,
            StoreLinks.resolveUpgradeLink(UpgradeLinkInput(platform = "windows")),
        )
    }

    @Test
    fun `app update version parsing and comparison mirror RN`() {
        assertEquals(
            "0.7.0-alpha",
            AppLinks.parseAppUpdateVersionFromText("Новая версия Android - 0.7.0-alpha"),
        )
        assertNull(AppLinks.parseAppUpdateVersionFromText("plain broadcast"))
        assertNull(AppLinks.parseAppUpdateVersionFromText("Android -    "))
        assertTrue(AppLinks.compareFloraSocialVersions("0.6.0", "0.6.0-test") > 0)
        assertTrue(AppLinks.compareFloraSocialVersions("0.6.0-test", "0.6.0-test2") < 0)
        assertEquals(0, AppLinks.compareFloraSocialVersions("0.6.0-alpha", "0.6.0-alpha"))
        assertTrue(AppLinks.compareFloraSocialVersions("0.7.0", "0.6.9") > 0)
        assertTrue(AppLinks.isAppUpdateNotificationInstalled("Android - 0.6.0-alpha", "0.6.0"))
        assertFalse(AppLinks.isAppUpdateNotificationInstalled("Android - 0.7.0", "0.6.0"))
        assertFalse(AppLinks.isAppUpdateNotificationInstalled("nothing", "0.6.0"))
    }

    @Test
    fun `apk download url uses parsed version and rejects unsafe notification text`() {
        assertEquals(
            "https://social.flora-s.net/apk/flora-v0.7.0-alpha.apk",
            AppLinks.resolveAppUpdateApkDownloadUrl("Android - 0.7.0-alpha"),
        )
        assertEquals(
            "https://social.flora-s.net/apk/flora-v0.16.0-alpha.apk",
            AppLinks.resolveAppUpdateApkDownloadUrl(null),
        )
        assertEquals(
            "https://social.flora-s.net/apk/flora-v0.16.0-alpha.apk",
            AppLinks.resolveAppUpdateApkDownloadUrl("Android - ../evil"),
        )
        assertEquals(
            "https://social.flora-s.net/download",
            AppLinks.buildFloraSocialReleasePageUrl("0.7.0"),
        )
        assertEquals("https://gov.flora-s.net", AppLinks.resolveGovOrigin())
        assertEquals(
            "https://gov.example.net",
            AppLinks.resolveGovOrigin(" https://gov.example.net/// "),
        )
    }
}
