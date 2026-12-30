package social.flora.mobile.feature.messages

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** Minimum gap between lookup-triggered server syncs for one owner. */
internal const val V2_HISTORY_LOOKUP_SYNC_THROTTLE_MS: Long = 5_000L

/** Default debounce window for queued capture entries. */
internal const val V2_HISTORY_FLUSH_DELAY_MS: Long = 1_500L

/**
 * Candidate passwords for one history pass: the login password first, then the fallback proven by
 * the current provisioning call when it is a different, non-blank value.
 */
private fun fscpHistoryPasswordCandidates(primary: String?, fallback: String?): List<String> {
    val login = primary?.takeIf { it.isNotBlank() }
    val proven = fallback?.takeIf { it.isNotBlank() && it != login }
    return listOfNotNull(login, proven)
}

/**
 * Process-local history backup session: decrypted-entry cache, capture queue and sync (port of
 * `packages/flora_client_core/src/fscp/history_backup_session.ts`).
 *
 * A device caches decrypted message plaintexts keyed by the exact wire hash, batches new entries
 * and uploads them into the account's encrypted history backup on the server (merged,
 * password-sealed). The cache also answers fallback lookups when a local decrypt cannot open an
 * old message (for example an own message sent from another device).
 *
 * The account password comes only from the injected in-memory provider and is never stored. A
 * device that proved the password may cache the derived history key material in the injected
 * sealed key store. Every network, storage or crypto failure is swallowed: history sync is
 * best-effort and never affects message rendering, sending or provisioning.
 */
