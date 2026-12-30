import { afterEach, describe, expect, it, vi } from "vitest";

import {
  FloraAudioError,
  FLORA_AUDIO_ERROR_CODES,
  FLORA_AUDIO_MAX_DURATION_MS,
  FLORA_AUDIO_MIN_DURATION_MS,
  cancelRecording,
  createFloraAudio,
  createPlayer,
  getPlayerStatus,
  getRecordingLevel,
  getRecordingStatus,
  pause,
  play,
  releaseAllPlayers,
  releasePlayer,
  requestMicrophonePermissions,
  seekTo,
  startRecording,
  stopRecording,
  type FloraAudioNativeModule,
} from "./index";

// The wrapper must be importable without a React Native runtime: the native lookup is replaced
// with an absent module here, while the behaviour under test is driven by explicit fakes.
vi.mock("expo-modules-core", () => ({
  requireOptionalNativeModule: () => null,
}));

type NativeRecording = {
  uri: string;
  fileName: string;
  mimeType: string;
  durationMs: number;
  sizeBytes: number;
};

const RECORDING: NativeRecording = {
  uri: "file:///cache/flora_audio/voice_20261203T101112345Z.m4a",
  fileName: "voice_20261203T101112345Z.m4a",
  mimeType: "audio/mp4",
  durationMs: 4_200,
  sizeBytes: 33_600,
};

type FakeNative = FloraAudioNativeModule & {
  starts: number[];
  createdSources: string[];
  state(): "idle" | "recording";
};

type FakeOptions = {
  permission?: unknown;
  stopFailure?: string;
  recording?: unknown;
};

function nativeFailure(code: string, message = "native failure"): Error {
  return Object.assign(new Error(message), { code });
}

function createFakeNative(options: FakeOptions = {}): FakeNative {
  let state: "idle" | "recording" = "idle";
  let cancelled = false;
  let pending: unknown = null;
  let recordings = 0;
  let players = 0;
  const starts: number[] = [];
  const createdSources: string[] = [];
  const playerState = new Map<
    string,
    { uri: string; playing: boolean; positionMs: number; durationMs: number }
  >();
  const hasPermission = Object.prototype.hasOwnProperty.call(options, "permission");

  return {
    starts,
    createdSources,
    state: () => state,
    requestMicrophonePermissions: async () =>
      hasPermission ? options.permission : { granted: true, canAskAgain: true },
    startRecording: async (maxDurationMs: number) => {
      if (state === "recording") {
        throw nativeFailure(FLORA_AUDIO_ERROR_CODES.alreadyRecording);
      }
      starts.push(maxDurationMs);
      state = "recording";
      cancelled = false;
      pending = null;
      recordings += 1;
      return { recordingId: `recording-${recordings}` };
    },
    stopRecording: async () => {
      if (options.stopFailure !== undefined) {
        throw nativeFailure(options.stopFailure);
      }
      if (state === "recording") {
        state = "idle";
        return options.recording ?? RECORDING;
      }
      if (cancelled) {
        cancelled = false;
        return null;
      }
      if (pending !== null) {
        const value = pending;
        pending = null;
        return value;
      }
      throw nativeFailure(FLORA_AUDIO_ERROR_CODES.notRecording);
    },
    cancelRecording: async () => {
      state = "idle";
      pending = null;
      cancelled = true;
    },
    getRecordingStatus: async () => state,
    getRecordingLevel: async () => (state === "recording" ? -32.5 : -160),
    createPlayer: async (sourceUri: string) => {
      createdSources.push(sourceUri);
      players += 1;
      const playerId = `player-${players}`;
      playerState.set(playerId, {
        uri: sourceUri,
        playing: false,
        positionMs: 0,
        durationMs: 2_400,
      });
      return { playerId, durationMs: 2_400 };
    },
    play: async (playerId: string) => {
      const player = playerState.get(playerId);
      if (!player) throw nativeFailure(FLORA_AUDIO_ERROR_CODES.playerNotFound);
      player.playing = true;
    },
    pause: async (playerId: string) => {
      const player = playerState.get(playerId);
      if (!player) throw nativeFailure(FLORA_AUDIO_ERROR_CODES.playerNotFound);
      player.playing = false;
    },
    seekTo: async (playerId: string, positionMs: number) => {
      const player = playerState.get(playerId);
      if (!player) throw nativeFailure(FLORA_AUDIO_ERROR_CODES.playerNotFound);
      player.positionMs = positionMs;
    },
    getPlayerStatus: async (playerId: string) => {
      const player = playerState.get(playerId);
      if (!player) throw nativeFailure(FLORA_AUDIO_ERROR_CODES.playerNotFound);
      return {
        playing: player.playing,
        positionMs: player.positionMs,
        durationMs: player.durationMs,
      };
    },
    releasePlayer: async (playerId: string) => {
      playerState.delete(playerId);
    },
    releaseAllPlayers: async () => {
      playerState.clear();
    },
  };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the permission surface", () => {
  it("maps the native response to the public permission shape", async () => {
    const cases: [unknown, { granted: boolean; canAskAgain: boolean }][] = [
      [{ granted: true, canAskAgain: false }, { granted: true, canAskAgain: false }],
      [{ status: "granted", canAskAgain: true }, { granted: true, canAskAgain: true }],
      [{ status: "denied", canAskAgain: true }, { granted: false, canAskAgain: true }],
      [{ granted: false }, { granted: false, canAskAgain: false }],
      [undefined, { granted: false, canAskAgain: false }],
      ["granted", { granted: false, canAskAgain: false }],
    ];

    for (const [permission, expected] of cases) {
      const audio = createFloraAudio(createFakeNative({ permission }));
      await expect(audio.requestMicrophonePermissions()).resolves.toEqual(expected);
    }
  });

  it("reports a denial when the native permission request fails", async () => {
    const native = createFakeNative();
    native.requestMicrophonePermissions = async () => {
      throw new Error("permission bridge is gone");
    };
    const audio = createFloraAudio(native);

    await expect(audio.requestMicrophonePermissions()).resolves.toEqual({
      granted: false,
      canAskAgain: false,
    });
  });
});

