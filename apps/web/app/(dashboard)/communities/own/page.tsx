"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import { useProtectedPage } from "@/app/_dashboard/use_protected_page";
import { communityHref } from "@/app/(dashboard)/communities/communities_seed";
import { communityListItemToRecord } from "@/app/(dashboard)/communities/community_profile";
import { CommunityNotFound } from "@/app/(dashboard)/communities/community_page_content";
import { apiListOwnedCommunities } from "@/lib/social_api";
import styles from "@/app/(dashboard)/profile/profile.module.css";

function CommunityOwnPageContent() {
  const router = useRouter();
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const list = await apiListOwnedCommunities();
        if (cancelled) return;
        const first = list[0];
        if (first) {
          router.replace(communityHref(communityListItemToRecord(first, "owned")));
          return;
        }
      } catch {
        /* not found */
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [router]);

  if (loading) return <section className={styles.page} />;
  return <CommunityNotFound />;
}

export default function CommunityOwnPage() {
  const { isClient, hasToken } = useProtectedPage();
  if (!isClient || !hasToken) return <div className={styles.page} />;
  return <CommunityOwnPageContent />;
}
