/*
 * flora_client_ffi.h — C ABI of the Flora.Client native core (flora-client-ffi, W9a).
 *
 * Canonical prose: documents/security/ffi_abi.md. This header mirrors src/abi.rs; a Rust test
 * fails when the two drift. Frames are a fixed header followed by UTF-8 JSON:
 *
 *   [ flora_ffi_envelope (24 bytes) ][ payload_len bytes of JSON ]
 *
 * Events are drained only by flora_ffi_poll_events; the subscription callback is wake-only and
 * carries no payload. Every function is safe to call from any thread; the implementation never
 * unwinds across the boundary and reports FFI_PANIC instead.
 */
#ifndef FLORA_CLIENT_FFI_H
#define FLORA_CLIENT_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define FLORA_FFI_ABI_VERSION 1u
#define FLORA_FFI_ENVELOPE_VERSION 1u
#define FLORA_FFI_ENVELOPE_SIZE 24
#define FLORA_FFI_MAX_PAYLOAD (256u * 1024u)
#define FLORA_FFI_MAX_SUBSCRIPTIONS 8
#define FLORA_FFI_CRITICAL_QUEUE_LIMIT 64
#define FLORA_FFI_ASYNC_INFLIGHT_LIMIT 8
#define FLORA_FFI_TRANSPORT_TIMEOUT_MS 30000

typedef enum flora_ffi_status {
    FLORA_FFI_OK = 0,
    FLORA_FFI_INVALID_ARGUMENT = -1,
    FLORA_FFI_BUFFER_TOO_SMALL = -2,
    FLORA_FFI_UNSUPPORTED_KIND = -3,
    FLORA_FFI_NOT_HANDSHAKED = -4,
    FLORA_FFI_UNKNOWN_REQUEST = -5,
    FLORA_FFI_PAYLOAD_TOO_LARGE = -6,
    FLORA_FFI_PANIC = -7,
    FLORA_FFI_SUBSCRIPTION_LIMIT = -8,
    FLORA_FFI_BACKPRESSURE = -9,
    FLORA_FFI_UNSUPPORTED_ABI_VERSION = -10,
    FLORA_FFI_FSCP_ERROR = -11,
    FLORA_FFI_FSCP_IDENTITY_REBIND = -12,
    FLORA_FFI_HOST_ERROR = -13
} flora_ffi_status;

typedef enum flora_ffi_event_kind {
    FLORA_FFI_EVENT_BRIDGE_READY = 1,
    FLORA_FFI_EVENT_SESSION_STATE = 2,
    FLORA_FFI_EVENT_STATE_SNAPSHOT = 3,
    FLORA_FFI_EVENT_COMMAND_COMPLETED = 4,
    FLORA_FFI_EVENT_METRICS_DROPPED = 5,
    FLORA_FFI_EVENT_TRANSPORT_REQUEST = 6,
    FLORA_FFI_EVENT_FSCP_BOOTSTRAP = 7,
    FLORA_FFI_EVENT_FSCP_EPOCH = 8,
    FLORA_FFI_EVENT_FSCP_MATERIAL = 9,
    FLORA_FFI_EVENT_FSCP_V2_MATERIAL_STATE = 10,
    FLORA_FFI_EVENT_FSCP_V2_SESSION = 11,
    FLORA_FFI_EVENT_FSCP_V2_SENT = 12,
    FLORA_FFI_EVENT_FSCP_V2_RECEIVED = 13,
    FLORA_FFI_EVENT_FSCP_V2_BUNDLES = 14,
    FLORA_FFI_EVENT_FSCP_V2_SAFETY_NUMBER = 15,
    FLORA_FFI_EVENT_FSCP_V2_SEND_RETRY = 16,
    FLORA_FFI_EVENT_FSCP_V2_DEVICE_APPROVAL = 17,
    FLORA_FFI_EVENT_FSCP_V2_RECEIVED_PREVIEW = 18,
    FLORA_FFI_EVENT_FSCP_V2_D2D_APPLIED = 19,
    FLORA_FFI_EVENT_FSCP_V2_BOOTSTRAP_OUTCOME = 20,
    FLORA_FFI_EVENT_FSCP_V2_D2D_TARGET_PREPARED = 21,
    FLORA_FFI_EVENT_FSCP_V2_D2D_ENVELOPE_BUILT = 22,
    FLORA_FFI_EVENT_FSCP_V2_BACKUP_OUTCOME = 23,
    FLORA_FFI_EVENT_FSCP_V2_DEVICE_PROOF = 24,
    FLORA_FFI_EVENT_SESSION_AUTH = 25,
    FLORA_FFI_EVENT_API_RESPONSE = 26
} flora_ffi_event_kind;

