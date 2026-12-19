"use client";

import { useEffect, useId, useState, type FormEvent } from "react";
import { isStepUpTwoFactorChallenge } from "@/lib/auth";
import {
  bootstrapV2ActiveAccount,
  bootstrapV2InitialAccount,
} from "@/lib/fscp/v2_auto_bootstrap";
import { acquireV2StepUp } from "@/lib/fscp/v2_auto_approve_consent";
import type { V2BootstrapGateAction } from "@/lib/fscp/v2_bootstrap_gate";
import { peekV2AccountPassword, setV2AccountPassword } from "@/lib/fscp/v2_account_password_store";
import { getOrCreateV2DeviceUuid } from "@/lib/fscp/v2_device_identity";
import { clearV2StepUp, peekV2StepUp } from "@/lib/fscp/v2_step_up_store";
import {
  ACKNOWLEDGEMENT_REQUIRED,
  AWAITING_DEVICE_TEXT,
  AUTO_PASSPHRASE_HINT,
  BOOTSTRAP_PASSWORD_TEXT,
  DATA_LOSS_TEXT,
  ENROLL_STEP_UP_TEXT,
  GENERIC_FAILURE,
  NO_SECOND_DEVICE_HINT,
  PASSWORD_REQUIRED,
  PROVISIONING_TEXT,
  RECOVER_ACCESS_ACTION,
  RESTORE_PASSWORD_TEXT,
  TWO_FACTOR_HINT,
  v2BootstrapRejectedMessage,
} from "./v2_bootstrap_copy";
import { V2BootstrapRecoveryForm } from "./v2_bootstrap_recovery_form";
import styles from "./v2_bootstrap_modal.module.css";

type Props = {
  open: boolean;
  action: Exclude<V2BootstrapGateAction, "none">;
  ownerUserUuid: string;
  /** For `bootstrap-step-up`: whether the fresh login step-up token is unavailable. */
  requiresStepUp?: boolean;
  /** For `provision-password`: why the account password is needed. */
  passwordPurpose?: "restore" | "bootstrap";
  /** For `provisioning-error`: message safe to show (never contains credentials). */
  errorMessage?: string;
  onClose: () => void;
  onCompleted: () => void;
  /** Re-run automatic provisioning / consent registration after a user action. */
  onRetry?: () => void;
  /** Switch a pending device to the email account-recovery bootstrap (no second device). */
  onRecover?: () => void;
};

const STATUS_TEXT: Record<"wait" | "frozen", string> = {
  wait: "Шифрование сообщений обновляется. Попробуйте позже.",
  frozen: "Аккаунт заморожен: сообщения временно недоступны.",
};

function isAutoBootstrapAction(
  action: Exclude<V2BootstrapGateAction, "none">,
): action is "bootstrap-new" | "bootstrap-step-up" {
  return action === "bootstrap-new" || action === "bootstrap-step-up";
}

/**
 * FCS-2 v2 bootstrap gate dialog.
 *
 * The key backup is sealed with the account password; no extra passphrase is invented. The
 * dialog asks for the account password only when the tab has no in-memory handoff: to open the
 * backup on a new device, to bootstrap the first epoch, or to register the pending-device
 * auto-approve consent / step-up. Credentials live in component state only, are never logged
 * and never reach an error text built from them.
 */
