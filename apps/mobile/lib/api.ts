import { configureApiClient, primeApiBaseUrl } from "@flora/client-core/api";
import { floraClientIdentity } from "./client_version_header";
import { createPollingSignalsProvider } from "@flora/client-core/signals";
import { configureTelemetry, getTelemetry } from "@flora/client-core/telemetry";
import Constants from "expo-constants";
import { buildMobileDeviceProofHeader } from "./fscp/v2_device_proof";
import { router } from "expo-router";
import { mobileSessionStore, resolveApiBaseUrl } from "./session";
import {
  handleSessionUnauthorized,
  useSessionStore,
} from "@/stores/session_store";

/** Повторный вызов безопасен (HMR сбрасывает _config в client-core, но не этот модуль). */
export function initFloraClient(): void {
  const apiBaseUrl = resolveApiBaseUrl();
  primeApiBaseUrl(apiBaseUrl);
  configureApiClient({
    apiBaseUrl,
    session: mobileSessionStore,
    retrySafeRefreshBackend: true,
    // Expo inlines EXPO_OS at bundle time; the helper stays free of RN imports
    // and Node-testable. Do not cast `process.env`: the Babel define plugin only
    // replaces the plain member expression.
    clientIdentity: floraClientIdentity(
      process.env.EXPO_OS,
      Constants.expoConfig?.version,
    ),
    onUnauthorized: () => {
      handleSessionUnauthorized();
      router.replace("/(auth)/login");
    },
    onUpgradeRequired: () => {
      router.replace("/upgrade-required");
    },
    onPascalFallback: (key) => {
      getTelemetry().capture({ type: "pascal_case_fallback", key });
      if (__DEV__) console.warn("[pascal-fallback]", key);
    },
    deviceProofHeader: buildMobileDeviceProofHeader,
  });
}

// До первого render/effect: avatarImageUrl/postImageUrl и прочие apiUrl() не падают.
initFloraClient();

export const signalsProvider = createPollingSignalsProvider({
  enabled: () => useSessionStore.getState().isAuthenticated,
});

export { configureTelemetry, getTelemetry };
