"use client";

import { useCallback, useState } from "react";
import { useRouter } from "next/navigation";
import { ApiRequestError } from "@/lib/auth";
import { apiDeleteCommunity } from "@/lib/social_api";
import { notifyOwnedCommunitiesChanged } from "@/app/(dashboard)/communities/owned_communities_events";
import { useCommunitySettings } from "./community_settings_context";
import styles from "@/app/(dashboard)/settings/settings.module.css";

export function CommunitySettingsDangerTab() {
  const router = useRouter();
  const { community, draft, discardChanges } = useCommunitySettings();
  const [confirmName, setConfirmName] = useState("");
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const confirmTarget = (draft.name.trim() || community.name).trim();
  const canDelete = confirmName.trim().length > 0 && confirmName.trim() === confirmTarget;

  const onDelete = useCallback(async () => {
    if (!canDelete || deleting) return;
    setError(null);
    setDeleting(true);
    try {
      await apiDeleteCommunity(community.communityId);
      discardChanges();
      notifyOwnedCommunitiesChanged();
      router.replace("/communities");
      router.refresh();
    } catch (e) {
      setError(e instanceof ApiRequestError || e instanceof Error ? e.message : "Не удалось удалить сообщество.");
      setDeleting(false);
    }
  }, [canDelete, community.communityId, deleting, discardChanges, router]);

  return (
    <div className={styles.tabContent}>
      <div className={styles.formSection}>
        <h3 className={styles.formSectionTitle}>Удаление сообщества</h3>
        <p className={styles.formHint}>
          Это действие необратимо. Все участники, посты и настройки сообщества будут удалены.
        </p>
        <div className={styles.formGroup}>
          <label className={styles.label} htmlFor="community-delete-confirm">
            Введите название сообщества для подтверждения
          </label>
          <input
            id="community-delete-confirm"
            type="text"
            className={styles.input}
            value={confirmName}
            placeholder={confirmTarget}
            autoComplete="off"
            onChange={(e) => {
              setError(null);
              setConfirmName(e.target.value);
            }}
          />
        </div>

        {error ? (
          <p className={styles.formFeedbackError} role="alert">
            {error}
          </p>
        ) : null}

        <div className={styles.formActions}>
          <button
            type="button"
            className={`${styles.btn} ${styles.btnDanger}`}
            disabled={!canDelete || deleting}
            onClick={() => void onDelete()}
          >
            {deleting ? "Удаление…" : "Удалить сообщество"}
          </button>
        </div>
      </div>
    </div>
  );
}
