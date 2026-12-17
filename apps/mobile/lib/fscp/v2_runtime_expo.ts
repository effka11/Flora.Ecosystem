/**
 * Expo binding of the process-wide FCS-2 host runtime.
 *
 * This is the only place the runtime meets the native bridge and the app version: the handshake
 * announces the installed build, and the host is composed over the correlated v2 commands of the
 * singleton bridge. Pure consumers and node tests stay on `v2_runtime.ts`.
 */

import {
  createFscpV2Commands,
  createFscpV2Host,
  floraClientFfi,
  isFloraClientFfiAvailable,
} from "flora-client-ffi";
import { getFloraSocialAppVersion } from "@/lib/app_links";
import { installV2FfiTransport } from "@/lib/fscp/v2_ffi_transport";
import { createV2Runtime } from "@/lib/fscp/v2_runtime";

// The bootstrap command reaches the core over `transport.request`, so the host handler must be
// installed before the first host is created.
installV2FfiTransport();

export const floraV2Runtime = createV2Runtime({
  isAvailable: isFloraClientFfiAvailable,
  handshake: () => {
    floraClientFfi.handshake(getFloraSocialAppVersion());
  },
  createHost: () => createFscpV2Host(createFscpV2Commands(floraClientFfi)),
});
