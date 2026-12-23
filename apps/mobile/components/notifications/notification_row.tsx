import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import type { NotificationDto } from "@flora/client-core/contracts";
import { useEffect, useRef, useState } from "react";
import {
  ActivityIndicator,
  Pressable,
  StyleSheet,
  Text,
  View,
} from "react-native";
import { AppUpdateProgressModal } from "@/components/notifications/app_update_progress_modal";
import { formatNotificationTimeAgoRu } from "@/lib/format_notification_time_ago_ru";
import { cancelInteractiveApkUpdate, runUserUpdateFromNotification } from "@/lib/apk_update";
import type { ApkUpdateProgress } from "@/lib/apk_update/progress";
import { isAppUpdateNotificationInstalled } from "@/lib/app_links";
import { useSPx } from "@/lib/flora_grid_provider";
import { useFloraTheme } from "@/lib/flora_theme_provider";
import { floraColors, floraFeedPost, floraSpacing, floraTokens, kegl, sPx, tracking } from "@/lib/theme";

type NotificationRowProps = {
  item: NotificationDto;
  onPress: () => void;
};

const ICON_SIZE = () => floraSpacing.grid * 3;
/** Как наполнение поста: padding карточки + contentInsetRight = 25px от края экрана. */
const CONTENT_INSET_RIGHT_FROM_SCREEN = () => floraFeedPost.paddingHorizontal + floraFeedPost.contentInsetRight;

function iconForType(type: string): keyof typeof Ionicons.glyphMap {
  if (type === "like") return "heart";
  if (type === "reply" || type === "follow") return "arrow-undo";
  if (type === "app_update") return "cloud-download-outline";
  if (type === "login_alert") return "log-in-outline";
  if (type === "developer") return "globe-outline";
  return "notifications-outline";
}

function iconColorsForType(type: string) {
  if (type === "like") {
    return { bg: "rgba(249, 24, 128, 0.15)", color: "#f91880" };
  }
  if (type === "reply" || type === "follow") {
    return { bg: floraTokens.accentGreenOverlay20, color: floraColors.greenLight };
  }
  if (type === "app_update") {
    return { bg: floraTokens.accentGreenOverlay20, color: floraColors.greenLight };
  }
  if (type === "login_alert" || type === "developer") {
    return { bg: "rgba(29, 155, 240, 0.15)", color: "#1d9bf0" };
  }
  return { bg: floraColors.overlay(0.08), color: floraColors.overlay(0.7) };
}

