"use client";

import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useCurrentUser } from "@/app/_dashboard/current_user_context";
import { ApiRequestError } from "@/lib/auth";
import {
  bootstrapPlaintextFromLocalMaterial,
  createRecoveryBackup,
} from "@/lib/fscp";
import { generateRecoveryPhrase } from "@/lib/fscp/facade";
import { RECOVERY_WORDLIST_ID } from "@flora/client-core/fscp";
import { msgGetRecoveryBackups, msgPutRecoveryBackup } from "@/lib/messaging_api";
import styles from "./settings.module.css";

type SettingsRecoveryPhraseModalProps = {
  open: boolean;
  closing: boolean;
  onClose: () => void;
};

export function SettingsRecoveryPhraseModal({ open, closing, onClose }: SettingsRecoveryPhraseModalProps) {
  const titleId = useId();
  const { me, fscpMaterial, fscpBootstrapLoading } = useCurrentUser();
  const [existingCount, setExistingCount] = useState(0);
  const [phrase, setPhrase] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [generating, setGenerating] = useState(false);
  const generationRef = useRef(0);
  const saveRef = useRef(0);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  const reset = useCallback(() => {
    generationRef.current += 1;
    saveRef.current += 1;
    setPhrase("");
    setConfirmed(false);
    setError(null);
    setSuccess(null);
    setBusy(false);
    setGenerating(false);
  }, []);

  const loadMeta = useCallback(async () => {
    try {
      const rows = await msgGetRecoveryBackups();
      setExistingCount(rows.length);
    } catch {
      setExistingCount(0);
    }
  }, []);

  useEffect(() => {
    if (!open) {
      reset();
      return;
    }
    void loadMeta();
  }, [open, reset, loadMeta]);

  const onGenerate = () => {
    const token = ++generationRef.current;
    setError(null);
    setSuccess(null);
    setConfirmed(false);
    setPhrase("");
    setGenerating(true);
    void generateRecoveryPhrase()
      .then((value) => {
        if (generationRef.current === token) setPhrase(value);
      })
      .catch(() => {
        if (generationRef.current === token) {
          setError("Не удалось сгенерировать фразу.");
        }
      })
      .finally(() => {
        if (generationRef.current === token) setGenerating(false);
      });
  };

  const onSave = async () => {
    if (generating) return;
    if (!me?.userUuid || !fscpMaterial) {
      setError("Ключи FSCP ещё не готовы. Откройте сообщения и повторите попытку.");
      return;
    }
    if (!phrase) {
      setError("Сначала сгенерируйте ключ-фразу.");
      return;
    }
    if (!confirmed) {
      setError("Подтвердите, что вы сохранили фразу в надёжном месте.");
      return;
    }

    setBusy(true);
    setError(null);
    setSuccess(null);
    const token = ++saveRef.current;
    try {
      const plaintext = await bootstrapPlaintextFromLocalMaterial(
        fscpMaterial.agreementPrivateKey,
        fscpMaterial.signingPrivateKey,
      );
      const recoveryKeyId = crypto.randomUUID();
      const recoveryRevision = existingCount + 1;
      const payload = await createRecoveryBackup({
        userUuid: me.userUuid,
        recoveryPhrase: phrase,
        plaintext,
        recoveryRevision,
        epochSetRevision: 1,
        recoveryKeyId,
        wordlistId: RECOVERY_WORDLIST_ID,
      });
      await msgPutRecoveryBackup(payload);
      if (saveRef.current !== token) return;
      setSuccess("Ключ-фраза сохранена на сервере в зашифрованном виде.");
      await loadMeta();
      if (saveRef.current !== token) return;
      setPhrase("");
      setConfirmed(false);
    } catch (e) {
      if (saveRef.current !== token) return;
      setError(
        e instanceof ApiRequestError || e instanceof Error
          ? e.message
          : "Не удалось сохранить резервную копию с ключ-фразой.",
      );
    } finally {
      if (saveRef.current === token) setBusy(false);
    }
  };

  if (!open) return null;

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
              Ключ-фраза восстановления
            </h2>
            <button type="button" className={styles.settingsConfirmModalClose} aria-label="Закрыть" onClick={onClose}>
              ×
            </button>
          </div>
          <div className={styles.settingsConfirmModalBody}>
            <p className={styles.settingsConfirmModalText}>
              12 слов для восстановления доступа к зашифрованным сообщениям. Храните фразу отдельно от пароля.
              {existingCount > 0 ? ` На сервере уже ${existingCount} резервных копий.` : ""}
            </p>
            {fscpBootstrapLoading ? <p className={styles.formHint}>Инициализация ключей FSCP…</p> : null}
            {phrase ? (
              <p className={styles.securityMonospaceBlock} role="status">
                {phrase}
              </p>
            ) : null}
            <div className={styles.securityPasswordActions}>
              <button type="button" className={`${styles.btn} ${styles.btnGhost}`} disabled={busy || generating} onClick={onGenerate}>
                {generating ? "Генерация…" : phrase ? "Сгенерировать заново" : "Сгенерировать фразу"}
              </button>
              {phrase ? (
                <label className={styles.securityCheckboxRow}>
                  <input
                    type="checkbox"
                    checked={confirmed}
                    disabled={busy || generating}
                    onChange={(e) => setConfirmed(e.target.checked)}
                  />
                  <span>Я записал(а) фразу в надёжном месте</span>
                </label>
              ) : null}
            </div>
            {phrase ? (
              <button
                type="button"
                className={`${styles.btn} ${styles.btnPrimary}`}
                disabled={busy || generating || !confirmed || fscpBootstrapLoading || !fscpMaterial}
                onClick={() => void onSave()}
              >
                {busy ? "Сохранение…" : "Сохранить на сервере"}
              </button>
            ) : null}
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
