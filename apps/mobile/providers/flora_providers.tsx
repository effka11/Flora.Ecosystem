import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import NetInfo from "@react-native-community/netinfo";
import * as SplashScreen from "expo-splash-screen";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { AppState, type AppStateStatus } from "react-native";
import { SafeAreaProvider } from "react-native-safe-area-context";
import { KeyboardProvider } from "react-native-keyboard-controller";
import { OfflineBanner } from "@/components/offline_banner";
import { InstallPermissionHost } from "@/components/apk_update/install_permission_host";
import { initFloraClient } from "@/lib/api";
import {
  handleColdStartPushNavigation,
  installPushNotificationListeners,
  registerPushTokenWithServer,
  unregisterPushTokenFromServer,
} from "@/lib/push_notifications";
import { isNativePushEnabled } from "@/lib/push_capabilities";
import { setSecurePushAppForeground } from "flora-secure-push";
import { canRequestPackageInstalls } from "flora-apk-updater";
import { FloraAppServices, QueryClientRefBridge } from "@/providers/flora_app_services";
import { FloraGridProvider } from "@/lib/flora_grid_provider";
import { runAppUpdateCatchUp } from "@/lib/apk_update/auto_update";
import {
  isAutoUpdateEnabled,
  isInAppUpdatesEnabled,
  reconcileInstallPermissionWithOs,
} from "@/lib/apk_update/auto_update_preference";
import { isSideloadUpdatesEnabled } from "@/lib/apk_update/capabilities";
import { startChatCachePersist } from "@/lib/chat_cache_persist";
import { startDecryptWarmPersist } from "@/lib/decrypt_warm_persist";
import { initMobileSodium } from "@/lib/fscp/sodium";
import { provisionV2DeviceForOwner } from "@/lib/fscp/v2_device_provisioning";
import { startMessageTextMeasurePersist } from "@/lib/message_text_measure_persist";
import { initStorageMigrations } from "@/lib/mmkv";
import { hydrateChatDiskCache } from "@/stores/chat_disk_cache";
import { hydrateDecryptWarmDisk } from "@/stores/decrypt_warm_disk_cache";
import { initSentry, initTelemetry } from "@/lib/sentry";
import { useSessionStore } from "@/stores/session_store";
import { useFscpStore } from "@/stores/fscp_store";

void SplashScreen.preventAutoHideAsync().catch(() => undefined);

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 1,
      staleTime: 15_000,
    },
  },
});