typedef enum flora_ffi_command_kind {
    FLORA_FFI_COMMAND_BRIDGE_HANDSHAKE = 1,
    FLORA_FFI_COMMAND_STATE_SNAPSHOT = 2,
    FLORA_FFI_COMMAND_SESSION_SIGN_OUT = 3,
    FLORA_FFI_COMMAND_BRIDGE_PING = 4,
    FLORA_FFI_COMMAND_FSCP_RESOLVE = 5,
    FLORA_FFI_COMMAND_FSCP_SYNC_ON_LOGIN = 6,
    FLORA_FFI_COMMAND_FSCP_CHECK_EPOCH = 7,
    FLORA_FFI_COMMAND_TRANSPORT_RESPONSE = 8,
    FLORA_FFI_COMMAND_FSCP_MATERIAL_STATUS = 9,
    FLORA_FFI_COMMAND_FSCP_CLEAR_MATERIAL = 10,
    FLORA_FFI_COMMAND_FSCP_WIPE_MATERIAL = 11,
    FLORA_FFI_COMMAND_FSCP_V2_MATERIAL_ENSURE = 12,
    FLORA_FFI_COMMAND_FSCP_V2_ESTABLISH_OUTBOUND = 13,
    FLORA_FFI_COMMAND_FSCP_V2_ESTABLISH_INBOUND = 14,
    FLORA_FFI_COMMAND_FSCP_V2_SEND_DM = 15,
    FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM = 16,
    FLORA_FFI_COMMAND_FSCP_V2_DEVICE_BUNDLES = 17,
    FLORA_FFI_COMMAND_FSCP_V2_SAFETY_NUMBER = 18,
    FLORA_FFI_COMMAND_FSCP_V2_SEND_RETRY = 19,
    FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_APPROVAL = 20,
    FLORA_FFI_COMMAND_FSCP_V2_RECEIVE_DM_PREVIEW = 21,
    FLORA_FFI_COMMAND_FSCP_V2_APPLY_D2D_ENVELOPE = 22,
    FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH = 23,
    FLORA_FFI_COMMAND_FSCP_V2_PREPARE_D2D_TARGET = 24,
    FLORA_FFI_COMMAND_FSCP_V2_SEND_D2D_RECOVERY = 25,
    FLORA_FFI_COMMAND_FSCP_V2_BOOTSTRAP_EPOCH_WITH_PASSWORD = 26,
    FLORA_FFI_COMMAND_FSCP_V2_RESTORE_KEY_BACKUP = 27,
    FLORA_FFI_COMMAND_FSCP_V2_ROTATE_KEY_BACKUP_PASSPHRASE = 28,
    FLORA_FFI_COMMAND_FSCP_V2_SIGN_DEVICE_PROOF = 29,
    FLORA_FFI_COMMAND_SESSION_SIGN_IN = 30,
    FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_PASSWORD = 31,
    FLORA_FFI_COMMAND_SESSION_TWO_FACTOR_CODE = 32,
    FLORA_FFI_COMMAND_SESSION_REGISTER = 33,
    FLORA_FFI_COMMAND_SESSION_REGISTER_VERIFY = 34,
    FLORA_FFI_COMMAND_SESSION_REGISTER_CANCEL = 35,
    FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_START = 36,
    FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_VERIFY = 37,
    FLORA_FFI_COMMAND_SESSION_PASSWORD_RESET_COMPLETE = 38,
    FLORA_FFI_COMMAND_SESSION_COMPLETE_PROFILE = 39,
    FLORA_FFI_COMMAND_SESSION_REFRESH = 40,
    FLORA_FFI_COMMAND_API_REQUEST = 41,
    FLORA_FFI_COMMAND_API_UPLOAD = 42,
    FLORA_FFI_COMMAND_API_DOWNLOAD = 43
} flora_ffi_command_kind;

