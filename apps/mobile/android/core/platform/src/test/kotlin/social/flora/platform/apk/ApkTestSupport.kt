package social.flora.platform.apk

internal class InMemoryApkStorage : ApkKeyValueStorage {
    val strings = LinkedHashMap<String, String>()
    val ints = LinkedHashMap<String, Int>()
    val longs = LinkedHashMap<String, Long>()
    val booleans = LinkedHashMap<String, Boolean>()

    override fun getString(key: String): String? = strings[key]

    override fun putString(key: String, value: String?) {
        if (value == null) strings.remove(key) else strings[key] = value
    }

    override fun getInt(key: String, default: Int): Int = ints[key] ?: default

    override fun putInt(key: String, value: Int) {
        ints[key] = value
    }

    override fun getLong(key: String, default: Long): Long = longs[key] ?: default

    override fun putLong(key: String, value: Long) {
        longs[key] = value
    }

    override fun getBoolean(key: String, default: Boolean): Boolean = booleans[key] ?: default

    override fun putBoolean(key: String, value: Boolean) {
        booleans[key] = value
    }

    override fun remove(key: String) {
        strings.remove(key)
        ints.remove(key)
        longs.remove(key)
        booleans.remove(key)
    }

    override fun clear() {
        strings.clear()
        ints.clear()
        longs.clear()
        booleans.clear()
    }
}

internal object ApkFixtures {
    const val SHA = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    const val VERSION = "1.2.3"
    const val APK_URL = "https://social.flora-s.net/apk/flora-v1.2.3.apk"

    fun manifest(
        version: String = VERSION,
        versionCode: Int = 1203,
        apkUrl: String = APK_URL,
        sha256: String = SHA,
        sizeBytes: Long? = 1000L,
        notificationUuid: String? = null,
        text: String? = null,
    ): UpdateManifest = UpdateManifest(
        version = version,
        versionCode = versionCode,
        apkUrl = apkUrl,
        sha256 = sha256,
        sizeBytes = sizeBytes,
        notificationUuid = notificationUuid,
        text = text,
    )

    fun latestJson(
        version: String = VERSION,
        versionCode: Int = 1203,
        apkUrl: String = APK_URL,
        sha256: String = SHA,
        sizeBytes: Long = 5000L,
    ): String =
        """{"version":"$version","versionCode":$versionCode,"apkUrl":"$apkUrl","sha256":"$sha256","sizeBytes":$sizeBytes}"""

    fun catalogJson(): String =
        """{"updatedAt":"2026-01-01T00:00:00.000Z","releases":[{"version":"$VERSION","versionCode":1203,"apkFileName":"flora-v$VERSION.apk","apkUrl":"$APK_URL","sha256":"$SHA","sizeBytes":5000,"publishedAt":"2026-01-01T00:00:00.000Z"}]}"""
}