describe("the recording state machine", () => {
  it("walks idle to recording and back with the finalized asset", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await expect(audio.getRecordingStatus()).resolves.toBe("idle");
    await expect(audio.startRecording()).resolves.toEqual({ recordingId: "recording-1" });
    await expect(audio.getRecordingStatus()).resolves.toBe("recording");
    await expect(audio.stopRecording()).resolves.toEqual(RECORDING);
    await expect(audio.getRecordingStatus()).resolves.toBe("idle");
  });

  it("rejects a second start with a stable code", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await audio.startRecording();
    await expect(audio.startRecording()).rejects.toMatchObject({
      name: "FloraAudioError",
      code: FLORA_AUDIO_ERROR_CODES.alreadyRecording,
    });
    expect(native.starts).toHaveLength(1);
  });

  it("rejects a stop while idle with a stable code", async () => {
    const audio = createFloraAudio(createFakeNative());

    const failure = await audio.stopRecording().catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(FloraAudioError);
    expect((failure as FloraAudioError).code).toBe(FLORA_AUDIO_ERROR_CODES.notRecording);
  });

  it("returns null on the stop that follows cancel and reports idle afterwards", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await audio.startRecording();
    await audio.cancelRecording();
    await expect(audio.getRecordingStatus()).resolves.toBe("idle");
    await expect(audio.stopRecording()).resolves.toBeNull();
    await expect(audio.stopRecording()).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.notRecording,
    });
  });

  it("reports a size-cap failure with the stable recording_too_large code", async () => {
    const native = createFakeNative({
      stopFailure: FLORA_AUDIO_ERROR_CODES.recordingTooLarge,
    });
    const audio = createFloraAudio(native);

    await audio.startRecording();
    await expect(audio.stopRecording()).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.recordingTooLarge,
    });
  });

  it("rejects a malformed native asset instead of returning it", async () => {
    const native = createFakeNative({ recording: { ...RECORDING, uri: "" } });
    const audio = createFloraAudio(native);

    await audio.startRecording();
    await expect(audio.stopRecording()).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.recordingFailed,
    });
  });

  it("replaces an unknown native failure with a stable code and no native text", async () => {
    const native = createFakeNative();
    native.stopRecording = async () => {
      throw nativeFailure("E_WEIRD", `cannot finalize ${RECORDING.uri}`);
    };
    const audio = createFloraAudio(native);

    await audio.startRecording();
    const failure = await audio.stopRecording().catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(FloraAudioError);
    expect((failure as FloraAudioError).code).toBe(FLORA_AUDIO_ERROR_CODES.recordingFailed);
    expect((failure as Error).message).not.toContain(RECORDING.uri);
    expect((failure as Error).message).not.toContain(RECORDING.fileName);
  });
});

