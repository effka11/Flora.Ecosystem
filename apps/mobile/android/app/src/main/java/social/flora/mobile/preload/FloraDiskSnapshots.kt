package social.flora.mobile.preload

import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.Locale
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.serializer
import social.flora.mobile.feature.communities.CommunityItem
import social.flora.mobile.feature.feed.FeedListState
import social.flora.mobile.feature.messages.MessagesConversation
import social.flora.mobile.feature.messages.MessagesConversationsPage
import social.flora.mobile.feature.messages.MessagesGroup
import social.flora.mobile.feature.messages.MessagesOverlay
import social.flora.mobile.feature.messages.ThreadMessagesPage
import social.flora.mobile.feature.music.MusicPlaylist
import social.flora.mobile.feature.music.MusicTrack
import social.flora.mobile.feature.people.PeopleUser
import social.flora.mobile.feature.profile.ProfilePost
import social.flora.mobile.feature.profile.PublicProfile
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

/** D1 disk snapshot envelope (`schema`, `owner`, `updatedAt`, payload). */
@Serializable
private data class SnapshotEnvelope(
    val schema: Int,
    val key: String,
    val owner: String,
    val updatedAt: Long,
    val payload: JsonElement,
)

@Serializable
private data class SnapshotIndex(val entries: List<SnapshotIndexItem>)

@Serializable
private data class SnapshotIndexItem(
    val key: String,
    val owner: String,
    val updatedAt: Long,
    val sizeBytes: Long,
    val fileName: String,
)

internal val FloraSnapshotJson: Json = Json {
    ignoreUnknownKeys = true
    encodeDefaults = true
    explicitNulls = true
}

/** One validated snapshot decoded from disk. */
data class DiskSnapshot(val value: Any, val updatedAt: Long)

/**
 * One persistent key family: schema version, snapshot TTL and value
 * serialization. Keys outside the registry are never written to disk.
 */
class SnapshotFamily internal constructor(
    val id: String,
    val schema: Int,
    val ttlMs: Long,
    val encode: (Any) -> JsonElement?,
    val decode: (JsonElement) -> Any?,
)

private inline fun <reified T : Any> snapshotFamily(
    id: String,
    ttlMs: Long,
    schema: Int = FloraSnapshotPolicy.SNAPSHOT_SCHEMA,
    noinline sanitize: (T) -> T? = { it },
): SnapshotFamily = SnapshotFamily(
    id = id,
    schema = schema,
    ttlMs = ttlMs,
    encode = { value ->
        val typed = value as? T
        if (typed == null) {
            null
        } else {
            sanitize(typed)?.let { clean ->
                runCatching { FloraSnapshotJson.encodeToJsonElement(serializer<T>(), clean) }.getOrNull()
            }
        }
    },
    decode = { element ->
        runCatching { FloraSnapshotJson.decodeFromJsonElement(serializer<T>(), element) }
            .getOrNull()
            ?.let(sanitize)
    },
)

/** D1 budgets and snapshot TTLs (`documents/preload/android.md` §5.2). */
object FloraSnapshotPolicy {
    const val SNAPSHOT_SCHEMA: Int = 1
    const val MAX_SNAPSHOT_BYTES: Int = 256 * 1024
    const val MAX_ENTRIES: Int = 256
    const val MAX_TOTAL_BYTES: Long = 32L * 1024L * 1024L
    const val MAX_THREAD_SNAPSHOTS: Int = 64

    private const val HOUR_MS: Long = 60L * 60L * 1000L
    private const val DAY_MS: Long = 24L * HOUR_MS
    const val CHATS_TTL_MS: Long = 14L * DAY_MS
    const val FEED_TTL_MS: Long = 12L * HOUR_MS
    const val LISTS_TTL_MS: Long = DAY_MS
    const val MUSIC_TTL_MS: Long = 7L * DAY_MS
}

private object SnapshotFamilies {
    private fun sanitizeConversation(value: MessagesConversation): MessagesConversation =
        value.copy(
            // Plaintext previews are not persisted once the wire ciphertext exists.
            lastMessageContent = if (value.lastMessageWire != null) null else value.lastMessageContent,
        )

    val conversations = snapshotFamily<MessagesConversationsPage>(
        id = "messages:conversations",
        ttlMs = FloraSnapshotPolicy.CHATS_TTL_MS,
    ) { page ->
        page.copy(
            items = page.items
                .filter { it.conversationUuid.isNotBlank() }
                .distinctBy { it.conversationUuid }
                .take(60)
                .map(::sanitizeConversation),
        )
    }

