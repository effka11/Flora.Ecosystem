/**
 * Props-only modal that shows the v2 safety number of a 1:1 conversation (`FCS2-5b`, 142d).
 *
 * The modal owns no service, storage or navigation: the screen passes one closed view state plus
 * the close, verify and retry callbacks. Content follows the state: a grouped selectable number
 * with the status line and the verify action, one guard explanation with a retry, a folded error
 * with a retry, or an empty frame while idle. The scrim uses the app-wide modal scrim literal;
 * every other colour, size and rhythm comes from the Flora tokens.
 */

import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { Modal, Pressable, StyleSheet, Text, View } from "react-native";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";
import {
  V2_SAFETY_TITLE,
  V2_SAFETY_VERIFY_LABEL,
  v2SafetyStatusText,
  type V2SafetyViewState,
} from "@/lib/fscp/v2_safety_ui";

/** Shown when the conversation carries no peer display name. */
const PEER_FALLBACK = "Собеседник";

const LOADING_TEXT = "Загрузка кода…";
const ERROR_TEXT = "Не удалось получить код проверки.";
const RETRY_LABEL = "Повторить";

type V2SafetyUnavailableReason = Extract<V2SafetyViewState, { kind: "unavailable" }>["reason"];

const UNAVAILABLE_TEXT: Readonly<Record<V2SafetyUnavailableReason, string>> = {
  params: "Нет данных для сверки кода.",
  "peer-identity": "Не удалось прочитать ключи собеседника.",
  "own-identity": "Не удалось прочитать ключи этого устройства.",
};

type Props = {
  visible: boolean;
  peerDisplayName: string;
  state: "idle" | "loading" | V2SafetyViewState;
  onClose: () => void;
  onVerify: () => void;
  onRetry?: () => void;
};

export function V2SafetyNumberModal({
  visible,
  peerDisplayName,
  state,
  onClose,
  onVerify,
  onRetry,
}: Props) {
  const sp = useSPx();
  const trimmedPeerName = peerDisplayName.trim();
  const peerName = trimmedPeerName.length > 0 ? trimmedPeerName : PEER_FALLBACK;

  const renderBody = () => {
    if (state === "idle") {
      return null;
    }
    if (state === "loading") {
      return <Text style={styles.loadingText}>{LOADING_TEXT}</Text>;
    }
    if (state.kind === "ready") {
      return (
        <>
          <Text style={styles.code} selectable>
            {state.groups}
          </Text>
          <Text style={[styles.statusText, state.status === "changed" && styles.statusWarning]}>
            {v2SafetyStatusText(state.status, state.verified)}
          </Text>
          {state.verified ? null : (
            <ActionButton label={V2_SAFETY_VERIFY_LABEL} onPress={onVerify} primary />
          )}
        </>
      );
    }
    if (state.kind === "unavailable") {
      return (
        <>
          <Text style={styles.bodyText}>{UNAVAILABLE_TEXT[state.reason]}</Text>
          {onRetry ? <ActionButton label={RETRY_LABEL} onPress={onRetry} /> : null}
        </>
      );
    }
    return (
      <>
        <Text style={[styles.bodyText, styles.errorText]}>{ERROR_TEXT}</Text>
        {onRetry ? <ActionButton label={RETRY_LABEL} onPress={onRetry} /> : null}
      </>
    );
  };

  return (
    <Modal
      visible={visible}
      transparent
      animationType="fade"
      statusBarTranslucent
      onRequestClose={onClose}
    >
      <Pressable
        style={styles.backdrop}
        onPress={onClose}
        accessible={false}
      >
        <View
          style={styles.card}
          accessibilityViewIsModal
          onStartShouldSetResponder={() => true}
        >
          <View style={styles.header}>
            <Text style={styles.title}>{V2_SAFETY_TITLE}</Text>
            <Pressable
              accessibilityRole="button"
              accessibilityLabel="Закрыть"
              style={({ pressed }) => [styles.closeBtn, pressed && styles.pressed]}
              onPress={onClose}
            >
              <Ionicons name="close" size={sp(20)} color={floraColors.gray} />
            </Pressable>
          </View>
          <Text style={styles.peerName}>{peerName}</Text>
          {renderBody()}
        </View>
      </Pressable>
    </Modal>
  );
}