describe("the recording level surface", () => {
  it("passes a dBFS reading through while recording and reports silence while idle", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await expect(audio.getRecordingLevel()).resolves.toBe(-160);
    await audio.startRecording();
    await expect(audio.getRecordingLevel()).resolves.toBe(-32.5);
    await audio.stopRecording();
    await expect(audio.getRecordingLevel()).resolves.toBe(-160);
  });

  it("clamps a reading into the [-160, 0] dBFS range", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);
    const cases: [unknown, number][] = [
      [1.5, 0],
      [0, 0],
      [-0.5, -0.5],
      [-159.75, -159.75],
      [-400, -160],
    ];

    for (const [level, expected] of cases) {
      native.getRecordingLevel = async () => level;
      await expect(audio.getRecordingLevel()).resolves.toBe(expected);
    }
  });

  it("reads a malformed reading as silence", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);
    const malformed: unknown[] = [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      undefined,
      null,
      "loud",
      {},
      true,
    ];

    for (const level of malformed) {
      native.getRecordingLevel = async () => level;
      await expect(audio.getRecordingLevel()).resolves.toBe(-160);
    }
  });

  it("reads a failed poll as silence instead of throwing", async () => {
    const native = createFakeNative();
    native.getRecordingLevel = async () => {
      throw nativeFailure("E_METERING", "metering bridge is gone");
    };
    const audio = createFloraAudio(native);

    await expect(audio.getRecordingLevel()).resolves.toBe(-160);
  });

  it("resolves silence without the native module", async () => {
    const audio = createFloraAudio(null);

    await expect(audio.getRecordingLevel()).resolves.toBe(-160);
    await expect(getRecordingLevel()).resolves.toBe(-160);
  });
});

describe("the duration clamp", () => {
  it("clamps the requested duration to one second through thirty minutes", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);
    const requested: (number | undefined)[] = [
      undefined,
      0,
      -1,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      90_000,
      90_000.6,
      FLORA_AUDIO_MAX_DURATION_MS * 4,
    ];

    for (const maxDurationMs of requested) {
      await audio.startRecording(maxDurationMs === undefined ? undefined : { maxDurationMs });
      await audio.cancelRecording();
    }

    expect(native.starts).toEqual([
      FLORA_AUDIO_MAX_DURATION_MS,
      FLORA_AUDIO_MIN_DURATION_MS,
      FLORA_AUDIO_MIN_DURATION_MS,
      FLORA_AUDIO_MAX_DURATION_MS,
      FLORA_AUDIO_MAX_DURATION_MS,
      90_000,
      90_001,
      FLORA_AUDIO_MAX_DURATION_MS,
    ]);
  });
});