    val groups = snapshotFamily<List<MessagesGroup>>(
        id = "messages:groups",
        ttlMs = FloraSnapshotPolicy.CHATS_TTL_MS,
    ) { list ->
        list.filter { it.conversationUuid.isNotBlank() }.distinctBy { it.conversationUuid }.take(40)
    }

    val overlay = snapshotFamily<MessagesOverlay>(
        id = "messages:overlay",
        ttlMs = FloraSnapshotPolicy.CHATS_TTL_MS,
    )

    val viewerUuid = snapshotFamily<String>(
        id = "messages:viewer-uuid",
        ttlMs = FloraSnapshotPolicy.CHATS_TTL_MS,
    ) { value -> value.trim().lowercase(Locale.ROOT).takeIf { it.isNotEmpty() } }

    val thread = snapshotFamily<ThreadMessagesPage>(
        id = "messages:thread",
        ttlMs = FloraSnapshotPolicy.CHATS_TTL_MS,
    ) { page ->
        page.copy(
            items = page.items
                .filter { it.messageUuid.isNotBlank() }
                .distinctBy { it.messageUuid }
                .takeLast(40),
        )
    }

    val feed = snapshotFamily<FeedListState>(
        id = "feed",
        ttlMs = FloraSnapshotPolicy.FEED_TTL_MS,
    ) { state ->
        // Only the first page with content flags cleared; transient UI flags never persist.
        state.copy(
            items = state.items.distinctBy { it.postUuid }.take(20),
            loading = false,
            error = false,
            loadingMore = false,
            refreshing = false,
        )
    }

    val people = snapshotFamily<List<PeopleUser>>(
        id = "people",
        ttlMs = FloraSnapshotPolicy.LISTS_TTL_MS,
    ) { list -> list.distinctBy { it.username.lowercase(Locale.ROOT) }.take(60) }

    val communities = snapshotFamily<List<CommunityItem>>(
        id = "communities",
        ttlMs = FloraSnapshotPolicy.LISTS_TTL_MS,
    ) { list -> list.distinctBy { it.communityId }.take(60) }

    val profile = snapshotFamily<PublicProfile>(
        id = "profile",
        ttlMs = FloraSnapshotPolicy.LISTS_TTL_MS,
    )

    val profilePosts = snapshotFamily<List<ProfilePost>>(
        id = "profile:posts",
        ttlMs = FloraSnapshotPolicy.LISTS_TTL_MS,
    ) { list -> list.distinctBy { it.postUuid }.take(40) }

    val musicLibrary = snapshotFamily<List<MusicTrack>>(
        id = "music:library",
        ttlMs = FloraSnapshotPolicy.MUSIC_TTL_MS,
    ) { list -> list.distinctBy { it.id } }

    val musicPlaylists = snapshotFamily<List<MusicPlaylist>>(
        id = "music:playlists",
        ttlMs = FloraSnapshotPolicy.MUSIC_TTL_MS,
    ) { list -> list.distinctBy { it.id } }
}

/**
 * Resolves the persistent snapshot family of a cache key; `null` means the key
 * is memory-only (settings, notifications, search, auth and unknown keys).
 */
fun snapshotFamilyFor(key: String): SnapshotFamily? = when {
    key == FloraPreloadKeys.MESSAGES_CONVERSATIONS -> SnapshotFamilies.conversations
    key == FloraPreloadKeys.MESSAGES_GROUPS -> SnapshotFamilies.groups
    key == FloraPreloadKeys.MESSAGES_OVERLAY -> SnapshotFamilies.overlay
    key == FloraPreloadKeys.MESSAGES_VIEWER_UUID -> SnapshotFamilies.viewerUuid
    key.startsWith("messages:thread:") && key.endsWith(":first") -> SnapshotFamilies.thread
    key == FloraPreloadKeys.feed("recommendations") ||
        key == FloraPreloadKeys.feed("subscriptions") -> SnapshotFamilies.feed
    key == FloraPreloadKeys.PEOPLE_RECOMMENDED ||
        key.startsWith("people:followers:") ||
        key.startsWith("people:following:") -> SnapshotFamilies.people
    key == FloraPreloadKeys.COMMUNITIES_RECOMMENDED ||
        key == FloraPreloadKeys.COMMUNITIES_OWNED ||
        key.startsWith("communities:subscriptions:") -> SnapshotFamilies.communities
    key.startsWith("profile:posts:") -> SnapshotFamilies.profilePosts
    key.startsWith("profile:") -> SnapshotFamilies.profile
    key == FloraPreloadKeys.MUSIC_LIBRARY -> SnapshotFamilies.musicLibrary
    key == FloraPreloadKeys.MUSIC_PLAYLISTS -> SnapshotFamilies.musicPlaylists
    else -> null
}

