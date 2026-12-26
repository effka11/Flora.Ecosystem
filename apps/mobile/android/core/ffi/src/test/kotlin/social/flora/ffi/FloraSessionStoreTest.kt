package social.flora.ffi

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHandshake
import social.flora.ffi.contracts.BridgeSessionStatus
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.SessionAuthErrorCode
import social.flora.ffi.contracts.SessionAuthResultDto
import social.flora.ffi.contracts.SessionAuthStatus
import social.flora.ffi.contracts.SessionSignOutRequest
import social.flora.ffi.contracts.SessionStateDto

class FloraSessionStoreTest {

    private fun sessionStateJson(dto: SessionStateDto): String =
        Json.encodeToString(SessionStateDto.serializer(), dto)

    private fun sessionAuthJson(
        requestId: Long,
        status: SessionAuthStatus,
        errorCode: SessionAuthErrorCode? = null,
    ): String = Json.encodeToString(
        SessionAuthResultDto.serializer(),
        SessionAuthResultDto(errorCode = errorCode, requestId = requestId, status = status),
    )

    private fun completedJson(
        requestId: Long,
        status: BridgeCommandStatus = BridgeCommandStatus.Ok,
        errorCode: Int? = null,
        error: String? = null,
    ): String = Json.encodeToString(
        CommandResultDto.serializer(),
        CommandResultDto(requestId = requestId, status = status, errorCode = errorCode, error = error),
    )

