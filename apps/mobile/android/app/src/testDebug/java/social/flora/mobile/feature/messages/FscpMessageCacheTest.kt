package social.flora.mobile.feature.messages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FscpMessageCacheTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val otherOwner = "22222222-2222-4222-8222-222222222222"
    private val wire = "fscp2:wire-one"
    private val otherWire = "fscp2:wire-two"

    private fun opened(text: String) = FscpReceiveUiOutcome.Opened(
        text = text,
        senderUserUuid = "33333333-3333-4333-8333-333333333333",
        senderDeviceUuid = "44444444-4444-4444-8444-444444444444",
    )

    private class FakeUnreadableStore : FscpLegacyUnreadableStore {
        val entries = mutableMapOf<String, MutableSet<String>>()

        override fun contains(ownerUserUuid: String, wireHash: String): Boolean =
            entries[ownerUserUuid]?.contains(wireHash) == true

        override fun add(ownerUserUuid: String, wireHash: String) {
            entries.getOrPut(ownerUserUuid) { mutableSetOf() }.add(wireHash)
        }

        override fun clear(ownerUserUuid: String?) {
            if (ownerUserUuid == null) entries.clear() else entries.remove(ownerUserUuid)
        }
    }

    @Test
    fun `preview cache is owner scoped and normalizes the owner key`() {
        val cache = FscpMessageCache()
        cache.putPreview(owner, wire, FscpPreviewUiState.Ready("hello"))

        assertEquals(FscpPreviewUiState.Ready("hello"), cache.getPreview(owner, wire))
        assertEquals(
            FscpPreviewUiState.Ready("hello"),
            cache.getPreview("  " + owner.uppercase() + "  ", wire),
        )
        assertNull(cache.getPreview(otherOwner, wire))
        assertNull(cache.getPreview("   ", wire))
        assertNull(cache.getPreview(owner, "   "))
    }

    @Test
    fun `preview cache accepts only terminal preview states`() {
        val cache = FscpMessageCache()
        val terminal = listOf(
            FscpPreviewUiState.Ready("text"),
            FscpPreviewUiState.Media,
            FscpPreviewUiState.Voice,
            FscpPreviewUiState.Passthrough,
            FscpPreviewUiState.Unavailable,
            FscpPreviewUiState.OwnOtherDevice,
        )
        for ((index, state) in terminal.withIndex()) {
            val targetWire = "fscp2:terminal-$index"
            cache.putPreview(owner, targetWire, state)
            assertEquals(state, cache.getPreview(owner, targetWire))
        }

        cache.putPreview(owner, wire, FscpPreviewUiState.Ready("stale"))
        cache.putPreview(owner, wire, FscpPreviewUiState.Decrypting)
        assertNull(cache.getPreview(owner, wire))

        cache.putPreview(owner, wire, FscpPreviewUiState.Ready("stale"))
        cache.putPreview(owner, wire, FscpPreviewUiState.Failed)
        assertNull(cache.getPreview(owner, wire))
    }

    @Test
    fun `preview cache evicts the oldest entries beyond the per-owner cap`() {
        val cache = FscpMessageCache(maxPreviewsPerOwner = 2)
        cache.putPreview(owner, "fscp2:w1", FscpPreviewUiState.Ready("1"))
        cache.putPreview(owner, "fscp2:w2", FscpPreviewUiState.Ready("2"))
        cache.putPreview(otherOwner, "fscp2:w1", FscpPreviewUiState.Ready("other"))

        cache.putPreview(owner, "fscp2:w3", FscpPreviewUiState.Ready("3"))

        assertNull(cache.getPreview(owner, "fscp2:w1"))
        assertEquals(FscpPreviewUiState.Ready("2"), cache.getPreview(owner, "fscp2:w2"))
        assertEquals(FscpPreviewUiState.Ready("3"), cache.getPreview(owner, "fscp2:w3"))
        assertEquals(FscpPreviewUiState.Ready("other"), cache.getPreview(otherOwner, "fscp2:w1"))

        // Re-putting an existing entry refreshes its position; the next oldest is evicted.
        cache.putPreview(owner, "fscp2:w2", FscpPreviewUiState.Ready("2b"))
        cache.putPreview(owner, "fscp2:w4", FscpPreviewUiState.Ready("4"))
        assertNull(cache.getPreview(owner, "fscp2:w3"))
        assertEquals(FscpPreviewUiState.Ready("2b"), cache.getPreview(owner, "fscp2:w2"))
        assertEquals(FscpPreviewUiState.Ready("4"), cache.getPreview(owner, "fscp2:w4"))
    }

    @Test
    fun `received cache stores opened content per owner and evicts oldest`() {
        val cache = FscpMessageCache(maxWiresPerOwner = 2)
        val first = opened("first")
        val second = opened("second")
        cache.putReceived(owner, "fscp2:r1", first)
        cache.putReceived(owner, "fscp2:r2", second)
        assertEquals(first, cache.getReceived(owner.uppercase(), "fscp2:r1"))
        assertNull(cache.getReceived(otherOwner, "fscp2:r1"))

        cache.putReceived(owner, "fscp2:r3", opened("third"))
        assertNull(cache.getReceived(owner, "fscp2:r1"))
        assertEquals(second, cache.getReceived(owner, "fscp2:r2"))
        assertEquals(opened("third"), cache.getReceived(owner, "fscp2:r3"))
    }

    @Test
    fun `preview cache never fills or answers the received store`() {
        val cache = FscpMessageCache()
        cache.putPreview(owner, wire, FscpPreviewUiState.Ready("preview"))
        assertNull(cache.getReceived(owner, wire))

        val received = opened("opened")
        cache.putReceived(owner, wire, received)
        assertEquals(FscpPreviewUiState.Ready("preview"), cache.getPreview(owner, wire))
        assertEquals(received, cache.getReceived(owner, wire))
        assertNull(cache.getPreview(owner, otherWire))
        assertNull(cache.getReceived(owner, otherWire))
    }

    @Test
    fun `unreadable legacy store is owner scoped normalized bounded and cleared`() {
        val cache = FscpMessageCache(maxWiresPerOwner = 2)
        assertFalse(cache.isUnreadable(owner, "fscp1:a"))

        cache.markUnreadable(owner, "fscp1:a")
        assertTrue(cache.isUnreadable("  " + owner.uppercase() + "  ", "fscp1:a"))
        assertFalse(cache.isUnreadable(otherOwner, "fscp1:a"))
        assertFalse(cache.isUnreadable("   ", "fscp1:a"))
        assertFalse(cache.isUnreadable(owner, "   "))
        assertNull(cache.getPreview(owner, "fscp1:a"))
        assertNull(cache.getReceived(owner, "fscp1:a"))

        cache.markUnreadable(owner, "fscp1:b")
        cache.markUnreadable(owner, "fscp1:c")
        assertFalse(cache.isUnreadable(owner, "fscp1:a"))
        assertTrue(cache.isUnreadable(owner, "fscp1:b"))
        assertTrue(cache.isUnreadable(owner, "fscp1:c"))

        cache.clear(owner)
        assertFalse(cache.isUnreadable(owner, "fscp1:b"))
        cache.markUnreadable(owner, "fscp1:d")
        cache.clear()
        assertFalse(cache.isUnreadable(owner, "fscp1:d"))
    }

    @Test
    fun `unreadable verdict survives a new cache through the persistent store`() {
        val store = FakeUnreadableStore()
        val legacyWire = "fscp1:legacy-unreadable"
        val first = FscpMessageCache(unreadableStore = store)
        first.markUnreadable(owner, legacyWire)
        assertEquals(1, store.entries[owner]?.size)
        assertNull(first.getPreview(owner, legacyWire))

        val restarted = FscpMessageCache(unreadableStore = store)
        assertTrue(restarted.isUnreadable(owner, legacyWire))
        assertEquals(
            FscpPreviewUiState.Unavailable,
            restarted.getTerminalPreview(owner, legacyWire),
        )
        assertNull(restarted.getPreview(owner, legacyWire))
        assertEquals(
            FscpPreviewUiState.Ready("cached"),
            FscpMessageCache(unreadableStore = store).also {
                it.putPreview(owner, "fscp2:preview", FscpPreviewUiState.Ready("cached"))
            }.getTerminalPreview(owner, "fscp2:preview"),
        )
        assertNull(restarted.getTerminalPreview(owner, "fscp2:unknown"))

        restarted.clear(owner)
        assertFalse(restarted.isUnreadable(owner, legacyWire))
        assertTrue(store.entries.isEmpty())
        assertFalse(FscpMessageCache(unreadableStore = store).isUnreadable(owner, legacyWire))
    }

    @Test
    fun `unreadable memory eviction keeps the persistent verdict`() {
        val store = FakeUnreadableStore()
        val cache = FscpMessageCache(maxWiresPerOwner = 1, unreadableStore = store)
        cache.markUnreadable(owner, "fscp1:first")
        cache.markUnreadable(owner, "fscp1:second")

        assertTrue(cache.isUnreadable(owner, "fscp1:first"))
        assertTrue(cache.isUnreadable(owner, "fscp1:second"))
        assertEquals(2, store.entries[owner]?.size)
    }

    @Test
    fun `clear drops every owner and a single owner`() {
        val store = FakeUnreadableStore()
        val cache = FscpMessageCache(unreadableStore = store)
        cache.putPreview(owner, wire, FscpPreviewUiState.Ready("a"))
        cache.putReceived(owner, wire, opened("a"))
        cache.markUnreadable(owner, "fscp1:a")
        cache.putPreview(otherOwner, wire, FscpPreviewUiState.Ready("b"))
        cache.putReceived(otherOwner, wire, opened("b"))
        cache.markUnreadable(otherOwner, "fscp1:a")

        cache.clear(owner)

        assertNull(cache.getPreview(owner, wire))
        assertNull(cache.getReceived(owner, wire))
        assertFalse(cache.isUnreadable(owner, "fscp1:a"))
        assertFalse(store.contains(owner, wireCacheKeyForTest("fscp1:a")))
        assertEquals(FscpPreviewUiState.Ready("b"), cache.getPreview(otherOwner, wire))
        assertEquals(opened("b"), cache.getReceived(otherOwner, wire))
        assertTrue(cache.isUnreadable(otherOwner, "fscp1:a"))

        cache.clear()

        assertNull(cache.getPreview(otherOwner, wire))
        assertNull(cache.getReceived(otherOwner, wire))
        assertFalse(cache.isUnreadable(otherOwner, "fscp1:a"))
        assertTrue(store.entries.isEmpty())
    }

    private fun wireCacheKeyForTest(wire: String): String = historyWireHashV2(wire)
}
