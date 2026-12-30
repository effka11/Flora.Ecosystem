import { mapPlaylistSummaryDto, type PlaylistItem } from "@/app/(dashboard)/music/music_playlists";
import { mapMusicTrackDtoToItem } from "@/app/(dashboard)/music/music_track_mappers";
import type { MusicTrackItem } from "@/app/(dashboard)/music/music_tracks";
import { invalidateMusicCaches, musicLibraryCache, musicPlaylistsCache } from "@/lib/dashboard_preload";

export type MusicLibrarySnapshot = {
  tracks: MusicTrackItem[];
  playlists: PlaylistItem[];
};

export function peekMusicLibrarySnapshot(): MusicLibrarySnapshot | null {
  const library = musicLibraryCache.peek();
  const playlists = musicPlaylistsCache.peek();
  if (!library || !playlists) return null;
  return {
    tracks: library.map(mapMusicTrackDtoToItem),
    playlists: playlists.map(mapPlaylistSummaryDto),
  };
}

export async function loadMusicLibrarySnapshot(options?: { refresh?: boolean }): Promise<MusicLibrarySnapshot> {
  if (options?.refresh) {
    invalidateMusicCaches();
  }

  const [library, playlistRows] = await Promise.all([musicLibraryCache.get(), musicPlaylistsCache.get()]);
  musicLibraryCache.set(library);
  musicPlaylistsCache.set(playlistRows);

  return {
    tracks: library.map(mapMusicTrackDtoToItem),
    playlists: playlistRows.map(mapPlaylistSummaryDto),
  };
}
