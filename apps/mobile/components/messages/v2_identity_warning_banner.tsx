import { Pressable, StyleSheet, Text, View } from "react-native";
import {
  identityWarningText,
  type V2IdentityWarning,
} from "@/lib/fscp/v2_identity_warnings";
import { liveGridStyles } from "@/lib/live_grid_styles";
import { floraColors, floraSpacing, kegl, sPx } from "@/lib/theme";

type Props = {
  warnings: readonly V2IdentityWarning[];
  peerDisplayName: string;
  onVerify: () => void;
  onDismiss: () => void;
};

/**
 * In-flow notice for D54 sender-identity warnings of one conversation.
 *
 * The banner owns no state: a screen drains the process-local queue and passes the records in.
 * An empty list renders nothing, and at most the first two warnings are shown so a first contact
 * followed by a rebind stays readable without pushing the whole thread down.
 */
export function V2IdentityWarningBanner({
  warnings,
  peerDisplayName,
  onVerify,
  onDismiss,
}: Props) {
  if (warnings.length === 0) {
    return null;
  }
  const shown = warnings.slice(0, 2);

  return (
    <View style={styles.banner} accessibilityRole="alert">
      {shown.map((warning) => (
        <View
          key={`${warning.peerUserUuid}:${warning.senderDeviceUuid}:${warning.kind}`}
          style={styles.warning}
        >
          <Text style={styles.text}>{identityWarningText(warning.kind, peerDisplayName)}</Text>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel="Проверить код"
            onPress={onVerify}
            style={({ pressed }) => [styles.verifyButton, pressed && styles.buttonPressed]}
          >
            <Text style={styles.verifyText}>Проверить код</Text>
          </Pressable>
        </View>
      ))}
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Скрыть предупреждение"
        onPress={onDismiss}
        style={({ pressed }) => [styles.dismissButton, pressed && styles.buttonPressed]}
      >
        <Text style={styles.dismissText}>Скрыть предупреждение</Text>
      </Pressable>
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  banner: {
    gap: floraSpacing.gridFine * 2,
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.gridFine * 2,
    borderLeftWidth: sPx(3),
    borderLeftColor: floraColors.signal,
    backgroundColor: floraColors.surface,
  },
  warning: {
    gap: floraSpacing.gridFine,
  },
  text: {
    color: floraColors.text,
    fontSize: kegl(13),
    lineHeight: sPx(18),
  },
  verifyButton: {
    alignSelf: "flex-start",
    paddingHorizontal: floraSpacing.gridFine * 2,
    paddingVertical: floraSpacing.gridFine,
    borderRadius: sPx(4),
    backgroundColor: floraColors.overlay(0.08),
  },
  verifyText: {
    color: floraColors.accent,
    fontSize: kegl(13),
    fontWeight: "500",
  },
  dismissButton: {
    alignSelf: "flex-end",
    paddingHorizontal: floraSpacing.gridFine * 2,
    paddingVertical: floraSpacing.gridFine,
  },
  dismissText: {
    color: floraColors.textSecondary,
    fontSize: kegl(12),
  },
  buttonPressed: {
    opacity: 0.7,
  },
}));
