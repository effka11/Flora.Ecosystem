import { useFloraTheme } from "@/lib/flora_theme_provider";
import { liveGridStyles } from "@/lib/live_grid_styles";
import { Ionicons } from "@expo/vector-icons";
import { apiGetMusicArtist, apiGetMusicArtistTracks } from "@flora/client-core/api";
import { useQuery } from "@tanstack/react-query";
import { useLocalSearchParams } from "expo-router";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import { MusicDetailLayout } from "@/components/music/music_detail_layout";
import { MusicTracksList } from "@/components/music/music_sections";
import { mapMusicTracksDto } from "@/lib/music/music_models";
import { musicTrackItemsToPlayerTracks } from "@/lib/music/music_player_mapping";
import { useMusicStore } from "@/stores/music_store";
import { useSPx } from "@/lib/flora_grid_provider";
import { floraColors, floraSpacing, kegl, sPx } from "@/lib/theme";

function routeParam(value: string | string[] | undefined): string {
  return Array.isArray(value) ? value[0] ?? "" : value ?? "";
}

export default function MusicArtistScreen() {
  useFloraTheme();
  const sp = useSPx();
  const params = useLocalSearchParams<{ artistUuid?: string }>();
  const artistUuid = routeParam(params.artistUuid);
  const playQueue = useMusicStore((s) => s.playQueue);

  const artistQuery = useQuery({
    queryKey: ["music-artist", artistUuid],
    enabled: artistUuid.length > 0,
    queryFn: () => apiGetMusicArtist(artistUuid),
  });
  const tracksQuery = useQuery({
    queryKey: ["music-artist-tracks", artistUuid, 1],
    enabled: artistUuid.length > 0,
    queryFn: () => apiGetMusicArtistTracks(artistUuid, 1, 40),
  });

  const artist = artistQuery.data;
  const tracks = mapMusicTracksDto(tracksQuery.data?.tracks ?? []);

  return (
    <MusicDetailLayout title={artist?.displayName ?? "Исполнитель"} subtitle={artist ? `${artist.tracksCount} треков` : null}>
      {artistQuery.isLoading || tracksQuery.isLoading ? (
        <View style={styles.loading}>
          <ActivityIndicator color={floraColors.greenLight} />
        </View>
      ) : artistQuery.isError || !artist ? (
        <Text style={styles.emptyHint}>Не удалось загрузить исполнителя.</Text>
      ) : (
        <ScrollView contentContainerStyle={styles.content} showsVerticalScrollIndicator={false}>
          <View style={styles.hero}>
            <View style={styles.artistCover}>
              <Ionicons name="person" size={sp(34)} color={floraColors.greenDark} />
            </View>
            <View style={styles.heroMeta}>
              <Text style={styles.heroTitle}>{artist.displayName}</Text>
              <Text style={styles.heroSubtitle}>{artist.tracksCount} треков</Text>
              <Pressable
                style={({ pressed }) => [styles.playAllBtn, pressed && styles.pressed, tracks.length === 0 && styles.disabled]}
                onPress={() => {
                  if (tracks.length > 0) {
                    playQueue(musicTrackItemsToPlayerTracks(tracks), 0, { sourceId: `artist:${artist.artistUuid}` });
                  }
                }}
                disabled={tracks.length === 0}
              >
                <Ionicons name="play" size={sp(16)} color={floraColors.greenDark} />
                <Text style={styles.playAllText}>Слушать</Text>
              </Pressable>
            </View>
          </View>
          <MusicTracksList title="Треки исполнителя" tracks={tracks} sourceId={`artist:${artist.artistUuid}`} />
        </ScrollView>
      )}
    </MusicDetailLayout>
  );
}

const styles = liveGridStyles(() => StyleSheet.create({
  content: {
    paddingVertical: floraSpacing.grid,
    paddingBottom: floraSpacing.grid * 7,
    gap: floraSpacing.grid,
  },
  loading: {
    flex: 1,
    alignItems: "center",
    justifyContent: "center",
  },
  emptyHint: {
    color: floraColors.gray,
    textAlign: "center",
    marginTop: floraSpacing.grid * 3,
  },
  hero: {
    marginHorizontal: floraSpacing.grid,
    flexDirection: "row",
    gap: floraSpacing.grid,
    padding: floraSpacing.grid,
    borderRadius: sPx(18),
    backgroundColor: floraColors.surface,
    borderWidth: 1,
    borderColor: floraColors.overlay(0.08),
  },
  artistCover: {
    width: sPx(92),
    height: sPx(92),
    borderRadius: sPx(46),
    backgroundColor: floraColors.greenLight,
    alignItems: "center",
    justifyContent: "center",
  },
  heroMeta: {
    flex: 1,
    minWidth: 0,
    justifyContent: "center",
    gap: floraSpacing.gridFine,
  },
  heroTitle: {
    color: floraColors.whiteTemplate,
    fontSize: kegl(20),
    fontWeight: "300",
  },
  heroSubtitle: {
    color: floraColors.gray,
    fontSize: kegl(13),
  },
  playAllBtn: {
    alignSelf: "flex-start",
    minHeight: sPx(36),
    borderRadius: 999,
    flexDirection: "row",
    alignItems: "center",
    gap: floraSpacing.gridFine,
    paddingHorizontal: floraSpacing.grid,
    backgroundColor: floraColors.greenLight,
    marginTop: floraSpacing.gridFine,
  },
  playAllText: {
    color: floraColors.greenDark,
    fontSize: kegl(14),
  },
  pressed: {
    opacity: 0.72,
  },
  disabled: {
    opacity: 0.5,
  },
}));
