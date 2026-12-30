package social.flora.platform.system.connectivity

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * [ConnectivityManager.NetworkCallback] adapter feeding [ConnectivityLogic].
 *
 * Mirrors the RN `@react-native-community/netinfo` listener used by
 * `use_network_class.ts` and `offline_banner.tsx`: the state starts
 * optimistically online and the default-network callback replaces it with the
 * active network's capability snapshot on every availability/capability change.
 * Fixtures bypass this monitor and use a deterministic online snapshot.
 */
class SystemConnectivity(context: Context) : AutoCloseable {
    private val appContext: Context = context.applicationContext ?: context
    private val manager: ConnectivityManager? =
        appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager

    private val _state = MutableStateFlow(ConnectivitySnapshot.OptimisticOnline)
    val state: StateFlow<ConnectivitySnapshot> = _state.asStateFlow()

    @Volatile
    private var registered = false

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            refresh()
        }

        override fun onLost(network: Network) {
            refresh()
        }

        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            refresh()
        }

        override fun onUnavailable() {
            _state.value = ConnectivityLogic.forUnavailableNetwork()
        }
    }

    /** Registers the default-network callback; safe to call more than once. */
    @Synchronized
    fun start() {
        if (registered) return
        val connectivity = manager ?: return
        _state.value = snapshotFor(connectivity)
        try {
            connectivity.registerDefaultNetworkCallback(callback)
            registered = true
        } catch (_: RuntimeException) {
            // Missing ACCESS_NETWORK_STATE or a restricted device: keep the last snapshot.
        }
    }

    @Synchronized
    fun stop() {
        if (!registered) return
        registered = false
        runCatching { manager?.unregisterNetworkCallback(callback) }
    }

    override fun close() = stop()

    private fun refresh() {
        val connectivity = manager ?: return
        _state.value = snapshotFor(connectivity)
    }

    private fun snapshotFor(connectivity: ConnectivityManager): ConnectivitySnapshot {
        val network = runCatching { connectivity.activeNetwork }.getOrNull()
            ?: return ConnectivitySnapshot(
                isConnected = false,
                isInternetReachable = false,
                transport = NetworkTransport.NONE,
            )
        val capabilities = runCatching { connectivity.getNetworkCapabilities(network) }.getOrNull()
            ?: return ConnectivitySnapshot(
                isConnected = false,
                isInternetReachable = false,
                transport = transportOf(null),
            )
        val hasInternet = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        val validated = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
        return ConnectivitySnapshot(
            isConnected = hasInternet,
            isInternetReachable = if (hasInternet) validated else false,
            transport = transportOf(capabilities),
        )
    }

    private fun transportOf(capabilities: NetworkCapabilities?): NetworkTransport = when {
        capabilities == null -> NetworkTransport.NONE
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> NetworkTransport.WIFI
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> NetworkTransport.CELLULAR
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> NetworkTransport.ETHERNET
        else -> NetworkTransport.OTHER
    }
}
