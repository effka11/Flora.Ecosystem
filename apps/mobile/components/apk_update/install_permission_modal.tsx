import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { Modal, Pressable, StyleSheet, Text, View } from "react-native";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";

type Props = {
  visible: boolean;
  busy?: boolean;
  onDismiss: () => void;
  onDecline: () => void;
  onAllow: () => void;
};

export function InstallPermissionModal({
  visible,
  busy = false,
  onDismiss,
  onDecline,
  onAllow,
}: Props) {
  const sp = useSPx();
  return (
    <Modal
      visible={visible}
      transparent
      animationType="fade"
      onRequestClose={busy ? undefined : onDismiss}
    >
      <View style={styles.backdrop}>
        <View style={styles.card} accessibilityViewIsModal>
          <View style={styles.iconWrap}>
            <Ionicons name="shield-checkmark-outline" size={sp(28)} color={floraColors.greenLight} />
          </View>

          <Text style={styles.title}>Обновления приложения</Text>
          <Text style={styles.body}>
            Разрешите установку из этого источника, чтобы Flora могла обновляться без Google Play.
          </Text>

          <Pressable
            style={({ pressed }) => [
              styles.primaryBtn,
              (pressed || busy) && styles.btnPressed,
              busy && styles.btnDisabled,
            ]}
            onPress={onAllow}
            disabled={busy}
            accessibilityRole="button"
            accessibilityLabel="Разрешить"
          >
            <Text style={styles.primaryBtnText}>{busy ? "Открываем настройки…" : "Разрешить"}</Text>
          </Pressable>

          <Pressable
            style={({ pressed }) => [styles.secondaryBtn, pressed && !busy && styles.btnPressed]}
            onPress={onDecline}
            disabled={busy}
            accessibilityRole="button"
            accessibilityLabel="Нет, спасибо"
          >
            <Text style={styles.secondaryBtnText}>Нет, спасибо</Text>
          </Pressable>
        </View>
      </View>
    </Modal>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  backdrop: {
    flex: 1,
    backgroundColor: "rgba(0, 0, 0, 0.55)",
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: floraSpacing.grid * 2,
  },
  card: {
    width: "100%",
    maxWidth: sPx(320),
    borderRadius: floraSpacing.grid,
    backgroundColor: floraColors.surfaceElevated,
    borderWidth: 1,
    borderColor: floraColors.border,
    paddingHorizontal: floraSpacing.grid * 2,
    paddingTop: floraSpacing.grid * 2,
    paddingBottom: floraSpacing.grid * 2 - floraSpacing.gridFine,
    alignItems: "center",
    gap: floraSpacing.grid,
  },
  iconWrap: {
    width: floraSpacing.grid * 3,
    height: floraSpacing.grid * 3,
    borderRadius: (floraSpacing.grid * 3) / 2,
    backgroundColor: floraColors.overlay(0.15),
    alignItems: "center",
    justifyContent: "center",
  },
  title: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(17),
    fontWeight: "500",
    letterSpacing: tracking(0.34),
    textAlign: "center",
    lineHeight: sPx(22),
  },
  body: {
    color: floraColors.gray,
    fontSize: kegl(14),
    fontWeight: "300",
    letterSpacing: tracking(0.42),
    textAlign: "center",
    lineHeight: sPx(20),
  },
  primaryBtn: {
    marginTop: floraSpacing.gridFine,
    width: "100%",
    paddingVertical: floraSpacing.gridFine * 2 + sPx(2),
    borderRadius: 9999,
    backgroundColor: floraColors.greenLight,
    alignItems: "center",
  },
  primaryBtnText: {
    color: floraColors.bg,
    fontSize: kegl(14),
    fontWeight: "400",
    letterSpacing: tracking(0.42),
  },
  secondaryBtn: {
    width: "100%",
    paddingVertical: floraSpacing.gridFine * 2,
    borderRadius: 9999,
    alignItems: "center",
  },
  secondaryBtnText: {
    color: floraColors.gray,
    fontSize: kegl(14),
    fontWeight: "300",
    letterSpacing: tracking(0.42),
  },
  btnPressed: {
    opacity: 0.85,
  },
  btnDisabled: {
    opacity: 0.7,
  },
}));