/**
 * D1 disk snapshot store: `cacheDir/flora_data_cache` with SHA-256 file names,
 * per-family schema/TTL, owner isolation, an atomic index and LRU/TTL caps.
 * Every method catches IO failures and reports `null`/`false` instead of throwing.
 */
class FloraDiskSnapshots(
    private val directory: File,
    private val clock: () -> Long = { System.currentTimeMillis() },
) {
    private data class Entry(
        val key: String,
        val owner: String,
        val updatedAt: Long,
        val sizeBytes: Long,
        val fileName: String,
    )

    private val lock = Any()
    private var loaded = false
    private val entries = LinkedHashMap<String, Entry>()
    private var totalBytes = 0L

    /** Count of snapshots skipped because the encoded payload exceeded the D1 per-key cap. */
    var skippedBySize: Int = 0
        private set

    /** Snapshot keys currently indexed (after loading the persisted index). */
    fun keys(): List<String> = synchronized(lock) {
        ensureLoaded()
        entries.keys.toList()
    }

    fun hasEntries(): Boolean = synchronized(lock) {
        ensureLoaded()
        entries.isNotEmpty()
    }

    fun put(key: String, value: Any, owner: String, updatedAt: Long = clock()): Boolean = synchronized(lock) {
        val family = snapshotFamilyFor(key) ?: return false
        val normalizedOwner = normalizeOwner(owner) ?: return false
        val payload = family.encode(value) ?: return false
        val payloadBytes = runCatching {
            FloraSnapshotJson.encodeToString(JsonElement.serializer(), payload).toByteArray(Charsets.UTF_8).size
        }.getOrNull() ?: return false
        if (payloadBytes > FloraSnapshotPolicy.MAX_SNAPSHOT_BYTES) {
            skippedBySize += 1
            return false
        }
        ensureLoaded()
        // One owner per store: a verified owner switch drops the previous owner's snapshots.
        entries.values.filter { it.owner != normalizedOwner }.map { it.key }.forEach(::deleteEntryLocked)
        if (!ensureDirectory()) return false
        val fileName = fileNameFor(key)
        val envelope = SnapshotEnvelope(
            schema = family.schema,
            key = key,
            owner = normalizedOwner,
            updatedAt = updatedAt,
            payload = payload,
        )
        val bytes = runCatching {
            FloraSnapshotJson.encodeToString(SnapshotEnvelope.serializer(), envelope).toByteArray(Charsets.UTF_8)
        }.getOrNull() ?: return false
        if (!writeAtomically(File(directory, fileName), bytes)) return false
        entries.put(key, Entry(key, normalizedOwner, updatedAt, bytes.size.toLong(), fileName))?.let {
            totalBytes -= it.sizeBytes
        }
        totalBytes += bytes.size.toLong()
        pruneLocked()
        persistIndexLocked()
        true
    }

    fun read(key: String, owner: String): DiskSnapshot? = synchronized(lock) {
        val family = snapshotFamilyFor(key) ?: return null
        val normalizedOwner = normalizeOwner(owner) ?: return null
        ensureLoaded()
        val entry = entries[key] ?: return null
        val now = clock()
        if (entry.owner != normalizedOwner || ageMs(now, entry.updatedAt) > family.ttlMs) {
            deleteEntryLocked(key)
            persistIndexLocked()
            return null
        }
        val text = runCatching { File(directory, entry.fileName).readText(Charsets.UTF_8) }.getOrNull()
        if (text == null) {
            deleteEntryLocked(key)
            persistIndexLocked()
            return null
        }
        val envelope = runCatching {
            FloraSnapshotJson.decodeFromString(SnapshotEnvelope.serializer(), text)
        }.getOrNull()
        if (envelope == null ||
            envelope.schema != family.schema ||
            envelope.key != key ||
            envelope.owner != normalizedOwner ||
            envelope.updatedAt != entry.updatedAt ||
            ageMs(now, envelope.updatedAt) > family.ttlMs
        ) {
            deleteEntryLocked(key)
            persistIndexLocked()
            return null
        }
        val decoded = family.decode(envelope.payload)
        if (decoded == null) {
            deleteEntryLocked(key)
            persistIndexLocked()
            return null
        }
        DiskSnapshot(decoded, envelope.updatedAt)
    }

    fun remove(key: String) = synchronized(lock) {
        ensureLoaded()
        if (key in entries) {
            deleteEntryLocked(key)
            persistIndexLocked()
        }
    }

    fun removePrefix(prefix: String) = synchronized(lock) {
        ensureLoaded()
        val matched = entries.keys.filter { it.startsWith(prefix) }
        if (matched.isEmpty()) return
        matched.forEach(::deleteEntryLocked)
        persistIndexLocked()
    }

    fun clear() = synchronized(lock) {
        loaded = true
        entries.clear()
        totalBytes = 0L
        val dir = directory
        if (dir.isDirectory) {
            dir.listFiles()?.forEach { it.deleteRecursively() }
        }
    }

    private fun ensureLoaded() {
        if (loaded) return
        loaded = true
        val file = File(directory, INDEX_FILE)
        if (!file.isFile) return
        val index = runCatching {
            FloraSnapshotJson.decodeFromString(SnapshotIndex.serializer(), file.readText(Charsets.UTF_8))
        }.getOrNull()
        if (index == null) {
            file.delete()
            return
        }
        for (item in index.entries) {
            if (item.key.isBlank() || item.fileName.isBlank() ||
                item.fileName.contains('/') || item.fileName.contains('\\')
            ) {
                continue
            }
            if (!File(directory, item.fileName).isFile) continue
            val entry = Entry(item.key, item.owner, item.updatedAt, item.sizeBytes, item.fileName)
            entries[item.key] = entry
            totalBytes += entry.sizeBytes
        }
        val before = entries.size
        pruneLocked()
        if (entries.size != before) persistIndexLocked()
    }

    private fun pruneLocked() {
        val now = clock()
        val expired = entries.values.filter { entry ->
            val family = snapshotFamilyFor(entry.key)
            family == null || ageMs(now, entry.updatedAt) > family.ttlMs
        }.map { it.key }
        expired.forEach(::deleteEntryLocked)

        val threads = entries.values
            .filter { it.key.startsWith("messages:thread:") }
            .sortedByDescending { it.updatedAt }
        if (threads.size > FloraSnapshotPolicy.MAX_THREAD_SNAPSHOTS) {
            threads.drop(FloraSnapshotPolicy.MAX_THREAD_SNAPSHOTS).forEach { deleteEntryLocked(it.key) }
        }

        if (entries.size > FloraSnapshotPolicy.MAX_ENTRIES || totalBytes > FloraSnapshotPolicy.MAX_TOTAL_BYTES) {
            val oldestFirst = entries.values.sortedBy { it.updatedAt }
            for (entry in oldestFirst) {
                if (entries.size <= FloraSnapshotPolicy.MAX_ENTRIES &&
                    totalBytes <= FloraSnapshotPolicy.MAX_TOTAL_BYTES
                ) {
                    break
                }
                deleteEntryLocked(entry.key)
            }
        }
    }

    private fun deleteEntryLocked(key: String) {
        val entry = entries.remove(key) ?: return
        totalBytes -= entry.sizeBytes
        if (totalBytes < 0) totalBytes = 0
        File(directory, entry.fileName).delete()
    }

    private fun persistIndexLocked() {
        val dir = directory
        if (!dir.isDirectory && !dir.mkdirs()) return
        val index = SnapshotIndex(
            entries = entries.values.map {
                SnapshotIndexItem(it.key, it.owner, it.updatedAt, it.sizeBytes, it.fileName)
            },
        )
        val bytes = runCatching {
            FloraSnapshotJson.encodeToString(SnapshotIndex.serializer(), index).toByteArray(Charsets.UTF_8)
        }.getOrNull() ?: return
        writeAtomically(File(dir, INDEX_FILE), bytes)
    }

    private fun ensureDirectory(): Boolean {
        val dir = directory
        return dir.isDirectory || dir.mkdirs() || dir.isDirectory
    }

    private fun writeAtomically(target: File, bytes: ByteArray): Boolean {
        val temp = File(target.parentFile, ".${target.name}.${System.nanoTime()}.tmp")
        return try {
            FileOutputStream(temp).use { out ->
                out.write(bytes)
                out.flush()
            }
            if (temp.renameTo(target)) {
                true
            } else {
                // Windows JVM tests cannot rename over an existing file; Android/Linux replaces atomically.
                if (target.exists()) target.delete()
                val renamed = temp.renameTo(target)
                if (!renamed) temp.delete()
                renamed
            }
        } catch (_: Exception) {
            temp.delete()
            false
        }
    }

    private fun ageMs(now: Long, updatedAt: Long): Long = (now - updatedAt).coerceAtLeast(0L)

    private fun normalizeOwner(owner: String): String? =
        owner.trim().lowercase(Locale.ROOT).takeIf { it.isNotEmpty() }

    private fun fileNameFor(key: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(key.toByteArray(Charsets.UTF_8))
        val hex = StringBuilder(digest.size * 2)
        for (byte in digest) {
            val value = byte.toInt() and 0xFF
            hex.append(HEX[value shr 4])
            hex.append(HEX[value and 0x0F])
        }
        return hex.toString() + ".json"
    }

    companion object {
        const val INDEX_FILE = "index.v1.json"
        private const val HEX = "0123456789abcdef"
    }
}

