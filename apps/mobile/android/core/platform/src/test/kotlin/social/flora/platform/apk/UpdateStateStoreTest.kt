package social.flora.platform.apk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateStateStoreTest {
    private fun newStore(storage: InMemoryApkStorage = InMemoryApkStorage()) =
        UpdateStateStore(storage) to storage

    @Test
    fun `defaults to idle without manifest download id or error`() {
        val (store, _) = newStore()
        assertEquals(UpdatePhase.IDLE, store.getPhase())
        assertNull(store.getManifest())
        assertEquals(-1L, store.getDownloadId())
        assertNull(store.getLastError())
        assertFalse(store.isAutoUpdateEnabled())
    }

    @Test
    fun `saves and reads manifest lowercasing sha and dropping non-positive size`() {
        val (store, storage) = newStore()
        store.saveManifest(
            ApkFixtures.manifest(sha256 = ApkFixtures.SHA.uppercase(), sizeBytes = 0L),
        )
        val manifest = store.getManifest()
        assertEquals("1.2.3", manifest?.version)
        assertEquals(1203, manifest?.versionCode)
        assertEquals(ApkFixtures.APK_URL, manifest?.apkUrl)
        assertEquals(ApkFixtures.SHA, manifest?.sha256)
        assertNull(manifest?.sizeBytes)
        assertEquals(ApkFixtures.SHA, storage.strings["sha256"])
    }

    @Test
    fun `manifest keeps optional notification metadata and positive size`() {
        val (store, _) = newStore()
        store.saveManifest(
            ApkFixtures.manifest(
                sizeBytes = 12345L,
                notificationUuid = "notif-1",
                text = "Новая версия Android - 1.2.3",
            ),
        )
        val manifest = store.getManifest()!!
        assertEquals(12345L, manifest.sizeBytes)
        assertEquals("notif-1", manifest.notificationUuid)
        assertEquals("Новая версия Android - 1.2.3", manifest.text)
    }

    @Test
    fun `invalid persisted manifest fields yield null`() {
        val (store, storage) = newStore()
        store.saveManifest(ApkFixtures.manifest())
        storage.putInt("versionCode", 0)
        assertNull(store.getManifest())
        storage.putInt("versionCode", 1203)
        storage.putString("version", "   ")
        assertNull(store.getManifest())
        storage.putString("version", "1.2.3")
        storage.putString("apkUrl", "")
        assertNull(store.getManifest())
        storage.putString("apkUrl", ApkFixtures.APK_URL)
        storage.putString("sha256", "")
        assertNull(store.getManifest())
    }

    @Test
    fun `persists phases and falls back to idle on unknown value`() {
        val (store, storage) = newStore()
        for (phase in UpdatePhase.entries) {
            store.setPhase(phase)
            assertEquals(phase, store.getPhase())
        }
        storage.putString("phase", "BOGUS")
        assertEquals(UpdatePhase.IDLE, store.getPhase())
    }

    @Test
    fun `tracks download id and last error`() {
        val (store, _) = newStore()
        store.setDownloadId(42L)
        assertEquals(42L, store.getDownloadId())
        store.setLastError("boom")
        assertEquals("boom", store.getLastError())
        store.clearError()
        assertNull(store.getLastError())
        store.setLastError("again")
        store.setLastError(null)
        assertNull(store.getLastError())
    }

    @Test
    fun `resetToIdle clears phase error and download id but keeps manifest and auto flag`() {
        val (store, _) = newStore()
        store.saveManifest(ApkFixtures.manifest())
        store.setAutoUpdateEnabled(true)
        store.setDownloadId(7L)
        store.setLastError("failed")
        store.setPhase(UpdatePhase.FAILED)

        store.resetToIdle()
        assertEquals(UpdatePhase.IDLE, store.getPhase())
        assertNull(store.getLastError())
        assertEquals(-1L, store.getDownloadId())
        assertEquals(1203, store.getManifest()?.versionCode)
        assertTrue(store.isAutoUpdateEnabled())
    }

    @Test
    fun `auto update preference toggles independently`() {
        val (store, _) = newStore()
        store.setAutoUpdateEnabled(true)
        assertTrue(store.isAutoUpdateEnabled())
        store.setAutoUpdateEnabled(false)
        assertFalse(store.isAutoUpdateEnabled())
    }

    @Test
    fun `toJsMap exposes the state snapshot`() {
        val (store, _) = newStore()
        store.saveManifest(ApkFixtures.manifest(sizeBytes = 999L, text = "hi"))
        store.setPhase(UpdatePhase.READY)
        store.setDownloadId(5L)
        store.setAutoUpdateEnabled(true)
        val map = store.toJsMap()
        assertEquals("READY", map["phase"])
        assertEquals("1.2.3", map["version"])
        assertEquals(1203, map["versionCode"])
        assertEquals(ApkFixtures.APK_URL, map["apkUrl"])
        assertEquals(ApkFixtures.SHA, map["sha256"])
        assertEquals(999L, map["sizeBytes"])
        assertNull(map["lastError"])
        assertEquals(5L, map["downloadId"])
        assertEquals(true, map["autoUpdateEnabled"])
    }

    @Test
    fun `storage clear removes all keys`() {
        val (store, storage) = newStore()
        store.saveManifest(ApkFixtures.manifest())
        store.setPhase(UpdatePhase.FAILED)
        store.setLastError("x")
        storage.clear()
        assertEquals(UpdatePhase.IDLE, store.getPhase())
        assertNull(store.getManifest())
        assertNull(store.getLastError())
    }
}
