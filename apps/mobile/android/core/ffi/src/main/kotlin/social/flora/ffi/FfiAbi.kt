package social.flora.ffi

/**
 * Mirror of the `flora-client-ffi` C ABI (`products/flora_client/crates/flora_client_ffi/include/
 * flora_client_ffi.h`) and the published bridge contract (`flora_client_bridge_contracts`).
 *
 * [FfiAbiParityTest] fails when any value drifts from the C header or the Rust constants;
 * `documents/security/ffi_abi.md` is the canonical prose.
 */
object FfiAbi {
    // Header defines.
    const val FFI_ABI_VERSION = 1
    const val ENVELOPE_VERSION = 1
    const val ENVELOPE_SIZE = 24
    const val MAX_PAYLOAD = 256 * 1024
    const val MAX_SUBSCRIPTIONS = 8
    const val CRITICAL_QUEUE_LIMIT = 64
    const val ASYNC_INFLIGHT_LIMIT = 8
    const val TRANSPORT_TIMEOUT_MS = 30000

    // Status codes (`flora_ffi_status`).
    const val OK = 0
    const val INVALID_ARGUMENT = -1
    const val BUFFER_TOO_SMALL = -2
    const val UNSUPPORTED_KIND = -3
    const val NOT_HANDSHAKED = -4
    const val UNKNOWN_REQUEST = -5
    const val PAYLOAD_TOO_LARGE = -6
    const val PANIC = -7
    const val SUBSCRIPTION_LIMIT = -8
    const val BACKPRESSURE = -9
    const val UNSUPPORTED_ABI_VERSION = -10
    const val FSCP_ERROR = -11
    const val FSCP_IDENTITY_REBIND = -12
    const val HOST_ERROR = -13

    // Event kinds (`flora_ffi_event_kind`).
    const val EVENT_BRIDGE_READY = 1
    const val EVENT_SESSION_STATE = 2
    const val EVENT_STATE_SNAPSHOT = 3
    const val EVENT_COMMAND_COMPLETED = 4
    const val EVENT_METRICS_DROPPED = 5
    const val EVENT_TRANSPORT_REQUEST = 6
    const val EVENT_FSCP_BOOTSTRAP = 7
    const val EVENT_FSCP_EPOCH = 8
    const val EVENT_FSCP_MATERIAL = 9
    const val EVENT_FSCP_V2_MATERIAL_STATE = 10
    const val EVENT_FSCP_V2_SESSION = 11
    const val EVENT_FSCP_V2_SENT = 12
    const val EVENT_FSCP_V2_RECEIVED = 13
    const val EVENT_FSCP_V2_BUNDLES = 14
    const val EVENT_FSCP_V2_SAFETY_NUMBER = 15
    const val EVENT_FSCP_V2_SEND_RETRY = 16
    const val EVENT_FSCP_V2_DEVICE_APPROVAL = 17
    const val EVENT_FSCP_V2_RECEIVED_PREVIEW = 18
    const val EVENT_FSCP_V2_D2D_APPLIED = 19
    const val EVENT_FSCP_V2_BOOTSTRAP_OUTCOME = 20
    const val EVENT_FSCP_V2_D2D_TARGET_PREPARED = 21
    const val EVENT_FSCP_V2_D2D_ENVELOPE_BUILT = 22
    const val EVENT_FSCP_V2_BACKUP_OUTCOME = 23
    const val EVENT_FSCP_V2_DEVICE_PROOF = 24
    const val EVENT_SESSION_AUTH = 25
    const val EVENT_API_RESPONSE = 26

    // Command kinds (`flora_ffi_command_kind`).
    const val COMMAND_BRIDGE_HANDSHAKE = 1
    const val COMMAND_STATE_SNAPSHOT = 2
    const val COMMAND_SESSION_SIGN_OUT = 3
    const val COMMAND_BRIDGE_PING = 4
    const val COMMAND_FSCP_RESOLVE = 5
    const val COMMAND_FSCP_SYNC_ON_LOGIN = 6
    const val COMMAND_FSCP_CHECK_EPOCH = 7
    const val COMMAND_TRANSPORT_RESPONSE = 8
    const val COMMAND_FSCP_MATERIAL_STATUS = 9
    const val COMMAND_FSCP_CLEAR_MATERIAL = 10
    const val COMMAND_FSCP_WIPE_MATERIAL = 11
    const val COMMAND_FSCP_V2_MATERIAL_ENSURE = 12
    const val COMMAND_FSCP_V2_ESTABLISH_OUTBOUND = 13
    const val COMMAND_FSCP_V2_ESTABLISH_INBOUND = 14
    const val COMMAND_FSCP_V2_SEND_DM = 15
    const val COMMAND_FSCP_V2_RECEIVE_DM = 16
    const val COMMAND_FSCP_V2_DEVICE_BUNDLES = 17
    const val COMMAND_FSCP_V2_SAFETY_NUMBER = 18
    const val COMMAND_FSCP_V2_SEND_RETRY = 19
    const val COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL = 20
    const val COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW = 21
    const val COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE = 22
    const val COMMAND_FSCP_V2_BOOTSTRAP_EPOCH = 23
    const val COMMAND_FSCP_V2_PREPARE_D2D_TARGET = 24
    const val COMMAND_FSCP_V2_SEND_D2D_RECOVERY = 25
    const val COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD = 26
    const val COMMAND_FSCP_V2_RESTORE_KEY_BACKUP = 27
    const val COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE = 28
    const val COMMAND_FSCP_V2_SIGN_DEVICE_PROOF = 29
    const val COMMAND_SESSION_SIGN_IN = 30
    const val COMMAND_SESSION_TWO_FACTOR_PASSWORD = 31
    const val COMMAND_SESSION_TWO_FACTOR_CODE = 32
    const val COMMAND_SESSION_REGISTER = 33
    const val COMMAND_SESSION_REGISTER_VERIFY = 34
    const val COMMAND_SESSION_REGISTER_CANCEL = 35
    const val COMMAND_SESSION_PASSWORD_RESET_START = 36
    const val COMMAND_SESSION_PASSWORD_RESET_VERIFY = 37
    const val COMMAND_SESSION_PASSWORD_RESET_COMPLETE = 38
    const val COMMAND_SESSION_COMPLETE_PROFILE = 39
    const val COMMAND_SESSION_REFRESH = 40
    const val COMMAND_API_REQUEST = 41
    const val COMMAND_API_UPLOAD = 42
    const val COMMAND_API_DOWNLOAD = 43

    /** Subscription bit for every event kind: `kind - 1` across the 26 published kinds. */
    const val ALL_EVENTS_MASK = 0x3FFFFFF

    // Bridge contract versions (`flora_client_bridge_contracts`).
    const val BRIDGE_ABI_VERSION = 2
    const val BRIDGE_SCHEMA_VERSION = 15
}
