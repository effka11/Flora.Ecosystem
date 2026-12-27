package social.flora.platform.apk

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL

data class ApkHttpResponse(val status: Int, val body: String?)

fun interface ApkHttpFetcher {
    fun fetch(url: String, headers: Map<String, String>): ApkHttpResponse
}

/** Direct channel HTTP (`social.flora-s.net`, outside the API origin proxy). */
class HttpUrlConnectionApkFetcher(
    private val timeoutMs: Int = DEFAULT_TIMEOUT_MS,
) : ApkHttpFetcher {
    override fun fetch(url: String, headers: Map<String, String>): ApkHttpResponse {
        var currentUrl = url
        var hops = 0
        while (true) {
            val connection = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = timeoutMs
                readTimeout = timeoutMs
                instanceFollowRedirects = false
                for ((name, value) in headers) setRequestProperty(name, value)
            }
            val status: Int
            val location: String?
            try {
                status = connection.responseCode
                if (status !in 300..399) {
                    if (status !in 200..299) {
                        return ApkHttpResponse(status, null)
                    }
                    val body = connection.inputStream.use(::readBounded)
                    return ApkHttpResponse(status, body)
                }
                location = connection.getHeaderField("Location")
            } finally {
                connection.disconnect()
            }
            if (hops >= MAX_REDIRECTS) {
                return ApkHttpResponse(status, null)
            }
            val next = UpdateUrlAllowlist.resolveAllowedRedirect(currentUrl, location)
                ?: return ApkHttpResponse(status, null)
            currentUrl = next
            hops += 1
        }
    }

    private fun readBounded(input: java.io.InputStream): String? {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_BODY_BYTES) return null
            output.write(buffer, 0, read)
        }
        return output.toString(Charsets.UTF_8.name())
    }

    private companion object {
        const val DEFAULT_TIMEOUT_MS = 20_000
        const val MAX_BODY_BYTES = 2 * 1024 * 1024
        const val MAX_REDIRECTS = 3
    }
}

/**
 * Fetches and validates the Flora channel manifest/catalog (port of RN
 * `channel_release.ts`). `update.json` is tried first and `releases.json` is
 * the fallback; every URL goes through [UpdateUrlAllowlist].
 */
class ApkChannelClient(
    private val fetcher: ApkHttpFetcher,
    private val userAgent: String = DEFAULT_USER_AGENT,
) {
    private fun headers(): Map<String, String> = mapOf(
        "Accept" to "application/json, */*",
        "User-Agent" to userAgent,
        // Avoid sticky HTTP caches serving a previous update.json (wrong sha256).
        "Cache-Control" to "no-cache",
        "Pragma" to "no-cache",
    )

    private fun fetchBody(url: String): String? {
        if (!UpdateUrlAllowlist.isAllowed(url)) return null
        val response = runCatching { fetcher.fetch(url, headers()) }.getOrNull() ?: return null
        if (response.status !in 200..299) return null
        return response.body
    }

    fun fetchCatalog(): ApkChannelCatalog? {
        val body = fetchBody(RELEASES_URL) ?: return null
        return ApkChannelParser.parseCatalog(body)
    }

    fun fetchLatestUpdateManifest(): UpdateManifest? {
        val latestBody = fetchBody(LATEST_UPDATE_URL)
        if (latestBody != null) {
            ApkChannelParser.parseLatestManifest(latestBody)?.let { return it }
        }
        val catalog = fetchCatalog() ?: return null
        val first = catalog.releases.firstOrNull() ?: return null
        return ApkChannelParser.releaseToManifest(first)
    }

    fun resolveInstalledBuildOfficiality(
        installedVersion: String,
        installedVersionCode: Int,
    ): Boolean {
        val catalog = runCatching { fetchCatalog() }.getOrNull() ?: return false
        return ApkManifestSecurity.isOfficialChannelRelease(
            installedVersion = installedVersion,
            installedVersionCode = installedVersionCode,
            releases = catalog.releases,
        )
    }

    companion object {
        const val LATEST_UPDATE_URL =
            "https://social.flora-s.net/apk/flora.social-android-update.json"
        const val RELEASES_URL = "https://social.flora-s.net/apk/releases.json"
        const val DEFAULT_USER_AGENT = "FloraSocial-Android/0"

        fun android(context: Context): ApkChannelClient {
            val app = context.applicationContext ?: context
            val build = installedBuildNumber(app)
            return ApkChannelClient(
                fetcher = HttpUrlConnectionApkFetcher(),
                userAgent = "FloraSocial-Android/$build",
            )
        }

        private fun installedBuildNumber(context: Context): String = runCatching {
            val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                context.packageManager.getPackageInfo(
                    context.packageName,
                    PackageManager.PackageInfoFlags.of(0),
                )
            } else {
                @Suppress("DEPRECATION")
                context.packageManager.getPackageInfo(context.packageName, 0)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                info.longVersionCode.toString()
            } else {
                @Suppress("DEPRECATION")
                info.versionCode.toString()
            }
        }.getOrDefault("0")
    }
}
