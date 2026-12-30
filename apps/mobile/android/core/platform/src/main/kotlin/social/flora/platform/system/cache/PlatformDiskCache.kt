package social.flora.platform.system.cache

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

/**
 * Disk cache adapter backed by `context.cacheDir/<directoryName>` and
 * [DiskCacheIndex] (LRU by size/entries/TTL).
 *
 * Keys are hashed with [DiskCachePolicy.storageFileName], so URL keys can
 * never traverse out of the cache directory. Writes go through a `.part` temp
 * file and rename; failures return `null`/`false` instead of throwing.
 */
class PlatformDiskCache(
    context: Context,
    private val directoryName: String = DiskCachePolicy.DEFAULT_CACHE_DIRECTORY,
    limits: DiskCacheLimits = DiskCacheLimits(),
    private val clock: () -> Long = { System.currentTimeMillis() },
) {
    private val appContext: Context = context.applicationContext ?: context
    private val index = DiskCacheIndex(limits)

    private val directory: File
        get() = File(appContext.cacheDir, directoryName)

    init {
        restore()
    }

    /** Stores [bytes] under [key]; returns the written file or `null`. */
    @Synchronized
    fun put(key: String, bytes: ByteArray): File? {
        val dir = ensureDirectory() ?: return null
        val target = File(dir, DiskCachePolicy.storageFileName(key))
        val temp = File(dir, ".${target.name}.part")
        return try {
            FileOutputStream(temp).use { out ->
                out.write(bytes)
                out.flush()
            }
            if (target.exists() && !target.delete()) {
                temp.delete()
                return null
            }
            if (!temp.renameTo(target)) {
                temp.delete()
                return null
            }
            val now = clock()
            target.setLastModified(now)
            val evicted = index.put(target.name, bytes.size.toLong(), now)
            deleteEvicted(evicted)
            target
        } catch (_: IOException) {
            temp.delete()
            null
        }
    }

    /** Resolves [key] and refreshes its LRU timestamp. */
    @Synchronized
    fun get(key: String): File? {
        val file = File(directory, DiskCachePolicy.storageFileName(key))
        if (!file.isFile) {
            index.remove(file.name)
            return null
        }
        val now = clock()
        file.setLastModified(now)
        if (index.entry(file.name) == null) {
            deleteEvicted(index.put(file.name, file.length(), now))
        } else {
            index.touch(file.name, now)
        }
        return file
    }

    @Synchronized
    fun remove(key: String): Boolean {
        val file = File(directory, DiskCachePolicy.storageFileName(key))
        index.remove(file.name)
        return !file.exists() || file.delete()
    }

    /** Runs TTL/size/count eviction; returns how many files were deleted. */
    @Synchronized
    fun prune(): Int {
        val evicted = index.prune(clock())
        deleteEvicted(evicted)
        return evicted.size
    }

    /** Clears this cache's files and index. */
    @Synchronized
    fun clear(): Boolean {
        index.clear()
        val dir = directory
        if (!dir.exists()) return true
        var ok = true
        dir.listFiles()?.forEach { entry ->
            if (!entry.deleteRecursively() && entry.exists()) ok = false
        }
        return ok
    }

    @Synchronized
    fun stats(): DiskCacheStats = index.stats()

    private fun ensureDirectory(): File? {
        val dir = directory
        if (dir.isDirectory) return dir
        return if (dir.mkdirs() || dir.isDirectory) dir else null
    }

    private fun restore() {
        val dir = directory
        if (!dir.isDirectory) return
        val files = dir.listFiles()?.filter { it.isFile && !it.name.startsWith(".") }.orEmpty()
        val entries = files.map { file ->
            DiskCacheEntry(
                key = file.name,
                sizeBytes = file.length(),
                lastUsedMs = file.lastModified(),
            )
        }
        index.restore(entries)
        deleteEvicted(index.prune(clock()))
    }

    private fun deleteEvicted(keys: List<String>) {
        if (keys.isEmpty()) return
        val dir = directory
        for (key in keys) {
            val file = File(dir, key)
            if (file.exists()) file.delete()
        }
    }

    companion object {
        /**
         * Clears every transient cache directory (media, files, camera, managed
         * disk cache). Called on sign-out and account wipe.
         */
        fun clearAll(context: Context): Boolean {
            val cacheRoot = context.applicationContext?.cacheDir ?: context.cacheDir
            var ok = true
            for (name in DiskCachePolicy.WIPE_CACHE_DIRECTORIES) {
                val dir = File(cacheRoot, name)
                if (!dir.exists()) continue
                dir.listFiles()?.forEach { entry ->
                    if (!entry.deleteRecursively() && entry.exists()) ok = false
                }
                if (!dir.delete() && dir.exists()) ok = false
            }
            return ok
        }
    }
}
