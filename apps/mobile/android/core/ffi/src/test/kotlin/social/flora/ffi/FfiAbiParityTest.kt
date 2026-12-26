package social.flora.ffi

import java.nio.file.Files
import java.nio.file.Paths
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Fails when [FfiAbi] drifts from the C header or the Rust bridge-contract constants.
 * Paths come from Gradle system properties (`floraFfiHeaderFile`, `floraBridgeContractsFile`).
 */
class FfiAbiParityTest {
    @Test
    fun `header defines match FfiAbi`() {
        val expected = mapOf(
            "FLORA_FFI_ABI_VERSION" to FfiAbi.FFI_ABI_VERSION.toLong(),
            "FLORA_FFI_ENVELOPE_VERSION" to FfiAbi.ENVELOPE_VERSION.toLong(),
            "FLORA_FFI_ENVELOPE_SIZE" to FfiAbi.ENVELOPE_SIZE.toLong(),
            "FLORA_FFI_MAX_PAYLOAD" to FfiAbi.MAX_PAYLOAD.toLong(),
            "FLORA_FFI_MAX_SUBSCRIPTIONS" to FfiAbi.MAX_SUBSCRIPTIONS.toLong(),
            "FLORA_FFI_CRITICAL_QUEUE_LIMIT" to FfiAbi.CRITICAL_QUEUE_LIMIT.toLong(),
            "FLORA_FFI_ASYNC_INFLIGHT_LIMIT" to FfiAbi.ASYNC_INFLIGHT_LIMIT.toLong(),
            "FLORA_FFI_TRANSPORT_TIMEOUT_MS" to FfiAbi.TRANSPORT_TIMEOUT_MS.toLong(),
        )
        assertEquals(expected, parseDefines(readHeader()))
    }

    @Test
    fun `header status codes match FfiAbi`() {
        val expected = mapOf(
            "FLORA_FFI_OK" to FfiAbi.OK.toLong(),
            "FLORA_FFI_INVALID_ARGUMENT" to FfiAbi.INVALID_ARGUMENT.toLong(),
            "FLORA_FFI_BUFFER_TOO_SMALL" to FfiAbi.BUFFER_TOO_SMALL.toLong(),
            "FLORA_FFI_UNSUPPORTED_KIND" to FfiAbi.UNSUPPORTED_KIND.toLong(),
            "FLORA_FFI_NOT_HANDSHAKED" to FfiAbi.NOT_HANDSHAKED.toLong(),
            "FLORA_FFI_UNKNOWN_REQUEST" to FfiAbi.UNKNOWN_REQUEST.toLong(),
            "FLORA_FFI_PAYLOAD_TOO_LARGE" to FfiAbi.PAYLOAD_TOO_LARGE.toLong(),
            "FLORA_FFI_PANIC" to FfiAbi.PANIC.toLong(),
            "FLORA_FFI_SUBSCRIPTION_LIMIT" to FfiAbi.SUBSCRIPTION_LIMIT.toLong(),
            "FLORA_FFI_BACKPRESSURE" to FfiAbi.BACKPRESSURE.toLong(),
            "FLORA_FFI_UNSUPPORTED_ABI_VERSION" to FfiAbi.UNSUPPORTED_ABI_VERSION.toLong(),
            "FLORA_FFI_FSCP_ERROR" to FfiAbi.FSCP_ERROR.toLong(),
            "FLORA_FFI_FSCP_IDENTITY_REBIND" to FfiAbi.FSCP_IDENTITY_REBIND.toLong(),
            "FLORA_FFI_HOST_ERROR" to FfiAbi.HOST_ERROR.toLong(),
        )
        assertEquals(expected, parseEnum(readHeader(), "flora_ffi_status"))
    }

