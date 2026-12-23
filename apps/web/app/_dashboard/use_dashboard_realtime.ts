"use client";

import { type SignalsStreamHandle } from "@flora/client-core/signals";
import {
  sharedPresenceStore,
  startPresenceHeartbeat,
} from "@flora/client-core/presence";
import { useEffect } from "react";
import {
  conversationsCache,
  invalidateNotificationsCache,
} from "@/lib/dashboard_preload";
import { initWebApiClient } from "@/lib/api_client";
import { notifyMessagesUnreadChanged } from "@/lib/messaging_api";
import {
  notifyNotificationsChanged,
  notifyReadChanged,
  notifyTypingChanged,
} from "@/lib/realtime_events";
import { refreshClosedThreadOnMessageSignal } from "@/lib/closed_thread_refresh";
import { ensureFreshAccessToken, getAccessToken } from "@/lib/auth";
import { connectSignalsStreamAuto } from "@/lib/realtime_wasm";
import { resolveRealtimeStreamApiRoot } from "@/lib/realtime_api";

/** Дать Next скомпилировать /api/* до long-lived SSE (иначе abort/Failed to fetch на cold start). */
const SSE_CONNECT_DELAY_MS = 750;

export function useDashboardRealtime(enabled: boolean, viewerUuid?: string | null): void {
  useEffect(() => {
    if (!enabled) return;

    let stream: SignalsStreamHandle | null = null;
    let cancelled = false;
    const heartbeat = startPresenceHeartbeat({
      enabled: () => enabled && !cancelled,
      isVisible: () =>
        typeof document === "undefined" ? true : document.visibilityState === "visible",
    });

    const onVis = () => heartbeat.onVisibilityChange();
    document.addEventListener("visibilitychange", onVis);

    const startTimer = window.setTimeout(() => {
      void (async () => {
        try {
          // The signals stream needs the configured API client; FSCP sodium/KDF init moved to the
          // wasm facade and no longer belongs to this widely mounted hook.
          initWebApiClient();
        } catch {
          return;
        }
        if (cancelled) return;

        stream = connectSignalsStreamAuto(
          {
            enabled: () => enabled && !cancelled,
            streamBaseUrl: resolveRealtimeStreamApiRoot() || undefined,
            // Network blips / Strict Mode abort — reconnect loop; не шумим в overlay.
            onError: () => undefined,
            onConnected: (signal) => {
              sharedPresenceStore.setConnectionId(signal.connectionId);
              void sharedPresenceStore.resyncSnapshots().catch(() => {});
            },
            onPresence: (signal) => {
              sharedPresenceStore.applySnapshot({
                userUuid: signal.userUuid,
                isOnline: signal.isOnline,
                lastSeenAt: signal.lastSeenAt,
              });
            },
            onTyping: (signal) => {
              notifyTypingChanged(signal);
            },
            onRead: (signal) => {
              notifyReadChanged(signal);
            },
            onMessage: (signal) => {
              conversationsCache.invalidate();
              refreshClosedThreadOnMessageSignal(signal, viewerUuid);
              notifyMessagesUnreadChanged({
                conversationUuid: signal.conversationUuid,
                senderUserUuid: signal.senderUserUuid,
                kind: signal.kind,
              });
            },
            onOpen: () => {
              conversationsCache.invalidate();
              notifyMessagesUnreadChanged();
              void sharedPresenceStore.resyncSnapshots().catch(() => {});
            },
            onNotification: (signal) => {
              invalidateNotificationsCache();
              notifyNotificationsChanged({
                notificationUuid: signal.notificationUuid,
                type: signal.type,
                category: signal.category,
              });
            },
            onNotificationRemoved: (signal) => {
              invalidateNotificationsCache();
              notifyNotificationsChanged({
                notificationUuid: signal.notificationUuid,
              });
            },
          },
          {
            // Shell owns the credential: the wasm core is token-free and reads the header value
            // before every attempt (P3-1b-2; the TS `authFetch` did this internally).
            getAuthorization: async () => {
              await ensureFreshAccessToken();
              const token = getAccessToken();
              return token ? `Bearer ${token}` : null;
            },
          },
        );
      })();
    }, SSE_CONNECT_DELAY_MS);

    return () => {
      cancelled = true;
      window.clearTimeout(startTimer);
      document.removeEventListener("visibilitychange", onVis);
      heartbeat.stop();
      sharedPresenceStore.setConnectionId(null);
      stream?.close();
    };
  }, [enabled, viewerUuid]);
}
