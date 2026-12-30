"use client";

/**
 * 1:1 safety number (documents/fscp/FSCP.md §Safety number, compliance item 6): both clients must
 * show the same 64 hex characters for the same inputs; the check is out-of-band. The number is
 * computed by the wasm facade instead of the TypeScript crypto.
 *
 * The v2 number (128 hex, both `(userUuid, keyEpochId, Ed25519, ML-DSA-65)` identity pairs) wins
 * whenever the peer identity is available; v1 stays as the fallback while only the TOFU Ed25519
 * key is known. Identity keys: the viewer's v2 identity comes from the local device bundle (the
 * v1 signing key from the facade profile summary); the peer's identity is TOFU from the last
 * successfully opened inbound wire. Before the first inbound message the session is not `ready`
 * and the modal shows a hint.
 */

import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  dmConversationUuid,
  formatSafetyNumberGroups,
  safetyNumber as computeSafetyNumber,
  safetyNumberV2,
  type SafetyNumberV2Identity,
} from "@/lib/fscp/facade";
import styles from "./messages.module.css";

type MessagesSafetyNumberModalProps = {
  open: boolean;
  closing: boolean;
  peerDisplayName: string;
  viewerUserUuid: string;
  peerUserUuid: string;
  /** Whether local E2E keys are available on this device; gates the hint, not the number. */
  keysReady: boolean;
  /** Peer Ed25519 key from the last opened inbound wire; null until the session is ready. */
  peerIdentityPublicKeyBase64Url: string | null;
  /** Full v2 peer identity from the newest applicable inbound wire; preferred over v1 when set. */
  peerV2Identity: SafetyNumberV2Identity | null;
  /** Own v2 identity from the local device bundle; null when this device has no bundled material. */
  loadViewerV2Identity: () => Promise<SafetyNumberV2Identity | null>;
  onClose: () => void;
};

type SafetyNumberState = Readonly<{ hex: string | null; error: string | null }>;

