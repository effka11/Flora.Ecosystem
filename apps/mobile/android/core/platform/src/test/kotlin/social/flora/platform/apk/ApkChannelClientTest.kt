package social.flora.platform.apk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ApkChannelClientTest {
    private class FakeFetcher(
        private val handler: (String, Map<String, String>) -> ApkHttpResponse,
    ) : ApkHttpFetcher {
        val calls = mutableListOf<Pair<String, Map<String, String>>>()

        override fun fetch(url: String, headers: Map<String, String>): ApkHttpResponse {
            calls += url to headers
            return handler(url, headers)
        }
    }

    @Test
    fun `fetchLatest uses update json first and sends channel headers`() {
        val fetcher = FakeFetcher { url, _ ->
            if (url == ApkChannelClient.LATEST_UPDATE_URL) {
                ApkHttpResponse(200, ApkFixtures.latestJson())
            } else {
                ApkHttpResponse(404, null)
            }
        }
        val client = ApkChannelClient(fetcher, userAgent = "FloraSocial-Android/900014")
        val manifest = client.fetchLatestUpdateManifest()
        assertNotNull(manifest)
        assertEquals(1203, manifest!!.versionCode)
        assertEquals(1, fetcher.calls.size)
        val (url, headers) = fetcher.calls.single()
        assertEquals(ApkChannelClient.LATEST_UPDATE_URL, url)
        assertEquals("FloraSocial-Android/900014", headers["User-Agent"])
        assertEquals("no-cache", headers["Cache-Control"])
        assertEquals("no-cache", headers["Pragma"])
        assertEquals("application/json, */*", headers["Accept"])
    }

    @Test
    fun `fetchLatest falls back to catalog when update json is invalid or fails`() {
        val invalidLatest = FakeFetcher { url, _ ->
            if (url == ApkChannelClient.LATEST_UPDATE_URL) {
                ApkHttpResponse(200, """{"version":"1.2.3","versionCode":1,"apkUrl":"https://social.flora-s.net/apk/flora-v9.apk","sha256":"${ApkFixtures.SHA}"}""")
            } else {
                ApkHttpResponse(200, ApkFixtures.catalogJson())
            }
        }
        val fromInvalid = ApkChannelClient(invalidLatest).fetchLatestUpdateManifest()
        assertNotNull(fromInvalid)
        assertEquals(1203, fromInvalid!!.versionCode)
        assertEquals(2, invalidLatest.calls.size)

        val httpError = FakeFetcher { url, _ ->
            if (url == ApkChannelClient.LATEST_UPDATE_URL) {
                ApkHttpResponse(503, null)
            } else {
                ApkHttpResponse(200, ApkFixtures.catalogJson())
            }
        }
        assertEquals(1203, ApkChannelClient(httpError).fetchLatestUpdateManifest()!!.versionCode)
    }

    @Test
    fun `fetchLatest returns null when both channel endpoints fail`() {
        val fetcher = FakeFetcher { _, _ -> ApkHttpResponse(500, null) }
        assertNull(ApkChannelClient(fetcher).fetchLatestUpdateManifest())
        assertEquals(2, fetcher.calls.size)

        val throwing = ApkChannelClient(ApkHttpFetcher { _, _ -> throw IllegalStateException("offline") })
        assertNull(throwing.fetchLatestUpdateManifest())
        assertNull(throwing.fetchCatalog())
    }

    @Test
    fun `fetchCatalog rejects malformed body`() {
        val fetcher = FakeFetcher { _, _ -> ApkHttpResponse(200, "not-json") }
        assertNull(ApkChannelClient(fetcher).fetchCatalog())
    }

    @Test
    fun `resolveInstalledBuildOfficiality matches catalog entries`() {
        val ok = FakeFetcher { _, _ -> ApkHttpResponse(200, ApkFixtures.catalogJson()) }
        val client = ApkChannelClient(ok)
        assertTrue(client.resolveInstalledBuildOfficiality("1.2.3", 1203))
        assertFalse(client.resolveInstalledBuildOfficiality("1.2.3", 1204))
        assertFalse(client.resolveInstalledBuildOfficiality("1.2.4", 1203))
        assertFalse(client.resolveInstalledBuildOfficiality("", 1203))
    }

    @Test
    fun `resolveInstalledBuildOfficiality fails closed on network errors`() {
        val fetcher = FakeFetcher { _, _ -> ApkHttpResponse(500, null) }
        assertFalse(ApkChannelClient(fetcher).resolveInstalledBuildOfficiality("1.2.3", 1203))
        val throwing = ApkChannelClient(ApkHttpFetcher { _, _ -> throw IllegalStateException("offline") })
        assertFalse(throwing.resolveInstalledBuildOfficiality("1.2.3", 1203))
    }

    @Test
    fun `fetchCatalog accepts empty releases list`() {
        val fetcher = FakeFetcher { _, _ -> ApkHttpResponse(200, """{"releases":[]}""") }
        val catalog = ApkChannelClient(fetcher).fetchCatalog()
        assertNotNull(catalog)
        assertEquals(0, catalog!!.releases.size)
        assertNull(ApkChannelClient(fetcher).fetchLatestUpdateManifest())
    }
}
