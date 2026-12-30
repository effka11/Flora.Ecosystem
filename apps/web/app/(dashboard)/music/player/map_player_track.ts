import { coverColorIdToColor } from "@/app/(dashboard)/music/music_default_covers";
import { parseMusicTrackKindId } from "@/app/(dashboard)/music/music_track_kinds";
import type { MusicTrackItem } from "@/app/(dashboard)/music/music_tracks";
import type { PlayerTrack } from "@/app/(dashboard)/music/player/player_types";
import {
  apiFetchMusicTrackAudioBlob,
  type MusicFlowTrackDto,
} from "@/lib/music_api";
import { getMusicTrackCoverBlobCached } from "@/lib/music_track_cover_cache";

export function mapMusicTrackItemToPlayerTrack(track: MusicTrackItem): PlayerTrack {
  return {
    id: track.id,
    title: track.title,
    artist: track.artist,
    artistCredits: track.artistCredits,
    durationSeconds: track.durationSeconds,
    coverColor: track.coverColor,
    trackKindId: track.trackKindId,
    loadAudio: () => apiFetchMusicTrackAudioBlob(track.id),
    loadCover: track.hasCoverImage ? () => getMusicTrackCoverBlobCached(track.id) : undefined,
  };
}

export function mapMusicTrackItemsToPlayerTracks(tracks: MusicTrackItem[]): PlayerTrack[] {
  return tracks.map(mapMusicTrackItemToPlayerTrack);
}

export function mapFlowTrackDtoToPlayerTrack(track: MusicFlowTrackDto): PlayerTrack {
  return {
    id: track.trackUuid,
    title: track.title,
    artist: track.artistDisplay,
    artistCredits: track.artistCredits,
    durationSeconds: Math.max(0, Math.round(track.durationMs / 1000)),
    coverColor: coverColorIdToColor(track.coverColorId),
    trackKindId: parseMusicTrackKindId(track.trackKindId),
    loadAudio: () => apiFetchMusicTrackAudioBlob(track.trackUuid),
    loadCover: track.hasCoverImage ? () => getMusicTrackCoverBlobCached(track.trackUuid) : undefined,
  };
}

export function mapFlowTrackDtosToPlayerTracks(tracks: MusicFlowTrackDto[]): PlayerTrack[] {
  return tracks.map(mapFlowTrackDtoToPlayerTrack);
}