function ActionButton({
  label,
  onPress,
  primary = false,
}: {
  label: string;
  onPress: () => void;
  primary?: boolean;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      style={({ pressed }) => [
        styles.actionBtn,
        primary ? styles.actionBtnPrimary : styles.actionBtnGhost,
        pressed && styles.pressed,
      ]}
      onPress={onPress}
    >
      <Text
        style={[
          styles.actionBtnText,
          primary ? styles.actionBtnTextPrimary : styles.actionBtnTextGhost,
        ]}
      >
        {label}
      </Text>
    </Pressable>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  backdrop: {
    flex: 1,
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: floraSpacing.grid * 2,
    backgroundColor: "rgba(0, 0, 0, 0.55)",
  },
  card: {
    width: "100%",
    maxWidth: sPx(340),
    borderRadius: floraSpacing.grid,
    backgroundColor: floraColors.surfaceElevated,
    borderWidth: 1,
    borderColor: floraColors.border,
    padding: floraSpacing.grid * 2,
    gap: floraSpacing.grid,
  },
  header: {
    flexDirection: "row",
    alignItems: "center",
    gap: floraSpacing.grid,
  },
  title: {
    flex: 1,
    color: floraColors.text,
    fontSize: kegl(17),
    fontWeight: "500",
    letterSpacing: tracking(0.34),
    lineHeight: sPx(22),
  },
  closeBtn: {
    width: floraSpacing.grid * 3,
    height: floraSpacing.grid * 3,
    borderRadius: floraSpacing.grid * 1.5,
    alignItems: "center",
    justifyContent: "center",
  },
  peerName: {
    color: floraColors.textSecondary,
    fontSize: kegl(14),
    fontWeight: "300",
    letterSpacing: tracking(0.42),
    lineHeight: 4 * floraSpacing.gridFine,
  },
  code: {
    color: floraColors.text,
    backgroundColor: floraColors.surface,
    borderWidth: 1,
    borderColor: floraColors.border,
    borderRadius: floraSpacing.gridFine * 2,
    padding: floraSpacing.grid,
    fontSize: kegl(15),
    fontWeight: "400",
    letterSpacing: tracking(0.6),
    lineHeight: 5 * floraSpacing.gridFine,
    textAlign: "center",
  },
  statusText: {
    color: floraColors.textMuted,
    fontSize: kegl(13),
    fontWeight: "300",
    letterSpacing: tracking(0.39),
    lineHeight: 4 * floraSpacing.gridFine,
  },
  statusWarning: {
    color: floraColors.signal,
  },
  loadingText: {
    color: floraColors.textMuted,
    fontSize: kegl(13),
    fontWeight: "300",
    letterSpacing: tracking(0.39),
    lineHeight: 4 * floraSpacing.gridFine,
  },
  bodyText: {
    color: floraColors.textSecondary,
    fontSize: kegl(14),
    fontWeight: "300",
    letterSpacing: tracking(0.42),
    lineHeight: 4 * floraSpacing.gridFine,
  },
  errorText: {
    color: floraColors.signal,
  },
  actionBtn: {
    minHeight: floraSpacing.grid * 3,
    borderRadius: floraSpacing.grid * 3,
    alignItems: "center",
    justifyContent: "center",
    paddingHorizontal: floraSpacing.grid * 2,
  },
  actionBtnPrimary: {
    backgroundColor: floraColors.accent,
  },
  actionBtnGhost: {
    borderWidth: 1,
    borderColor: floraColors.border,
  },
  actionBtnText: {
    fontSize: kegl(14),
    fontWeight: "400",
    letterSpacing: tracking(0.42),
    lineHeight: floraSpacing.grid,
  },
  actionBtnTextPrimary: {
    color: floraColors.bg,
  },
  actionBtnTextGhost: {
    color: floraColors.text,
  },
  pressed: {
    opacity: 0.85,
  },
}));
