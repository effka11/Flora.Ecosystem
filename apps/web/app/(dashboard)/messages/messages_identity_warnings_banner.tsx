"use client";

import type { FscpV2IdentityWarning } from "@/lib/fscp/v2_facade";
import { identityWarningKey, identityWarningText } from "./messages_identity_warnings";
import styles from "./messages.module.css";

type MessagesIdentityWarningsBannerProps = {
  warnings: readonly FscpV2IdentityWarning[];
  peerDisplayName: string;
  onDismiss: (warning: FscpV2IdentityWarning) => void;
  /** Opens the existing safety-number modal of the same peer; omitted when no peer is resolved. */
  onVerify?: () => void;
};

/** Two notices already cover a device change plus a first contact without crowding the thread. */
const VISIBLE_WARNING_LIMIT = 2;

/**
 * In-flow sender-identity alerts of the open DM.
 *
 * The text never names a UUID or a raw error: it only tells the user that the peer key is new or
 * changed and that the safety number must be compared out-of-band.
 */
export function MessagesIdentityWarningsBanner({
  warnings,
  peerDisplayName,
  onDismiss,
  onVerify,
}: MessagesIdentityWarningsBannerProps) {
  if (warnings.length === 0) return null;
  return (
    <>
      {warnings.slice(0, VISIBLE_WARNING_LIMIT).map((warning) => (
        <div
          key={identityWarningKey(warning)}
          className={styles.messagesIdentityWarning}
          role="alert"
        >
          <p className={styles.messagesIdentityWarningText}>
            {identityWarningText(warning.kind, peerDisplayName)}
          </p>
          {onVerify ? (
            <button
              type="button"
              className={styles.messagesIdentityWarningAction}
              onClick={onVerify}
            >
              Проверить код
            </button>
          ) : null}
          <button
            type="button"
            className={styles.messagesIdentityWarningDismiss}
            aria-label="Скрыть предупреждение"
            onClick={() => onDismiss(warning)}
          >
            <svg
              width="var(--flora-sPx-14)"
              height="var(--flora-sPx-14)"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              aria-hidden
            >
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>
      ))}
    </>
  );
}
