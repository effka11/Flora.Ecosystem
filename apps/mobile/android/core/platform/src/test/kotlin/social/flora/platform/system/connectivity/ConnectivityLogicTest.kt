package social.flora.platform.system.connectivity

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ConnectivityLogicTest {
    @Test
    fun `unknown connectivity stays online like RN classifyNetwork`() {
        val unknown = ConnectivitySnapshot()
        assertEquals(NetworkStatus.ONLINE, ConnectivityLogic.classifyNetwork(unknown))
        assertTrue(ConnectivityLogic.canWarmNetwork(unknown))
    }

    @Test
    fun `disconnected or type none is offline`() {
        val disconnected = ConnectivitySnapshot(isConnected = false, transport = NetworkTransport.WIFI)
        assertEquals(NetworkStatus.OFFLINE, ConnectivityLogic.classifyNetwork(disconnected))
        assertFalse(ConnectivityLogic.canWarmNetwork(disconnected))

        val noTransport = ConnectivitySnapshot(isConnected = true, transport = NetworkTransport.NONE)
        assertEquals(NetworkStatus.OFFLINE, ConnectivityLogic.classifyNetwork(noTransport))
    }

    @Test
    fun `connected transports classify online`() {
        for (transport in listOf(
            NetworkTransport.WIFI,
            NetworkTransport.CELLULAR,
            NetworkTransport.ETHERNET,
            NetworkTransport.OTHER,
        )) {
            val snapshot = ConnectivitySnapshot(
                isConnected = true,
                isInternetReachable = true,
                transport = transport,
            )
            assertEquals(NetworkStatus.ONLINE, ConnectivityLogic.classifyNetwork(snapshot))
            assertFalse(ConnectivityLogic.isOfflineBannerVisible(snapshot))
        }
    }

    @Test
    fun `offline banner matches the RN provider condition`() {
        assertFalse(
            ConnectivityLogic.isOfflineBannerVisible(
                ConnectivitySnapshot(isConnected = true, isInternetReachable = true),
            ),
        )
        assertFalse(
            ConnectivityLogic.isOfflineBannerVisible(
                ConnectivitySnapshot(isConnected = true, isInternetReachable = null),
            ),
        )
        assertTrue(
            ConnectivityLogic.isOfflineBannerVisible(
                ConnectivitySnapshot(isConnected = true, isInternetReachable = false),
            ),
        )
        assertTrue(
            ConnectivityLogic.isOfflineBannerVisible(
                ConnectivitySnapshot(isConnected = false, isInternetReachable = null),
            ),
        )
        assertTrue(ConnectivityLogic.isOfflineBannerVisible(ConnectivitySnapshot()))
    }

    @Test
    fun `optimistic snapshot is online and hides the banner`() {
        val optimistic = ConnectivitySnapshot.OptimisticOnline
        assertEquals(NetworkStatus.ONLINE, ConnectivityLogic.classifyNetwork(optimistic))
        assertFalse(ConnectivityLogic.isOfflineBannerVisible(optimistic))
    }

    @Test
    fun `unavailable network snapshot is offline and shows the banner`() {
        val unavailable = ConnectivityLogic.forUnavailableNetwork()
        assertEquals(NetworkStatus.OFFLINE, ConnectivityLogic.classifyNetwork(unavailable))
        assertTrue(ConnectivityLogic.isOfflineBannerVisible(unavailable))
        assertEquals(NetworkTransport.NONE, unavailable.transport)
    }
}
