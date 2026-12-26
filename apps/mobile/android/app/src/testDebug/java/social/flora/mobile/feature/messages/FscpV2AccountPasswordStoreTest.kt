package social.flora.mobile.feature.messages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FscpV2AccountPasswordStoreTest {
    @Test
    fun `password is kept in memory with normalized owner and expires after ttl`() {
        var now = 1_000_000L
        val store = FscpV2AccountPasswordStore(now = { now })

        store.set("  OWNER-ABC  ", "secret-pass")

        assertEquals("secret-pass", store.peek("owner-abc"))
        assertEquals("secret-pass", store.peek(" OWNER-ABC "))
        assertNull(store.peek("other-owner"))

        now += FscpV2AccountPasswordStore.TTL_MS - 1
        assertEquals("secret-pass", store.peek("owner-abc"))

        now += 1
        assertNull(store.peek("owner-abc"))
    }

    @Test
    fun `blank password clears the entry and blank owner is ignored`() {
        val store = FscpV2AccountPasswordStore(now = { 0L })

        store.set("owner-a", "pass-a")
        store.set("owner-b", "pass-b")
        store.set("   ", "ignored")
        store.set("owner-a", "   ")

        assertNull(store.peek("owner-a"))
        assertEquals("pass-b", store.peek("owner-b"))
        assertNull(store.peek("   "))
    }

    @Test
    fun `clear and clearAll drop stored passwords`() {
        val store = FscpV2AccountPasswordStore(now = { 0L })
        store.set("owner-a", "pass-a")
        store.set("owner-b", "pass-b")

        store.clear("OWNER-A")
        assertNull(store.peek("owner-a"))
        assertEquals("pass-b", store.peek("owner-b"))

        store.clearAll()
        assertNull(store.peek("owner-b"))
    }

    @Test
    fun `handoff binds a fresh login password to the owner exactly once`() {
        val store = FscpV2AccountPasswordStore(now = { 5_000L })

        store.rememberPending("login-pass")
        assertTrue(store.hasPending())

        assertTrue(store.bindPending("  OWNER-ABC  ") { true })
        assertEquals("login-pass", store.peek("owner-abc"))
        assertFalse(store.hasPending())

        // A duplicate observer that loses the take cannot steal or overwrite the bound value.
        assertFalse(store.bindPending("owner-abc") { true })
        assertEquals("login-pass", store.peek("owner-abc"))
        assertNull(store.peek("other-owner"))
    }

    @Test
    fun `expired pending handoff is not bound to any owner`() {
        var now = 1_000L
        val store = FscpV2AccountPasswordStore(now = { now })

        store.rememberPending("login-pass")
        now += FscpV2AccountPasswordStore.TTL_MS

        assertFalse(store.hasPending())
        assertFalse(store.bindPending("owner-a") { true })
        assertNull(store.peek("owner-a"))
    }

    @Test
    fun `logout clearAll drops a pending handoff so it cannot cross accounts`() {
        val store = FscpV2AccountPasswordStore(now = { 0L })

        store.set("owner-a", "old-pass")
        store.rememberPending("login-pass")
        store.clearAll()

        assertFalse(store.hasPending())
        assertFalse(store.bindPending("owner-b") { true })
        assertNull(store.peek("owner-a"))
        assertNull(store.peek("owner-b"))
    }

    @Test
    fun `blank owner does not consume a fresh handoff and blank password clears it`() {
        val store = FscpV2AccountPasswordStore(now = { 0L })

        store.rememberPending("login-pass")
        assertFalse(store.bindPending("   ") { true })
        assertTrue(store.hasPending())

        store.rememberPending("   ")
        assertFalse(store.hasPending())
        assertFalse(store.bindPending("owner-a") { true })
    }

    @Test
    fun `failed session guard leaves pending so a new login binds to the new owner`() {
        val store = FscpV2AccountPasswordStore(now = { 0L })

        // Stale resolver: the session identity changed under the guard, so the take is refused.
        store.rememberPending("stale-pass")
        assertFalse(store.bindPending("owner-a") { false })
        assertTrue(store.hasPending())
        assertNull(store.peek("owner-a"))

        // The new login replaces the pending handoff; the fresh session binds it to its owner.
        store.rememberPending("fresh-pass")
        assertTrue(store.bindPending("owner-b") { true })
        assertEquals("fresh-pass", store.peek("owner-b"))
        assertNull(store.peek("owner-a"))
    }
}