    private fun fakeSession(
        transport: FloraTestTransport,
        status: SessionAuthStatus = SessionAuthStatus.Authenticated,
        errorCode: SessionAuthErrorCode? = null,
        stateBefore: SessionStateDto? = null,
    ) {
        transport.onCommand = { _, requestId, _ ->
            val frames = ArrayList<ByteArray>()
            if (stateBefore != null) {
                frames.add(
                    encodeFrame(FfiAbi.EVENT_SESSION_STATE, sessionStateJson(stateBefore)),
                )
            }
            frames.add(
                encodeFrame(
                    FfiAbi.EVENT_SESSION_AUTH,
                    sessionAuthJson(requestId, status, errorCode),
                ),
            )
            frames.add(
                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.enqueueFrames(*frames.toTypedArray())
            transport.wake()
            FfiAbi.OK
        }
    }

    private fun withStore(block: suspend (FloraSessionStore, FloraTestTransport) -> Unit) {
        val transport = FloraTestTransport()
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = FloraSessionStore(client, scope)
        store.start()
        try {
            runBlocking {
                delay(100)
                block(store, transport)
            }
        } finally {
            store.close()
            client.unsubscribe()
            scope.cancel()
        }
    }

    private suspend fun awaitState(
        store: FloraSessionStore,
        predicate: (FloraSessionState) -> Boolean,
    ): FloraSessionState = withTimeout(2_000L) { store.state.first(predicate) }

    @Test
    fun `session state events drive Loading SignedOut TwoFactorPending Authenticated`() =
        withStore { store, transport ->
            assertEquals(FloraSessionState.Loading, store.state.value)

            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_SESSION_STATE,
                    sessionStateJson(
                        SessionStateDto(
                            status = BridgeSessionStatus.Anonymous,
                            expiresAtMs = null,
                            requiresProfileCompletion = null,
                            twoFactorEnabled = null,
                            challengeError = null,
                        ),
                    ),
                ),
            )
            transport.wake()
            assertEquals(FloraSessionState.SignedOut, awaitState(store) { it is FloraSessionState.SignedOut })

            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_SESSION_STATE,
                    sessionStateJson(
                        SessionStateDto(
                            status = BridgeSessionStatus.TwoFactorPending,
                            expiresAtMs = null,
                            requiresProfileCompletion = null,
                            twoFactorEnabled = null,
                            challengeError = "invalid code",
                        ),
                    ),
                ),
            )
            transport.wake()
            assertEquals(
                FloraSessionState.TwoFactorPending("invalid code"),
                awaitState(store) { it is FloraSessionState.TwoFactorPending },
            )

            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_SESSION_STATE,
                    sessionStateJson(
                        SessionStateDto(
                            status = BridgeSessionStatus.Authenticated,
                            expiresAtMs = 1764500000000L,
                            requiresProfileCompletion = true,
                            twoFactorEnabled = true,
                            challengeError = null,
                        ),
                    ),
                ),
            )
            transport.wake()
            assertEquals(
                FloraSessionState.Authenticated(
                    expiresAtMs = 1764500000000L,
                    requiresProfileCompletion = true,
                    twoFactorEnabled = true,
                ),
                awaitState(store) { it is FloraSessionState.Authenticated },
            )
        }

    @Test
    fun `signIn applies typed session results without leaking credentials`() =
        withStore { store, transport ->
            fakeSession(
                transport,
                status = SessionAuthStatus.Authenticated,
                stateBefore = SessionStateDto(
                    status = BridgeSessionStatus.Authenticated,
                    expiresAtMs = 1764500000000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = true,
                    challengeError = null,
                ),
            )
            val outcome = store.signIn("user@example.com", "top-secret-password")
            val completed = outcome as SessionAuthOutcome.Completed
            assertEquals(SessionAuthStatus.Authenticated, completed.result.status)
            assertEquals(FfiAbi.COMMAND_SESSION_SIGN_IN, transport.commands.single().kind)
            assertEquals(
                FloraSessionState.Authenticated(
                    expiresAtMs = 1764500000000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = true,
                ),
                awaitState(store) { it is FloraSessionState.Authenticated },
            )
            assertFalse(store.state.value.toString().contains("top-secret-password"))
            assertFalse(store.state.value.toString().contains("user@example.com"))
        }

    @Test
    fun `rejected credentials account block and upgrade map to closed states`() =
        withStore { store, transport ->
            fakeSession(
                transport,
                status = SessionAuthStatus.Rejected,
                errorCode = SessionAuthErrorCode.InvalidCredentials,
            )
            var outcome = store.signIn("user@example.com", "wrong") as SessionAuthOutcome.Completed
            assertEquals(SessionAuthErrorCode.InvalidCredentials, outcome.result.errorCode)
            assertEquals(FloraSessionState.SignedOut, store.state.value)

            fakeSession(
                transport,
                status = SessionAuthStatus.Rejected,
                errorCode = SessionAuthErrorCode.AccountBlocked,
            )
            outcome = store.signIn("user@example.com", "secret") as SessionAuthOutcome.Completed
            assertEquals(SessionAuthErrorCode.AccountBlocked, outcome.result.errorCode)
            assertTrue(store.state.value is FloraSessionState.Blocked)

            fakeSession(
                transport,
                status = SessionAuthStatus.Rejected,
                errorCode = SessionAuthErrorCode.UpgradeRequired,
            )
            outcome = store.signIn("user@example.com", "secret") as SessionAuthOutcome.Completed
            assertEquals(SessionAuthErrorCode.UpgradeRequired, outcome.result.errorCode)
            assertEquals(FloraSessionState.UpgradeRequired, store.state.value)

            fakeSession(transport, status = SessionAuthStatus.TwoFactorRequired)
            outcome = store.signIn("user@example.com", "secret") as SessionAuthOutcome.Completed
            assertEquals(SessionAuthStatus.TwoFactorRequired, outcome.result.status)
            assertEquals(FloraSessionState.TwoFactorPending(null), store.state.value)
        }

    @Test
    fun `every session wrapper sends its command kind`() = withStore { store, transport ->
        val calls: List<Pair<Int, suspend (FloraSessionStore) -> SessionAuthOutcome>> = listOf(
            FfiAbi.COMMAND_SESSION_SIGN_IN to { s -> s.signIn("user@example.com", "pass") },
            FfiAbi.COMMAND_SESSION_TWO_FACTOR_PASSWORD to { s -> s.twoFactorPassword("pass") },
            FfiAbi.COMMAND_SESSION_TWO_FACTOR_CODE to { s -> s.twoFactorCode("123456") },
            FfiAbi.COMMAND_SESSION_REGISTER to { s -> s.register("user@example.com", "pass") },
            FfiAbi.COMMAND_SESSION_REGISTER_VERIFY to { s ->
                s.registerVerify("user@example.com", "123456")
            },
            FfiAbi.COMMAND_SESSION_REGISTER_CANCEL to { s ->
                s.registerCancel("user@example.com")
            },
            FfiAbi.COMMAND_SESSION_PASSWORD_RESET_START to { s ->
                s.passwordResetStart("user@example.com")
            },
            FfiAbi.COMMAND_SESSION_PASSWORD_RESET_VERIFY to { s ->
                s.passwordResetVerify("user@example.com", "123456")
            },
            FfiAbi.COMMAND_SESSION_PASSWORD_RESET_COMPLETE to { s ->
                s.passwordResetComplete("user@example.com", "new-pass")
            },
            FfiAbi.COMMAND_SESSION_COMPLETE_PROFILE to { s -> s.completeProfile("Alice", "alice") },
            FfiAbi.COMMAND_SESSION_REFRESH to { s -> s.refresh() },
        )
        for ((kind, call) in calls) {
            transport.commands.clear()
            fakeSession(transport, status = SessionAuthStatus.Completed)
            val outcome = call(store)
            assertTrue("${kind}: $outcome", outcome is SessionAuthOutcome.Completed)
            assertEquals(kind, transport.commands.single().kind)
        }
        transport.commands.clear()
        fakeSession(transport, status = SessionAuthStatus.Completed)
        assertTrue(store.refreshSession() is SessionAuthOutcome.Completed)
        assertEquals(FfiAbi.COMMAND_SESSION_REFRESH, transport.commands.single().kind)
    }

    @Test
    fun `session auth events apply transitions without a command`() = withStore { store, transport ->
        transport.enqueueFrames(
            encodeFrame(
                FfiAbi.EVENT_SESSION_AUTH,
                sessionAuthJson(9L, SessionAuthStatus.Authenticated),
            ),
        )
        transport.wake()
        assertEquals(
            FloraSessionState.Authenticated(),
            awaitState(store) { it is FloraSessionState.Authenticated },
        )

        transport.enqueueFrames(
            encodeFrame(
                FfiAbi.EVENT_SESSION_AUTH,
                sessionAuthJson(10L, SessionAuthStatus.Rejected, SessionAuthErrorCode.AccountBlocked),
            ),
        )
        transport.wake()
        assertTrue(awaitState(store) { it is FloraSessionState.Blocked } is FloraSessionState.Blocked)
    }

    @Test
    fun `signOut completes with and without wipe payload`() = withStore { store, transport ->
        transport.onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_SESSION_STATE,
                    sessionStateJson(
                        SessionStateDto(
                            status = BridgeSessionStatus.Anonymous,
                            expiresAtMs = null,
                            requiresProfileCompletion = null,
                            twoFactorEnabled = null,
                            challengeError = null,
                        ),
                    ),
                ),
                encodeFrame(
                    FfiAbi.EVENT_COMMAND_COMPLETED,
                    completedJson(requestId),
                ),
            )
            transport.wake()
            FfiAbi.OK
        }
        val plain = store.signOut()
        assertTrue(plain is SignOutOutcome.Completed)
        assertEquals(FloraSessionState.SignedOut, awaitState(store) { it is FloraSessionState.SignedOut })
        assertEquals(FfiAbi.COMMAND_SESSION_SIGN_OUT, transport.commands.single().kind)
        assertNull(transport.commands.single().payload)

        transport.commands.clear()
        val owner = "4d0f1e2a-3b4c-4d5e-9f60-718293a4b5c6"
        val wipe = store.signOut(wipeLocalMaterial = true, ownerUserUuid = owner)
        assertTrue(wipe is SignOutOutcome.Completed)
        val call = transport.commands.single()
        val request = Json.decodeFromString(
            SessionSignOutRequest.serializer(),
            String(requireNotNull(call.payload), Charsets.UTF_8),
        )
        assertEquals(SessionSignOutRequest(wipeLocalMaterial = true, ownerUserUuid = owner), request)

        transport.commands.clear()
        val wipeAll = store.signOut(wipeLocalMaterial = true)
        assertTrue(wipeAll is SignOutOutcome.Completed)
        val allRequest = Json.decodeFromString(
            SessionSignOutRequest.serializer(),
            String(requireNotNull(transport.commands.single().payload), Charsets.UTF_8),
        )
        assertEquals(SessionSignOutRequest(wipeLocalMaterial = true, ownerUserUuid = null), allRequest)
    }

    @Test
    fun `session sign out rejection is reported`() = withStore { store, transport ->
        transport.onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_COMMAND_COMPLETED,
                    completedJson(
                        requestId,
                        BridgeCommandStatus.Rejected,
                        FfiAbi.HOST_ERROR,
                        "token store clear failed",
                    ),
                ),
            )
            transport.wake()
            FfiAbi.OK
        }
        val outcome = store.signOut()
        assertEquals(SignOutOutcome.Rejected(FfiAbi.HOST_ERROR, "token store clear failed"), outcome)
        assertEquals(FloraSessionState.Loading, store.state.value)
    }

    @Test
    fun `handshake outcome seeds the session state`() = withStore { store, _ ->
        store.onHandshake(
            HandshakeOutcome.Ready(
                handshake = BridgeHandshake(bridgeAbiVersion = 2L, uiBuildId = "native-debug"),
                state = SessionStateDto(
                    status = BridgeSessionStatus.Authenticated,
                    expiresAtMs = 1000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = false,
                    challengeError = null,
                ),
            ),
        )
        assertEquals(
            FloraSessionState.Authenticated(
                expiresAtMs = 1000L,
                requiresProfileCompletion = false,
                twoFactorEnabled = false,
            ),
            store.state.value,
        )
    }

    @Test
    fun `handshake without state or unavailable falls back to SignedOut`() = withStore { store, _ ->
        store.onHandshake(HandshakeOutcome.Unavailable)
        assertEquals(FloraSessionState.SignedOut, store.state.value)

        store.onHandshake(
            HandshakeOutcome.Ready(
                handshake = BridgeHandshake(bridgeAbiVersion = 2L, uiBuildId = "native-debug"),
                state = SessionStateDto(
                    status = BridgeSessionStatus.Authenticated,
                    expiresAtMs = 1000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = false,
                    challengeError = null,
                ),
            ),
        )
        store.onHandshake(HandshakeOutcome.TimedOut)
        assertTrue(store.state.value is FloraSessionState.Authenticated)
    }

    @Test
    fun `close stops the subscription`() {
        val transport = FloraTestTransport()
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = FloraSessionStore(client, scope)
        store.start()
        try {
            runBlocking {
                delay(100)
                store.close()
                delay(50)
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_SESSION_STATE,
                        sessionStateJson(
                            SessionStateDto(
                                status = BridgeSessionStatus.Authenticated,
                                expiresAtMs = 1L,
                                requiresProfileCompletion = false,
                                twoFactorEnabled = false,
                                challengeError = null,
                            ),
                        ),
                    ),
                )
                transport.wake()
                delay(200)
                assertEquals(FloraSessionState.Loading, store.state.value)
            }
        } finally {
            store.close()
            client.unsubscribe()
            scope.cancel()
        }
    }
}