export function V2BootstrapModal({
  open,
  action,
  ownerUserUuid,
  requiresStepUp,
  passwordPurpose,
  errorMessage,
  onClose,
  onCompleted,
  onRetry,
  onRecover,
}: Props) {
  const titleId = useId();
  const dataLossId = useId();
  const dataLossConfirmId = useId();
  const passwordId = useId();
  const codeId = useId();

  const [dataLossAcknowledged, setDataLossAcknowledged] = useState(false);
  const [needsPassword, setNeedsPassword] = useState(
    requiresStepUp !== false || peekV2AccountPassword(ownerUserUuid) === null,
  );
  const [password, setPassword] = useState("");
  const [twoFactorCode, setTwoFactorCode] = useState("");
  const [codeRevealed, setCodeRevealed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [recoveryBusy, setRecoveryBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // A new open/action pair starts from empty fields; a closed dialog keeps nothing.
  useEffect(() => {
    setDataLossAcknowledged(false);
    setNeedsPassword(
      requiresStepUp !== false || peekV2AccountPassword(ownerUserUuid) === null,
    );
    setPassword("");
    setTwoFactorCode("");
    setCodeRevealed(false);
    setBusy(false);
    setRecoveryBusy(false);
    setError(null);
  }, [open, action, requiresStepUp, ownerUserUuid]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || busy || recoveryBusy) return;
      onClose();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [open, busy, recoveryBusy, onClose]);

  if (!open) return null;

  const clearSecrets = () => {
    setPassword("");
    setTwoFactorCode("");
  };

  const onAutoBootstrapSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (!dataLossAcknowledged) {
      setError(ACKNOWLEDGEMENT_REQUIRED);
      return;
    }
    if (action === "bootstrap-step-up") {
      const storedPassword = peekV2AccountPassword(ownerUserUuid);
      const token = peekV2StepUp(ownerUserUuid);
      if (!needsPassword && token === null) {
        setNeedsPassword(true);
        setPassword("");
        setError(PASSWORD_REQUIRED);
        return;
      }
      const secret = needsPassword ? password : (storedPassword ?? "");
      if (secret.trim().length === 0) {
        setNeedsPassword(true);
        setError(PASSWORD_REQUIRED);
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const result = await bootstrapV2ActiveAccount({
          ownerUserUuid,
          uxConfirmationId: crypto.randomUUID(),
          deviceUuid: getOrCreateV2DeviceUuid(),
          password: secret,
          ...(token !== null ? { stepUpToken: token } : {}),
          ...(codeRevealed && twoFactorCode.trim().length > 0
            ? { twoFactorCode: twoFactorCode.trim() }
            : {}),
        });
        switch (result.status) {
          case "bootstrapped":
            clearSecrets();
            onCompleted();
            return;
          case "requiresTwoFactor":
            setCodeRevealed(true);
            setError(
              result.error && result.error.trim().length > 0 ? result.error : TWO_FACTOR_HINT,
            );
            return;
          case "rejected":
            if (result.code === "stepUpRequired") {
              clearV2StepUp(ownerUserUuid);
              setNeedsPassword(true);
              setPassword("");
              setCodeRevealed(true);
              setError("Подтверждение устарело. Введите пароль аккаунта ещё раз.");
            } else {
              setError(v2BootstrapRejectedMessage(result.code));
            }
            return;
          case "invalid-input":
            if (result.error === PASSWORD_REQUIRED) setNeedsPassword(true);
            setError(result.error);
            return;
          case "recovery-required":
          case "unsupported-state":
            setError(GENERIC_FAILURE);
            return;
        }
      } catch (thrown) {
        setError(
          thrown instanceof Error && thrown.message.trim().length > 0
            ? thrown.message
            : GENERIC_FAILURE,
        );
      } finally {
        setBusy(false);
      }
      return;
    }

    if (password.trim().length === 0) {
      setError(PASSWORD_REQUIRED);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await bootstrapV2InitialAccount({
        ownerUserUuid,
        uxConfirmationId: crypto.randomUUID(),
        deviceUuid: getOrCreateV2DeviceUuid(),
        password,
      });
      switch (result.status) {
        case "bootstrapped":
          onCompleted();
          return;
        case "rejected":
          setError(v2BootstrapRejectedMessage(result.code));
          return;
        case "requiresTwoFactor":
          setCodeRevealed(true);
          setError(
            result.error && result.error.trim().length > 0 ? result.error : TWO_FACTOR_HINT,
          );
          return;
        case "invalid-input":
          setError(result.error);
          return;
        case "recovery-required":
        case "unsupported-state":
          setError(GENERIC_FAILURE);
          return;
      }
    } catch (thrown) {
      setError(
        thrown instanceof Error && thrown.message.trim().length > 0
          ? thrown.message
          : GENERIC_FAILURE,
      );
    } finally {
      setBusy(false);
    }
  };

  const onProvisionPasswordSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (password.trim().length === 0) {
      setError(PASSWORD_REQUIRED);
      return;
    }
    setV2AccountPassword(ownerUserUuid, password);
    clearSecrets();
    setError(null);
    onRetry?.();
  };

  const onEnrollStepUpSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (password.trim().length === 0) {
      setError(PASSWORD_REQUIRED);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await acquireV2StepUp(
        ownerUserUuid,
        password,
        codeRevealed && twoFactorCode.trim().length > 0 ? twoFactorCode.trim() : undefined,
      );
      if (isStepUpTwoFactorChallenge(result)) {
        setCodeRevealed(true);
        setError(result.error && result.error.trim().length > 0 ? result.error : TWO_FACTOR_HINT);
        return;
      }
      clearSecrets();
      onRetry?.();
    } catch (thrown) {
      setError(
        thrown instanceof Error && thrown.message.trim().length > 0
          ? thrown.message
          : GENERIC_FAILURE,
      );
    } finally {
      setBusy(false);
    }
  };

  const form = isAutoBootstrapAction(action);
  const recoveryFallback = onRecover ? (
    <div className={styles.recoveryFallback}>
      <p className={styles.hint}>{NO_SECOND_DEVICE_HINT}</p>
      <button
        type="button"
        className={styles.linkButton}
        onClick={onRecover}
        disabled={busy || recoveryBusy}
      >
        {RECOVER_ACCESS_ACTION}
      </button>
    </div>
  ) : null;
  const statusText =
    action === "wait" || action === "frozen" ? STATUS_TEXT[action] : null;

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="Закрыть"
        onClick={onClose}
        disabled={busy || recoveryBusy}
      />
      <div className={styles.layer} role="presentation">
        <div className={styles.dialog} role="dialog" aria-modal aria-labelledby={titleId}>
          <div className={styles.header}>
            <h2 id={titleId} className={styles.title}>
              Обновление шифрования сообщений
            </h2>
          </div>
          {action === "recovery-required" ? (
            <V2BootstrapRecoveryForm
              ownerUserUuid={ownerUserUuid}
              onClose={onClose}
              onCompleted={onCompleted}
              onBusyChange={setRecoveryBusy}
            />
          ) : action === "provision-password" ? (
            <form className={styles.body} onSubmit={onProvisionPasswordSubmit}>
              <p className={styles.text}>
                {passwordPurpose === "bootstrap" ? BOOTSTRAP_PASSWORD_TEXT : RESTORE_PASSWORD_TEXT}
              </p>
              <div className={styles.field}>
                <label className={styles.label} htmlFor={passwordId}>
                  Пароль аккаунта
                </label>
                <input
                  id={passwordId}
                  type="password"
                  className={styles.input}
                  value={password}
                  disabled={busy}
                  autoFocus
                  autoComplete="current-password"
                  onChange={(event) => {
                    setPassword(event.target.value);
                    if (error) setError(null);
                  }}
                />
              </div>
              {error ? (
                <p className={styles.error} role="alert">
                  {error}
                </p>
              ) : null}
              <div className={styles.actions}>
                <button
                  type="button"
                  className={styles.btnGhost}
                  onClick={onClose}
                  disabled={busy}
                >
                  Позже
                </button>
                <button type="submit" className={styles.btnPrimary} disabled={busy}>
                  Продолжить
                </button>
              </div>
            </form>
          ) : form ? (
            <form className={styles.body} onSubmit={onAutoBootstrapSubmit}>
              <p id={dataLossId} className={styles.text}>
                {DATA_LOSS_TEXT}
              </p>
              {(action === "bootstrap-step-up" && needsPassword) ||
              action === "bootstrap-new" ? (
                <div className={styles.field}>
                  <label className={styles.label} htmlFor={passwordId}>
                    Пароль аккаунта
                  </label>
                  <input
                    id={passwordId}
                    type="password"
                    className={styles.input}
                    value={password}
                    disabled={busy}
                    autoFocus
                    autoComplete="current-password"
                    onChange={(event) => {
                      setPassword(event.target.value);
                      if (error) setError(null);
                    }}
                  />
                </div>
              ) : null}
              {action === "bootstrap-step-up" && codeRevealed ? (
                <div className={styles.field}>
                  <label className={styles.label} htmlFor={codeId}>
                    Код из приложения
                  </label>
                  <input
                    id={codeId}
                    type="text"
                    className={styles.input}
                    value={twoFactorCode}
                    disabled={busy}
                    autoFocus
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    onChange={(event) => {
                      setTwoFactorCode(event.target.value);
                      if (error) setError(null);
                    }}
                  />
                </div>
              ) : null}
              <p className={styles.hint}>{AUTO_PASSPHRASE_HINT}</p>
              <div className={styles.consent}>
                <input
                  id={dataLossConfirmId}
                  type="checkbox"
                  className={styles.checkbox}
                  checked={dataLossAcknowledged}
                  disabled={busy}
                  required
                  aria-describedby={dataLossId}
                  onChange={(event) => {
                    setDataLossAcknowledged(event.target.checked);
                    if (error) setError(null);
                  }}
                />
                <label className={styles.consentLabel} htmlFor={dataLossConfirmId}>
                  Я понимаю, что старые сообщения будут недоступны
                </label>
              </div>
              {error ? (
                <p className={styles.error} role="alert">
                  {error}
                </p>
              ) : null}
              <div className={styles.actions}>
                <button
                  type="button"
                  className={styles.btnGhost}
                  onClick={onClose}
                  disabled={busy}
                >
                  Позже
                </button>
                <button type="submit" className={styles.btnPrimary} disabled={busy}>
                  {busy ? "Обновляем…" : "Обновить шифрование"}
                </button>
              </div>
            </form>
          ) : action === "enroll-step-up" ? (
            <form className={styles.body} onSubmit={onEnrollStepUpSubmit}>
              <p className={styles.text}>{ENROLL_STEP_UP_TEXT}</p>
              <div className={styles.field}>
                <label className={styles.label} htmlFor={passwordId}>
                  Пароль аккаунта
                </label>
                <input
                  id={passwordId}
                  type="password"
                  className={styles.input}
                  value={password}
                  disabled={busy}
                  autoFocus
                  autoComplete="current-password"
                  onChange={(event) => {
                    setPassword(event.target.value);
                    if (error) setError(null);
                  }}
                />
              </div>
              {codeRevealed ? (
                <div className={styles.field}>
                  <label className={styles.label} htmlFor={codeId}>
                    Код из приложения
                  </label>
                  <input
                    id={codeId}
                    type="text"
                    className={styles.input}
                    value={twoFactorCode}
                    disabled={busy}
                    autoFocus
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    onChange={(event) => {
                      setTwoFactorCode(event.target.value);
                      if (error) setError(null);
                    }}
                  />
                </div>
              ) : null}
              {error ? (
                <p className={styles.error} role="alert">
                  {error}
                </p>
              ) : null}
              <div className={styles.actions}>
                <button
                  type="button"
                  className={styles.btnGhost}
                  onClick={onClose}
                  disabled={busy}
                >
                  Позже
                </button>
                <button type="submit" className={styles.btnPrimary} disabled={busy}>
                  {busy ? "Проверяем…" : "Подтвердить устройство"}
                </button>
              </div>
              {recoveryFallback}
            </form>
          ) : action === "awaiting-device" ? (
            <div className={styles.body}>
              <p className={styles.text}>{AWAITING_DEVICE_TEXT}</p>
              {error ? (
                <p className={styles.error} role="alert">
                  {error}
                </p>
              ) : null}
              <div className={styles.actions}>
                <button type="button" className={styles.btnGhost} onClick={onClose}>
                  Позже
                </button>
                <button type="button" className={styles.btnPrimary} onClick={onRetry}>
                  Проверить
                </button>
              </div>
              {recoveryFallback}
            </div>
          ) : action === "provisioning" ? (
            <div className={styles.body}>
              <p className={styles.text}>{PROVISIONING_TEXT}</p>
              <div className={styles.actions}>
                <button type="button" className={styles.btnGhost} onClick={onClose}>
                  Позже
                </button>
              </div>
            </div>
          ) : action === "provisioning-error" ? (
            <div className={styles.body}>
              <p className={styles.text}>{errorMessage ?? GENERIC_FAILURE}</p>
              {error ? (
                <p className={styles.error} role="alert">
                  {error}
                </p>
              ) : null}
              <div className={styles.actions}>
                <button type="button" className={styles.btnGhost} onClick={onClose}>
                  Позже
                </button>
                <button type="button" className={styles.btnPrimary} onClick={onRetry}>
                  Повторить
                </button>
              </div>
              {recoveryFallback}
            </div>
          ) : (
            <div className={styles.body}>
              <p className={styles.text}>{statusText}</p>
              <div className={styles.actions}>
                <button type="button" className={styles.btnGhost} onClick={onClose} disabled={busy}>
                  Позже
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
