import type { ReactNode } from "react";
import { StyleSheet, Text, View } from "react-native";
import { liveGridStyles } from "@/lib/live_grid_styles";
import { useFloraTheme } from "@/lib/flora_theme_provider";
import { kegl, sPx } from "@/lib/flora_grid_runtime";
import { floraColors } from "@/lib/theme";

type Props = {
  badge?: number;
  children: ReactNode;
};

function formatBadge(count: number): string {
  if (count > 99) return "99+";
  return String(count);
}

export function TabBarIconWithBadge({ badge = 0, children }: Props) {
  // Бейдж берёт цвета из живой палитры — подписка на тему нужна здесь,
  // иконка подписывается сама.
  useFloraTheme();
  const showBadge = badge > 0;

  return (
    <View style={styles.wrap}>
      {children}
      {showBadge ? (
        <View style={styles.badge} accessibilityLabel={`Непрочитанных: ${badge > 99 ? 99 : badge}`}>
          <Text style={styles.badgeText}>{formatBadge(badge)}</Text>
        </View>
      ) : null}
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  wrap: {
    width: sPx(28),
    height: sPx(28),
    alignItems: "center",
    justifyContent: "center",
    overflow: "visible",
  },
  badge: {
    position: "absolute",
    top: -sPx(3),
    right: -sPx(8),
    minWidth: sPx(14),
    height: sPx(14),
    paddingHorizontal: sPx(3),
    borderRadius: sPx(7),
    backgroundColor: floraColors.signal,
    alignItems: "center",
    justifyContent: "center",
  },
  badgeText: {
    color: floraColors.bg,
    fontSize: kegl(9),
    fontWeight: "700",
    lineHeight: kegl(11),
  },
}));
