//
//  FloraSecurePushBridge.h — C ABI of the fscp-mobile-ffi preview surface.
//
//  Mirrors `products/fscp/crates/fscp_mobile_ffi/src/lib.rs`; the static library is vendored as
//  `FSCPMobileFFI.xcframework`. Both entry points write a NUL-terminated UTF-8 value into a
//  caller-owned buffer and never allocate across the FFI boundary. The private key and the
//  preview wire stay in native code and are never logged.
//
#ifndef FLORA_SECURE_PUSH_BRIDGE_H
#define FLORA_SECURE_PUSH_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Status codes returned by both entry points.
enum {
  FSCP_PREVIEW_OK = 0,
  FSCP_PREVIEW_INVALID_ARGUMENT = -1,
  FSCP_PREVIEW_OPEN_FAILED = -2,
  FSCP_PREVIEW_OUTPUT_TOO_SMALL = -3,
};

/// Generates an installation preview keypair as JSON:
/// {"previewKeyId","publicKeyBase64Url","privateKeyBase64Url"}.
///
/// `output` must reference a writable buffer of `output_len` bytes.
int32_t fscp_mobile_generate_preview_keypair(char *output, size_t output_len);

/// Opens a `fscpnp1:` notification preview wire into a plaintext UTF-8 buffer.
///
/// All string arguments must be NUL-terminated; `output` must reference a writable buffer of
/// `output_len` bytes.
int32_t fscp_mobile_open_notification_preview(
    const char *wire,
    const char *recipient_user_uuid,
    const char *installation_uuid,
    const char *preview_key_id,
    const char *private_key_base64_url,
    char *output,
    size_t output_len);

#ifdef __cplusplus
}
#endif

#endif /* FLORA_SECURE_PUSH_BRIDGE_H */
