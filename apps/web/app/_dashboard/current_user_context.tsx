"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { apiGetMe, ensureFreshAccessToken, getAccessToken, type MeResponse } from "@/lib/auth";
import { resetMessagingSessionCaches } from "@/lib/messaging_session_caches";
import type {
  FscpBootstrapProjection,
  FscpBootstrapStatus,
  FscpTransportFailureClass,
} from "@/lib/fscp/facade";
import {
  forgetFacadeProfiles,
  forgetV2Facades,
  forgetV2SendSessions,
  hasStoredV2Material,
  resolveMaterial,
  syncOnLogin,
  takeProvenAccountPassword,
} from "@/lib/fscp/facade";
import { isFcs2Server } from "@/lib/fscp/fcs2_server_probe";
import {
  autoApprovePendingV2Devices,
  V2_AUTO_APPROVE_INTERVAL_MS,
} from "@/lib/fscp/v2_auto_approve";
import { forgetV2HistoryBackupSession } from "@/lib/fscp/v2_history_backup";
import {
  provisionV2DeviceForOwner,
  subscribeV2ProvisioningEvents,
} from "@/lib/fscp/v2_device_provisioning";
import { getTelemetry } from "@flora/client-core/telemetry";
import { fscpTransientRetryDelayMs } from "@/lib/fscp_transient_retry";
import { setDeviceProofOwner } from "@/lib/fscp/v2_device_proof";

/** Reasons that justify auto-opening the unlock modal without an explicit user click. */
type SilentUnlockReason = "needs_restore" | "wrong_password" | "backup_not_found";

/** Background retry cadence while this browser is a pending v2 device awaiting D2D approval. */
const V2_PROVISIONING_RETRY_INTERVAL_MS = 10_000;

type CurrentUserValue = {
  me: MeResponse | null;
  loading: boolean;
  refresh: () => Promise<void>;
  /** Локальные ключи E2E разблокированы и доступны на этом устройстве (wasm-фасад хранит материал). */
  fscpReady: boolean;
  /**
   * Stored FCS-2 device material is present on this device.
   *
   * On an `fcs2` server the v1 facade never becomes ready (its key-backup route is the v2 one),
   * so the legacy `fscpReady` stays false on a v2-only device. Chat gates that only need *some*
   * usable local material — thread decrypt, previews, safety number — read this flag as well.
   */
  fscpV2Ready: boolean;
  /** Публичный id ключа устройства из хранилища фасада; не серверный UUID устройства. */
  fscpDeviceKeyId: string | null;
  fscpBootstrapLoading: boolean;
  fscpBootstrapError: string | null;
  /** Последний статус резолва FSCP. Источник истины для триггера парольной модалки (не error-строка). */
  fscpStatus: FscpBootstrapStatus | null;
  /** Transport failure class when `fscpStatus === "transient_error"` (otherwise null). Drives the banner. */
  fscpFailure: FscpTransportFailureClass | null;
  /**
   * Restore-only ввод пароля: восстановить ключи из серверного backup один раз.
   * НЕ перезаписывает backup (authoritativeOverwrite=false) — живая сессия не доказывает,
   * что пароль текущий (анти-клоббер, ревью п.2). Возвращает итоговый статус.
   */
  restoreFscpWithPassword: (password: string) => Promise<FscpBootstrapStatus>;
  fscpUnlockOpen: boolean;
  openFscpUnlock: () => void;
  closeFscpUnlock: () => void;
};

const CurrentUserContext = createContext<CurrentUserValue | null>(null);

/** Только устойчивые состояния ключей требуют пароля — НЕ сетевые/500 ошибки (ревью п.5). */
export function fscpStatusNeedsPassword(status: FscpBootstrapStatus | null): boolean {
  return status === "needs_restore" || status === "backup_not_found" || status === "wrong_password";
}

function fscpStatusHint(status: FscpBootstrapStatus): string {
  switch (status) {
    case "needs_restore":
      return "Войдите с паролем для восстановления ключей E2E";
    case "backup_not_found":
      return "Резервная копия ключей не найдена на сервере";
    case "wrong_password":
      return "Неверный пароль — ключи не восстановлены";
    default:
      return `FSCP: ${status}`;
  }
}

