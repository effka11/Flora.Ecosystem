"use client";

import {
  fscpStatusNeedsPassword,
  useCurrentUser,
} from "@/app/_dashboard/current_user_context";
import styles from "./fscp_mobile_backup_callout.module.css";

export function FscpMobileBackupCallout() {
  const { fscpReady, fscpBootstrapLoading, fscpStatus, openFscpUnlock } = useCurrentUser();

  if (fscpBootstrapLoading) {
    return null;
  }

  // Нет локальных ключей и статус требует пароля → inline-восстановление (не редирект в /login).
  if (!fscpReady) {
    if (!fscpStatusNeedsPassword(fscpStatus)) return null;
    return (
      <div className={styles.banner} role="status">
        <p className={styles.text}>
          На этом устройстве нет ключей шифрования сообщений.{" "}
          <button type="button" className={styles.linkButton} onClick={openFscpUnlock}>
            Ввести пароль
          </button>{" "}
          для восстановления.
        </p>
      </div>
    );
  }

  return null;
}
