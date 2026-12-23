import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { useState } from "react";
import { Modal, Pressable, StyleSheet, Text, View } from "react-native";
import { FloraAvatar } from "@/components/flora_avatar";
import {
  OnlineStatusDot,
  ONLINE_STATUS_PROFILE_DOT_SIZE,
  ONLINE_STATUS_PROFILE_EDGE_NUDGE,
} from "@/components/messages/online_status_dot";
import { ProfileAvatarEditorModal } from "@/components/profile/profile_avatar_editor_modal";
import { ProfileCardActions } from "@/components/profile/profile_card_actions";
import { ProfileCardStatus } from "@/components/profile/profile_card_status";
import { floraColors, floraProfile, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";
import { useSPx } from "@/lib/flora_grid_provider";

/** Временно скрываем статус на карточке профиля (mobile layout в доработке). */
const SHOW_PROFILE_STATUS = false;

const AVATAR_NUDGE_X = () => (39 - 38) * floraSpacing.grid - sPx(8) + floraSpacing.gridFine * 2;
const TEXT_NUDGE_X = () => floraSpacing.gridFine * 2;
const STATUS_TOP = () => 4 * floraSpacing.grid + sPx(4);
const PROFILE_AVATAR_BORDER = () => sPx(4);
/** Web `--profile-avatar-size` (border-box). Explicit px — `%` of an absolute shell collapses on Android. */
const PROFILE_AVATAR_OUTER = () => floraProfile.avatarSize;
/** Inner photo: outer − live ring on each side. Same as Web `FLORA_PROFILE_AVATAR_INNER_PX`. */
const PROFILE_AVATAR_INNER = () => floraProfile.avatarSize - PROFILE_AVATAR_BORDER() * 2;
/** Badge scale diameter = Web `--profile-avatar-size` (border-box 98). */
const PROFILE_AVATAR_DIAMETER = () => PROFILE_AVATAR_OUTER();
/** profile.module.css — .profileDetailsTrigger */
const DETAILS_BTN_SIZE = () => 8 * floraSpacing.gridFine;
const DETAILS_ICON_SIZE = () => 4 * floraSpacing.gridFine;

type ProfileCardHeaderProps = {
  displayName: string;
  username: string;
  avatarUuid?: string | null;
  userUuid?: string;
  status?: string | null;
  followersCount?: number;
  followingCount?: number;
  statusLoading?: boolean;
  isOnline?: boolean;
  onSettingsPress?: () => void;
  showDetailsTrigger?: boolean;
  avatarEditable?: boolean;
  actionVariant?: "own" | "other";
  onWritePress?: () => void;
  isFollowing?: boolean;
  followBusy?: boolean;
  onToggleFollow?: () => void;
  accountBlocked?: boolean;
};

export function ProfileCardHeader({
  displayName,
  username,
  avatarUuid,
  userUuid,
  status,
  followersCount = 0,
  followingCount = 0,
  statusLoading = false,
  isOnline = false,
  onSettingsPress,
  showDetailsTrigger = true,
  avatarEditable = false,
  actionVariant,
  onWritePress,
  isFollowing,
  followBusy,
  onToggleFollow,
  accountBlocked = false,
}: ProfileCardHeaderProps) {
  const sp = useSPx();
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [avatarOpen, setAvatarOpen] = useState(false);
  const [avatarCacheVersion, setAvatarCacheVersion] = useState(0);
  const trimmedStatus = (status ?? "").trim();
  const canEditAvatar = avatarEditable || !!onSettingsPress;

  return (
    <View style={styles.root}>
      <View style={styles.cover} />
      <View style={styles.info}>
        <View style={styles.infoTop}>
          <View style={styles.avatarShell}>
            <Pressable
              disabled={!canEditAvatar}
              onPress={() => canEditAvatar && setAvatarOpen(true)}
              accessibilityRole={canEditAvatar ? "button" : undefined}
              accessibilityLabel={canEditAvatar ? "Открыть аватар" : undefined}
              style={styles.avatarWrap}
            >
              <FloraAvatar
                size={PROFILE_AVATAR_INNER()}
                avatarUuid={avatarUuid}
                displayName={displayName}
                username={username}
                seed={userUuid ?? username}
                cacheVersion={avatarCacheVersion}
                accountBlocked={accountBlocked}
              />
            </Pressable>
            <OnlineStatusDot
              online={isOnline}
              identityKey={userUuid ?? username}
              avatarDiameter={PROFILE_AVATAR_DIAMETER()}
              sizeAtRef={ONLINE_STATUS_PROFILE_DOT_SIZE}
              edgeNudge={ONLINE_STATUS_PROFILE_EDGE_NUDGE}
            />
          </View>
          {SHOW_PROFILE_STATUS ? (
            <ProfileCardStatus status={status} loading={statusLoading} style={styles.status} />
          ) : null}
        </View>

        <View style={styles.nameRow}>
          <Text style={styles.name} numberOfLines={1}>
            {displayName}
          </Text>
          <Text style={styles.username} numberOfLines={1}>
            @{username || "username"}
          </Text>
        </View>

        <Text style={styles.stats}>
          {followersCount} подписчиков · {followingCount} подписок
        </Text>

        {actionVariant === "own" && onSettingsPress ? (
          <ProfileCardActions variant="own" onEditProfilePress={onSettingsPress} />
        ) : null}
        {actionVariant === "other" && (onWritePress || onToggleFollow) ? (
          <ProfileCardActions
            variant="other"
            onWritePress={onWritePress}
            isFollowing={isFollowing}
            followBusy={followBusy}
            onToggleFollow={onToggleFollow}
          />
        ) : null}

        {showDetailsTrigger ? (
          <View style={styles.detailsBtnWrap} pointerEvents="box-none">
            <Pressable
              onPress={() => setDetailsOpen(true)}
              accessibilityRole="button"
              accessibilityLabel="Подробнее о профиле"
              hitSlop={sp(8)}
              style={({ pressed }) => [styles.detailsBtn, pressed && styles.detailsBtnPressed]}
            >
              <Ionicons name="chatbox-outline" size={DETAILS_ICON_SIZE()} color="rgba(250, 250, 250, 0.7)" />
            </Pressable>
          </View>
        ) : null}
      </View>

      <Modal visible={detailsOpen} transparent animationType="fade" onRequestClose={() => setDetailsOpen(false)}>
        <Pressable style={styles.modalBackdrop} onPress={() => setDetailsOpen(false)}>
          <Pressable style={styles.modalDialog} onPress={(e) => e.stopPropagation()}>
            <View style={styles.modalHeader}>
              <Text style={styles.modalTitle}>Описание профиля</Text>
              <Pressable
                accessibilityRole="button"
                accessibilityLabel="Закрыть"
                hitSlop={sp(10)}
                onPress={() => setDetailsOpen(false)}
              >
                <Ionicons name="close" size={sp(22)} color={floraColors.gray} />
              </Pressable>
            </View>

            <View style={styles.modalBody}>
              <View style={styles.detailRow}>
                <Text style={styles.detailLabel}>Имя</Text>
                <Text style={styles.detailValue}>{displayName || "—"}</Text>
              </View>
              <View style={styles.detailRow}>
                <Text style={styles.detailLabel}>Юзернейм</Text>
                <Text style={styles.detailValue}>@{username || "—"}</Text>
              </View>
              {trimmedStatus ? (
                <View style={styles.detailRow}>
                  <Text style={styles.detailLabel}>Статус</Text>
                  <Text style={styles.detailValue}>{trimmedStatus}</Text>
                </View>
              ) : null}
            </View>

            {onSettingsPress ? (
              <Pressable
                style={({ pressed }) => [styles.editBtn, pressed && styles.editBtnPressed]}
                onPress={() => {
                  setDetailsOpen(false);
                  onSettingsPress();
                }}
              >
                <Text style={styles.editBtnText}>Редактировать профиль</Text>
              </Pressable>
            ) : null}
          </Pressable>
        </Pressable>
      </Modal>

      {canEditAvatar ? (
        <ProfileAvatarEditorModal
          visible={avatarOpen}
          onClose={() => setAvatarOpen(false)}
          displayName={displayName}
          username={username}
          userUuid={userUuid}
          avatarUuid={avatarUuid}
          cacheVersion={avatarCacheVersion}
          accountBlocked={accountBlocked}
          onAvatarChanged={() => setAvatarCacheVersion((v) => v + 1)}
        />
      ) : null}
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  root: {
    position: "relative",
    overflow: "visible",
    paddingTop: floraSpacing.grid,
    paddingBottom: floraSpacing.grid,
    borderBottomWidth: 1,
    borderBottomColor: floraProfile.statusStripe,
  },
  cover: {
    position: "absolute",
    left: floraSpacing.grid,
    right: floraSpacing.grid,
    top: floraSpacing.grid,
    height: floraProfile.coverHeight,
    borderRadius: sPx(12),
    backgroundColor: floraColors.accentDark,
  },
  info: {
    position: "relative",
    paddingHorizontal: floraSpacing.grid,
    paddingBottom: floraSpacing.grid,
    marginTop: floraProfile.coverHeight - floraSpacing.grid * 3,
    paddingRight: DETAILS_BTN_SIZE() + floraSpacing.grid * 2,
  },
  infoTop: {
    position: "relative",
    overflow: "visible",
    minHeight: floraProfile.avatarSize,
    marginBottom: floraSpacing.gridFine,
  },
  avatarShell: {
    position: "absolute",
    left: AVATAR_NUDGE_X(),
    top: -sPx(4),
    width: PROFILE_AVATAR_OUTER(),
    height: PROFILE_AVATAR_OUTER(),
    overflow: "visible",
  },
  avatarWrap: {
    width: PROFILE_AVATAR_OUTER(),
    height: PROFILE_AVATAR_OUTER(),
    borderWidth: PROFILE_AVATAR_BORDER(),
    borderColor: floraColors.bg,
    borderRadius: PROFILE_AVATAR_OUTER() / 2,
    overflow: "hidden",
  },
  status: {
    position: "absolute",
    left: floraProfile.avatarSize + floraSpacing.grid,
    right: 0,
    top: STATUS_TOP(),
    transform: [{ translateX: -floraSpacing.grid }],
  },
  nameRow: {
    flexDirection: "row",
    alignItems: "baseline",
    flexWrap: "wrap",
    gap: floraSpacing.grid,
    paddingLeft: TEXT_NUDGE_X(),
    marginTop: floraSpacing.gridFine,
  },
  name: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(20),
    fontWeight: "300",
    letterSpacing: tracking(0.6),
  },
  username: {
    color: floraColors.gray,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
  },
  stats: {
    color: floraColors.gray,
    paddingLeft: TEXT_NUDGE_X(),
    marginTop: floraSpacing.gridFine + sPx(2),
    fontSize: kegl(14),
    fontWeight: "300",
    letterSpacing: tracking(0.42),
  },
  detailsBtnWrap: {
    position: "absolute",
    right: floraSpacing.grid * 2,
    bottom: floraSpacing.grid,
  },
  detailsBtn: {
    width: DETAILS_BTN_SIZE(),
    height: DETAILS_BTN_SIZE(),
    alignItems: "center",
    justifyContent: "center",
    borderWidth: 1,
    borderColor: "rgba(250, 250, 250, 0.12)",
    borderRadius: DETAILS_BTN_SIZE() / 2,
    backgroundColor: "transparent",
  },
  detailsBtnPressed: {
    borderColor: "rgba(221, 226, 232, 0.3)",
  },
  modalBackdrop: {
    flex: 1,
    backgroundColor: "rgba(0, 0, 0, 0.65)",
    alignItems: "center",
    justifyContent: "center",
    padding: floraSpacing.grid * 2,
  },
  modalDialog: {
    width: "100%",
    maxWidth: sPx(560),
    borderRadius: floraSpacing.grid,
    backgroundColor: floraColors.surface,
    borderWidth: 1,
    borderColor: floraColors.overlay(0.12),
    overflow: "hidden",
  },
  modalHeader: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.grid,
    borderBottomWidth: 1,
    borderBottomColor: floraProfile.statusStripe,
  },
  modalTitle: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(18),
    fontWeight: "300",
  },
  modalBody: {
    paddingHorizontal: floraSpacing.grid,
    paddingVertical: floraSpacing.grid,
    gap: floraSpacing.gridFine * 2,
  },
  detailRow: {
    gap: floraSpacing.gridFine,
  },
  detailLabel: {
    color: floraColors.gray,
    fontSize: kegl(14),
    fontWeight: "300",
  },
  detailValue: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(14),
    fontWeight: "300",
  },
  editBtn: {
    marginHorizontal: floraSpacing.grid,
    marginBottom: floraSpacing.grid,
    paddingVertical: sPx(12),
    alignItems: "center",
    borderWidth: 1,
    borderColor: floraColors.overlay(0.4),
    borderRadius: floraSpacing.gridFine * 2,
  },
  editBtnPressed: {
    backgroundColor: floraColors.overlay(0.1),
  },
  editBtnText: {
    color: floraColors.greenLight,
    fontSize: kegl(15),
    fontWeight: "300",
    letterSpacing: tracking(0.45),
  },
}));