export function NotificationRow({ item, onPress }: NotificationRowProps) {
  useFloraTheme();
  const sp = useSPx();
  const iconName = iconForType(item.type);
  const iconColors = iconColorsForType(item.type);
  const isAppUpdate = item.type === "app_update";
  const [alreadyInstalled, setAlreadyInstalled] = useState(() =>
    isAppUpdate ? isAppUpdateNotificationInstalled(item.text) : false,
  );
  const showUpdateButton = isAppUpdate && !alreadyInstalled;
  const [updating, setUpdating] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [progress, setProgress] = useState<ApkUpdateProgress | null>(null);
  const mountedRef = useRef(true);
  const cancelledRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    setAlreadyInstalled(
      item.type === "app_update" ? isAppUpdateNotificationInstalled(item.text) : false,
    );
  }, [item.notificationUuid, item.type, item.text]);

  const closeModal = () => {
    if (!mountedRef.current) return;
    setUpdating(false);
    setCancelling(false);
    setProgress(null);
  };

  const handleCancel = () => {
    if (cancelling) return;
    const phase = progress?.phase;
    if (phase === "error" || phase === "done") {
      closeModal();
      return;
    }
    cancelledRef.current = true;
    setCancelling(true);
    void cancelInteractiveApkUpdate()
      .catch(() => undefined)
      .finally(() => {
        closeModal();
      });
  };

  const handleUpdate = () => {
    if (updating) return;
    cancelledRef.current = false;
    setUpdating(true);
    setCancelling(false);
    // No progress card until after permission sheet (avoids double modal).
    setProgress(null);

    const onProgress = (next: ApkUpdateProgress) => {
      if (!mountedRef.current || cancelledRef.current) return;
      setProgress(next);
    };

    void (async () => {
      try {
        const result = await runUserUpdateFromNotification(item.text, onProgress);
        if (cancelledRef.current || (result.ok && result.status === "cancelled")) {
          closeModal();
          return;
        }

        if (!result.ok) {
          onProgress({
            phase: "error",
            message: result.error || "Не удалось обновить приложение",
            code: result.code,
          });
          return;
        }

        if (
          result.status === "up_to_date" ||
          result.status === "installed" ||
          result.status === "opened_channel"
        ) {
          closeModal();
          if (result.status !== "opened_channel" && mountedRef.current) {
            setAlreadyInstalled(true);
          }
          return;
        }

        if (result.status === "pending_user_action") {
          onProgress({
            phase: "installing",
            message: "Подтвердите установку в системном окне",
          });
        }
      } catch (err: unknown) {
        if (cancelledRef.current) {
          closeModal();
          return;
        }
        const detail =
          err instanceof Error && err.message ? err.message : "Не удалось запустить обновление";
        onProgress({ phase: "error", message: detail });
      }
    })();
  };

  return (
    <View style={styles.shell}>
      <Pressable
        style={({ pressed }) => [
          styles.item,
          !item.isRead && styles.itemUnread,
          pressed && styles.itemPressed,
          isAppUpdate && styles.itemWithTrailing,
        ]}
        onPress={onPress}
        accessibilityRole="button"
      >
        <View style={[styles.iconWrap, { backgroundColor: iconColors.bg }]}>
          <Ionicons name={iconName} size={sp(20)} color={iconColors.color} />
        </View>
        <View style={styles.body}>
          <Text style={[styles.text, !item.isRead && styles.textUnread]} numberOfLines={2}>
            {item.text}
          </Text>
          <Text style={styles.time}>{formatNotificationTimeAgoRu(item.createdAt)}</Text>
        </View>
      </Pressable>

      {isAppUpdate && alreadyInstalled ? (
        <Text style={styles.updatedLabel} accessibilityRole="text">
          Обновлено
        </Text>
      ) : null}
      {showUpdateButton ? (
        <Pressable
          style={({ pressed }) => [styles.updateBtn, pressed && styles.itemPressed]}
          onPress={handleUpdate}
          disabled={updating}
          accessibilityRole="button"
          accessibilityLabel="Обновить приложение"
        >
          {updating ? (
            <ActivityIndicator color={floraColors.bg} size="small" />
          ) : (
            <Text style={styles.updateBtnText}>Обновить</Text>
          )}
        </Pressable>
      ) : null}
      {showUpdateButton ? (
        <AppUpdateProgressModal
          visible={updating && progress != null}
          progress={progress}
          onClose={closeModal}
          onCancel={handleCancel}
          cancelling={cancelling}
        />
      ) : null}
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  shell: {
    flexDirection: "row",
    alignItems: "center",
    width: "100%",
    borderBottomColor: floraColors.overlay(0.06),
    borderBottomWidth: 1,
  },
  item: {
    flex: 1,
    flexDirection: "row",
    alignItems: "center",
    minWidth: 0,
    gap: floraSpacing.grid,
    paddingTop: floraSpacing.grid * 2 - 1,
    paddingBottom: floraSpacing.grid * 2 - sPx(2),
    paddingLeft: floraSpacing.grid,
    paddingRight: CONTENT_INSET_RIGHT_FROM_SCREEN(),
  },
  itemWithTrailing: {
    paddingRight: floraSpacing.gridFine,
  },
  itemPressed: {
    backgroundColor: floraColors.overlay(0.04),
  },
  itemUnread: {
    backgroundColor: floraColors.overlay(0.06),
  },
  iconWrap: {
    width: ICON_SIZE(),
    height: ICON_SIZE(),
    borderRadius: ICON_SIZE() / 2,
    alignItems: "center",
    justifyContent: "center",
    flexShrink: 0,
  },
  body: {
    flex: 1,
    minWidth: 0,
    gap: floraSpacing.gridFine,
  },
  text: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
    lineHeight: sPx(20),
  },
  textUnread: {
    fontWeight: "500",
    color: floraColors.whiteTemplate,
  },
  time: {
    color: floraColors.gray,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
    lineHeight: sPx(20),
  },
  updateBtn: {
    flexShrink: 0,
    marginRight: floraSpacing.grid,
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.gridFine * 2,
    borderRadius: 9999,
    backgroundColor: floraColors.greenLight,
    minWidth: sPx(88),
    alignItems: "center",
    justifyContent: "center",
  },
  updateBtnText: {
    color: floraColors.bg,
    fontSize: kegl(13),
    fontWeight: "400",
    letterSpacing: tracking(0.39),
  },
  detailsBtn: {
    flexShrink: 0,
    marginRight: floraSpacing.grid,
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.gridFine * 2,
    borderRadius: 9999,
    borderWidth: 1,
    borderColor: floraColors.greenLight,
    alignItems: "center",
    justifyContent: "center",
  },
  detailsBtnText: {
    color: floraColors.greenLight,
    fontSize: kegl(13),
    fontWeight: "400",
    letterSpacing: tracking(0.39),
  },
  updatedLabel: {
    flexShrink: 0,
    marginRight: floraSpacing.grid,
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.gridFine * 2,
    minWidth: sPx(88),
    textAlign: "center",
    color: floraColors.gray,
    fontSize: kegl(13),
    fontWeight: "400",
    letterSpacing: tracking(0.39),
  },
}));