    @Test
    fun `header event kinds match FfiAbi`() {
        val expected = mapOf(
            "FLORA_FFI_EVENT_BRIDGE_READY" to FfiAbi.EVENT_BRIDGE_READY.toLong(),
            "FLORA_FFI_EVENT_SESSION_STATE" to FfiAbi.EVENT_SESSION_STATE.toLong(),
            "FLORA_FFI_EVENT_STATE_SNAPSHOT" to FfiAbi.EVENT_STATE_SNAPSHOT.toLong(),
            "FLORA_FFI_EVENT_COMMAND_COMPLETED" to FfiAbi.EVENT_COMMAND_COMPLETED.toLong(),
            "FLORA_FFI_EVENT_METRICS_DROPPED" to FfiAbi.EVENT_METRICS_DROPPED.toLong(),
            "FLORA_FFI_EVENT_TRANSPORT_REQUEST" to FfiAbi.EVENT_TRANSPORT_REQUEST.toLong(),
            "FLORA_FFI_EVENT_FSCP_BOOTSTRAP" to FfiAbi.EVENT_FSCP_BOOTSTRAP.toLong(),
            "FLORA_FFI_EVENT_FSCP_EPOCH" to FfiAbi.EVENT_FSCP_EPOCH.toLong(),
            "FLORA_FFI_EVENT_FSCP_MATERIAL" to FfiAbi.EVENT_FSCP_MATERIAL.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_MATERIAL_STATE" to FfiAbi.EVENT_FSCP_V2_MATERIAL_STATE.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_SESSION" to FfiAbi.EVENT_FSCP_V2_SESSION.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_SENT" to FfiAbi.EVENT_FSCP_V2_SENT.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_RECEIVED" to FfiAbi.EVENT_FSCP_V2_RECEIVED.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_BUNDLES" to FfiAbi.EVENT_FSCP_V2_BUNDLES.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_SAFETY_NUMBER" to FfiAbi.EVENT_FSCP_V2_SAFETY_NUMBER.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_SEND_RETRY" to FfiAbi.EVENT_FSCP_V2_SEND_RETRY.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_DEVICE_APPROVAL" to FfiAbi.EVENT_FSCP_V2_DEVICE_APPROVAL.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_RECEIVED_PREVIEW" to FfiAbi.EVENT_FSCP_V2_RECEIVED_PREVIEW.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_D2D_APPLIED" to FfiAbi.EVENT_FSCP_V2_D2D_APPLIED.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_BOOTSTRAP_OUTCOME" to FfiAbi.EVENT_FSCP_V2_BOOTSTRAP_OUTCOME.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_D2D_TARGET_PREPARED" to FfiAbi.EVENT_FSCP_V2_D2D_TARGET_PREPARED.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_D2D_ENVELOPE_BUILT" to FfiAbi.EVENT_FSCP_V2_D2D_ENVELOPE_BUILT.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_BACKUP_OUTCOME" to FfiAbi.EVENT_FSCP_V2_BACKUP_OUTCOME.toLong(),
            "FLORA_FFI_EVENT_FSCP_V2_DEVICE_PROOF" to FfiAbi.EVENT_FSCP_V2_DEVICE_PROOF.toLong(),
            "FLORA_FFI_EVENT_SESSION_AUTH" to FfiAbi.EVENT_SESSION_AUTH.toLong(),
            "FLORA_FFI_EVENT_API_RESPONSE" to FfiAbi.EVENT_API_RESPONSE.toLong(),
        )
        assertEquals(expected, parseEnum(readHeader(), "flora_ffi_event_kind"))
    }

    @Test
    fun `header command kinds match FfiAbi`() {
        val expected = mapOf(
            "FLORA_FFI_COMMAND_BRIDGE_HANDSHAKE" to FfiAbi.COMMAND_BRIDGE_HANDSHAKE.toLong(),
            "FLORA_FFI_COMMAND_STATE_SNAPSHOT" to FfiAbi.COMMAND_STATE_SNAPSHOT.toLong(),
            "FLORA_FFI_COMMAND_SESSION_SIGN_OUT" to FfiAbi.COMMAND_SESSION_SIGN_OUT.toLong(),
            "FLORA_FFI_COMMAND_BRIDGE_PING" to FfiAbi.COMMAND_BRIDGE_PING.toLong(),
            "FLORA_FFI_COMMAND_FSCP_RESOLVE" to FfiAbi.COMMAND_FSCP_RESOLVE.toLong(),
            "FLORA_FFI_COMMAND_FSCP_SYNC_ON_LOGIN" to FfiAbi.COMMAND_FSCP_SYNC_ON_LOGIN.toLong(),
            "FLORA_FFI_COMMAND_FSCP_CHECK_EPOCH" to FfiAbi.COMMAND_FSCP_CHECK_EPOCH.toLong(),
            "FLORA_FFI_COMMAND_TRANSPORT_RESPONSE" to FfiAbi.COMMAND_TRANSPORT_RESPONSE.toLong(),
            "FLORA_FFI_COMMAND_FSCP_MATERIAL_STATUS" to FfiAbi.COMMAND_FSCP_MATERIAL_STATUS.toLong(),
            "FLORA_FFI_COMMAND_FSCP_CLEAR_MATERIAL" to FfiAbi.COMMAND_FSCP_CLEAR_MATERIAL.toLong(),
            "FLORA_FFI_COMMAND_FSCP_WIPE_MATERIAL" to FfiAbi.COMMAND_FSCP_WIPE_MATERIAL.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_MATERIAL_ENSURE" to FfiAbi.COMMAND_FSCP_V2_MATERIAL_ENSURE.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_ESTABLISH_OUTBOUND" to FfiAbi.COMMAND_FSCP_V2_ESTABLISH_OUTBOUND.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_ESTABLISH_INBOUND" to FfiAbi.COMMAND_FSCP_V2_ESTABLISH_INBOUND.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SEND_DM" to FfiAbi.COMMAND_FSCP_V2_SEND_DM.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM" to FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_DEVICE_BUNDLES" to FfiAbi.COMMAND_FSCP_V2_DEVICE_BUNDLES.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SAFETY_NUMBER" to FfiAbi.COMMAND_FSCP_V2_SAFETY_NUMBER.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SEND_RETRY" to FfiAbi.COMMAND_FSCP_V2_SEND_RETRY.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL" to FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW" to FfiAbi.COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE" to FfiAbi.COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH" to FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_PREPARE_D2D_TARGET" to FfiAbi.COMMAND_FSCP_V2_PREPARE_D2D_TARGET.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SEND_D2D_RECOVERY" to FfiAbi.COMMAND_FSCP_V2_SEND_D2D_RECOVERY.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD" to
                FfiAbi.COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_RESTORE_KEY_BACKUP" to FfiAbi.COMMAND_FSCP_V2_RESTORE_KEY_BACKUP.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE" to
                FfiAbi.COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE.toLong(),
            "FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_PROOF" to FfiAbi.COMMAND_FSCP_V2_SIGN_DEVICE_PROOF.toLong(),
            "FLORA_FFI_COMMAND_SESSION_SIGN_IN" to FfiAbi.COMMAND_SESSION_SIGN_IN.toLong(),
            "FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_PASSWORD" to
                FfiAbi.COMMAND_SESSION_TWO_FACTOR_PASSWORD.toLong(),
            "FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_CODE" to
                FfiAbi.COMMAND_SESSION_TWO_FACTOR_CODE.toLong(),
            "FLORA_FFI_COMMAND_SESSION_REGISTER" to FfiAbi.COMMAND_SESSION_REGISTER.toLong(),
            "FLORA_FFI_COMMAND_SESSION_REGISTER_VERIFY" to
                FfiAbi.COMMAND_SESSION_REGISTER_VERIFY.toLong(),
            "FLORA_FFI_COMMAND_SESSION_REGISTER_CANCEL" to
                FfiAbi.COMMAND_SESSION_REGISTER_CANCEL.toLong(),
            "FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_START" to
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_START.toLong(),
            "FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_VERIFY" to
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_VERIFY.toLong(),
            "FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_COMPLETE" to
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_COMPLETE.toLong(),
            "FLORA_FFI_COMMAND_SESSION_COMPLETE_PROFILE" to
                FfiAbi.COMMAND_SESSION_COMPLETE_PROFILE.toLong(),
            "FLORA_FFI_COMMAND_SESSION_REFRESH" to FfiAbi.COMMAND_SESSION_REFRESH.toLong(),
            "FLORA_FFI_COMMAND_API_REQUEST" to FfiAbi.COMMAND_API_REQUEST.toLong(),
            "FLORA_FFI_COMMAND_API_UPLOAD" to FfiAbi.COMMAND_API_UPLOAD.toLong(),
            "FLORA_FFI_COMMAND_API_DOWNLOAD" to FfiAbi.COMMAND_API_DOWNLOAD.toLong(),
        )
        assertEquals(expected, parseEnum(readHeader(), "flora_ffi_command_kind"))
    }