export function CurrentUserProvider({ children }: { children: ReactNode }) {
  const [me, setMe] = useState<MeResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [fscpReady, setFscpReady] = useState(false);
  const [fscpV2Ready, setFscpV2Ready] = useState(false);
  /** Normalized owner of an `fcs2` server detected by the resolve effect; drives background v2 provisioning. */
  const [fcs2Owner, setFcs2Owner] = useState<string | null>(null);
  /** Owner whose v2 device is currently pending activation; only pending devices get timed retries. */
  const v2PendingOwnerRef = useRef<string | null>(null);
  const [fscpDeviceKeyId, setFscpDeviceKeyId] = useState<string | null>(null);
  /** Public identity of the last applied projection; a change invalidates the facade caches. */
  const fscpMaterialFingerprintRef = useRef<string | null>(null);
  /**
   * Apply the public readiness projection of a resolve/sync answer.
   *
   * Only a real change (logout, account switch, password restore, key rotation) drops the facade
   * profile and its imported handles: a repeated resolve of the same material must not free a
   * handle an in-flight read is about to use. A `transient_error` that still carries local
   * material keeps `fscpReady` true, so a metadata blip never blanks a working chat (defect 5).
   */
  const applyFscpReadiness = useCallback((projection: FscpBootstrapProjection | null) => {
    const ready = projection?.hasLocalMaterial ?? false;
    const deviceKeyId = ready ? (projection?.deviceKeyId ?? null) : null;
    const fingerprint = ready ? `${deviceKeyId ?? ""}:${projection?.keyEpochId ?? ""}` : null;
    if (!ready) resetMessagingSessionCaches();
    if (fingerprint !== fscpMaterialFingerprintRef.current) {
      forgetFacadeProfiles();
      // v2 handles and directed sessions bind to the device material the fingerprint names.
      forgetV2Facades();
      forgetV2SendSessions();
      forgetV2HistoryBackupSession();
      fscpMaterialFingerprintRef.current = fingerprint;
    }
    setFscpReady(ready);
    setFscpDeviceKeyId(deviceKeyId);
  }, []);
  const [fscpBootstrapLoading, setFscpBootstrapLoading] = useState(false);
  const [fscpBootstrapError, setFscpBootstrapError] = useState<string | null>(null);
  const [fscpStatus, setFscpStatus] = useState<FscpBootstrapStatus | null>(null);
  const [fscpFailure, setFscpFailure] = useState<FscpTransportFailureClass | null>(null);
  const [fscpUnlockOpen, setFscpUnlockOpen] = useState(false);
  /** Пользователь закрыл модалку — не открывать её автоматически снова до явного запроса. */
  const fscpUnlockDismissedRef = useRef(false);
  /** Чтобы при смене JWT/me не оставался материал предыдущего пользователя до конца loadOrCreate (иначе E2E расшифровка с чужим ключом и вечный кэш ошибки). */
  const fscpMaterialOwnerRef = useRef<string | null>(null);
  /** Bounded auto-retry timer for transient_error (failure="transient"); cleared on owner change/unmount. */
  const fscpRetryTimerRef = useRef<number | null>(null);

  const refresh = useCallback(async () => {
    if (!getAccessToken()) {
      fscpMaterialOwnerRef.current = null;
      setMe(null);
      applyFscpReadiness(null);
      setFscpBootstrapError(null);
      setFscpStatus(null);
      setFscpBootstrapLoading(false);
      return;
    }
    setLoading(true);
    try {
      await ensureFreshAccessToken();
      setMe(await apiGetMe());
    } catch {
      // Keep prior me when tokens are still present (transient network / refresh blip).
      if (!getAccessToken()) {
        fscpMaterialOwnerRef.current = null;
        setMe(null);
        applyFscpReadiness(null);
        setFscpBootstrapError(null);
        setFscpStatus(null);
        setFscpBootstrapLoading(false);
      } else {
        try {
          await ensureFreshAccessToken();
          setMe(await apiGetMe());
        } catch {
          if (!getAccessToken()) {
            fscpMaterialOwnerRef.current = null;
            setMe(null);
            applyFscpReadiness(null);
            setFscpBootstrapError(null);
            setFscpStatus(null);
            setFscpBootstrapLoading(false);
          }
          // else: leave previous me as-is
        }
      }
    } finally {
      setLoading(false);
    }
  }, [applyFscpReadiness]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    setDeviceProofOwner(me?.userUuid ?? null);
    return () => setDeviceProofOwner(null);
  }, [me?.userUuid]);

  const clearFscpRetryTimer = useCallback(() => {
    if (fscpRetryTimerRef.current !== null) {
      window.clearTimeout(fscpRetryTimerRef.current);
      fscpRetryTimerRef.current = null;
    }
  }, []);

  /**
   * Applies an FscpBootstrapProjection to state. Defect 5 (plan `fscp_restore_reliability`): the
   * kernel deliberately returns `transient_error` WITH local material when the keys already exist
   * and only a metadata call (pubkey lookup) failed transiently — never blank a working chat
   * because of that. `transient_error` gets no raw hint string; the dedicated banner (consumer
   * side, keyed on fscpStatus + fscpFailure) owns that copy instead of `fscpStatusHint`.
   */
  const applyFscpBootstrapResult = useCallback(
    (projection: FscpBootstrapProjection, cancelledRef: { current: boolean }) => {
      if (cancelledRef.current || !getAccessToken()) return;
      applyFscpReadiness(projection);
      setFscpStatus(projection.status);
      setFscpFailure(
        projection.status === "transient_error" ? (projection.failureClass ?? null) : null,
      );
      if (
        projection.status === "ready" ||
        projection.hasLocalMaterial ||
        projection.status === "transient_error"
      ) {
        setFscpBootstrapError(null);
      } else {
        setFscpBootstrapError(fscpStatusHint(projection.status));
      }
    },
    [applyFscpReadiness],
  );

  useEffect(() => {
    const ownerUserUuid = me?.userUuid;
    if (!ownerUserUuid || !getAccessToken()) {
      fscpMaterialOwnerRef.current = null;
      clearFscpRetryTimer();
      applyFscpReadiness(null);
      setFscpV2Ready(false);
      setFcs2Owner(null);
      v2PendingOwnerRef.current = null;
      setFscpBootstrapError(null);
      setFscpStatus(null);
      setFscpFailure(null);
      setFscpBootstrapLoading(false);
      return;
    }
    const ownerNorm = ownerUserUuid.trim().toLowerCase();
    if (!ownerNorm) {
      fscpMaterialOwnerRef.current = null;
      clearFscpRetryTimer();
      applyFscpReadiness(null);
      setFscpV2Ready(false);
      setFcs2Owner(null);
      v2PendingOwnerRef.current = null;
      setFscpBootstrapError(null);
      setFscpStatus(null);
      setFscpFailure(null);
      setFscpBootstrapLoading(false);
      return;
    }
    if (fscpMaterialOwnerRef.current !== ownerNorm) {
      fscpMaterialOwnerRef.current = ownerNorm;
      applyFscpReadiness(null);
      setFscpV2Ready(false);
      setFcs2Owner(null);
      v2PendingOwnerRef.current = null;
      // Новый пользователь — снова можно авто-открыть при необходимости.
      fscpUnlockDismissedRef.current = false;
    }

    const cancelledRef = { current: false };
    clearFscpRetryTimer();
    setFscpBootstrapLoading(true);
    setFscpBootstrapError(null);

    let resolveInFlight = false;
    let lastFailureTransient = false;

    const openUnlockModalForReason = (reason: SilentUnlockReason) => {
      if (cancelledRef.current || fscpUnlockDismissedRef.current) return;
      getTelemetry().capture({ type: "unlock_prompt_shown", reason });
      setFscpUnlockOpen(true);
    };

    const requestResolve = (retryAttempt: number) => {
      if (cancelledRef.current || resolveInFlight) return;
      resolveInFlight = true;
      clearFscpRetryTimer();
      void runResolve(retryAttempt).finally(() => {
        resolveInFlight = false;
      });
    };

    const scheduleTransientRetry = (attempt: number) => {
      if (cancelledRef.current) return;
      clearFscpRetryTimer();
      fscpRetryTimerRef.current = window.setTimeout(() => {
        fscpRetryTimerRef.current = null;
        requestResolve(attempt);
      }, fscpTransientRetryDelayMs(attempt));
    };

    // needs_restore: сначала одна молчаливая попытка доигранным паролем из логин-handoff
    // (single-use, TTL 90s — см. login_handoff.ts), и только если её нет/она не помогла —
    // модалка. authoritativeOverwrite: true обосновано в шапке login_handoff.ts.
    async function handleNeedsRestore() {
      const password = takeProvenAccountPassword(ownerNorm);
      if (cancelledRef.current) return;
      if (!password) {
        openUnlockModalForReason("needs_restore");
        return;
      }

      let syncResult: Awaited<ReturnType<typeof syncOnLogin>>;
      try {
        syncResult = await syncOnLogin(ownerNorm, password, { authoritativeOverwrite: true });
      } catch (e) {
        if (!cancelledRef.current) {
          getTelemetry().capture({ type: "login_handoff_used", ok: false });
          setFscpBootstrapError(e instanceof Error ? e.message : "Не удалось инициализировать FSCP");
          openUnlockModalForReason("needs_restore");
        }
        return;
      }
      if (cancelledRef.current) return;

      const bootstrap = syncResult.bootstrap;
      getTelemetry().capture({
        type: "login_sync_outcome",
        ok: bootstrap.status === "ready",
        ...(bootstrap.failureClass ? { failure: bootstrap.failureClass } : {}),
        // The wasm entry owns the internal retry budget and reports no attempt count.
        attempts: 1,
      });

      const ok = bootstrap.status === "ready";
      getTelemetry().capture({ type: "login_handoff_used", ok });
      applyFscpBootstrapResult(bootstrap, cancelledRef);

      if (ok) {
        lastFailureTransient = false;
        return;
      }
      if (bootstrap.status === "wrong_password" || bootstrap.status === "backup_not_found") {
        lastFailureTransient = false;
        openUnlockModalForReason(bootstrap.status);
        return;
      }
      // transient_error с failureClass="transient" → тихий баннер + ретрай, без модалки (пароль
      // уже потрачен — handoff single-use). failureClass="permanent" (kdf_failed/malformed) →
      // ни ретрая, ни модалки: спрашивать пароль ещё раз бессмысленно.
      lastFailureTransient =
        bootstrap.status === "transient_error" && bootstrap.failureClass === "transient";
      if (lastFailureTransient) scheduleTransientRetry(1);
    }

    async function runResolve(retryAttempt: number) {
      if (retryAttempt === 0) setFscpBootstrapLoading(true);
      try {
        // A device that already holds v2 material is a v2 device. On an `fcs2` server the v1
        // key-backup route answers with a v2 record the v1 facade cannot parse: the wasm panics
        // and poisons the shared instance the v2 send path runs on. The same route is served by
        // the v2 handler for every account on such a server, so the legacy password resolve and
        // unlock modal can never succeed there: skip them and let the v2 bootstrap gate own the
        // entry. A definite non-fcs2 answer keeps the legacy flow; a failed probe fails open.
        const storedV2 = await hasStoredV2Material(ownerNorm).catch(() => false);
        const fcs2 = storedV2 || (await isFcs2Server(ownerNorm).catch(() => false));
        if (fcs2) {
          if (cancelledRef.current || !getAccessToken()) return;
          lastFailureTransient = false;
          applyFscpReadiness(null);
          setFcs2Owner(ownerNorm);
          setFscpV2Ready(storedV2);
          setFscpStatus(null);
          setFscpBootstrapError(null);
          setFscpUnlockOpen(false);
          void provisionV2DeviceForOwner(ownerNorm)
            .then((outcome) => {
              if (outcome.kind === "pending") {
                v2PendingOwnerRef.current = ownerNorm;
              } else if (outcome.kind === "active") {
                v2PendingOwnerRef.current = null;
                setFscpV2Ready(true);
              } else {
                v2PendingOwnerRef.current = null;
              }
            })
            .catch(() => undefined);
          return;
        }
        setFcs2Owner(null);
        v2PendingOwnerRef.current = null;
        setFscpV2Ready(false);
        const result = await resolveMaterial({ ownerUserUuid: ownerNorm });
        if (cancelledRef.current || !getAccessToken()) return;
        applyFscpBootstrapResult(result, cancelledRef);

        const transient = result.status === "transient_error" && result.failureClass === "transient";
        lastFailureTransient = transient;
        if (result.status === "needs_restore") {
          await handleNeedsRestore();
        } else if (transient) {
          scheduleTransientRetry(retryAttempt + 1);
        }
      } catch (e) {
        if (cancelledRef.current) return;
        // Неожиданный throw (не по контракту transient_error — сам резолв ловит транзиенты и
        // возвращает статус). НЕ обнуляем fscpReady/fscpStatus здесь: предыдущее рабочее
        // состояние ключей безопаснее слепого сброса чата на постороннюю ошибку (дефект 5).
        setFscpBootstrapError(e instanceof Error ? e.message : "Не удалось инициализировать FSCP");
      } finally {
        if (!cancelledRef.current) setFscpBootstrapLoading(false);
      }
    }

    const retryTransientOnForeground = () => {
      if (cancelledRef.current || resolveInFlight || !lastFailureTransient) return;
      requestResolve(1);
    };
    const onVisibilityChange = () => {
      if (typeof document !== "undefined" && document.visibilityState === "visible") {
        retryTransientOnForeground();
      }
    };
    window.addEventListener("focus", retryTransientOnForeground);
    document.addEventListener("visibilitychange", onVisibilityChange);

    requestResolve(0);

    return () => {
      cancelledRef.current = true;
      clearFscpRetryTimer();
      window.removeEventListener("focus", retryTransientOnForeground);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [me?.userUuid, applyFscpBootstrapResult, clearFscpRetryTimer, applyFscpReadiness]);

  const autoApproveOwnerUuid = me?.userUuid ?? null;

  // Keep `fscpV2Ready` in sync with material changes applied by the automatic provisioning runtime.
  useEffect(() => {
    if (!fcs2Owner) return;
    const owner = fcs2Owner;
    let cancelled = false;
    const off = subscribeV2ProvisioningEvents(owner, (event) => {
      if (cancelled) return;
      if (event === "pending") {
        v2PendingOwnerRef.current = owner;
        setFscpV2Ready(false);
        return;
      }
      v2PendingOwnerRef.current = null;
      void hasStoredV2Material(owner)
        .then((has) => {
          if (!cancelled) setFscpV2Ready(has);
        })
        .catch(() => undefined);
    });
    return () => {
      cancelled = true;
      off();
    };
  }, [fcs2Owner]);

  // Retry automatic v2 provisioning while the device is not active yet: pending devices wait for
  // another active device to approve them, and foreground/focus triggers catch the approved state.
  useEffect(() => {
    if (!fcs2Owner || fscpV2Ready) return;
    const owner = fcs2Owner;
    let cancelled = false;
    const attempt = async () => {
      try {
        const outcome = await provisionV2DeviceForOwner(owner);
        if (cancelled) return;
        if (outcome.kind === "pending") {
          v2PendingOwnerRef.current = owner;
          return;
        }
        v2PendingOwnerRef.current = null;
        if (outcome.kind === "active") {
          const has = await hasStoredV2Material(owner).catch(() => false);
          if (!cancelled) setFscpV2Ready(has);
        }
      } catch {
        // Best-effort background provisioning; the bootstrap gate owns the visible fallback.
      }
    };
    const onFocus = () => {
      if (typeof document === "undefined" || document.visibilityState !== "hidden") void attempt();
    };
    const onVisibility = () => {
      if (typeof document !== "undefined" && document.visibilityState === "visible") void attempt();
    };
    const timer = window.setInterval(() => {
      if (typeof document !== "undefined" && document.visibilityState === "hidden") return;
      if (v2PendingOwnerRef.current === owner) void attempt();
    }, V2_PROVISIONING_RETRY_INTERVAL_MS);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [fcs2Owner, fscpV2Ready]);

  useEffect(() => {
    if (!autoApproveOwnerUuid || !fscpV2Ready) return;
    const owner = autoApproveOwnerUuid;
    let cancelled = false;
    let inFlight = false;

    const run = () => {
      if (cancelled || inFlight) return;
      inFlight = true;
      void autoApprovePendingV2Devices(owner)
        .catch(() => undefined)
        .finally(() => {
          inFlight = false;
        });
    };

    run();
    const timer = window.setInterval(run, V2_AUTO_APPROVE_INTERVAL_MS);
    const onFocus = () => run();
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") run();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);

    return () => {
      cancelled = true;
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [autoApproveOwnerUuid, fscpV2Ready]);

  const openFscpUnlock = useCallback(() => {
    fscpUnlockDismissedRef.current = false;
    getTelemetry().capture({ type: "unlock_prompt_shown", reason: "manual" });
    setFscpUnlockOpen(true);
  }, []);

  const closeFscpUnlock = useCallback(() => {
    fscpUnlockDismissedRef.current = true;
    setFscpUnlockOpen(false);
  }, []);

  const restoreFscpWithPassword = useCallback(
    async (password: string): Promise<FscpBootstrapStatus> => {
      if (!me?.userUuid) throw new Error("Нет активного пользователя.");
      // Same `fcs2` guard as the resolve effect: a v1 restore fetches the v2 key-backup record,
      // which the v1 facade cannot parse, and the wasm panic takes the v2 send path down with it.
      if (
        (await hasStoredV2Material(me.userUuid).catch(() => false)) ||
        (await isFcs2Server(me.userUuid).catch(() => false))
      ) {
        throw new Error(
          "Это устройство уже использует новое шифрование: парольная фраза не требуется.",
        );
      }
      const res = await syncOnLogin(me.userUuid, password, {
        authoritativeOverwrite: false,
      });
      const bootstrap = res.bootstrap;
      const status = bootstrap.status;
      if (getAccessToken()) {
        applyFscpReadiness(bootstrap);
        setFscpStatus(status);
        setFscpFailure(status === "transient_error" ? (bootstrap.failureClass ?? null) : null);
        setFscpBootstrapError(
          status === "ready" || bootstrap.hasLocalMaterial || status === "transient_error"
            ? null
            : fscpStatusHint(status),
        );
      }
      const telemetry = getTelemetry();
      if (status === "ready") {
        telemetry.capture({ type: "restore_success" });
        fscpUnlockDismissedRef.current = false;
        setFscpUnlockOpen(false);
      } else if (status === "wrong_password") {
        telemetry.capture({ type: "restore_failure", reason: "wrong_password" });
      } else if (status === "backup_not_found") {
        telemetry.capture({ type: "restore_failure", reason: "backup_not_found" });
      } else if (status === "transient_error" && bootstrap.failureClass === "transient") {
        // Manual unlock-modal path only — the silent handoff restore (CurrentUserContext's main
        // resolve effect) is already covered by login_sync_outcome/login_handoff_used and must
        // NOT also emit restore_failure, or transient counts would be double-booked.
        telemetry.capture({ type: "restore_failure", reason: "transient" });
      }
      return status;
    },
    [me, applyFscpReadiness],
  );

  const value = useMemo(
    () => ({
      me,
      loading,
      refresh,
      fscpReady,
      fscpV2Ready,
      fscpDeviceKeyId,
      fscpBootstrapLoading,
      fscpBootstrapError,
      fscpStatus,
      fscpFailure,
      restoreFscpWithPassword,
      fscpUnlockOpen,
      openFscpUnlock,
      closeFscpUnlock,
    }),
    [
      me,
      loading,
      refresh,
      fscpReady,
      fscpV2Ready,
      fscpDeviceKeyId,
      fscpBootstrapLoading,
      fscpBootstrapError,
      fscpStatus,
      fscpFailure,
      restoreFscpWithPassword,
      fscpUnlockOpen,
      openFscpUnlock,
      closeFscpUnlock,
    ]
  );

  return <CurrentUserContext.Provider value={value}>{children}</CurrentUserContext.Provider>;
}

export function useCurrentUser(): CurrentUserValue {
  const ctx = useContext(CurrentUserContext);
  if (!ctx) {
    throw new Error("useCurrentUser должен вызываться внутри CurrentUserProvider (оберните в DashboardShell).");
  }
  return ctx;
}
