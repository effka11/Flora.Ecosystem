import { requireOptionalNativeModule } from "expo-modules-core";

/** 1 second: the smallest useful auto-stop window for the max-duration parameter. */
export const FLORA_AUDIO_MIN_DURATION_MS = 1_000;

/** 30 minutes; mirrors `VOICE_MAX_DURATION_MS` in `apps/mobile/lib/voice_limits.ts`. */
export const FLORA_AUDIO_MAX_DURATION_MS = 30 * 60_000;

/** 14 MiB; mirrors `VOICE_MAX_UPLOAD_BYTES` in `apps/mobile/lib/voice_limits.ts`. */
export const FLORA_AUDIO_MAX_UPLOAD_BYTES = 14 * 1024 * 1024;

export const FLORA_AUDIO_MIME_TYPE = "audio/mp4" as const;

/** dBFS floor of the recording meter: silence, an idle recorder and a missing module. */
export const FLORA_AUDIO_SILENCE_DBFS = -160;

export type FloraPermission = {
  granted: boolean;
  canAskAgain: boolean;
};

export type FloraAudioRecording = {
  uri: string;
  fileName: string;
  mimeType: typeof FLORA_AUDIO_MIME_TYPE;
  durationMs: number;
  sizeBytes: number;
};

export type FloraAudioStatus = "idle" | "recording";

export type FloraAudioStartOptions = {
  maxDurationMs?: number;
};

export const FLORA_AUDIO_ERROR_CODES = {
  moduleUnavailable: "module_unavailable",
  microphonePermissionDenied: "microphone_permission_denied",
  alreadyRecording: "recording_already_in_progress",
  notRecording: "not_recording",
  recordingTooLarge: "recording_too_large",
  recordingFailed: "recording_failed",
  invalidSource: "invalid_source",
  playerNotFound: "player_not_found",
  playerFailed: "player_failed",
} as const;

export type FloraAudioErrorCode =
  (typeof FLORA_AUDIO_ERROR_CODES)[keyof typeof FLORA_AUDIO_ERROR_CODES];

const ERROR_MESSAGES: Record<FloraAudioErrorCode, string> = {
  [FLORA_AUDIO_ERROR_CODES.moduleUnavailable]:
    "The Flora audio native module is not available in this build.",
  [FLORA_AUDIO_ERROR_CODES.microphonePermissionDenied]:
    "Microphone permission is required to record voice messages.",
  [FLORA_AUDIO_ERROR_CODES.alreadyRecording]: "A voice recording is already in progress.",
  [FLORA_AUDIO_ERROR_CODES.notRecording]: "No voice recording is in progress.",
  [FLORA_AUDIO_ERROR_CODES.recordingTooLarge]:
    "The voice recording exceeds the maximum allowed size.",
  [FLORA_AUDIO_ERROR_CODES.recordingFailed]: "The voice recording could not be completed.",
  [FLORA_AUDIO_ERROR_CODES.invalidSource]:
    "The audio source must be a local file:// URI.",
  [FLORA_AUDIO_ERROR_CODES.playerNotFound]: "The audio player is not available.",
  [FLORA_AUDIO_ERROR_CODES.playerFailed]: "The audio player could not complete the operation.",
};

export class FloraAudioError extends Error {
  readonly code: FloraAudioErrorCode;

  constructor(code: FloraAudioErrorCode, message: string = ERROR_MESSAGES[code]) {
    super(message);
    this.name = "FloraAudioError";
    this.code = code;
  }
}

/**
 * Raw native contract. The wrapper only relies on these methods and never on the native error
 * text: messages may contain file paths and must not reach logs or callers.
 */
export type FloraAudioNativeModule = {
  requestMicrophonePermissions(): Promise<unknown>;
  startRecording(maxDurationMs: number): Promise<unknown>;
  stopRecording(): Promise<unknown>;
  cancelRecording(): Promise<void>;
  getRecordingStatus(): Promise<unknown>;
  getRecordingLevel(): Promise<unknown>;
  createPlayer(sourceUri: string): Promise<unknown>;
  play(playerId: string): Promise<void>;
  pause(playerId: string): Promise<void>;
  seekTo(playerId: string, positionMs: number): Promise<void>;
  getPlayerStatus(playerId: string): Promise<unknown>;
  releasePlayer(playerId: string): Promise<void>;
  releaseAllPlayers(): Promise<void>;
};

export type FloraAudioPlayer = {
  playerId: string;
  durationMs: number;
};

export type FloraAudioPlayerStatus = {
  playing: boolean;
  positionMs: number;
  durationMs: number;
};

export type FloraAudio = {
  requestMicrophonePermissions(): Promise<FloraPermission>;
  startRecording(options?: FloraAudioStartOptions): Promise<{ recordingId: string }>;
  stopRecording(): Promise<FloraAudioRecording | null>;
  cancelRecording(): Promise<void>;
  getRecordingStatus(): Promise<FloraAudioStatus>;
  getRecordingLevel(): Promise<number>;
  createPlayer(sourceUri: string): Promise<FloraAudioPlayer>;
  play(playerId: string): Promise<void>;
  pause(playerId: string): Promise<void>;
  seekTo(playerId: string, positionMs: number): Promise<void>;
  getPlayerStatus(playerId: string): Promise<FloraAudioPlayerStatus>;
  releasePlayer(playerId: string): Promise<void>;
  releaseAllPlayers(): Promise<void>;
};

