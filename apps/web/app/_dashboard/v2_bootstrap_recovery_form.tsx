"use client";

import { useId, useState, type FormEvent } from "react";
import { isTwoFactorChallenge } from "@/lib/auth";
import {
  bootstrapAfterAccountRecovery,
  completeAccountRecoveryOrConfirmLogin,
  loginV2AccountRecovery,
  startV2AccountRecovery,
  verifyV2AccountRecoveryCode,
} from "@/lib/fscp/v2_bootstrap_recovery";
import { getOrCreateV2DeviceUuid } from "@/lib/fscp/v2_device_identity";
import { msgGetE2EState } from "@/lib/messaging_api";
import {
  ACKNOWLEDGEMENT_REQUIRED,
  DATA_LOSS_TEXT,
  EMAIL_REQUIRED,
  GENERIC_FAILURE,
  PASSPHRASE_HINT,
  PASSPHRASE_MISMATCH,
  PASSPHRASE_REQUIRED,
  RECOVERY_CODE_REQUIRED,
  RECOVERY_PASSWORD_MISMATCH,
  RECOVERY_PASSWORD_REQUIRED,
  RECOVERY_PASSWORD_TOO_SHORT,
  RECOVERY_SESSION_INVALID,
  RECOVERY_STATE_UNSUPPORTED,
  TWO_FACTOR_HINT,
  v2BootstrapRejectedMessage,
} from "./v2_bootstrap_copy";
import styles from "./v2_bootstrap_modal.module.css";

type Step = "email" | "code";

type Props = {
  ownerUserUuid: string;
  onClose: () => void;
  onCompleted: () => void;
  /** Reports an in-flight recovery step so the host dialog can block dismiss. */
  onBusyChange?: (busy: boolean) => void;
  /** Test seam for the static render; production always starts on the email step. */
  initialStep?: Step;
};

const INTRO_TEXT =
  "Подтвердите доступ к аккаунту. Мы отправим код на email и попросим задать новый пароль.";

const DEV_CODE_HINT = "Тестовый режим: код из письма подставлен автоматически.";

/**
 * A message safe to show: the fallback replaces an empty one or one that repeats a secret this form
 * holds. Secrets never reach an alert paragraph.
 */
function safeMessage(
  raw: string | null | undefined,
  fallback: string,
  secrets: readonly string[],
): string {
  const message = raw?.trim() ?? "";
  if (message.length === 0) return fallback;
  return secrets.some((secret) => secret.length > 0 && message.includes(secret))
    ? fallback
    : message;
}

function safeThrownMessage(thrown: unknown, secrets: readonly string[]): string {
  return safeMessage(thrown instanceof Error ? thrown.message : null, GENERIC_FAILURE, secrets);
}

/**
 * Two-step account recovery of the v2 bootstrap gate (`FCS2-5a`, web slice 62b).
 *
 * Replaces the staged `recovery-required` status: starts the v1 password reset, verifies the code,
 * sets the new password, logs in on the fresh session and hands the issued completion token to
 * {@link bootstrapAfterAccountRecovery}. The completion token, the code, both passwords and the
 * passphrase live in component state only: nothing is logged, persisted or built into an error
 * text, and every secret is dropped on success, close and step change.
 */
