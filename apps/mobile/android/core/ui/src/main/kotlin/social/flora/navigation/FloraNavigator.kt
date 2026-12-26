package social.flora.navigation

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import social.flora.ui.FloraTab

/**
 * Navigation contract of the native shell: current route, per-tab and nested
 * back stacks, tab selection and a `SavedStateHandle`-compatible snapshot.
 */
interface FloraNavigator {
    val currentRoute: FloraRoute

    /** Observable current route for Compose hosts. */
    val route: StateFlow<FloraRoute>

    /** Selected bottom tab (derived from the active stack, or the last tab). */
    val selectedTab: FloraTab

    /** True when [back] would change the route instead of leaving the shell. */
    val canGoBack: Boolean

    fun navigate(route: FloraRoute, replace: Boolean = false)

    fun back(): Boolean

    fun selectTab(tab: FloraTab): Boolean

    /** Clears every stack and starts at [route] (tab stacks keep their root below it). */
    fun reset(route: FloraRoute)

    /** Snapshot suitable for `SavedStateHandle` (string keys and values only). */
    fun save(): Map<String, String>

    /** Restores a snapshot produced by [save]; malformed entries are ignored. */
    fun restore(state: Map<String, String>)
}

/**
 * Pure-Kotlin [FloraNavigator] with one back stack per tab / section:
 * `feed`, `music`, `messages`, `notifications`, `profile`, plus drawer stacks
 * (`auth`, `communities`, `people`, `contribute`, `settings`) and `root`
 * (`not_found`, `upgrade_required`).
 */