const NATIVE_MODULE_NAME = "FloraAudio";

const KNOWN_ERROR_CODES: ReadonlySet<string> = new Set(
  Object.values(FLORA_AUDIO_ERROR_CODES),
);

function clampMaxDurationMs(value: number | undefined): number {
  if (value === undefined || !Number.isFinite(value)) {
    return FLORA_AUDIO_MAX_DURATION_MS;
  }
  return Math.min(
    FLORA_AUDIO_MAX_DURATION_MS,
    Math.max(FLORA_AUDIO_MIN_DURATION_MS, Math.round(value)),
  );
}

function readObject(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>)
    : null;
}

function mapPermission(value: unknown): FloraPermission {
  const response = readObject(value);
  if (response === null) {
    return { granted: false, canAskAgain: false };
  }
  return {
    granted: response.granted === true || response.status === "granted",
    canAskAgain: response.canAskAgain === true,
  };
}

function readRecording(value: unknown): FloraAudioRecording | null {
  const response = readObject(value);
  if (response === null) {
    return null;
  }
  const { uri, fileName, mimeType, durationMs, sizeBytes } = response;
  if (typeof uri !== "string" || uri.length === 0) {
    return null;
  }
  if (typeof fileName !== "string" || fileName.length === 0) {
    return null;
  }
  if (mimeType !== FLORA_AUDIO_MIME_TYPE) {
    return null;
  }
  if (typeof durationMs !== "number" || !Number.isFinite(durationMs) || durationMs < 0) {
    return null;
  }
  if (typeof sizeBytes !== "number" || !Number.isFinite(sizeBytes) || sizeBytes < 0) {
    return null;
  }
  return {
    uri,
    fileName,
    mimeType: FLORA_AUDIO_MIME_TYPE,
    durationMs: Math.round(durationMs),
    sizeBytes: Math.round(sizeBytes),
  };
}

function readRecordingLevel(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return FLORA_AUDIO_SILENCE_DBFS;
  }
  return Math.min(0, Math.max(FLORA_AUDIO_SILENCE_DBFS, value));
}

function readNativeErrorCode(error: unknown): string | null {
  const record = readObject(error);
  const code = record?.code;
  return typeof code === "string" ? code : null;
}

function normalizeNativeError(
  error: unknown,
  fallbackCode: FloraAudioErrorCode,
): FloraAudioError {
  if (error instanceof FloraAudioError) {
    return error;
  }
  const code = readNativeErrorCode(error);
  if (code !== null && KNOWN_ERROR_CODES.has(code)) {
    return new FloraAudioError(code as FloraAudioErrorCode);
  }
  return new FloraAudioError(fallbackCode);
}

/**
 * Playback only accepts local files: the native players never open HTTP or
 * content URIs, so the source is validated before the bridge call.
 */
function normalizeLocalFileUri(value: unknown): string {
  if (
    typeof value !== "string" ||
    !value.startsWith("file://") ||
    value.includes("\u0000")
  ) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.invalidSource);
  }
  return value;
}

function normalizePlayerId(value: unknown): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerNotFound);
  }
  return value;
}

function normalizePositionMs(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  return Math.round(value);
}

