"use client";

import { useEffect, useId, useState, type FormEvent } from "react";
import {
  submitV2Bootstrap,
  type V2BootstrapGateAction,
} from "@/lib/fscp/v2_bootstrap_gate";
import { getOrCreateV2DeviceUuid } from "@/lib/fscp/v2_device_identity";
import styles from "./v2_bootstrap_modal.module.css";

type Props = {
  open: boolean;
  action: Exclude<V2BootstrapGateAction, "none">;
  ownerUserUuid: string;
  onClose: () => void;
  onCompleted: () => void;
};

const GENERIC_FAILURE = "Не удалось обновить шифрование. Повторите попытку.";

const DATA_LOSS_TEXT =
  "Старые сообщения останутся зашифрованными прежним ключом и не будут доступны в новом шифровании.";

const PASSPHRASE_HINT =
  "Парольная фраза не сохраняется на сервере. Без неё восстановить доступ на новом устройстве нельзя.";

const TWO_FACTOR_HINT = "Введите код из приложения-аутентификатора.";

const STATUS_TEXT: Record<"recovery-required" | "wait" | "frozen", string> = {
  "recovery-required":
    "На этом устройстве нет ключей новой эпохи. Восстановление доступа появится в следующем обновлении.",
  wait: "Шифрование сообщений обновляется. Попробуйте позже.",
  frozen: "Аккаунт заморожен: сообщения временно недоступны.",
};

/** Russian message of one kernel rejection; the generic text covers codes this bridge does not know. */
function rejectedMessage(code: string): string {
  switch (code) {
    case "identityConflict":
      return "Новая эпоха уже создана на другом устройстве. Нужно восстановление доступа.";
    case "revisionConflict":
    case "epochMismatch":
      return "Состояние ключей изменилось. Перезагрузите страницу.";
    case "unsupportedVersion":
      return "Клиент устарел. Обновите страницу.";
    case "notAllowed":
      return "Сейчас обновление недоступно для этого аккаунта.";
    case "kdfNotAllowed":
      return "Не удалось создать резервную копию.";
    default:
      return GENERIC_FAILURE;
  }
}

function isFormAction(
  action: Exclude<V2BootstrapGateAction, "none">,
): action is "bootstrap-new" | "bootstrap-step-up" {
  return action === "bootstrap-new" || action === "bootstrap-step-up";
}

/**
 * FCS-2 v2 bootstrap gate dialog (`FCS2-5a`, web slice 60b).
 *
 * Props-only by design: the gate decides the action, this component renders it and reports back
 * through `onClose`/`onCompleted`. Credentials and the passphrase live in component state only;
 * nothing is logged, and no error text is built from them.
 */
export function V2BootstrapModal({ open, action, ownerUserUuid, onClose, onCompleted }: Props) {
  const titleId = useId();
  const passphraseId = useId();
  const confirmationId = useId();
  const passwordId = useId();
  const codeId = useId();

  const [passphrase, setPassphrase] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [password, setPassword] = useState("");
  const [twoFactorCode, setTwoFactorCode] = useState("");
  const [codeRevealed, setCodeRevealed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // A new open/action pair starts from empty fields; a closed dialog keeps nothing.
  useEffect(() => {
    setPassphrase("");
    setConfirmation("");
    setPassword("");
    setTwoFactorCode("");
    setCodeRevealed(false);
    setBusy(false);
    setError(null);
  }, [open, action]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || busy) return;
      onClose();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [open, busy, onClose]);

  if (!open) return null;

  const onPassphraseChange = (value: string) => {
    setPassphrase(value);
    if (error) setError(null);
  };

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    if (passphrase.trim().length === 0) {
      setError("Введите парольную фразу.");
      return;
    }
    if (confirmation !== passphrase) {
      setError("Парольные фразы не совпадают.");
      return;
    }
    if (action === "bootstrap-step-up" && password.trim().length === 0) {
      setError("Введите пароль.");
      return;
    }

    setBusy(true);
    setError(null);
    try {
      const result = await submitV2Bootstrap({
        state: action === "bootstrap-new" ? "not_initialized" : "active",
        ownerUserUuid,
        deviceUuid: getOrCreateV2DeviceUuid(),
        uxConfirmationId: crypto.randomUUID(),
        passphrase,
        ...(action === "bootstrap-step-up" ? { password } : {}),
        ...(action === "bootstrap-step-up" && codeRevealed && twoFactorCode.trim().length > 0
          ? { twoFactorCode }
          : {}),
      });

      switch (result.status) {
        case "bootstrapped":
          setPassphrase("");
          setPassword("");
          setTwoFactorCode("");
          onCompleted();
          return;
        case "requiresTwoFactor":
          setCodeRevealed(true);
          setError(result.error && result.error.trim().length > 0 ? result.error : TWO_FACTOR_HINT);
          return;
        case "rejected":
          if (result.code === "stepUpRequired") {
            setPassword("");
            setCodeRevealed(true);
            setError("Подтверждение устарело. Введите пароль аккаунта ещё раз.");
          } else {
            setError(rejectedMessage(result.code));
          }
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

  const form = isFormAction(action);
  const statusText = form ? null : STATUS_TEXT[action];

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="Закрыть"
        onClick={onClose}
        disabled={busy}
      />
      <div className={styles.layer} role="presentation">
        <div className={styles.dialog} role="dialog" aria-modal aria-labelledby={titleId}>
          <div className={styles.header}>
            <h2 id={titleId} className={styles.title}>
              Обновление шифрования сообщений
            </h2>
          </div>
          {form ? (
            <form className={styles.body} onSubmit={onSubmit}>
              <p className={styles.text}>{DATA_LOSS_TEXT}</p>
              {action === "bootstrap-step-up" ? (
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
                  autoFocus={action === "bootstrap-new"}
                  autoComplete="new-password"
                  onChange={(event) => onPassphraseChange(event.target.value)}
                />
              </div>
              <div className={styles.field}>
                <label className={styles.label} htmlFor={confirmationId}>
                  Повторите парольную фразу
                </label>
                <input
                  id={confirmationId}
                  type="password"
                  className={styles.input}
                  value={confirmation}
                  disabled={busy}
                  autoComplete="new-password"
                  onChange={(event) => {
                    setConfirmation(event.target.value);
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
              <p className={styles.hint}>{PASSPHRASE_HINT}</p>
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