/** Keys hydrated before the first frame and in the background after it. */
object FloraSnapshotKeys {
    val messagesList: List<String> = listOf(
        FloraPreloadKeys.MESSAGES_CONVERSATIONS,
        FloraPreloadKeys.MESSAGES_GROUPS,
        FloraPreloadKeys.MESSAGES_OVERLAY,
        FloraPreloadKeys.MESSAGES_VIEWER_UUID,
    )

    val staticLists: List<String> = listOf(
        FloraPreloadKeys.feed("recommendations"),
        FloraPreloadKeys.feed("subscriptions"),
        FloraPreloadKeys.PEOPLE_RECOMMENDED,
        FloraPreloadKeys.COMMUNITIES_RECOMMENDED,
        FloraPreloadKeys.COMMUNITIES_OWNED,
        FloraPreloadKeys.MUSIC_LIBRARY,
        FloraPreloadKeys.MUSIC_PLAYLISTS,
    )

    /**
     * Critical hydration order: chats first, then keys of the active route
     * (`documents/preload/android.md` §5.2).
     */
    fun criticalKeys(route: FloraRoute): List<String> = buildList {
        addAll(messagesList)
        when (route.surface) {
            FloraSurface.FEED -> {
                add(FloraPreloadKeys.feed("recommendations"))
                add(FloraPreloadKeys.feed("subscriptions"))
            }
            FloraSurface.PEOPLE -> add(FloraPreloadKeys.PEOPLE_RECOMMENDED)
            FloraSurface.COMMUNITIES -> {
                add(FloraPreloadKeys.COMMUNITIES_RECOMMENDED)
                add(FloraPreloadKeys.COMMUNITIES_OWNED)
            }
            FloraSurface.MUSIC -> {
                add(FloraPreloadKeys.MUSIC_LIBRARY)
                add(FloraPreloadKeys.MUSIC_PLAYLISTS)
            }
            FloraSurface.MESSAGES_THREAD -> route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID)
                ?.takeIf { it.isNotBlank() }
                ?.let { add(FloraPreloadKeys.threadFirst(it)) }
            FloraSurface.PROFILE_USERNAME -> route.param(FloraDeepLinks.PARAM_USERNAME)
                ?.takeIf { it.isNotBlank() }
                ?.let {
                    add(FloraPreloadKeys.profile(it))
                    add(FloraPreloadKeys.profilePosts(it))
                }
            else -> Unit
        }
    }.distinct()

    /** Keys that depend on the signed-in handle, hydrated after `/me` resolves it. */
    fun handleKeys(username: String): List<String> {
        if (username.isBlank()) return emptyList()
        return listOf(
            FloraPreloadKeys.profile(username),
            FloraPreloadKeys.profilePosts(username),
            FloraPreloadKeys.peopleFollowers(username),
            FloraPreloadKeys.peopleFollowing(username),
            FloraPreloadKeys.communitiesSubscriptions(username),
        ).distinct()
    }

    /** Top private and group threads to hydrate after the chat list snapshot. */
    fun threadKeys(conversations: List<MessagesConversation>, groups: List<MessagesGroup>): List<String> {
        val dmKeys = conversations.asSequence()
            .filter { it.conversationUuid.isNotBlank() }
            .take(12)
            .map { FloraPreloadKeys.threadFirst(it.conversationUuid) }
        val groupKeys = groups.asSequence()
            .filter { it.conversationUuid.isNotBlank() }
            .take(6)
            .map { FloraPreloadKeys.threadFirst(it.conversationUuid) }
        return (dmKeys + groupKeys).distinct().toList()
    }
}