function readPlayer(value: unknown): FloraAudioPlayer {
  const response = readObject(value);
  const playerId = response?.playerId;
  const durationMs = response?.durationMs;
  if (typeof playerId !== "string" || playerId.length === 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  if (typeof durationMs !== "number" || !Number.isFinite(durationMs) || durationMs < 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  return { playerId, durationMs: Math.round(durationMs) };
}

function readPlayerStatus(value: unknown): FloraAudioPlayerStatus {
  const response = readObject(value);
  const playing = response?.playing;
  const positionMs = response?.positionMs;
  const durationMs = response?.durationMs;
  if (typeof playing !== "boolean") {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  if (typeof positionMs !== "number" || !Number.isFinite(positionMs) || positionMs < 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  if (typeof durationMs !== "number" || !Number.isFinite(durationMs) || durationMs < 0) {
    throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.playerFailed);
  }
  const duration = Math.round(durationMs);
  const position = Math.round(positionMs);
  return {
    playing,
    positionMs: duration > 0 ? Math.min(position, duration) : position,
    durationMs: duration,
  };
}

function createUnavailableFloraAudio(): FloraAudio {
  return {
    async requestMicrophonePermissions() {
      return { granted: false, canAskAgain: false };
    },
    async startRecording() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async stopRecording() {
      return null;
    },
    async cancelRecording() {
      return;
    },
    async getRecordingStatus() {
      return "idle";
    },
    async getRecordingLevel() {
      return FLORA_AUDIO_SILENCE_DBFS;
    },
    async createPlayer() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async play() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async pause() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async seekTo() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async getPlayerStatus() {
      throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.moduleUnavailable);
    },
    async releasePlayer() {
      return;
    },
    async releaseAllPlayers() {
      return;
    },
  };
}

/**
 * Builds the public surface over a native module. Exposed so the wrapper can be exercised with a
 * fake in unit tests; production code uses the module-level functions below.
 */
export function createFloraAudio(native: FloraAudioNativeModule | null): FloraAudio {
  if (native === null) {
    return createUnavailableFloraAudio();
  }

  return {
    async requestMicrophonePermissions() {
      try {
        return mapPermission(await native.requestMicrophonePermissions());
      } catch {
        // A failed permission request is reported as a denial; the OS owns the retry policy.
        return { granted: false, canAskAgain: false };
      }
    },

    async startRecording(options) {
      const maxDurationMs = clampMaxDurationMs(options?.maxDurationMs);
      let response: unknown;
      try {
        response = await native.startRecording(maxDurationMs);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.recordingFailed);
      }
      const recordingId = readObject(response)?.recordingId;
      if (typeof recordingId !== "string" || recordingId.length === 0) {
        throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.recordingFailed);
      }
      return { recordingId };
    },

    async stopRecording() {
      let response: unknown;
      try {
        response = await native.stopRecording();
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.recordingFailed);
      }
      if (response === null || response === undefined) {
        return null;
      }
      const recording = readRecording(response);
      if (recording === null) {
        throw new FloraAudioError(FLORA_AUDIO_ERROR_CODES.recordingFailed);
      }
      return recording;
    },

    async cancelRecording() {
      try {
        await native.cancelRecording();
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.recordingFailed);
      }
    },

    async getRecordingStatus() {
      try {
        const status = await native.getRecordingStatus();
        return status === "recording" ? "recording" : "idle";
      } catch {
        return "idle";
      }
    },

    async getRecordingLevel() {
      try {
        return readRecordingLevel(await native.getRecordingLevel());
      } catch {
        // A metering poll is best-effort: a bridge failure reads as silence, never as an error.
        return FLORA_AUDIO_SILENCE_DBFS;
      }
    },

    async createPlayer(sourceUri) {
      const localUri = normalizeLocalFileUri(sourceUri);
      let response: unknown;
      try {
        response = await native.createPlayer(localUri);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
      return readPlayer(response);
    },

    async play(playerId) {
      const id = normalizePlayerId(playerId);
      try {
        await native.play(id);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
    },

    async pause(playerId) {
      const id = normalizePlayerId(playerId);
      try {
        await native.pause(id);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
    },

    async seekTo(playerId, positionMs) {
      const id = normalizePlayerId(playerId);
      const position = normalizePositionMs(positionMs);
      try {
        await native.seekTo(id, position);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
    },

    async getPlayerStatus(playerId) {
      const id = normalizePlayerId(playerId);
      let response: unknown;
      try {
        response = await native.getPlayerStatus(id);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
      return readPlayerStatus(response);
    },

    async releasePlayer(playerId) {
      // Cleanup paths stay harmless: an empty id has no player to release.
      if (typeof playerId !== "string" || playerId.length === 0) {
        return;
      }
      try {
        await native.releasePlayer(playerId);
      } catch (error) {
        throw normalizeNativeError(error, FLORA_AUDIO_ERROR_CODES.playerFailed);
      }
    },

    async releaseAllPlayers() {
      try {
        await native.releaseAllPlayers();
      } catch {
        // Cleanup must not surface bridge failures to a caller that is tearing down.
      }
    },
  };
}

const nativeModule = requireOptionalNativeModule<FloraAudioNativeModule>(NATIVE_MODULE_NAME);
const audio = createFloraAudio(nativeModule);

export function requestMicrophonePermissions(): Promise<FloraPermission> {
  return audio.requestMicrophonePermissions();
}

export function startRecording(
  options?: FloraAudioStartOptions,
): Promise<{ recordingId: string }> {
  return audio.startRecording(options);
}

export function stopRecording(): Promise<FloraAudioRecording | null> {
  return audio.stopRecording();
}

export function cancelRecording(): Promise<void> {
  return audio.cancelRecording();
}

export function getRecordingStatus(): Promise<FloraAudioStatus> {
  return audio.getRecordingStatus();
}

export function getRecordingLevel(): Promise<number> {
  return audio.getRecordingLevel();
}

export function createPlayer(sourceUri: string): Promise<FloraAudioPlayer> {
  return audio.createPlayer(sourceUri);
}

export function play(playerId: string): Promise<void> {
  return audio.play(playerId);
}

export function pause(playerId: string): Promise<void> {
  return audio.pause(playerId);
}

export function seekTo(playerId: string, positionMs: number): Promise<void> {
  return audio.seekTo(playerId, positionMs);
}

export function getPlayerStatus(playerId: string): Promise<FloraAudioPlayerStatus> {
  return audio.getPlayerStatus(playerId);
}

export function releasePlayer(playerId: string): Promise<void> {
  return audio.releasePlayer(playerId);
}

export function releaseAllPlayers(): Promise<void> {
  return audio.releaseAllPlayers();
}