export function MessagesSafetyNumberModal({
  open,
  closing,
  peerDisplayName,
  viewerUserUuid,
  peerUserUuid,
  keysReady,
  peerIdentityPublicKeyBase64Url,
  peerV2Identity,
  loadViewerV2Identity,
  onClose,
}: MessagesSafetyNumberModalProps) {
  const titleId = useId();
  const descriptionId = useId();
  const closeRef = useRef<HTMLButtonElement>(null);
  const [copied, setCopied] = useState(false);
  const [safetyNumber, setSafetyNumber] = useState<SafetyNumberState>({ hex: null, error: null });

  const conversationUuid = useMemo(
    () => (viewerUserUuid && peerUserUuid ? dmConversationUuid(viewerUserUuid, peerUserUuid) : ""),
    [peerUserUuid, viewerUserUuid],
  );

  const close = useCallback(() => {
    setCopied(false);
    onClose();
  }, [onClose]);

  useEffect(() => {
    if (!open || closing) return;
    closeRef.current?.focus();
  }, [closing, open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [close, open]);

  useEffect(() => {
    if (!open || !keysReady || !conversationUuid) {
      setSafetyNumber({ hex: null, error: null });
      return;
    }
    if (peerV2Identity === null && !peerIdentityPublicKeyBase64Url) {
      setSafetyNumber({ hex: null, error: null });
      return;
    }
    let cancelled = false;
    setSafetyNumber({ hex: null, error: null });
    void (async () => {
      if (peerV2Identity !== null) {
        const viewer = await loadViewerV2Identity();
        if (cancelled) return;
        if (viewer === null) {
          setSafetyNumber({ hex: null, error: "Не удалось получить ключи этого устройства." });
          return;
        }
        const hex = await safetyNumberV2({ conversationUuid, first: viewer, second: peerV2Identity });
        if (!cancelled) setSafetyNumber({ hex, error: null });
        return;
      }
      if (!peerIdentityPublicKeyBase64Url) return;
      const hex = await computeSafetyNumber({
        ownerUserUuid: viewerUserUuid,
        conversationUuid,
        peerIdentityPublicKeyBase64Url,
      });
      if (!cancelled) setSafetyNumber({ hex, error: null });
    })().catch((error: unknown) => {
      if (cancelled) return;
      setSafetyNumber({
        hex: null,
        error:
          error instanceof Error && error.message.trim()
            ? error.message
            : "Не удалось вычислить safety number.",
      });
    });
    return () => {
      cancelled = true;
    };
  }, [
    conversationUuid,
    keysReady,
    loadViewerV2Identity,
    open,
    peerIdentityPublicKeyBase64Url,
    peerV2Identity,
    viewerUserUuid,
  ]);

  if (!open) return null;

  const name = peerDisplayName.trim() || "собеседником";
  const notReady = !peerIdentityPublicKeyBase64Url && peerV2Identity === null;
  const hex = safetyNumber.hex;
  const groups = hex ? formatSafetyNumberGroups(hex) : null;

  return (
    <>
      <div
        className={`${styles.messagesDeleteModalBackdrop}${closing ? ` ${styles.messagesDeleteModalBackdropClosing}` : ""}`}
        onClick={close}
        aria-hidden
      />
      <div className={styles.messagesDeleteModal} role="presentation">
        <div
          className={`${styles.messagesDeleteModalDialog}${closing ? ` ${styles.messagesDeleteModalDialogClosing}` : ""}`}
          role="dialog"
          aria-modal
          aria-labelledby={titleId}
          aria-describedby={descriptionId}
          onClick={(e) => e.stopPropagation()}
        >
          <div className={styles.messagesDeleteModalHeader}>
            <h2 id={titleId} className={styles.messagesDeleteModalTitle}>
              Проверка шифрования
            </h2>
            <button
              type="button"
              className={styles.messagesDeleteModalClose}
              onClick={close}
              ref={closeRef}
              aria-label="Закрыть"
            >
              &times;
            </button>
          </div>
          <div className={styles.messagesDeleteModalBody}>
            <p id={descriptionId} className={styles.messagesDeleteModalText}>
              Сравните этот код с {name} по другому каналу (лично или голосом). Совпадение
              подтверждает, что переписку шифруют именно ваши устройства и никто не подменил ключи.
            </p>
            {!keysReady ? (
              <p className={styles.messagesSafetyNumberHint}>
                E2E-ключи на этом устройстве ещё не разблокированы.
              </p>
            ) : notReady ? (
              <p className={styles.messagesSafetyNumberHint}>
                Код появится после первого расшифрованного сообщения от {name} — ключ собеседника
                ещё не получен.
              </p>
            ) : safetyNumber.error ? (
              <p className={styles.messagesDeleteModalError} role="alert">
                {safetyNumber.error}
              </p>
            ) : groups ? (
              <div className={styles.messagesSafetyNumberGrid} aria-label="Safety number">
                {groups.map((g, i) => (
                  <span key={i} className={styles.messagesSafetyNumberGroup}>
                    {g}
                  </span>
                ))}
              </div>
            ) : (
              <p className={styles.messagesSafetyNumberHint}>Вычисление…</p>
            )}
          </div>
          <div className={styles.messagesDeleteModalActions}>
            {hex ? (
              <button
                type="button"
                className={styles.messagesDeleteModalBtnCancel}
                onClick={() => {
                  const write = navigator.clipboard?.writeText(hex);
                  if (!write) return;
                  void write
                    .then(() => {
                      setCopied(true);
                      window.setTimeout(() => setCopied(false), 1500);
                    })
                    .catch(() => setCopied(false));
                }}
                aria-live="polite"
              >
                {copied ? "Скопировано" : "Скопировать"}
              </button>
            ) : null}
            <button type="button" className={styles.messagesDeleteModalBtnCancel} onClick={close}>
              Закрыть
            </button>
          </div>
        </div>
      </div>
    </>
  );
}
