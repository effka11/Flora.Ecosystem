import { requireOptionalNativeModule } from "expo-modules-core";

import {
  createFloraClientFfiBridge,
  createUnavailableFloraClientFfiBridge,
  type FloraClientFfiBridge,
  type FloraClientFfiNativeModule,
} from "./bridge";

export * from "./bridge";
export * from "./v2";
export * from "./v2_activation";
export * from "./v2_approve";
export * from "./v2_enrollment";
export * from "./v2_host";
export * from "./v2_send_recipients";

const NATIVE_MODULE_NAME = "FloraClientFfi";
const MISSING_MODULE_REASON =
  "this build has no FloraClientFfi native module (run `npx expo run:android` / `expo run:ios` with the module linked)";

const native = requireOptionalNativeModule<FloraClientFfiNativeModule>(NATIVE_MODULE_NAME);

/**
 * True when the Expo module is present and the C library behind it loaded. False on web, in a
 * dev build built before the module was linked, or when `libflora_client_ffi` is missing from the
 * APK/framework — the caller can then fall back instead of crashing.
 */
export function isFloraClientFfiAvailable(): boolean {
  try {
    return native?.isAvailable() === true;
  } catch {
    return false;
  }
}

/**
 * The bridge bound to this build.
 *
 * The ABI never delivers tokens, keys or raw state to JS; every payload is a token-free bridge
 * DTO. Use `setTransportHandler` to serve `transport.request` from the host (the seam owns the
 * origin, the HTTP timeout and authorization — the core names only an operation).
 */
export const floraClientFfi: FloraClientFfiBridge =
  native === null
    ? createUnavailableFloraClientFfiBridge(MISSING_MODULE_REASON)
    : createFloraClientFfiBridge(native);
