package social.flora.platform.system.connectivity

/** Reachability status used by prefetch/queue gates (`use_network_class.ts`). */
enum class NetworkStatus { ONLINE, OFFLINE }

/** Coarse transport class of the active network. */
enum class NetworkTransport { WIFI, CELLULAR, ETHERNET, OTHER, NONE }

/**
 * Android-free connectivity snapshot: `null` means unknown (NetInfo keeps an
 * unknown `isConnected` online, while the offline banner treats an unknown
 * state as offline until the first callback lands).
 */
data class ConnectivitySnapshot(
    val isConnected: Boolean? = null,
    val isInternetReachable: Boolean? = null,
    val transport: NetworkTransport = NetworkTransport.OTHER,
) {
    companion object {
        /** Optimistic start: a cold open keeps its prefetch window online. */
        val OptimisticOnline: ConnectivitySnapshot = ConnectivitySnapshot(
            isConnected = true,
            isInternetReachable = true,
            transport = NetworkTransport.OTHER,
        )
    }
}

/**
 * Pure port of `use_network_class.ts` (`classifyNetwork`) and
 * `components/offline_banner.tsx` (`offline = !(isConnected && isInternetReachable !== false)`).
 */
object ConnectivityLogic {
    /** Offline only when connectivity is sure; unknown stays online. */
    fun classifyNetwork(snapshot: ConnectivitySnapshot): NetworkStatus =
        if (snapshot.isConnected == false || snapshot.transport == NetworkTransport.NONE) {
            NetworkStatus.OFFLINE
        } else {
            NetworkStatus.ONLINE
        }

    /** Offline banner visibility, matching the RN provider banner. */
    fun isOfflineBannerVisible(snapshot: ConnectivitySnapshot): Boolean =
        !(snapshot.isConnected == true && snapshot.isInternetReachable != false)

    /** Prefetch/queue gate: only a confirmed-online link warms channels. */
    fun canWarmNetwork(snapshot: ConnectivitySnapshot): Boolean =
        classifyNetwork(snapshot) == NetworkStatus.ONLINE

    fun forUnavailableNetwork(): ConnectivitySnapshot = ConnectivitySnapshot(
        isConnected = false,
        isInternetReachable = false,
        transport = NetworkTransport.NONE,
    )
}