internal class FscpV2HistoryBackupSession(
    private val transport: FscpV2Transport,
    private val getPassword: (String) -> String?,
    private val getDeviceUuid: (String) -> String,
    private val keyStore: FscpV2HistoryBackupKeyStore? = null,
    private val getPrimaryKeyEpochId: (suspend (String) -> String?)? = null,
    private val scope: CoroutineScope,
    private val now: () -> String = ::fscpV2NowIso,
    private val nowMs: () -> Long = { System.currentTimeMillis() },
    private val flushDelayMs: Long = V2_HISTORY_FLUSH_DELAY_MS,
    private val cryptoDispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val openRecord: (
        ownerUserUuid: String,
        record: FscpHistoryBackupRecord,
        keyMaterial: FscpHistoryBackupKeyMaterial,
    ) -> FscpHistoryBackupOpened = ::openHistoryBackupRecordWithKeyV2,
) {
    private class OwnerState {
        val mutex = Mutex()
        val keyLoadMutex = Mutex()
        var contextEpochId: String? = null
        val entries = LinkedHashMap<String, FscpHistoryBackupEntry>()
        val pending = ArrayDeque<FscpHistoryBackupEntry>()
        var flushTimer = false
        var syncInFlight: CompletableDeferred<Unit>? = null
        var lastLookupSyncAtMs: Long? = null
        var keyMaterial: FscpHistoryBackupKeyMaterial? = null
        var keyLoaded = false
        var openedRevision: Long? = null
    }

    private val sessionLock = Any()
    private val states = mutableMapOf<String, OwnerState>()

    private fun stateOf(owner: String): OwnerState = synchronized(sessionLock) {
        states.getOrPut(owner) { OwnerState() }
    }

    private fun isCurrentState(owner: String, state: OwnerState): Boolean =
        synchronized(sessionLock) { states[owner] === state }

    private suspend fun loadStoredKey(owner: String, state: OwnerState): FscpHistoryBackupKeyMaterial? {
        synchronized(state) {
            state.keyMaterial?.let { return it }
            if (state.keyLoaded || keyStore == null) return null
        }
        return state.keyLoadMutex.withLock {
            synchronized(state) {
                state.keyMaterial?.let { return@withLock it }
                if (state.keyLoaded) return@withLock null
            }
            val parsed = try {
                keyStore?.load(owner)?.let { parseHistoryBackupKeyMaterialV2(it.toJson()) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
            synchronized(state) {
                if (parsed != null) state.keyMaterial = parsed
                state.keyLoaded = true
            }
            parsed
        }
    }

    private fun persistKey(
        owner: String,
        state: OwnerState,
        keyMaterial: FscpHistoryBackupKeyMaterial,
    ) {
        val parsed = parseHistoryBackupKeyMaterialV2(keyMaterial.toJson()) ?: return
        synchronized(sessionLock) {
            // A reset (logout/account switch) drops the state registration; a late in-flight
            // pass must not write its key back after the store was wiped.
            if (states[owner] !== state) return
            synchronized(state) {
                state.keyMaterial = parsed
                state.keyLoaded = true
            }
            if (keyStore != null) {
                try {
                    keyStore.save(owner, parsed)
                } catch (_: Exception) {
                    // An unavailable vault keeps the in-memory key usable for this process.
                }
            }
        }
    }

    private fun canFlush(owner: String, state: OwnerState): Boolean {
        val device = runCatching { getDeviceUuid(owner) }.getOrDefault("").trim()
        if (device.isEmpty()) return false
        val hasEpoch = synchronized(state) { !state.contextEpochId.isNullOrBlank() } ||
            getPrimaryKeyEpochId != null
        if (!hasEpoch) return false
        return synchronized(state) { state.keyMaterial != null } ||
            getPassword(owner) != null ||
            keyStore != null
    }

    private suspend fun resolveEpoch(owner: String, state: OwnerState): String {
        val remembered = synchronized(state) { state.contextEpochId?.trim().orEmpty() }
        if (remembered.isNotEmpty()) return remembered
        val resolver = getPrimaryKeyEpochId ?: return ""
        val resolved = try {
            resolver(owner)?.trim().orEmpty()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            ""
        }
        if (resolved.isNotEmpty()) {
            synchronized(state) { state.contextEpochId = resolved }
        }
        return resolved
    }

    private fun scheduleFlush(owner: String) {
        val state = stateOf(owner)
        synchronized(state) {
            if (state.flushTimer) return
            state.flushTimer = true
        }
        scope.launch {
            try {
                if (flushDelayMs > 0L) delay(flushDelayMs)
            } finally {
                synchronized(state) { state.flushTimer = false }
            }
            try {
                flushInternal(owner)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // Best-effort by contract.
            }
        }
    }

    private suspend fun syncInternal(
        owner: String,
        primaryKeyEpochId: String? = null,
        fallbackPassword: String? = null,
    ) {
        val state = stateOf(owner)
        try {
            state.mutex.withLock {
                syncLocked(owner, state, primaryKeyEpochId, fallbackPassword)
            }
        } finally {
            // Anchor the lookup throttle at the completion of every pass, not only at
            // its start: a slow pass must not make the next missing message fetch again.
            synchronized(state) { state.lastLookupSyncAtMs = nowMs() }
        }
    }

    private suspend fun syncLocked(
        owner: String,
        state: OwnerState,
        primaryKeyEpochId: String?,
        fallbackPassword: String? = null,
    ) {
        val epoch = primaryKeyEpochId?.trim().orEmpty()
        if (epoch.isNotEmpty()) synchronized(state) { state.contextEpochId = epoch }
        val deviceUuid = runCatching { getDeviceUuid(owner) }.getOrDefault("").trim()
        if (deviceUuid.isEmpty()) return
        // The login password comes first; the fallback is a password proven by this same
        // provisioning call and never replaces the provider password. The same value is not
        // derived twice.
        val passwords = fscpHistoryPasswordCandidates(getPassword(owner), fallbackPassword)
        val keyMaterial = loadStoredKey(owner, state)
        if (passwords.isEmpty() && keyMaterial == null) return
        val record = try {
            fetchHistoryBackupRecordV2(transport, deviceUuid)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            return
        }
        if (record == null) {
            synchronized(state) { state.openedRevision = null }
            val password = passwords.firstOrNull()
            if (keyMaterial == null && password != null) {
                val derived = try {
                    withContext(cryptoDispatcher) {
                        createHistoryBackupKeyMaterialV2(password = password, ownerUserUuid = owner)
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    return
                }
                persistKey(owner, state, derived)
            }
        } else if (synchronized(state) { state.openedRevision != record.historyRevision }) {
            var opened: FscpHistoryBackupOpened? = null
            if (keyMaterial != null) {
                try {
                    opened = withContext(cryptoDispatcher) {
                        openRecord(owner, record, keyMaterial)
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    opened = null
                }
            }
            // A stored key or a changed login password may no longer open the archive; the next
            // candidate is the password this call already proved, and a total miss leaves the
            // cache, the queued entries and the archive untouched.
            var proven: FscpHistoryBackupKeyMaterial? = null
            for (candidate in passwords) {
                if (opened != null) break
                val derived = try {
                    withContext(cryptoDispatcher) {
                        createHistoryBackupKeyMaterialV2(password = candidate, kdf = record.kdf)
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    null
                } ?: continue
                opened = try {
                    withContext(cryptoDispatcher) {
                        openRecord(owner, record, derived)
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    null
                }
                if (opened != null) proven = derived
            }
            val plaintext = opened?.plaintext ?: return
            // Only material that actually opened the record is kept.
            if (proven != null) persistKey(owner, state, proven)
            if (synchronized(state) { state.contextEpochId.isNullOrBlank() }) {
                synchronized(state) { state.contextEpochId = record.primaryKeyEpochId }
            }
            synchronized(state) {
                state.openedRevision = record.historyRevision
                for (entry in plaintext.entries) {
                    if (!state.entries.containsKey(entry.wireHashBase64Url)) {
                        state.entries[entry.wireHashBase64Url] = entry
                    }
                }
            }
        }
        if (synchronized(state) { state.pending.isNotEmpty() }) {
            flushLocked(owner, state)
        }
    }

    private suspend fun flushInternal(owner: String) {
        val state = stateOf(owner)
        state.mutex.withLock {
            flushLocked(owner, state)
        }
    }

    private suspend fun flushLocked(owner: String, state: OwnerState) {
        while (isCurrentState(owner, state) && synchronized(state) { state.pending.isNotEmpty() }) {
            val deviceUuid = runCatching { getDeviceUuid(owner) }.getOrDefault("").trim()
            if (deviceUuid.isEmpty()) return
            val epoch = resolveEpoch(owner, state)
            if (epoch.isEmpty()) return
            var keyMaterial = loadStoredKey(owner, state)
            val password = getPassword(owner)
            if (keyMaterial == null && password == null) return
            val batch = synchronized(state) {
                val copied = state.pending.toList()
                state.pending.clear()
                copied
            }
            var uploaded = false
            try {
                var attempt = 0
                while (attempt < 2) {
                    attempt += 1
                    if (keyMaterial == null) {
                        if (password == null) break
                        val derived = try {
                            withContext(cryptoDispatcher) {
                                createHistoryBackupKeyMaterialV2(password = password, ownerUserUuid = owner)
                            }
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (_: Exception) {
                            break
                        }
                        persistKey(owner, state, derived)
                        keyMaterial = derived
                    }
                    val material = keyMaterial ?: break
                    try {
                        val uploadedRecord = withContext(cryptoDispatcher) {
                            mergeHistoryBackupEntriesWithKeyV2(
                                transport = transport,
                                ownerUserUuid = owner,
                                keyMaterial = material,
                                deviceUuid = deviceUuid,
                                primaryKeyEpochId = epoch,
                                entries = batch,
                                now = now,
                            )
                        }
                        synchronized(state) {
                            state.openedRevision = uploadedRecord.historyRevision
                        }
                        uploaded = true
                        break
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (error: Exception) {
                        if (attempt == 1 && password != null &&
                            error is FscpV2HistoryBackupKeyMismatchException
                        ) {
                            val existing = try {
                                fetchHistoryBackupRecordV2(transport, deviceUuid)
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                break
                            }
                            val derived = try {
                                withContext(cryptoDispatcher) {
                                    createHistoryBackupKeyMaterialV2(
                                        password = password,
                                        kdf = existing?.kdf,
                                    )
                                }
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                break
                            }
                            persistKey(owner, state, derived)
                            keyMaterial = derived
                            continue
                        }
                        break
                    }
                }
            } finally {
                if (!uploaded) {
                    synchronized(state) {
                        for (index in batch.indices.reversed()) {
                            state.pending.addFirst(batch[index])
                        }
                    }
                }
            }
            if (!uploaded) return
        }
    }

    /** Cached plaintext for an exact wire; `null` when the entry is absent or malformed. */
    fun lookup(ownerUserUuid: String, wire: String): JsonObject? {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return null
        return try {
            val state = synchronized(sessionLock) { states[owner] } ?: return null
            val entry = synchronized(state) { state.entries[historyWireHashV2(wire)] }
                ?: return null
            normalizeFscpMessagePlaintextV2(entry.plaintext)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }
    }

    /** Remembers the primary epoch observed by provisioning and schedules a pending flush. */
    fun rememberContext(ownerUserUuid: String, primaryKeyEpochId: String) {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        val epoch = primaryKeyEpochId.trim()
        if (owner.isEmpty() || epoch.isEmpty()) return
        val state = stateOf(owner)
        synchronized(state) { state.contextEpochId = epoch }
        if (synchronized(state) { state.pending.isNotEmpty() } && canFlush(owner, state)) {
            scheduleFlush(owner)
        }
    }

    /** Loads/opens the account history and flushes queued captures; best-effort. */
    suspend fun sync(
        ownerUserUuid: String,
        primaryKeyEpochId: String? = null,
        fallbackPassword: String? = null,
    ) {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        try {
            syncInternal(owner, primaryKeyEpochId, fallbackPassword)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            // History sync is best-effort.
        }
    }

    /**
     * Requests one background sync without suspending the caller.
     *
     * Single-flight per owner: while another sync (including one started by [lookupOrSync]) is
     * in flight the request joins it and no parallel pass starts. Errors are swallowed like in
     * [sync].
     */
    fun requestSync(
        ownerUserUuid: String,
        primaryKeyEpochId: String? = null,
        fallbackPassword: String? = null,
    ) {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        val state = stateOf(owner)
        val deferred = CompletableDeferred<Unit>()
        val startHere = synchronized(state) {
            if (state.syncInFlight != null) {
                false
            } else {
                state.syncInFlight = deferred
                true
            }
        }
        if (!startHere) return
        scope.launch {
            try {
                syncInternal(owner, primaryKeyEpochId, fallbackPassword)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // History sync is best-effort.
            } finally {
                synchronized(state) {
                    if (state.syncInFlight === deferred) state.syncInFlight = null
                }
                deferred.complete(Unit)
            }
        }
    }

    /** Captures one decrypted plaintext under its exact wire; never throws. */
    fun capture(ownerUserUuid: String, wire: String, plaintext: JsonElement?) {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        try {
            val entry = buildHistoryBackupEntryV2(wire = wire, plaintext = plaintext, nowIso = now)
            val state = stateOf(owner)
            val added = synchronized(state) {
                if (state.entries.containsKey(entry.wireHashBase64Url)) {
                    false
                } else {
                    state.entries[entry.wireHashBase64Url] = entry
                    state.pending.addLast(entry)
                    true
                }
            }
            if (added && canFlush(owner, state)) {
                scheduleFlush(owner)
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            // A malformed plaintext never breaks the receive path.
        }
    }

    /** Lookup in memory, then run one throttled server sync and retry the lookup. */
    suspend fun lookupOrSync(ownerUserUuid: String, wire: String): JsonObject? {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return null
        lookup(owner, wire)?.let { return it }
        val state = stateOf(owner)
        val password = getPassword(owner)
        val keyMaterial = loadStoredKey(owner, state)
        if (password == null && keyMaterial == null) return null
        val running = synchronized(state) { state.syncInFlight }
        if (running != null) {
            running.await()
            return lookup(owner, wire)
        }
        val currentMs = nowMs()
        val deferred = CompletableDeferred<Unit>()
        var awaitOther: CompletableDeferred<Unit>? = null
        val startHere = synchronized(state) {
            val inFlight = state.syncInFlight
            if (inFlight != null) {
                awaitOther = inFlight
                false
            } else {
                val last = state.lastLookupSyncAtMs
                if (last != null && currentMs - last < V2_HISTORY_LOOKUP_SYNC_THROTTLE_MS) {
                    false
                } else {
                    state.lastLookupSyncAtMs = currentMs
                    state.syncInFlight = deferred
                    true
                }
            }
        }
        if (!startHere) {
            awaitOther?.await()
            return lookup(owner, wire)
        }
        try {
            syncInternal(owner)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            // Best-effort by contract.
        } finally {
            synchronized(state) {
                if (state.syncInFlight === deferred) state.syncInFlight = null
            }
            deferred.complete(Unit)
        }
        return lookup(owner, wire)
    }

    /** Flushes queued captures into the account history; best-effort. */
    suspend fun flush(ownerUserUuid: String) {
        val owner = normalizeHistoryBackupOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        try {
            flushInternal(owner)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            // Best-effort by contract.
        }
    }

    /** Drops the process-local cache, queue and in-memory keys (logout / account switch). */
    fun reset() {
        synchronized(sessionLock) {
            val snapshot = states.values.toList()
            states.clear()
            for (state in snapshot) {
                synchronized(state) {
                    state.entries.clear()
                    state.pending.clear()
                    state.keyMaterial = null
                    state.keyLoaded = false
                    state.contextEpochId = null
                    state.lastLookupSyncAtMs = null
                    state.openedRevision = null
                }
            }
        }
    }
}