export function FloraProviders({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const bootstrapSession = useSessionStore((s) => s.bootstrap);
  const reconcileSession = useSessionStore((s) => s.reconcileSession);
  const isAuthenticated = useSessionStore((s) => s.isAuthenticated);
  const accountBlocked = useSessionStore((s) => s.me?.accountBlocked === true);
  const userUuid = useSessionStore((s) => s.me?.userUuid ?? null);
  const prevUserUuidRef = useRef<string | null>(null);
  const coldStartPushHandledRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      const started = Date.now();
      initSentry();
      initTelemetry();
      initFloraClient();
      await initStorageMigrations();
      // Write-through auto-update preference (default OFF) + OS revoke sync before FCM.
      void isAutoUpdateEnabled();
      if (isSideloadUpdatesEnabled()) {
        reconcileInstallPermissionWithOs();
      }
      await initMobileSodium();
      await bootstrapSession();
      const session = useSessionStore.getState();
      if (session.isAuthenticated && session.me?.userUuid) {
        // Синхронная гидрация чатов с диска до первого кадра: список и топ-треды
        // рендерятся мгновенно, сеть обновит их тихо (Telegram-style cold start).
        try {
          hydrateChatDiskCache(queryClient, session.me.userUuid);
          hydrateDecryptWarmDisk(session.me.userUuid);
        } catch {
          // Повреждённый снапшот не должен ломать старт — просто идём по сети.
        }
        const fscp = useFscpStore.getState();
        const norm = session.me.userUuid.trim().toLowerCase();
        const alreadyReady =
          fscp.passwordSyncedForOwner === norm ||
          (fscp.ownerUserUuid === norm && fscp.status === "ready");
        if (!alreadyReady) {
          await useFscpStore.getState().bootstrap(session.me.userUuid);
        }
      }
      if (!cancelled) {
        setReady(true);
        if (__DEV__) console.debug("[bootstrap]", Date.now() - started, "ms");
        void SplashScreen.hideAsync().catch(() => undefined);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [bootstrapSession]);

  useEffect(() => {
    if (!ready || !isAuthenticated || !userUuid) return;

    const norm = userUuid.trim().toLowerCase();
    if (prevUserUuidRef.current !== null && prevUserUuidRef.current !== norm) {
      useFscpStore.getState().clearRuntimeState();
    }
    const fscp = useFscpStore.getState();
    const alreadyReady =
      fscp.passwordSyncedForOwner === norm ||
      (fscp.ownerUserUuid === norm && fscp.status === "ready");
    if (!alreadyReady) void fscp.bootstrap(userUuid);
    // Cold start and account switch: refresh the FCS-2 device verdict so the Messages UI
    // knows whether the legacy v1 banner applies. The runner dedupes an in-flight login attempt.
    void provisionV2DeviceForOwner(userUuid);
    prevUserUuidRef.current = norm;
  }, [ready, isAuthenticated, userUuid]);

  // Write-through персист messaging-кэшей на диск (см. lib/chatCachePersist).
  useEffect(() => {
    if (!ready || !isAuthenticated || !userUuid) return;
    return startChatCachePersist(queryClient, userUuid);
  }, [ready, isAuthenticated, userUuid]);

  // Раскладка текста пузырей — с диска (шифрованный снимок, см. модуль):
  // первый чат после перезапуска открывается с готовыми замерами.
  useEffect(() => {
    if (!ready || !isAuthenticated || !userUuid) return;
    return startMessageTextMeasurePersist(userUuid);
  }, [ready, isAuthenticated, userUuid]);

  // Расшифрованный хвост — тот же момент входа. Контейнер уже открыт в
  // bootstrap; здесь только дописываем новые хвосты, пока сессия жива.
  useEffect(() => {
    if (!ready || !isAuthenticated || !userUuid) return;
    return startDecryptWarmPersist(userUuid);
  }, [ready, isAuthenticated, userUuid]);

  useEffect(() => {
    if (!ready) return;
    setSecurePushAppForeground(AppState.currentState === "active");

    const syncSession = () => {
      void reconcileSession().catch(() => undefined);
    };

    syncSession();

    const appSub = AppState.addEventListener("change", (state: AppStateStatus) => {
      if (state === "active") {
        syncSession();
        void queryClient.invalidateQueries({ queryKey: ["conversations"] });
      }
    });

    const netSub = NetInfo.addEventListener((state) => {
      if (state.isConnected && state.isInternetReachable !== false) {
        syncSession();
      }
    });

    return () => {
      appSub.remove();
      netSub();
    };
  }, [ready, reconcileSession]);

  useEffect(() => {
    if (!ready) return;

    const retryIfPending = () => {
      const fscp = useFscpStore.getState();
      if (fscp.status === "registration_pending") {
        void fscp.retryPendingOperation();
      }
    };

    const appSub = AppState.addEventListener("change", (state: AppStateStatus) => {
      if (state === "active") retryIfPending();
    });

    const netSub = NetInfo.addEventListener((state) => {
      if (state.isConnected) retryIfPending();
    });

    return () => {
      appSub.remove();
      netSub();
    };
  }, [ready]);

  // Sideload: reconcile OS install permission on every foreground (even logged out).
  useEffect(() => {
    if (!ready || !isSideloadUpdatesEnabled()) return;

    reconcileInstallPermissionWithOs();

    const appSub = AppState.addEventListener("change", (state: AppStateStatus) => {
      if (state === "active") {
        reconcileInstallPermissionWithOs();
      }
    });
    return () => appSub.remove();
  }, [ready]);

  useEffect(() => {
    if (!ready || !isAuthenticated) return;

    if (!coldStartPushHandledRef.current) {
      coldStartPushHandledRef.current = true;
      void handleColdStartPushNavigation().catch(() => undefined);
    }

    const removePushListeners = isNativePushEnabled()
      ? installPushNotificationListeners()
      : () => undefined;

    if (isNativePushEnabled()) {
      void registerPushTokenWithServer(userUuid).catch(() => undefined);
    }

    const maybeCatchUp = () => {
      if (isSideloadUpdatesEnabled()) {
        reconcileInstallPermissionWithOs();
      }
      if (
        isSideloadUpdatesEnabled() &&
        isInAppUpdatesEnabled() &&
        isAutoUpdateEnabled() &&
        canRequestPackageInstalls()
      ) {
        void runAppUpdateCatchUp().catch(() => undefined);
      }
    };
    maybeCatchUp();

    const appSub = AppState.addEventListener("change", (state: AppStateStatus) => {
      setSecurePushAppForeground(state === "active");
      if (state !== "active") return;
      if (isNativePushEnabled()) {
        void registerPushTokenWithServer(userUuid).catch(() => undefined);
      }
      maybeCatchUp();
    });

    return () => {
      setSecurePushAppForeground(false);
      removePushListeners();
      appSub.remove();
    };
  }, [ready, isAuthenticated, userUuid]);

  useEffect(() => {
    if (ready && !isAuthenticated) {
      void unregisterPushTokenFromServer().catch(() => undefined);
    }
  }, [ready, isAuthenticated]);

  if (!ready) return null;

  return (
    <SafeAreaProvider>
      <FloraGridProvider>
        <KeyboardProvider
          statusBarTranslucent
          navigationBarTranslucent
          preserveEdgeToEdge
        >
          <QueryClientProvider client={queryClient}>
            <QueryClientRefBridge client={queryClient} />
            <FloraAppServices enabled={isAuthenticated && !accountBlocked} />
            <OfflineBanner />
            {isSideloadUpdatesEnabled() ? <InstallPermissionHost /> : null}
            {children}
          </QueryClientProvider>
        </KeyboardProvider>
      </FloraGridProvider>
    </SafeAreaProvider>
  );
}
