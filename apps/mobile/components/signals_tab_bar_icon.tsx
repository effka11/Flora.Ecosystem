import { TabBarIconWithBadge } from "@/components/tab_bar_icon_with_badge";
import { useTabBadges } from "@/lib/use_tab_badges";
import type { ReactNode } from "react";

type BadgeKey = "messagesUnread" | "notificationsUnread";

type Props = {
  badgeKey: BadgeKey;
  children: ReactNode;
};

export function SignalsTabBarIcon({ badgeKey, children }: Props) {
  const badges = useTabBadges();
  return <TabBarIconWithBadge badge={badges[badgeKey]}>{children}</TabBarIconWithBadge>;
}
