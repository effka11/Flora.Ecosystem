import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { router } from "expo-router";
import type { ReactNode } from "react";
import { Pressable, StyleSheet, Text, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";

export function MusicDetailLayout({
  title,
  subtitle,
  action,
  children,
}: {
  title: string;
  subtitle?: string | null;
  action?: ReactNode;
  children: ReactNode;
}) {
  const insets = useSafeAreaInsets();
  const sp = useSPx();
  return (
    <View style={styles.root}>
      <View style={[styles.header, { paddingTop: insets.top + floraSpacing.grid }]}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Назад"
          style={({ pressed }) => [styles.backBtn, pressed && styles.pressed]}
          onPress={() => router.back()}
        >
          <Ionicons name="chevron-back" size={sp(24)} color={floraColors.greenLight} />
        </Pressable>
        <View style={styles.titleBlock}>
          <Text style={styles.title} numberOfLines={1}>
            {title}
          </Text>
          {subtitle ? (
            <Text style={styles.subtitle} numberOfLines={1}>
              {subtitle}
            </Text>
          ) : null}
        </View>
        {action}
      </View>
      {children}
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  root: {
    flex: 1,
    backgroundColor: floraColors.bg,
  },
  header: {
    minHeight: sPx(72),
    flexDirection: "row",
    alignItems: "center",
    gap: floraSpacing.gridFine * 2,
    paddingHorizontal: floraSpacing.grid,
    paddingBottom: floraSpacing.gridFine * 2,
    borderBottomWidth: 1,
    borderBottomColor: floraColors.overlay(0.08),
    backgroundColor: floraColors.bg,
  },
  backBtn: {
    width: sPx(38),
    height: sPx(38),
    borderRadius: sPx(19),
    alignItems: "center",
    justifyContent: "center",
    borderWidth: 1,
    borderColor: floraColors.greenDark,
  },
  titleBlock: {
    flex: 1,
    minWidth: 0,
  },
  title: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(19),
    fontWeight: "300",
    letterSpacing: tracking(0.57),
  },
  subtitle: {
    color: floraColors.gray,
    fontSize: kegl(12),
    marginTop: sPx(2),
  },
  pressed: {
    opacity: 0.72,
  },
}));
