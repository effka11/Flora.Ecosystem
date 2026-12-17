"use client";

import { useCallback, useEffect, useId, useState } from "react";
import { useCurrentUser } from "@/app/_dashboard/current_user_context";
import { ApiRequestError } from "@/lib/auth";
import { ensureKeyBackup } from "@/lib/fscp/facade";
import {
  listPendingV2DevicesForOwner,
  recoverPendingV2Device,
  type V2RecoverPendingStage,
} from "@/lib/fscp/v2_device_recovery_source";
import { resetFscpLocalProfile } from "@/lib/fscp_profile_reset";
import { msgGetE2EState, msgGetKeyBackup, msgGetRecoveryBackups } from "@/lib/messaging_api";
import styles from "./settings.module.css";

type SettingsFscpKeysModalProps = {
  open: boolean;
  closing: boolean;
  onClose: () => void;
};

type PendingV2Device = { deviceUuid: string; deviceKeyId: string };

function readBackupRevision(raw: unknown): number {
  if (!raw || typeof raw !== "object") return 0;
  const o = raw as Record<string, unknown>;
  const v = o.backupRevision ?? o.BackupRevision;
  return typeof v === "number" && Number.isFinite(v) ? v : 0;
}

function v2RecoverFailureText(stage: V2RecoverPendingStage): string {
  switch (stage) {
    case "material":
      return "Ключи FCS-2 на этом устройстве не готовы.";
    case "source":
      return "Это устройство ещё не активно в текущей FCS-2 эпохе.";
    case "target":
      return "Устройство не найдено или отозвано.";
    case "approve":
      return "Сервер отклонил подтверждение устройства.";
    case "prepare":
    case "send":
    case "confirm":
      return "Не удалось подтвердить или собрать конверт ключей.";
    case "post":
      return "Сервер отклонил передачу ключей.";
    case "params":
    case "unexpected":
      return "Не удалось передать ключи. Попробуйте ещё раз.";
  }
}

