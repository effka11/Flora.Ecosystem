"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { sharedPresenceStore } from "@flora/client-core/presence";
import { profilePathFromUsername } from "@/app/_dashboard/user_display";
import { FloraAvatar } from "@/app/_shared/flora_avatar";
import { PeopleRowActions, type PeopleRowUser } from "./people_row_actions";
import styles from "./people.module.css";

type PeopleListRowProps = {
  user: PeopleRowUser;
  isSubscribed: boolean;
  actionAnimEpoch: number;
  onToggleSubscribe: () => void;
  /** §User Controls (FIRA-P): «не интересно» — только в рекомендациях. */
  onDismiss?: () => void;
};

export function PeopleListRow({
  user,
  isSubscribed,
  actionAnimEpoch,
  onToggleSubscribe,
  onDismiss,
}: PeopleListRowProps) {
  const [presenceTick, setPresenceTick] = useState(0);
  useEffect(() => sharedPresenceStore.subscribe(() => setPresenceTick((n) => n + 1)), []);

  const overlay = user.userUuid
    ? sharedPresenceStore.overlayOnline(user.userUuid, user.isOnline ?? false, user.lastSeenAt)
    : { isOnline: false, lastSeenAt: user.lastSeenAt ?? null };
  void presenceTick;

  return (
    <li className={styles.item}>
      <Link href={profilePathFromUsername(user.username)} className={styles.userMain}>
        <span className={styles.avatarWrap}>
          <FloraAvatar
            plain
            avatarUuid={user.avatarUuid}
            displayName={user.displayName}
            username={user.username}
            seed={user.id}
            accountBlocked={user.accountBlocked}
            className={styles.avatar}
          />
          <span
            className={`${styles.onlineBadge}${overlay.isOnline ? ` ${styles.onlineBadgeVisible}` : ""}`}
            aria-hidden
          />
        </span>
        <div className={styles.userBody}>
          <span className={styles.userPrimaryLine}>
            <span className={styles.displayName}>{user.displayName}</span>
            <span className={styles.userName}>{user.username}</span>
          </span>
          <span className={styles.userSecondaryLine}>
            <strong className={styles.followersCountValue}>{user.followers.toLocaleString("ru-RU")}</strong>
            <span>подписчиков</span>
          </span>
        </div>
      </Link>
      <PeopleRowActions
        user={user}
        isSubscribed={isSubscribed}
        actionAnimEpoch={actionAnimEpoch}
        onToggleSubscribe={onToggleSubscribe}
        onDismiss={onDismiss}
      />
    </li>
  );
}
