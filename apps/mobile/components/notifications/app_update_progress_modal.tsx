import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import {
  ActivityIndicator,
  Modal,
  Pressable,
  StyleSheet,
  Text,
  View,
} from "react-native";
import {
  labelForApkUpdatePhase,
  type ApkUpdateProgress,
} from "@/lib/apk_update/progress";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";

type Props = {
  visible: boolean;
  progress: ApkUpdateProgress | null;
  /** Dismiss after error/done (no cancel). */
  onClose: () => void;
  /** Stop update, clear pending APK cache, dismiss. */
  onCancel: () => void;
  cancelling?: boolean;
};

export function AppUpdateProgressModal({
  visible,
  progress,
  onClose,
  onCancel,
  cancelling = false,
}: Props) {
  const sp = useSPx();
  const phase = progress?.phase ?? "checking";
  const isError = phase === "error";
  const isDone = phase === "done";
  const canDismiss = isError || isDone;
  // PackageInstaller has no cancellation handle after its session is committed.
  const canCancel = !canDismiss && phase !== "installing";
  const title = progress?.message?.trim()
    ? progress.message
    : labelForApkUpdatePhase(phase);
  const fraction = progress?.fraction;
  const showBar = phase === "downloading";
  const pct =
    showBar && fraction != null && Number.isFinite(fraction)
      ? Math.min(100, Math.max(0, Math.round(fraction * 100)))
      : null;

  const handleRequestClose = () => {
    if (cancelling) return;
    if (canDismiss) onClose();
    else if (canCancel) onCancel();
  };

  return (
    <Modal
      visible={visible}
      transparent
      animationType="fade"
      onRequestClose={handleRequestClose}
    >
      <View style={styles.backdrop}>
        <View style={styles.card} accessibilityViewIsModal>
          {canDismiss || canCancel ? (
            <Pressable
              style={({ pressed }) => [styles.xBtn, pressed && styles.xBtnPressed]}
              onPress={handleRequestClose}
              disabled={cancelling}
              hitSlop={sp(12)}
              accessibilityRole="button"
              accessibilityLabel={canDismiss ? "Закрыть" : "Отменить обновление"}
            >
              <Ionicons name="close" size={sp(22)} color={floraColors.gray} />
            </Pressable>
          ) : null}

          <View style={styles.iconWrap}>
            {cancelling ? (
              <ActivityIndicator color={floraColors.greenLight} size="large" />
            ) : isError ? (
              <Ionicons name="alert-circle-outline" size={sp(28)} color={floraColors.error} />
            ) : isDone ? (
              <Ionicons name="checkmark-circle-outline" size={sp(28)} color={floraColors.greenLight} />
            ) : (
              <ActivityIndicator color={floraColors.greenLight} size="large" />
            )}
          </View>

          <Text style={styles.title}>{cancelling ? "Отмена…" : title}</Text>

          {showBar && !cancelling ? (
            <View style={styles.barTrack}>
              <View
                style={[
                  styles.barFill,
                  { width: pct != null ? `${pct}%` : "18%" },
                  pct == null && styles.barIndeterminate,
                ]}
              />
            </View>
          ) : null}

          {pct != null && !cancelling ? <Text style={styles.pct}>{pct}%</Text> : null}

          {canDismiss && !cancelling ? (
            <Pressable
              style={({ pressed }) => [styles.closeBtn, pressed && styles.closeBtnPressed]}
              onPress={onClose}
              accessibilityRole="button"
              accessibilityLabel="Закрыть"
            >
              <Text style={styles.closeBtnText}>Закрыть</Text>
            </Pressable>
          ) : !cancelling && !canCancel ? (
            <Text style={styles.hint}>Установка передана системе</Text>
          ) : null}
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
    paddingTop: floraSpacing.grid * 2 + floraSpacing.gridFine,
    paddingBottom: floraSpacing.grid * 2 - floraSpacing.gridFine,
    alignItems: "center",
    gap: floraSpacing.grid,
  },
  xBtn: {
    position: "absolute",
    top: floraSpacing.gridFine * 2,
    right: floraSpacing.gridFine * 2,
    width: sPx(32),
    height: sPx(32),
    borderRadius: sPx(16),
    alignItems: "center",
    justifyContent: "center",
    zIndex: 2,
  },
  xBtnPressed: {
    backgroundColor: floraColors.overlay(0.08),
  },
  iconWrap: {
    height: sPx(36),
    alignItems: "center",
    justifyContent: "center",
  },
  title: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(16),
    fontWeight: "400",
    letterSpacing: tracking(0.32),
    textAlign: "center",
    lineHeight: sPx(22),
  },
  barTrack: {
    width: "100%",
    height: sPx(4),
    borderRadius: sPx(2),
    backgroundColor: floraColors.overlay(0.08),
    overflow: "hidden",
  },
  barFill: {
    height: "100%",
    borderRadius: sPx(2),
    backgroundColor: floraColors.greenLight,
  },
  barIndeterminate: {
    opacity: 0.7,
  },
  pct: {
    color: floraColors.gray,
    fontSize: kegl(13),
    fontWeight: "300",
    letterSpacing: tracking(0.39),
  },
  hint: {
    color: floraColors.gray,
    fontSize: kegl(13),
    fontWeight: "300",
    letterSpacing: tracking(0.39),
    textAlign: "center",
  },
  closeBtn: {
    marginTop: floraSpacing.gridFine,
    paddingHorizontal: floraSpacing.grid * 2,
    paddingVertical: floraSpacing.gridFine * 2,
    borderRadius: 9999,
    backgroundColor: floraColors.greenLight,
    minWidth: sPx(120),
    alignItems: "center",
  },
  closeBtnPressed: {
    opacity: 0.85,
  },
  closeBtnText: {
    color: floraColors.bg,
    fontSize: kegl(14),
    fontWeight: "400",
    letterSpacing: tracking(0.42),
  },
}));