describe("the player surface", () => {
  const SOURCE = RECORDING.uri;

  it("creates a player and drives play, seek, status and release", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await expect(audio.createPlayer(SOURCE)).resolves.toEqual({
      playerId: "player-1",
      durationMs: 2_400,
    });
    expect(native.createdSources).toEqual([SOURCE]);

    await audio.play("player-1");
    await expect(audio.getPlayerStatus("player-1")).resolves.toEqual({
      playing: true,
      positionMs: 0,
      durationMs: 2_400,
    });

    await audio.seekTo("player-1", 1_200);
    await expect(audio.getPlayerStatus("player-1")).resolves.toEqual({
      playing: true,
      positionMs: 1_200,
      durationMs: 2_400,
    });

    await audio.pause("player-1");
    await expect(audio.getPlayerStatus("player-1")).resolves.toEqual({
      playing: false,
      positionMs: 1_200,
      durationMs: 2_400,
    });

    await audio.releasePlayer("player-1");
    await expect(audio.getPlayerStatus("player-1")).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.playerNotFound,
    });
    await expect(audio.releaseAllPlayers()).resolves.toBeUndefined();
  });

  it("rejects sources that are not local files before the bridge", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);
    const sources = [
      "",
      "https://example.com/voice.m4a",
      "content://media/external/audio/1",
      "file://bad\u0000name",
    ];

    for (const source of sources) {
      await expect(audio.createPlayer(source)).rejects.toMatchObject({
        name: "FloraAudioError",
        code: FLORA_AUDIO_ERROR_CODES.invalidSource,
      });
    }
    expect(native.createdSources).toEqual([]);
  });

  it("maps an unknown player id to player_not_found", async () => {
    const audio = createFloraAudio(createFakeNative());
    const operations = [
      () => audio.play("missing"),
      () => audio.pause("missing"),
      () => audio.seekTo("missing", 10),
      () => audio.getPlayerStatus("missing"),
    ];

    for (const operation of operations) {
      await expect(operation()).rejects.toMatchObject({
        code: FLORA_AUDIO_ERROR_CODES.playerNotFound,
      });
    }
  });

  it("rejects malformed positions and clamps the reported position", async () => {
    const native = createFakeNative();
    const audio = createFloraAudio(native);
    await audio.createPlayer(SOURCE);

    await expect(audio.seekTo("player-1", -1)).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.playerFailed,
    });
    await expect(audio.seekTo("player-1", Number.NaN)).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.playerFailed,
    });

    native.getPlayerStatus = async () => ({
      playing: true,
      positionMs: 9_999,
      durationMs: 2_400,
    });
    await expect(audio.getPlayerStatus("player-1")).resolves.toEqual({
      playing: true,
      positionMs: 2_400,
      durationMs: 2_400,
    });

    native.getPlayerStatus = async () => ({ playing: "yes" });
    await expect(audio.getPlayerStatus("player-1")).rejects.toMatchObject({
      code: FLORA_AUDIO_ERROR_CODES.playerFailed,
    });
  });

  it("replaces an unknown native failure with a stable code and no native text", async () => {
    const native = createFakeNative();
    native.getPlayerStatus = async () => {
      throw nativeFailure("E_WEIRD", `cannot read ${SOURCE}`);
    };
    const audio = createFloraAudio(native);
    await audio.createPlayer(SOURCE);

    const failure = await audio.getPlayerStatus("player-1").catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(FloraAudioError);
    expect((failure as FloraAudioError).code).toBe(FLORA_AUDIO_ERROR_CODES.playerFailed);
    expect((failure as Error).message).not.toContain(SOURCE);
  });
});

describe("logging", () => {
  it("keeps the URI and the file name out of the console and out of failures", async () => {
    const methods = ["debug", "info", "log", "warn", "error"] as const;
    const spies = methods.map((method) =>
      vi.spyOn(console, method).mockImplementation(() => {}),
    );
    const native = createFakeNative();
    const audio = createFloraAudio(native);

    await audio.requestMicrophonePermissions();
    await audio.startRecording();
    const recording = await audio.stopRecording();
    await audio.cancelRecording();
    await audio.stopRecording().catch(() => undefined);
    const playback = await audio.createPlayer(RECORDING.uri);
    await audio.play(playback.playerId);
    await audio.pause(playback.playerId);
    await audio.seekTo(playback.playerId, 10);
    await audio.getPlayerStatus(playback.playerId);
    await audio.releasePlayer(playback.playerId);
    await audio.releaseAllPlayers();

    expect(recording).toEqual(RECORDING);
    for (const spy of spies) {
      expect(spy).not.toHaveBeenCalled();
    }
  });
});

describe("a build without the native module", () => {
  it("reports no permission, idle status and a harmless cancel", async () => {
    await expect(requestMicrophonePermissions()).resolves.toEqual({
      granted: false,
      canAskAgain: false,
    });
    await expect(getRecordingStatus()).resolves.toBe("idle");
    await expect(stopRecording()).resolves.toBeNull();
    await expect(cancelRecording()).resolves.toBeUndefined();
  });

  it("rejects a start with the module_unavailable code", async () => {
    await expect(startRecording()).rejects.toMatchObject({
      name: "FloraAudioError",
      code: FLORA_AUDIO_ERROR_CODES.moduleUnavailable,
    });
  });

  it("rejects player operations with module_unavailable and keeps cleanup harmless", async () => {
    const expected = {
      name: "FloraAudioError",
      code: FLORA_AUDIO_ERROR_CODES.moduleUnavailable,
    };

    await expect(createPlayer(RECORDING.uri)).rejects.toMatchObject(expected);
    await expect(play("player-1")).rejects.toMatchObject(expected);
    await expect(pause("player-1")).rejects.toMatchObject(expected);
    await expect(seekTo("player-1", 0)).rejects.toMatchObject(expected);
    await expect(getPlayerStatus("player-1")).rejects.toMatchObject(expected);
    await expect(releasePlayer("player-1")).resolves.toBeUndefined();
    await expect(releaseAllPlayers()).resolves.toBeUndefined();
  });
});
