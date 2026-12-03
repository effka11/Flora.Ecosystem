"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { takeProvenAccountPassword } from "@flora/client-core/fscp";
import type { FscpBootstrapStatusName } from "@flora/client-core/fscp/wasm";
import { govFscpResolve, govFscpSyncOnLogin } from "@/lib/fscp/wasm_facade";
import { readUserUuidFromAccessToken } from "@/lib/gov_access_token";
import { govSessionStore } from "@/lib/gov_session_store";

type GovFscpValue = {
  fscpReady: boolean;
  fscpDeviceKeyId: string | null;
  fscpBootstrapLoading: boolean;
  fscpStatus: FscpBootstrapStatusName | null;
  restoreFscpWithPassword: (password: string) => Promise<FscpBootstrapStatusName>;
  fscpUnlockOpen: boolean;
  openFscpUnlock: () => void;
  closeFscpUnlock: () => void;
};

const GovFscpContext = createContext<GovFscpValue | null>(null);

/** The public projection both facade calls return; key material never enters React state. */
type GovFscpProjection = Readonly<{
  status: FscpBootstrapStatusName;
  deviceKeyId?: string | null;
  hasLocalMaterial: boolean;
}>;

export function fscpStatusNeedsPassword(status: FscpBootstrapStatusName | null): boolean {
  return status === "needs_restore" || status === "backup_not_found" || status === "wrong_password";
}

const subscribeSession = (onStoreChange: () => void) =>
  govSessionStore.subscribeSessionChanged(onStoreChange);
const getTokenSnapshot = () => govSessionStore.getAccessTokenSync();
const getServerTokenSnapshot = () => null;

export function GovFscpProvider({ children }: { children: ReactNode }) {
  const accessToken = useSyncExternalStore(subscribeSession, getTokenSnapshot, getServerTokenSnapshot);
  const ownerUserUuid = readUserUuidFromAccessToken(accessToken);
  const signedIn = Boolean(ownerUserUuid?.trim() && accessToken);
  const [fscpReady, setFscpReady] = useState(false);
  const [fscpDeviceKeyId, setFscpDeviceKeyId] = useState<string | null>(null);
  const [fscpBootstrapLoading, setFscpBootstrapLoading] = useState(false);
  const [fscpStatus, setFscpStatus] = useState<FscpBootstrapStatusName | null>(null);
  const [fscpUnlockOpen, setFscpUnlockOpen] = useState(false);
  const fscpUnlockDismissedRef = useRef(false);
  const fscpOwnerRef = useRef<string | null>(null);

  const applyBootstrap = useCallback((bootstrap: GovFscpProjection) => {
    if (!govSessionStore.getAccessTokenSync()) return;
    setFscpStatus(bootstrap.status);
    setFscpDeviceKeyId(bootstrap.deviceKeyId ?? null);
    setFscpReady(bootstrap.status === "ready" || bootstrap.hasLocalMaterial);
  }, []);

  useEffect(() => {
    const ownerNorm = ownerUserUuid?.trim().toLowerCase() ?? "";
    if (!ownerNorm || !accessToken) {
      fscpOwnerRef.current = null;
      queueMicrotask(() => {
        setFscpReady(false);
        setFscpDeviceKeyId(null);
        setFscpStatus(null);
        setFscpBootstrapLoading(false);
        setFscpUnlockOpen(false);
      });
      return;
    }
    let cancelled = false;
    if (fscpOwnerRef.current !== ownerNorm) {
      fscpOwnerRef.current = ownerNorm;
      fscpUnlockDismissedRef.current = false;
    }

    const openUnlock = () => {
      if (cancelled || fscpUnlockDismissedRef.current) return;
      setFscpUnlockOpen(true);
    };

    async function handleNeedsRestore() {
      const password = takeProvenAccountPassword(ownerNorm);
      if (cancelled) return;
      if (!password) {
        openUnlock();
        return;
      }
      try {
        const syncResult = await govFscpSyncOnLogin(ownerNorm, password, {
          authoritativeOverwrite: true,
        });
        if (cancelled || !govSessionStore.getAccessTokenSync()) return;
        applyBootstrap(syncResult.bootstrap);
        if (syncResult.bootstrap.status === "ready") return;
        if (fscpStatusNeedsPassword(syncResult.bootstrap.status)) openUnlock();
      } catch {
        if (!cancelled) openUnlock();
      }
    }

    void (async () => {
      await Promise.resolve();
      if (cancelled) return;
      setFscpBootstrapLoading(true);
      try {
        const bootstrap = await govFscpResolve(ownerNorm);
        if (cancelled || !govSessionStore.getAccessTokenSync()) return;
        applyBootstrap(bootstrap);
        if (bootstrap.status === "needs_restore") {
          await handleNeedsRestore();
        } else if (fscpStatusNeedsPassword(bootstrap.status)) {
          openUnlock();
        }
      } catch {
        if (!cancelled) setFscpStatus("transient_error");
      } finally {
        if (!cancelled) setFscpBootstrapLoading(false);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [accessToken, ownerUserUuid, applyBootstrap]);

  const openFscpUnlock = useCallback(() => {
    fscpUnlockDismissedRef.current = false;
    setFscpUnlockOpen(true);
  }, []);

  const closeFscpUnlock = useCallback(() => {
    fscpUnlockDismissedRef.current = true;
    setFscpUnlockOpen(false);
  }, []);

  const restoreFscpWithPassword = useCallback(
    async (password: string): Promise<FscpBootstrapStatusName> => {
      const owner = ownerUserUuid?.trim();
      if (!owner) throw new Error("Нет активного пользователя.");
      const res = await govFscpSyncOnLogin(owner, password, {
        authoritativeOverwrite: false,
      });
      applyBootstrap(res.bootstrap);
      if (res.bootstrap.status === "ready") {
        fscpUnlockDismissedRef.current = false;
        setFscpUnlockOpen(false);
      }
      return res.bootstrap.status;
    },
    [ownerUserUuid, applyBootstrap],
  );

  const value = useMemo(
    () => ({
      fscpReady: signedIn && fscpReady,
      fscpDeviceKeyId: signedIn ? fscpDeviceKeyId : null,
      fscpBootstrapLoading: signedIn ? fscpBootstrapLoading : false,
      fscpStatus: signedIn ? fscpStatus : null,
      restoreFscpWithPassword,
      fscpUnlockOpen: signedIn && fscpUnlockOpen,
      openFscpUnlock,
      closeFscpUnlock,
    }),
    [
      signedIn,
      fscpReady,
      fscpDeviceKeyId,
      fscpBootstrapLoading,
      fscpStatus,
      restoreFscpWithPassword,
      fscpUnlockOpen,
      openFscpUnlock,
      closeFscpUnlock,
    ],
  );

  return <GovFscpContext.Provider value={value}>{children}</GovFscpContext.Provider>;
}

export function useGovFscp(): GovFscpValue {
  const ctx = useContext(GovFscpContext);
  if (!ctx) {
    throw new Error("useGovFscp должен вызываться внутри GovFscpProvider.");
  }
  return ctx;
}