class FloraNavController(
    initialRoute: FloraRoute = FloraRoute.FEED,
) : FloraNavigator {
    private val stacks = LinkedHashMap<String, MutableList<FloraRoute>>()
    private var activeStackKey: String
    private var activeTabKey: String
    private val _route: MutableStateFlow<FloraRoute>

    init {
        val key = initialRoute.surface.stackKey
        val initialStack = mutableListOf<FloraRoute>()
        tabForStack(key)?.let { tab ->
            val root = FloraRoute(tab.rootSurface)
            if (initialRoute != root) initialStack.add(root)
        }
        initialStack.add(initialRoute)
        stacks[key] = initialStack
        activeStackKey = key
        activeTabKey = tabForStack(key)?.stackKey ?: FloraTab.FEED.stackKey
        _route = MutableStateFlow(initialRoute)
    }

    override val currentRoute: FloraRoute
        get() = stacks.getValue(activeStackKey).last()

    override val route: StateFlow<FloraRoute> = _route.asStateFlow()

    override val selectedTab: FloraTab
        get() = tabForStack(activeStackKey) ?: tabFromKey(activeTabKey) ?: FloraTab.FEED

    override val canGoBack: Boolean
        get() {
            val stack = stacks[activeStackKey] ?: return false
            return stack.size > 1 || tabForStack(activeStackKey) == null || activeStackKey != FEED_KEY
        }

    override fun navigate(route: FloraRoute, replace: Boolean) {
        val key = route.surface.stackKey
        val stack = stacks.getOrPut(key) { mutableListOf() }
        val tab = tabForStack(key)
        if (stack.isEmpty() && tab != null) {
            val root = FloraRoute(tab.rootSurface)
            if (route != root) stack.add(root)
        }
        when {
            replace -> if (stack.isEmpty()) stack.add(route) else stack[stack.lastIndex] = route
            stack.isEmpty() || stack.last() != route -> stack.add(route)
        }
        activeStackKey = key
        if (tab != null) activeTabKey = tab.stackKey
        publish()
    }

    override fun back(): Boolean {
        val stack = stacks[activeStackKey] ?: return false
        if (stack.size > 1) {
            stack.removeAt(stack.lastIndex)
            publish()
            return true
        }
        if (tabForStack(activeStackKey) == null) {
            stacks.remove(activeStackKey)
            val fallbackKey = activeTabKey.takeIf { stacks[it]?.isNotEmpty() == true }
                ?: FEED_KEY
            val fallbackStack = stacks.getOrPut(fallbackKey) {
                val tab = tabFromKey(fallbackKey) ?: FloraTab.FEED
                mutableListOf(FloraRoute(tab.rootSurface))
            }
            if (fallbackStack.isEmpty()) {
                val tab = tabFromKey(fallbackKey) ?: FloraTab.FEED
                fallbackStack.add(FloraRoute(tab.rootSurface))
            }
            activeStackKey = fallbackKey
            activeTabKey = fallbackKey
            publish()
            return true
        }
        if (activeStackKey != FEED_KEY) {
            return selectTab(FloraTab.FEED)
        }
        return false
    }

    override fun selectTab(tab: FloraTab): Boolean {
        val key = tab.stackKey
        val stack = stacks.getOrPut(key) { mutableListOf() }
        if (stack.isEmpty()) {
            stack.add(FloraRoute(tab.rootSurface))
        }
        if (activeStackKey == key) {
            if (stack.size == 1) return false
            val root = FloraRoute(tab.rootSurface)
            stack.clear()
            stack.add(root)
            activeTabKey = key
            publish()
            return true
        }
        activeStackKey = key
        activeTabKey = key
        publish()
        return true
    }

    override fun reset(route: FloraRoute) {
        stacks.clear()
        val key = route.surface.stackKey
        val stack = mutableListOf<FloraRoute>()
        val tab = tabForStack(key)
        if (tab != null) {
            val root = FloraRoute(tab.rootSurface)
            if (route != root) stack.add(root)
        }
        stack.add(route)
        stacks[key] = stack
        activeStackKey = key
        activeTabKey = tab?.stackKey ?: activeTabKey
        publish()
    }

    override fun save(): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        out[SAVE_VERSION] = SAVE_VERSION_VALUE
        out[SAVE_ACTIVE_STACK] = activeStackKey
        out[SAVE_ACTIVE_TAB] = activeTabKey
        val keys = stacks.keys.filter { stacks[it]?.isNotEmpty() == true }
        out[SAVE_STACK_COUNT] = keys.size.toString()
        keys.forEachIndexed { stackIndex, key ->
            val stack = stacks.getValue(key)
            out["$SAVE_STACK_PREFIX.$stackIndex.key"] = key
            out["$SAVE_STACK_PREFIX.$stackIndex.count"] = stack.size.toString()
            stack.forEachIndexed { routeIndex, route ->
                val prefix = "$SAVE_STACK_PREFIX.$stackIndex.$routeIndex"
                out["$prefix.surface"] = route.surface.id
                out["$prefix.params"] = encodeParams(route.params)
            }
        }
        return out
    }

    override fun restore(state: Map<String, String>) {
        if (state[SAVE_VERSION] != SAVE_VERSION_VALUE) return
        val stackCount = state[SAVE_STACK_COUNT]?.toIntOrNull() ?: return
        if (stackCount !in 0..MAX_STACKS) return
        val restored = LinkedHashMap<String, MutableList<FloraRoute>>()
        for (stackIndex in 0 until stackCount) {
            val key = state["$SAVE_STACK_PREFIX.$stackIndex.key"] ?: continue
            if (key !in KNOWN_STACK_KEYS) continue
            val count = state["$SAVE_STACK_PREFIX.$stackIndex.count"]?.toIntOrNull() ?: continue
            if (count !in 1..MAX_STACK_DEPTH) continue
            val routes = mutableListOf<FloraRoute>()
            for (routeIndex in 0 until count) {
                val prefix = "$SAVE_STACK_PREFIX.$stackIndex.$routeIndex"
                val surface = FloraSurface.fromId(state["$prefix.surface"]) ?: continue
                if (surface.stackKey != key) continue
                val params = decodeParams(state["$prefix.params"])
                routes.add(FloraRoute(surface, params))
            }
            if (routes.isNotEmpty()) restored[key] = routes
        }
        if (restored.isEmpty()) return
        val restoredTab = state[SAVE_ACTIVE_TAB]?.takeIf { it in TAB_KEYS } ?: FEED_KEY
        if (!restored.containsKey(restoredTab)) {
            val tab = tabFromKey(restoredTab) ?: FloraTab.FEED
            restored[restoredTab] = mutableListOf(FloraRoute(tab.rootSurface))
        }
        val restoredActive = state[SAVE_ACTIVE_STACK]?.takeIf { restored.containsKey(it) }
            ?: restoredTab
        stacks.clear()
        stacks.putAll(restored)
        activeStackKey = restoredActive
        activeTabKey = restoredTab
        publish()
    }

    private fun publish() {
        _route.value = stacks.getValue(activeStackKey).last()
    }

    private fun tabForStack(key: String): FloraTab? = tabFromKey(key)

    private fun tabFromKey(key: String): FloraTab? = when (key) {
        FloraTab.FEED.stackKey -> FloraTab.FEED
        FloraTab.MUSIC.stackKey -> FloraTab.MUSIC
        FloraTab.MESSAGES.stackKey -> FloraTab.MESSAGES
        FloraTab.NOTIFICATIONS.stackKey -> FloraTab.NOTIFICATIONS
        FloraTab.PROFILE.stackKey -> FloraTab.PROFILE
        else -> null
    }

    companion object {
        private const val SAVE_VERSION = "nav.version"
        private const val SAVE_VERSION_VALUE = "1"
        private const val SAVE_ACTIVE_STACK = "nav.activeStack"
        private const val SAVE_ACTIVE_TAB = "nav.activeTab"
        private const val SAVE_STACK_COUNT = "nav.stack.count"
        private const val SAVE_STACK_PREFIX = "nav.stack"
        private const val MAX_STACKS = 32
        private const val MAX_STACK_DEPTH = 64
        private const val FEED_KEY = "feed"

        private val TAB_KEYS: Set<String> = FloraTab.entries.map { it.stackKey }.toSet()

        private val KNOWN_STACK_KEYS: Set<String> = FloraSurface.ALL
            .map { it.stackKey }
            .toSet()

        private const val HEX = "0123456789ABCDEF"

        private fun encodeParams(params: Map<String, String>): String {
            if (params.isEmpty()) return ""
            return params.toSortedMap().entries.joinToString("&") { (key, value) ->
                "${percentEncode(key)}=${percentEncode(value)}"
            }
        }

        private fun decodeParams(raw: String?): Map<String, String> {
            if (raw.isNullOrEmpty()) return emptyMap()
            val out = LinkedHashMap<String, String>()
            for (pair in raw.split('&')) {
                val separator = pair.indexOf('=')
                if (separator <= 0) continue
                val key = percentDecode(pair.substring(0, separator)) ?: continue
                val value = percentDecode(pair.substring(separator + 1)) ?: continue
                out[key] = value
            }
            return out
        }

        private fun percentEncode(value: String): String {
            val bytes = value.toByteArray(Charsets.UTF_8)
            val out = StringBuilder(bytes.size * 3)
            for (byte in bytes) {
                val code = byte.toInt() and 0xFF
                if (isUnreserved(code)) {
                    out.append(code.toChar())
                } else {
                    out.append('%')
                    out.append(HEX[code shr 4])
                    out.append(HEX[code and 0x0F])
                }
            }
            return out.toString()
        }

        private fun percentDecode(value: String): String? {
            val bytes = ArrayList<Byte>(value.length)
            var index = 0
            while (index < value.length) {
                val char = value[index]
                if (char == '%') {
                    if (index + 2 >= value.length) return null
                    val high = hexValue(value[index + 1]) ?: return null
                    val low = hexValue(value[index + 2]) ?: return null
                    bytes.add(((high shl 4) or low).toByte())
                    index += 3
                } else {
                    bytes.add(char.code.toByte())
                    index += 1
                }
            }
            return String(bytes.toByteArray(), Charsets.UTF_8)
        }

        private fun isUnreserved(code: Int): Boolean =
            code in 'A'.code..'Z'.code ||
                code in 'a'.code..'z'.code ||
                code in '0'.code..'9'.code ||
                code == '-'.code ||
                code == '_'.code ||
                code == '.'.code ||
                code == '~'.code

        private fun hexValue(char: Char): Int? = when (char) {
            in '0'..'9' -> char - '0'
            in 'A'..'F' -> char - 'A' + 10
            in 'a'..'f' -> char - 'a' + 10
            else -> null
        }
    }
}
