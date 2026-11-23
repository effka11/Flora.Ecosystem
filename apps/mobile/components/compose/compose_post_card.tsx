import { liveGridStyles } from "@/lib/live_grid_styles";
import { formatAtHandle, profileDisplayName } from "@flora/client-core/display";
import type { RefObject } from "react";
import { StyleSheet, Text, TextInput, View } from "react-native";
import { ComposeMediaPreview } from "@/components/compose/compose_media_preview";
import { FloraAvatar } from "@/components/flora_avatar";
import type { DraftPostImage, DraftPostVideo } from "@/lib/compose/use_compose_post_media";
import { floraColors, floraFeedPost, floraSpacing, kegl, sPx, tracking } from "@/lib/theme";

type Props = {
  displayName: string;
  username?: string | null;
  avatarUuid?: string | null;
  communityName?: string | null;
  seed?: string;
  showHandle: boolean;
  text: string;
  placeholder: string;
  maxLength: number;
  error?: string | null;
  images: DraftPostImage[];
  video: DraftPostVideo | null;
  inputRef: RefObject<TextInput | null>;
  onChangeText: (value: string) => void;
  onSelectionChange: (start: number, end: number) => void;
  onRemoveImage: (index: number) => void;
  onRemoveVideo: () => void;
  accountBlocked?: boolean;
};

export function ComposePostCard({
  displayName,
  username,
  avatarUuid,
  communityName,
  seed,
  showHandle,
  text,
  placeholder,
  maxLength,
  error,
  images,
  video,
  inputRef,
  onChangeText,
  onSelectionChange,
  onRemoveImage,
  onRemoveVideo,
  accountBlocked = false,
}: Props) {
  const label = communityName
    ? communityName
    : profileDisplayName(displayName, username ?? "");

  return (
    <View style={styles.card}>
      <View style={styles.cardRow}>
        <View style={styles.avatarCell}>
          <FloraAvatar
            key={seed ?? avatarUuid ?? displayName}
            size={floraFeedPost.avatarSize}
            avatarUuid={avatarUuid}
            displayName={displayName}
            username={username ?? undefined}
            seed={seed}
            communityName={communityName ?? undefined}
            accountBlocked={accountBlocked}
          />
        </View>

        <View style={styles.contentColumn}>
          <View style={styles.headerBand}>
            <View style={styles.postMeta}>
              <View style={styles.postMetaLink}>
                <Text style={styles.author} numberOfLines={1} ellipsizeMode="tail">
                  {label}
                </Text>
                {showHandle && username ? (
                  <>
                    <View style={styles.postMetaGap} />
                    <Text style={styles.handle} numberOfLines={1} ellipsizeMode="tail">
                      {formatAtHandle(username)}
                    </Text>
                  </>
                ) : null}
              </View>
            </View>
          </View>

          <View style={styles.postBody}>
            <TextInput
              ref={inputRef}
              style={styles.input}
              placeholder={placeholder}
              placeholderTextColor={floraColors.gray}
              multiline
              value={text}
              onChangeText={onChangeText}
              onSelectionChange={(e) => {
                const { start, end } = e.nativeEvent.selection;
                onSelectionChange(start, end);
              }}
              maxLength={maxLength}
              textAlignVertical="top"
            />
            <ComposeMediaPreview
              images={images}
              video={video}
              onRemoveImage={onRemoveImage}
              onRemoveVideo={onRemoveVideo}
            />
            <Text style={styles.counter}>
              {text.length}/{maxLength}
            </Text>
            {error ? <Text style={styles.error}>{error}</Text> : null}
          </View>
        </View>
      </View>
    </View>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  card: {
    paddingHorizontal: floraFeedPost.paddingHorizontal,
    paddingTop: floraFeedPost.paddingTop,
    paddingBottom: floraFeedPost.paddingBottom,
  },
  cardRow: {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: floraFeedPost.columnGap,
  },
  avatarCell: {
    width: floraFeedPost.avatarSize,
    height: floraFeedPost.avatarSize,
    flexShrink: 0,
  },
  contentColumn: {
    flex: 1,
    minWidth: 0,
    marginLeft: floraFeedPost.contentNudgeX,
  },
  headerBand: {
    position: "relative",
    height: floraFeedPost.avatarSize,
    paddingTop: floraFeedPost.nicknameGapFromAvatarTop,
    overflow: "visible",
  },
  postMeta: {
    flex: 1,
    minWidth: 0,
    overflow: "visible",
  },
  postMetaLink: {
    flexDirection: "row",
    flexWrap: "nowrap",
    alignItems: "baseline",
    maxWidth: "100%",
    overflow: "visible",
  },
  postMetaGap: {
    width: floraSpacing.grid - sPx(2),
    flexShrink: 0,
  },
  author: {
    color: floraColors.whiteTemplate,
    fontWeight: "300",
    fontSize: kegl(15),
    letterSpacing: tracking(0.45),
    lineHeight: floraFeedPost.nicknamePaintLineHeight,
    flexShrink: 1,
    includeFontPadding: false,
    textAlignVertical: "top",
    overflow: "visible",
    transform: [{ translateY: floraFeedPost.nicknamePaintShiftY }],
  },
  handle: {
    color: floraColors.gray,
    fontWeight: "300",
    fontSize: kegl(15),
    letterSpacing: tracking(0.45),
    lineHeight: floraFeedPost.nicknamePaintLineHeight,
    flexShrink: 0,
    includeFontPadding: false,
    textAlignVertical: "top",
    overflow: "visible",
    transform: [{ translateY: floraFeedPost.nicknamePaintShiftY }],
  },
  postBody: {
    marginTop: floraFeedPost.bodyMarginTop,
    paddingRight: floraFeedPost.contentInsetRight,
  },
  input: {
    minHeight: 1.7 * kegl(15) * 4,
    marginBottom: floraFeedPost.textMarginBottom,
    color: floraColors.grayLight,
    fontSize: kegl(15),
    fontWeight: "300",
    lineHeight: 1.7 * kegl(15),
    letterSpacing: tracking(0.45),
    paddingTop: 0,
    paddingBottom: 0,
    paddingHorizontal: 0,
    includeFontPadding: false,
  },
  counter: {
    color: floraColors.gray,
    fontSize: kegl(12),
    fontWeight: "300",
    textAlign: "right",
    marginTop: floraSpacing.gridFine,
  },
  error: {
    color: floraColors.error,
    fontSize: kegl(14),
    fontWeight: "300",
    marginTop: floraSpacing.gridFine,
  },
}));