    @Test
    fun `bridge contract constants match FfiAbi`() {
        val source = readSystemPath("floraBridgeContractsFile")
        assertEquals(
            FfiAbi.BRIDGE_ABI_VERSION.toLong(),
            parseRustU32(source, "BRIDGE_ABI_VERSION"),
        )
        assertEquals(
            FfiAbi.BRIDGE_SCHEMA_VERSION.toLong(),
            parseRustU32(source, "BRIDGE_SCHEMA_VERSION"),
        )
    }

    private fun readHeader(): String = readSystemPath("floraFfiHeaderFile")

    private fun readSystemPath(property: String): String {
        val configured = System.getProperty(property)
            ?: error("$property system property is not set")
        val path = Paths.get(configured)
        check(Files.isRegularFile(path)) { "$property is not a file: $configured" }
        return String(Files.readAllBytes(path), Charsets.UTF_8)
    }

    private fun parseDefines(header: String): Map<String, Long> {
        val pattern = Regex("""^\s*#define\s+(FLORA_FFI_[A-Z0-9_]+)\s+(.+?)\s*$""")
        return header.lines()
            .mapNotNull { line ->
                pattern.find(line)?.let { match ->
                    match.groupValues[1] to evalCExpr(match.groupValues[2])
                }
            }
            .toMap()
    }

    private fun evalCExpr(raw: String): Long {
        val expression = raw.trim().removeSurrounding("(", ")").trim()
        return expression.split("*").fold(1L) { acc, factor ->
            acc * factor.trim().trimEnd('u', 'U', 'l', 'L').toLong()
        }
    }

    private fun parseEnum(header: String, name: String): Map<String, Long> {
        val pattern = Regex("""typedef\s+enum\s+$name\s*\{([^}]*)\}""")
        val body = pattern.find(header)?.groupValues?.get(1)
            ?: error("enum $name not found in header")
        return body.split(",")
            .map { it.substringBefore("//").trim() }
            .filter { it.isNotEmpty() }
            .associate { entry ->
                val match = Regex("""^([A-Z0-9_]+)\s*=\s*(-?\d+)$""").matchEntire(entry)
                    ?: error("unexpected $name entry: $entry")
                match.groupValues[1] to match.groupValues[2].toLong()
            }
    }

    private fun parseRustU32(source: String, name: String): Long {
        val pattern = Regex("""pub\s+const\s+$name\s*:\s*u32\s*=\s*(\d+)\s*;""")
        val match = pattern.find(source) ?: error("pub const $name: u32 not found")
        return match.groupValues[1].toLong()
    }
}
