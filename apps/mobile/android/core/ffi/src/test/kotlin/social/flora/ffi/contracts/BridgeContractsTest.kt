@file:OptIn(ExperimentalSerializationApi::class)

package social.flora.ffi.contracts

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

private val strictJson = Json {
    ignoreUnknownKeys = false
    coerceInputValues = false
    explicitNulls = true
}

private class FixtureCodec<T>(private val serializer: KSerializer<T>) {
    fun decode(raw: String): T = strictJson.decodeFromString(serializer, raw)

    fun assertRoundTrip(raw: String) {
        val decoded = decode(raw)
        val encoded = strictJson.encodeToString(serializer, decoded)
        val expected: JsonElement = Json.parseToJsonElement(raw)
        val actual: JsonElement = Json.parseToJsonElement(encoded)
        assertEquals("encoded fixture must equal the source", expected, actual)
    }

    fun assertRejected(raw: String) {
        assertThrows(Exception::class.java) { decode(raw) }
    }
}

private val fixtureCodecs: Map<String, FixtureCodec<*>> = mapOf(
    "session_sign_in_request." to FixtureCodec(SessionSignInRequest.serializer()),
    "session_two_factor_password_request." to FixtureCodec(
        SessionTwoFactorPasswordRequest.serializer(),
    ),
    "session_two_factor_code_request." to FixtureCodec(SessionTwoFactorCodeRequest.serializer()),
    "session_register_request." to FixtureCodec(SessionRegisterRequest.serializer()),
    "session_register_verify_request." to FixtureCodec(SessionRegisterVerifyRequest.serializer()),
    "session_register_cancel_request." to FixtureCodec(SessionRegisterCancelRequest.serializer()),
    "session_password_reset_start_request." to FixtureCodec(
        SessionPasswordResetStartRequest.serializer(),
    ),
    "session_password_reset_verify_request." to FixtureCodec(
        SessionPasswordResetVerifyRequest.serializer(),
    ),
    "session_password_reset_complete_request." to FixtureCodec(
        SessionPasswordResetCompleteRequest.serializer(),
    ),
    "session_complete_profile_request." to FixtureCodec(
        SessionCompleteProfileRequest.serializer(),
    ),
    "session_sign_out_request." to FixtureCodec(SessionSignOutRequest.serializer()),
    "session_auth_result." to FixtureCodec(SessionAuthResultDto.serializer()),
    "session_state." to FixtureCodec(SessionStateDto.serializer()),
    "bridge_api_request." to FixtureCodec(BridgeApiRequestDto.serializer()),
    "bridge_api_response." to FixtureCodec(BridgeApiResponseDto.serializer()),
    "bridge_api_response_headers." to FixtureCodec(BridgeApiResponseHeadersDto.serializer()),
    "bridge_api_transfer_metadata." to FixtureCodec(BridgeApiTransferMetadataDto.serializer()),
    "bridge_api_upload_request." to FixtureCodec(BridgeApiUploadRequestDto.serializer()),
    "bridge_api_download_request." to FixtureCodec(BridgeApiDownloadRequestDto.serializer()),
    "bridge_handshake." to FixtureCodec(BridgeHandshake.serializer()),
    "bridge_abi_version." to FixtureCodec(BridgeHandshake.serializer()),
    "command_result." to FixtureCodec(CommandResultDto.serializer()),
    "state_snapshot_request." to FixtureCodec(StateSnapshotRequest.serializer()),
)

private fun readFixture(path: Path): String = String(Files.readAllBytes(path), Charsets.UTF_8)

private fun fixturesDir(): Path {
    val configured = System.getProperty("floraBridgeFixturesDir")
        ?: error("floraBridgeFixturesDir system property is not set")
    val directory = Paths.get(configured)
    check(Files.isDirectory(directory)) { "floraBridgeFixturesDir is not a directory: $configured" }
    return directory
}

private fun coveredFixtures(): List<Pair<String, Path>> {
    val directory = fixturesDir()
    val names = Files.list(directory).use { stream ->
        stream.filter { Files.isRegularFile(it) }
            .map { it.fileName.toString() }
            .filter { name -> fixtureCodecs.keys.any { prefix -> name.startsWith(prefix) } }
            .sorted()
            .toList()
    }
    return names.map { name -> name to directory.resolve(name) }
}

private fun codecFor(fixtureName: String): FixtureCodec<*> {
    val matches = fixtureCodecs.filterKeys { prefix -> fixtureName.startsWith(prefix) }
    assertEquals("$fixtureName must map to exactly one serializer", 1, matches.size)
    return matches.values.single()
}

class BridgeContractsTest {
    @Test
    fun `every covered fixture has an explicit serializer mapping`() {
        val fixtures = coveredFixtures()
        assertFalse("no covered bridge fixtures found in ${fixturesDir()}", fixtures.isEmpty())
        for (prefix in fixtureCodecs.keys) {
            assertTrue(
                "no fixture found for $prefix",
                fixtures.any { (name, _) -> name.startsWith(prefix) },
            )
        }
        for ((name, _) in fixtures) {
            codecFor(name)
        }
    }

    @Test
    fun `every green fixture decodes and round-trips`() {
        val green = coveredFixtures().filter { (name, _) -> name.endsWith(".green.json") }
        assertTrue("no green fixtures found in ${fixturesDir()}", green.isNotEmpty())
        for ((name, path) in green) {
            codecFor(name).assertRoundTrip(readFixture(path))
        }
    }

    @Test
    fun `every shape red fixture fails decoding`() {
        val semanticInvariantRed = setOf(
            "session_auth_result.red.rejected_without_code.json",
            "session_auth_result.red.authenticated_with_code.json",
        )
        val red = coveredFixtures().filter { (name, _) -> !name.endsWith(".green.json") }
        assertTrue("no red fixtures found in ${fixturesDir()}", red.isNotEmpty())
        var checked = 0
        for ((name, path) in red) {
            if (name in semanticInvariantRed) {
                continue
            }
            codecFor(name).assertRejected(readFixture(path))
            checked++
        }
        assertTrue("expected shape-red fixtures beyond the semantic invariants", checked > 0)
    }

    @Test
    fun `semantic red auth results decode and violate the invariant`() {
        val names = listOf(
            "session_auth_result.red.rejected_without_code.json",
            "session_auth_result.red.authenticated_with_code.json",
        )
        for (name in names) {
            val raw = readFixture(fixturesDir().resolve(name))
            val result = strictJson.decodeFromString(SessionAuthResultDto.serializer(), raw)
            val consistent = when (result.status) {
                SessionAuthStatus.Rejected -> result.errorCode != null
                else -> result.errorCode == null
            }
            assertFalse("$name must violate the status/errorCode invariant", consistent)
        }
    }

    @Test
    fun `green auth results satisfy the status and error code invariant`() {
        val names = listOf(
            "session_auth_result.authenticated.green.json",
            "session_auth_result.rejected.green.json",
        )
        for (name in names) {
            val raw = readFixture(fixturesDir().resolve(name))
            val result = strictJson.decodeFromString(SessionAuthResultDto.serializer(), raw)
            val consistent = when (result.status) {
                SessionAuthStatus.Rejected -> result.errorCode != null
                else -> result.errorCode == null
            }
            assertTrue("$name must satisfy the status/errorCode invariant", consistent)
        }
    }
}