export function SettingsFscpKeysModal({ open, closing, onClose }: SettingsFscpKeysModalProps) {
  const titleId = useId();
  const { me, fscpReady, fscpDeviceKeyId, fscpBootstrapLoading, fscpBootstrapError, refresh } =
    useCurrentUser();
  const [e2eState, setE2eState] = useState("");
  const [hasPasswordBackup, setHasPasswordBackup] = useState(false);
  const [backupRevision, setBackupRevision] = useState(0);
  const [recoveryCount, setRecoveryCount] = useState(0);
  const [backupPassword, setBackupPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const ownerUserUuid = me?.userUuid ?? null;
  const [v2PendingDevices, setV2PendingDevices] = useState<readonly PendingV2Device[]>([]);
  const [v2PrimaryEpochId, setV2PrimaryEpochId] = useState<string | null>(null);
  const [v2PendingLoaded, setV2PendingLoaded] = useState(false);
  const [v2PendingError, setV2PendingError] = useState<string | null>(null);
  const [v2TransferBusyUuid, setV2TransferBusyUuid] = useState<string | null>(null);
  const [v2SentUuids, setV2SentUuids] = useState<readonly string[]>([]);
  const [v2TransferError, setV2TransferError] = useState<string | null>(null);
  const [v2TransferSuccess, setV2TransferSuccess] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [state, backup, recoveries] = await Promise.all([
        msgGetE2EState(),
        msgGetKeyBackup().catch(() => null),
        msgGetRecoveryBackups(),
      ]);
      setE2eState(state.state);
      setHasPasswordBackup(backup != null);
      setBackupRevision(readBackupRevision(backup));
      setRecoveryCount(recoveries.length);
    } catch {
      setE2eState("unknown");
      setHasPasswordBackup(false);
      setBackupRevision(0);
      setRecoveryCount(0);
    }
  }, []);

  const loadPendingV2 = useCallback(async () => {
    if (!ownerUserUuid) return;
    try {
      const result = await listPendingV2DevicesForOwner(ownerUserUuid);
      setV2PendingDevices(result.devices);
      setV2PrimaryEpochId(result.primaryKeyEpochId);
      setV2PendingError(null);
    } catch {
      setV2PendingDevices([]);
      setV2PrimaryEpochId(null);
      setV2PendingError("Не удалось загрузить список новых устройств.");
    } finally {
      setV2PendingLoaded(true);
    }
  }, [ownerUserUuid]);

  useEffect(() => {
    if (!open) {
      setBackupPassword("");
      setError(null);
      setSuccess(null);
      setV2TransferError(null);
      setV2TransferSuccess(null);
      setV2TransferBusyUuid(null);
      setV2PendingLoaded(false);
      setV2PendingDevices([]);
      setV2PrimaryEpochId(null);
      setV2PendingError(null);
      return;
    }
    void load();
  }, [open, load]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    void (async () => {
      // Defer past the render commit so the load does not set state synchronously in the effect.
      await Promise.resolve();
      if (cancelled) return;
      await loadPendingV2();
    })();
    return () => {
      cancelled = true;
    };
  }, [open, loadPendingV2]);

  const onUploadPasswordBackup = async () => {
    if (!me?.userUuid || !fscpReady) {
      setError("Ключи FSCP ещё не готовы.");
      return;
    }
    if (!backupPassword.trim()) {
      setError("Введите пароль для шифрования резервной копии.");
      return;
    }
    setBusy(true);
    setError(null);
    setSuccess(null);
    try {
      const result = await ensureKeyBackup(me.userUuid, backupPassword, {
        authoritativeOverwrite: true,
      });
      if (result.uploaded) {
        setSuccess("Резервная копия по паролю загружена на сервер.");
        setBackupPassword("");
        await load();
      } else if (result.skipReason === "unchanged") {
        setSuccess("Резервная копия уже актуальна.");
        setBackupPassword("");
      } else if (result.skipReason === "conflict") {
        setError("Конфликт epoch identity на сервере. Войдите с паролем заново.");
      } else {
        setError(`Не удалось обновить backup (${result.skipReason ?? "unknown"}).`);
      }
    } catch (e) {
      setError(
        e instanceof ApiRequestError || e instanceof Error
          ? e.message
          : "Не удалось загрузить резервную копию ключей.",
      );
    } finally {
      setBusy(false);
    }
  };

  const onRecoverV2Device = async (device: PendingV2Device) => {
    if (!ownerUserUuid || !v2PrimaryEpochId || v2TransferBusyUuid) return;
    setV2TransferBusyUuid(device.deviceUuid);
    setV2TransferError(null);
    setV2TransferSuccess(null);
    try {
      const result = await recoverPendingV2Device(
        {
          ownerUserUuid,
          keyEpochId: v2PrimaryEpochId,
          targetDeviceUuid: device.deviceUuid,
        },
        {
          confirm: async (fp) =>
            window.confirm(
              `Fingerprint: ${fp.fingerprintHex}\nУстройство: ${fp.deviceUuid}\n\nПодтвердите, что код совпадает на новом устройстве. Передать ключи?`,
            ),
        },
      );
      if (result.kind === "sent") {
        setV2SentUuids((prev) =>
          prev.includes(device.deviceUuid) ? prev : [...prev, device.deviceUuid],
        );
        setV2TransferSuccess(
          "Ключи отправлены. Откройте приложение на новом устройстве, чтобы завершить активацию.",
        );
        await loadPendingV2();
      } else if (result.kind === "failed") {
        setV2TransferError(v2RecoverFailureText(result.stage));
      }
    } catch {
      setV2TransferError("Не удалось передать ключи. Попробуйте ещё раз.");
    } finally {
      setV2TransferBusyUuid(null);
    }
  };

  const onClearLocalKeys = () => {
    if (!me?.userUuid || busy) return;
    const ok = window.confirm(
      "Удалить ключи FSCP с этого устройства? История сообщений здесь перестанет расшифровываться до повторной настройки.",
    );
    if (!ok) return;
    void (async () => {
      setBusy(true);
      setError(null);
      setSuccess(null);
      try {
        await resetFscpLocalProfile(me.userUuid);
        setSuccess("Локальные ключи удалены.");
        await refresh();
      } catch (e) {
        setError(
          e instanceof Error ? e.message : "Не удалось удалить локальные ключи FSCP.",
        );
      } finally {
        setBusy(false);
      }
    })();
  };

  if (!open) return null;

  const deviceKeyId = fscpDeviceKeyId ?? "—";

  return (
    <>
      <button
        type="button"
        className={`${styles.settingsConfirmModalBackdrop}${closing ? ` ${styles.settingsConfirmModalBackdropClosing}` : ""}`}
        aria-label="Закрыть"
        onClick={onClose}
      />
      <div className={styles.settingsConfirmModal} role="presentation">
        <div
          className={`${styles.settingsConfirmModalDialog}${closing ? ` ${styles.settingsConfirmModalDialogClosing}` : ""}`}
          role="dialog"
          aria-modal
          aria-labelledby={titleId}
        >
          <div className={styles.settingsConfirmModalHeader}>
            <h2 id={titleId} className={styles.settingsConfirmModalTitle}>
              Ключи сообщений FSCP
            </h2>
            <button type="button" className={styles.settingsConfirmModalClose} aria-label="Закрыть" onClick={onClose}>
              ×
            </button>
          </div>
          <div className={styles.settingsConfirmModalBody}>
            <div className={styles.listCard}>
              <div className={styles.listCardInfo}>
                <p className={styles.listCardTitle}>Состояние E2E</p>
                <p className={styles.listCardDesc}>{e2eState || "—"}</p>
              </div>
            </div>
            <div className={styles.listCard}>
              <div className={styles.listCardInfo}>
                <p className={styles.listCardTitle}>Ключ устройства E2E</p>
                <p className={styles.listCardDesc}>{deviceKeyId}</p>
                <p className={styles.listCardDesc}>
                  Идентификатор ключа в хранилище фасада, не серверный UUID устройства.
                </p>
              </div>
            </div>
            <div className={styles.listCard}>
              <div className={styles.listCardInfo}>
                <p className={styles.listCardTitle}>Резервные копии</p>
                <p className={styles.listCardDesc}>
                  По паролю: {hasPasswordBackup ? `ревизия ${backupRevision}` : "нет"} · По ключ-фразе: {recoveryCount}
                </p>
              </div>
            </div>
            <div className={styles.listCard}>
              <div className={styles.listCardInfo}>
                <p className={styles.listCardTitle}>Новые устройства (FCS-2)</p>
                {!v2PendingLoaded ? (
                  <p className={styles.listCardDesc}>Загрузка…</p>
                ) : null}
                {v2PendingLoaded && !v2PendingError && v2PendingDevices.length === 0 ? (
                  <p className={styles.listCardDesc}>Ожидающих устройств нет.</p>
                ) : null}
              </div>
            </div>
            {v2PendingError ? (
              <p className={styles.formFeedbackError} role="alert">
                {v2PendingError}
              </p>
            ) : null}
            {v2PendingLoaded && !v2PendingError
              ? v2PendingDevices.map((device) => {
                  const sent = v2SentUuids.includes(device.deviceUuid);
                  const deviceBusy = v2TransferBusyUuid === device.deviceUuid;
                  return (
                    <div key={device.deviceUuid} className={styles.listCard}>
                      <div className={styles.listCardInfo}>
                        <p className={styles.listCardDesc}>{device.deviceUuid}</p>
                      </div>
                      <button
                        type="button"
                        className={`${styles.btn} ${styles.btnPrimary}`}
                        disabled={sent || v2TransferBusyUuid !== null || !v2PrimaryEpochId}
                        onClick={() => void onRecoverV2Device(device)}
                      >
                        {deviceBusy
                          ? "Передача…"
                          : sent
                            ? "Ключи отправлены"
                            : "Подтвердить и передать ключи"}
                      </button>
                    </div>
                  );
                })
              : null}
            {v2TransferError ? (
              <p className={styles.formFeedbackError} role="alert">
                {v2TransferError}
              </p>
            ) : null}
            {v2TransferSuccess ? (
              <p className={styles.formFeedbackSuccess} role="status">
                {v2TransferSuccess}
              </p>
            ) : null}
            {fscpBootstrapLoading ? <p className={styles.formHint}>Инициализация ключей…</p> : null}
            {fscpBootstrapError ? (
              <p className={styles.formFeedbackError} role="alert">
                {fscpBootstrapError}
              </p>
            ) : null}
            <p className={styles.settingsConfirmModalText}>
              Загрузите на сервер резервную копию ключей паролем аккаунта — это нужно для мобильного приложения.
            </p>
            <input
              type="password"
              className={styles.input}
              placeholder="Пароль аккаунта"
              value={backupPassword}
              disabled={busy || fscpBootstrapLoading || !fscpReady}
              onChange={(e) => setBackupPassword(e.target.value)}
              autoComplete="new-password"
            />
            <div className={styles.securityPasswordActions}>
              <button
                type="button"
                className={`${styles.btn} ${styles.btnPrimary}`}
                disabled={busy || fscpBootstrapLoading || !fscpReady}
                onClick={() => void onUploadPasswordBackup()}
              >
                {busy ? "Загрузка…" : "Обновить backup сейчас"}
              </button>
              <button
                type="button"
                className={`${styles.btn} ${styles.btnGhost}`}
                disabled={busy || !me?.userUuid}
                onClick={onClearLocalKeys}
              >
                {busy ? "Удаление…" : "Удалить ключи с устройства"}
              </button>
            </div>
            {error ? (
              <p className={styles.formFeedbackError} role="alert">
                {error}
              </p>
            ) : null}
            {success ? (
              <p className={styles.formFeedbackSuccess} role="status">
                {success}
              </p>
            ) : null}
          </div>
          <div className={styles.settingsConfirmModalActions}>
            <button type="button" className={`${styles.btn} ${styles.btnGhost}`} onClick={onClose}>
              Закрыть
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