/* Fixed prefix of every event frame; payload follows at offset 24. */
typedef struct flora_ffi_envelope {
    uint32_t version;
    uint32_t kind;
    uint64_t generation;
    uint32_t payload_version;
    uint32_t payload_len;
} flora_ffi_envelope;

typedef uint64_t flora_ffi_subscription_id;

/* Wake-only notification: drain with flora_ffi_poll_events, never from here. */
typedef void (*flora_ffi_callback)(void *user_data);

uint32_t flora_ffi_abi_version(void);

flora_ffi_subscription_id flora_ffi_subscribe(uint32_t kind_mask,
                                                flora_ffi_callback callback,
                                                void *user_data);

int32_t flora_ffi_unsubscribe(flora_ffi_subscription_id id);

int32_t flora_ffi_poll_events(uint8_t *buffer, size_t capacity, size_t *out_written);

int32_t flora_ffi_command(uint32_t kind, uint64_t request_id, const uint8_t *payload, size_t len);

int32_t flora_ffi_cancel(uint64_t request_id);

/* Host-sealed durable FCS-2 state. The host supplies seal/unseal callbacks backed by its
 * platform keystore (AndroidKeyStore AES-256-GCM) and a private directory. `seal`/`unseal`
 * return status 0 with a malloc'd buffer in `*out`/`*out_len`, status 1 when unseal refuses the
 * blob (tampered, foreign owner or wrong key) and any other status on an internal failure; the
 * caller releases every returned buffer with `free_bytes`. */
typedef int32_t (*flora_ffi_seal_callback)(const uint8_t *owner, size_t owner_len,
                                           const uint8_t *plain, size_t plain_len,
                                           uint8_t **out, size_t *out_len);

typedef int32_t (*flora_ffi_unseal_callback)(const uint8_t *owner, size_t owner_len,
                                             const uint8_t *sealed, size_t sealed_len,
                                             uint8_t **out, size_t *out_len);

typedef void (*flora_ffi_free_bytes_callback)(uint8_t *bytes, size_t len);

typedef struct flora_ffi_state_host {
    flora_ffi_seal_callback seal;
    flora_ffi_unseal_callback unseal;
    flora_ffi_free_bytes_callback free_bytes;
} flora_ffi_state_host;

int32_t flora_ffi_set_state_host(const flora_ffi_state_host *host);

int32_t flora_ffi_set_state_dir(const uint8_t *path, size_t len);

/* Host-call boundary (ffi_abi.md 2.5): HTTP executor, streaming transfer, DPoP signer and the
 * OS TokenStore. Requests/responses are UTF-8 JSON with camelCase fields; the callbacks are
 * the trusted core<->host seam, never a bridge event. Output buffers are host-allocated and
 * released with free_bytes. A missing callback fails closed at the point of use. */
typedef int32_t (*flora_ffi_http_execute_callback)(const uint8_t *request_json,
                                                   size_t request_len,
                                                   uint8_t **response_json,
                                                   size_t *response_len);

typedef int32_t (*flora_ffi_http_transfer_callback)(const uint8_t *request_json,
                                                    size_t request_len,
                                                    uint8_t **response_json,
                                                    size_t *response_len);

typedef int32_t (*flora_ffi_dpop_sign_callback)(const uint8_t *request_json,
                                                size_t request_len,
                                                uint8_t **proof,
                                                size_t *proof_len);

typedef int32_t (*flora_ffi_token_load_callback)(uint8_t **bytes, size_t *len);

typedef int32_t (*flora_ffi_token_store_callback)(const uint8_t *bytes, size_t len);

typedef int32_t (*flora_ffi_token_clear_callback)(void);

typedef struct flora_ffi_host_services {
    flora_ffi_http_execute_callback http_execute;
    flora_ffi_http_transfer_callback http_transfer;
    flora_ffi_dpop_sign_callback dpop_sign;
    flora_ffi_token_load_callback token_load;
    flora_ffi_token_store_callback token_store;
    flora_ffi_token_clear_callback token_clear;
    flora_ffi_free_bytes_callback free_bytes;
} flora_ffi_host_services;

int32_t flora_ffi_set_host_services(const flora_ffi_host_services *services);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* FLORA_CLIENT_FFI_H */
