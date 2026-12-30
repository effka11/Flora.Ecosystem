import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { memo } from "react";
import { StyleSheet, View, type StyleProp, type ViewStyle } from "react-native";

import { useSPx } from "@/lib/flora_grid_provider";
import { useFloraTheme } from "@/lib/flora_theme_provider";
import { floraColors, floraSpacing, sPx } from "@/lib/theme";
import type { MessageDeliveryState } from "@/lib/message_delivery_state";

type Props = {
  state: MessageDeliveryState;
  sentColor?: string;
  /** Меньший отступ, когда галочки идут сразу после inline-времени. */
  compactMargin?: boolean;
  /** Внешняя геометрия слота (например, зазор до текста превью в списке). */
  style?: StyleProp<ViewStyle>;
};

/** Без react-native-svg — работает в текущем dev build; размеры как messagesBubbleReceipt на Web. */
function ChatMessageReadReceiptInner({
  state,
  sentColor = "rgba(242, 244, 246, 0.78)",
  compactMargin = false,
  style,
}: Props) {
  const sp = useSPx();
  useFloraTheme();
  const receiptStyle = [styles.receipt, compactMargin && styles.receiptCompactMargin, style];

  if (state === "sending") {
    return (
      <View style={receiptStyle} accessibilityLabel="Отправляется">
        <Ionicons name="time-outline" size={sp(13)} color={sentColor} />
      </View>
    );
  }

  if (state === "read") {
    return (
      <View style={[receiptStyle, styles.receiptRead]} accessibilityLabel="Прочитано">
        <Ionicons name="checkmark" size={sp(15)} color={floraColors.greenLight} />
        <Ionicons
          name="checkmark"
          size={sp(15)}
          color={floraColors.greenLight}
          style={styles.receiptReadSecond}
        />
      </View>
    );
  }

  return (
    <View style={receiptStyle} accessibilityLabel="Отправлено">
      <Ionicons name="checkmark" size={sp(15)} color={sentColor} />
    </View>
  );
}

export const ChatMessageReadReceipt = memo(ChatMessageReadReceiptInner);

const styles = liveGridStyles(() => StyleSheet.create({
  /** Fixed 18×15 slot so sending/sent/read never resize the bubble (parity web). */
  receipt: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    width: sPx(18),
    height: 3 * floraSpacing.gridFine,
    marginLeft: floraSpacing.gridFine * 2,
    opacity: 0.82,
  },
  receiptCompactMargin: {
    marginLeft: sPx(2),
  },
  receiptRead: {
    justifyContent: "flex-start",
    opacity: 1,
  },
  /** Две галочки в том же слоте 18: шаг между ними — как было при size 11 (−8 → 3). */
  receiptReadSecond: {
    marginLeft: -sPx(12),
  },
}));