export function V2BootstrapRecoveryForm({
  ownerUserUuid,
  onClose,
  onCompleted,
  onBusyChange,
  initialStep = "email",
}: Props) {
  const emailId = useId();
  const dataLossId = useId();
  const acknowledgementId = useId();
  const codeId = useId();
  const newPasswordId = useId();
  const passwordConfirmationId = useId();
  const passphraseId = useId();
  const passphraseConfirmationId = useId();
  const twoFactorId = useId();

  const [step, setStep] = useState<Step>(initialStep);
  const [email, setEmail] = useState("");
  const [resetToken, setResetToken] = useState("");
  const [completionToken, setCompletionToken] = useState("");
  const [passwordCompleted, setPasswordCompleted] = useState(false);
  const [code, setCode] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [passwordConfirmation, setPasswordConfirmation] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [passphraseConfirmation, setPassphraseConfirmation] = useState("");
  const [acknowledged, setAcknowledged] = useState(false);
  const [twoFactorRequired, setTwoFactorRequired] = useState(false);
  const [twoFactorCode, setTwoFactorCode] = useState("");
  const [devCodeHint, setDevCodeHint] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const clearSecrets = () => {
    setResetToken("");
    setCompletionToken("");
    setPasswordCompleted(false);
    setCode("");
    setNewPassword("");
    setPasswordConfirmation("");
    setPassphrase("");
    setPassphraseConfirmation("");
    setTwoFactorRequired(false);
    setTwoFactorCode("");
    setDevCodeHint(null);
    setAcknowledged(false);
  };

  const close = () => {
    clearSecrets();
    onClose();
  };

  const onEmailSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const address = email.trim();
    if (address.length === 0 || !address.includes("@")) {
      setError(EMAIL_REQUIRED);
      return;
    }

    setBusy(true);
    onBusyChange?.(true);
    setError(null);
    try {
      const started = await startV2AccountRecovery(address);
      setEmail(address);
      // A fresh start invalidates any secret an earlier code step may have left.
      setCompletionToken("");
      setPasswordCompleted(false);
      setNewPassword("");
      setPasswordConfirmation("");
      setPassphrase("");
      setPassphraseConfirmation("");
      setAcknowledged(false);
      setTwoFactorRequired(false);
      setTwoFactorCode("");
      setResetToken(started.resetToken);
      setCode(started.devVerificationCode ?? "");
      setDevCodeHint(started.devVerificationCode ? DEV_CODE_HINT : null);
      setStep("code");
    } catch (thrown) {
      setError(safeThrownMessage(thrown, []));
    } finally {
      setBusy(false);
      onBusyChange?.(false);
    }
  };

  const onCodeSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    if (code.trim().length === 0) {
      setError(RECOVERY_CODE_REQUIRED);
      return;
    }
    if (newPassword.trim().length === 0) {
      setError(RECOVERY_PASSWORD_REQUIRED);
      return;
    }
    if ([...newPassword].length < 8) {
      setError(RECOVERY_PASSWORD_TOO_SHORT);
      return;
    }
    if (passwordConfirmation !== newPassword) {
      setError(RECOVERY_PASSWORD_MISMATCH);
      return;
    }
    if (passphrase.trim().length === 0) {
      setError(PASSPHRASE_REQUIRED);
      return;
    }
    if (passphraseConfirmation !== passphrase) {
      setError(PASSPHRASE_MISMATCH);
      return;
    }
    if (!acknowledged) {
      setError(ACKNOWLEDGEMENT_REQUIRED);
      return;
    }

    const secrets = [
      code,
      newPassword,
      passwordConfirmation,
      passphrase,
      passphraseConfirmation,
      resetToken,
      completionToken,
      twoFactorCode,
    ];

    setBusy(true);
    onBusyChange?.(true);
    setError(null);
    try {
      // The code is exchanged once; a completion failure retries only the password step.
      let sessionToken = completionToken;
      if (sessionToken.length === 0) {
        const verified = await verifyV2AccountRecoveryCode(resetToken, code);
        sessionToken = verified.completionToken;
        setCompletionToken(sessionToken);
      }
      // A lost completion response still proves the password change when the new password logs in.
      let sessionOpened = false;
      if (!passwordCompleted) {
        const completion = await completeAccountRecoveryOrConfirmLogin(
          email,
          sessionToken,
          newPassword,
        );
        setPasswordCompleted(true);
        if (completion.status === "completed-with-2fa") {
          setTwoFactorRequired(true);
          setError(safeMessage(completion.challenge.error, TWO_FACTOR_HINT, secrets));
          return;
        }
        sessionOpened = completion.status === "completed-with-login";
      }

      if (!sessionOpened) {
        const attempt = await loginV2AccountRecovery(
          email,
          newPassword,
          twoFactorRequired ? twoFactorCode : undefined,
        );
        if (isTwoFactorChallenge(attempt)) {
          setTwoFactorRequired(true);
          setError(safeMessage(attempt.error, TWO_FACTOR_HINT, secrets));
          return;
        }
      }

      const e2e = await msgGetE2EState();
      if (e2e.state !== "locked" && e2e.state !== "active_new_epoch") {
        setError(RECOVERY_STATE_UNSUPPORTED);
        return;
      }

      const result = await bootstrapAfterAccountRecovery({
        state: e2e.state,
        ownerUserUuid,
        deviceUuid: getOrCreateV2DeviceUuid(),
        passphrase,
        uxConfirmationId: crypto.randomUUID(),
        accountRecoverySessionId: sessionToken,
      });

      switch (result.status) {
        case "bootstrapped":
          clearSecrets();
          onCompleted();
          return;
        case "rejected":
          setError(v2BootstrapRejectedMessage(result.code));
          return;
        case "requiresTwoFactor":
          // The recovery path never issues a step-up challenge; only the login step gates 2FA.
          setError(safeMessage(result.error, GENERIC_FAILURE, secrets));
          return;
        case "recovery-required":
          setError(RECOVERY_SESSION_INVALID);
          return;
        case "unsupported-state":
          setError(RECOVERY_STATE_UNSUPPORTED);
          return;
        case "invalid-input":
          setError(safeMessage(result.error, GENERIC_FAILURE, secrets));
          return;
      }
    } catch (thrown) {
      setError(safeThrownMessage(thrown, secrets));
    } finally {
      setBusy(false);
      onBusyChange?.(false);
    }
  };

  if (step === "email") {
    return (
      <form className={styles.body} onSubmit={onEmailSubmit}>
        <p className={styles.text}>{INTRO_TEXT}</p>
        <div className={styles.field}>
          <label className={styles.label} htmlFor={emailId}>
            Email
          </label>
          <input
            id={emailId}
            type="email"
            className={styles.input}
            value={email}
            disabled={busy}
            required
            autoFocus
            autoComplete="email"
            onChange={(event) => {
              setEmail(event.target.value);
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
          <button type="button" className={styles.btnGhost} onClick={close} disabled={busy}>
            Позже
          </button>
          <button type="submit" className={styles.btnPrimary} disabled={busy}>
            {busy ? "Отправляем…" : "Получить код"}
          </button>
        </div>
      </form>
    );
  }

  return (
    <form className={styles.body} onSubmit={onCodeSubmit}>
      <p id={dataLossId} className={styles.text}>
        {DATA_LOSS_TEXT}
      </p>
      <div className={styles.field}>
        <label className={styles.label} htmlFor={codeId}>
          Код из сообщения
        </label>
        <input
          id={codeId}
          type="text"
          className={styles.input}
          value={code}
          disabled={busy || passwordCompleted}
          autoFocus
          inputMode="numeric"
          autoComplete="one-time-code"
          onChange={(event) => {
            setCode(event.target.value);
            if (error) setError(null);
          }}
        />
      </div>
      {devCodeHint ? <p className={styles.hint}>{devCodeHint}</p> : null}
      <div className={styles.field}>
        <label className={styles.label} htmlFor={newPasswordId}>
          Новый пароль
        </label>
        <input
          id={newPasswordId}
          type="password"
          className={styles.input}
          value={newPassword}
          disabled={busy || passwordCompleted}
          autoComplete="new-password"
          onChange={(event) => {
            setNewPassword(event.target.value);
            if (error) setError(null);
          }}
        />
      </div>
      <div className={styles.field}>
        <label className={styles.label} htmlFor={passwordConfirmationId}>
          Повторите новый пароль
        </label>
        <input
          id={passwordConfirmationId}
          type="password"
          className={styles.input}
          value={passwordConfirmation}
          disabled={busy || passwordCompleted}
          autoComplete="new-password"
          onChange={(event) => {
            setPasswordConfirmation(event.target.value);
            if (error) setError(null);
          }}
        />
      </div>
      <div className={styles.field}>
        <label className={styles.label} htmlFor={passphraseId}>
          Парольная фраза
        </label>
        <input
          id={passphraseId}
          type="password"
          className={styles.input}
          value={passphrase}
          disabled={busy}
          autoComplete="new-password"
          onChange={(event) => {
            setPassphrase(event.target.value);
            if (error) setError(null);
          }}
        />
      </div>
      <div className={styles.field}>
        <label className={styles.label} htmlFor={passphraseConfirmationId}>
          Повторите парольную фразу
        </label>
        <input
          id={passphraseConfirmationId}
          type="password"
          className={styles.input}
          value={passphraseConfirmation}
          disabled={busy}
          autoComplete="new-password"
          onChange={(event) => {
            setPassphraseConfirmation(event.target.value);
            if (error) setError(null);
          }}
        />
      </div>
      {twoFactorRequired ? (
        <div className={styles.field}>
          <label className={styles.label} htmlFor={twoFactorId}>
            Код из приложения
          </label>
          <input
            id={twoFactorId}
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
      <p className={styles.hint}>{PASSPHRASE_HINT}</p>
      <div className={styles.consent}>
        <input
          id={acknowledgementId}
          type="checkbox"
          className={styles.checkbox}
          checked={acknowledged}
          disabled={busy}
          required
          aria-describedby={dataLossId}
          onChange={(event) => {
            setAcknowledged(event.target.checked);
            if (error) setError(null);
          }}
        />
        <label className={styles.consentLabel} htmlFor={acknowledgementId}>
          Я понимаю, что старые сообщения будут недоступны
        </label>
      </div>
      {error ? (
        <p className={styles.error} role="alert">
          {error}
        </p>
      ) : null}
      <div className={styles.actions}>
        <button type="button" className={styles.btnGhost} onClick={close} disabled={busy}>
          Позже
        </button>
        <button type="submit" className={styles.btnPrimary} disabled={busy}>
          {busy ? "Восстанавливаем…" : "Восстановить доступ"}
        </button>
      </div>
    </form>
  );
}
