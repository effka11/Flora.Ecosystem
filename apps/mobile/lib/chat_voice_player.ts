/**
 * Imperative shared chat-voice player (no React effect ownership).
 *
 * Audio runs in the local `flora-audio` native player: it accepts only local
 * `file://` sources and reports progress through `getPlayerStatus`, so the
 * session mirrors polled status instead of player events.
 */
import {
  createPlayer,
  getPlayerStatus,
  pause,
  play,
  releasePlayer,
  seekTo,
  type FloraAudioPlayerStatus,
} from "flora-audio";

import { normalizePlayableAudioUri } from "@/lib/voice_playback_audio";
import { useMusicStore } from "@/stores/music_store";

type Listener = () => void;

export type ChatVoiceSession = {
  activeId: string | null;
  uri: string | null;
  shouldPlay: boolean;
  token: number;
  playing: boolean;
  error: string | null;
};

/** Status polling cadence; stop ticks are counted per poll. */
export const CHAT_VOICE_POLL_INTERVAL_MS = 200;
/** Consecutive stopped polls after playback that finish the session. */
export const CHAT_VOICE_STOP_TICKS = 2;
/** Distance to the track end that counts as finished before `playing` drops. */
export const CHAT_VOICE_END_SLACK_MS = 200;

/** Window for `play()` to report a running player before the start fails. */
const START_TIMEOUT_MS = 1_000;
/** Gap between start-confirmation status reads. */
const START_POLL_MS = 40;

export type ChatVoiceStatusSnapshot = {
  playing: boolean;
  positionMs: number;
  durationMs: number;
};

export type ChatVoicePollCounters = {
  sawPlaying: boolean;
  stoppedTicks: number;
};

export type ChatVoicePollDecision = ChatVoicePollCounters & {
  finish: boolean;
};

let session: ChatVoiceSession = {
  activeId: null,
  uri: null,
  shouldPlay: false,
  token: 0,
  playing: false,
  error: null,
};

let nativePlayerId: string | null = null;
let playGeneration = 0;
let watchTimer: ReturnType<typeof setTimeout> | null = null;

const listeners = new Set<Listener>();

function emit(): void {
  for (const listener of listeners) listener();
}

function setSession(patch: Partial<ChatVoiceSession>): void {
  session = { ...session, ...patch };
  emit();
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error && err.message.trim() ? err.message : fallback;
}

/** The native status has no finish flag: the end is derived from the position. */
function reachedEnd(status: ChatVoiceStatusSnapshot): boolean {
  return (
    status.durationMs > 0 &&
    status.positionMs >= status.durationMs - CHAT_VOICE_END_SLACK_MS &&
    !status.playing
  );
}

/**
 * Pure finish rule for one poll: once playback was observed, two stopped polls
 * end the session; a position at the track end ends it even if the stop was
 * never observed. The counters are carried into the next poll.
 */
export function advanceChatVoicePoll(
  counters: ChatVoicePollCounters,
  status: ChatVoiceStatusSnapshot,
): ChatVoicePollDecision {
  const sawPlaying = counters.sawPlaying || status.playing;
  const stoppedTicks = status.playing
    ? 0
    : counters.stoppedTicks + (counters.sawPlaying ? 1 : 0);
  return {
    sawPlaying,
    stoppedTicks,
    finish:
      (sawPlaying && !status.playing && stoppedTicks >= CHAT_VOICE_STOP_TICKS) ||
      reachedEnd(status),
  };
}

function stopWatch(): void {
  if (watchTimer) {
    clearTimeout(watchTimer);
    watchTimer = null;
  }
}

/** Takes ownership of the current id so a repeated release is a no-op. */
function takeNativePlayerId(): string | null {
  const id = nativePlayerId;
  nativePlayerId = null;
  return id;
}

/**
 * Pause, optionally rewind, then release a native player. Bridge failures stay
 * contained: cleanup runs on cancel, error and finish paths and never throws.
 */
function disposeNativePlayer(nativeId: string | null, rewind: boolean): void {
  if (!nativeId) return;
  void (async () => {
    try {
      await pause(nativeId);
    } catch {
      // The player may already be gone; the release below still has to run.
    }
    if (rewind) {
      try {
        await seekTo(nativeId, 0);
      } catch {
        // Rewind is cosmetic once the session is idle.
      }
    }
    try {
      await releasePlayer(nativeId);
    } catch {
      // A release failure leaves nothing the session can retry.
    }
  })();
}

function finishPlaybackSession(): void {
  stopWatch();
  // The session goes idle before native cleanup settles: the poll loop is
  // stopped and a finished bubble must not stay active while the bridge
  // tears the player down.
  setSession({
    shouldPlay: false,
    playing: false,
    activeId: null,
    error: null,
  });
  disposeNativePlayer(takeNativePlayerId(), true);
}

/** Session-level failure for the active bubble; `activeId` is kept so the card shows it. */
function failActivePlayback(err: unknown): void {
  stopWatch();
  const nativeId = takeNativePlayerId();
  setSession({
    error: errorMessage(err, "Не удалось воспроизвести"),
    shouldPlay: false,
    playing: false,
  });
  disposeNativePlayer(nativeId, false);
}

function startWatch(gen: number, nativeId: string, sawPlaying: boolean): void {
  stopWatch();
  let counters: ChatVoicePollCounters = { sawPlaying, stoppedTicks: 0 };

  function stillActive(): boolean {
    return gen === playGeneration && nativePlayerId === nativeId;
  }

  async function tick(): Promise<void> {
    watchTimer = null;
    if (!stillActive()) {
      stopWatch();
      return;
    }
    let status: FloraAudioPlayerStatus;
    try {
      status = await getPlayerStatus(nativeId);
    } catch (err) {
      if (stillActive()) failActivePlayback(err);
      return;
    }
    if (!stillActive()) return;

    const decision = advanceChatVoicePoll(counters, status);
    counters = {
      sawPlaying: decision.sawPlaying,
      stoppedTicks: decision.stoppedTicks,
    };
    if (session.playing !== status.playing) {
      setSession({ playing: status.playing });
    }
    if (decision.finish) {
      finishPlaybackSession();
      return;
    }
    watchTimer = setTimeout(() => {
      void tick();
    }, CHAT_VOICE_POLL_INTERVAL_MS);
  }

  watchTimer = setTimeout(() => {
    void tick();
  }, CHAT_VOICE_POLL_INTERVAL_MS);
}

/**
 * `play()` only proves the native call returned; the first status read proves
 * the player is running. A clip that already ended is returned as-is and is
 * finished by the poll loop through the end-position rule.
 */
async function confirmPlaybackStarted(
  nativeId: string,
  gen: number,
): Promise<FloraAudioPlayerStatus> {
  const deadline = Date.now() + START_TIMEOUT_MS;
  while (Date.now() < deadline) {
    if (gen !== playGeneration || nativePlayerId !== nativeId) {
      throw new Error("cancelled");
    }
    const status = await getPlayerStatus(nativeId);
    if (status.playing || reachedEnd(status)) return status;
    await sleep(START_POLL_MS);
  }
  throw new Error("Плеер не запустил воспроизведение");
}

export function subscribeChatVoicePlayer(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getChatVoiceSession(): ChatVoiceSession {
  return session;
}

export function isChatVoicePlaying(playerId: string): boolean {
  return session.activeId === playerId && session.playing;
}

export function pauseChatVoicePlayback(): void {
  playGeneration += 1;
  stopWatch();
  const nativeId = takeNativePlayerId();
  setSession({
    shouldPlay: false,
    playing: false,
    activeId: null,
    error: null,
  });
  disposeNativePlayer(nativeId, false);
}

export async function toggleChatVoicePlayback(
  playerId: string,
  uri: string,
): Promise<void> {
  if (!uri.trim()) throw new Error("Пустой URI голосового");

  if (session.activeId === playerId && session.playing) {
    pauseChatVoicePlayback();
    return;
  }
  // Ignore double-tap while the same bubble is still starting.
  if (session.activeId === playerId && session.shouldPlay) {
    return;
  }

  try {
    const music = useMusicStore.getState();
    if (music.playing && typeof music.togglePlay === "function") {
      music.togglePlay();
    }
  } catch {
    /* music store optional */
  }

  // The native player opens local files itself and rejects every other scheme.
  const playable = normalizePlayableAudioUri(uri.trim());
  const gen = ++playGeneration;

  setSession({
    activeId: playerId,
    uri: playable,
    shouldPlay: true,
    token: session.token + 1,
    playing: false,
    error: null,
  });

  disposeNativePlayer(takeNativePlayerId(), false);

  try {
    const created = await createPlayer(playable);
    if (gen !== playGeneration) {
      disposeNativePlayer(created.playerId, false);
      return;
    }
    nativePlayerId = created.playerId;

    await play(created.playerId);
    if (gen !== playGeneration) return;

    const status = await confirmPlaybackStarted(created.playerId, gen);
    if (gen !== playGeneration) return;

    setSession({ playing: status.playing, shouldPlay: true, error: null });
    startWatch(gen, created.playerId, status.playing);
  } catch (err) {
    if (gen !== playGeneration) return;
    const message = errorMessage(err, "Не удалось воспроизвести");
    if (message === "cancelled") return;
    failActivePlayback(err);
    throw err instanceof Error ? err : new Error(message);
  }
}
