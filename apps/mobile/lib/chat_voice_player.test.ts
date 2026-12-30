import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("flora-audio", () => ({
  createPlayer: vi.fn(),
  getPlayerStatus: vi.fn(),
  pause: vi.fn(),
  play: vi.fn(),
  releasePlayer: vi.fn(),
  seekTo: vi.fn(),
}));

vi.mock("@/stores/music_store", () => ({
  useMusicStore: {
    getState: () => ({ playing: false, togglePlay: vi.fn() }),
  },
}));

// eslint-disable-next-line import/first -- vi.mock must be registered before the module under test loads.
import * as floraAudio from "flora-audio";

// eslint-disable-next-line import/first -- vi.mock must be registered before the module under test loads.
import {
  advanceChatVoicePoll,
  getChatVoiceSession,
  pauseChatVoicePlayback,
  toggleChatVoicePlayback,
  type ChatVoicePollCounters,
  type ChatVoiceStatusSnapshot,
} from "./chat_voice_player";

const createPlayerMock = vi.mocked(floraAudio.createPlayer);
const getPlayerStatusMock = vi.mocked(floraAudio.getPlayerStatus);
const playMock = vi.mocked(floraAudio.play);
const pauseMock = vi.mocked(floraAudio.pause);
const releasePlayerMock = vi.mocked(floraAudio.releasePlayer);

function fakeStatus(
  playing: boolean,
  positionMs: number,
  durationMs: number,
): ChatVoiceStatusSnapshot {
  return { playing, positionMs, durationMs };
}

const UNSTARTED: ChatVoicePollCounters = { sawPlaying: false, stoppedTicks: 0 };

describe("advanceChatVoicePoll", () => {
  it("keeps an unstarted session open in the middle of the track", () => {
    expect(advanceChatVoicePoll(UNSTARTED, fakeStatus(false, 0, 5000))).toEqual({
      sawPlaying: false,
      stoppedTicks: 0,
      finish: false,
    });
  });

  it("records playback and keeps the session open on a playing poll", () => {
    expect(advanceChatVoicePoll(UNSTARTED, fakeStatus(true, 120, 5000))).toEqual({
      sawPlaying: true,
      stoppedTicks: 0,
      finish: false,
    });
  });

  it("resets stopped ticks when playback resumes", () => {
    expect(
      advanceChatVoicePoll(
        { sawPlaying: true, stoppedTicks: 1 },
        fakeStatus(true, 400, 5000),
      ),
    ).toEqual({ sawPlaying: true, stoppedTicks: 0, finish: false });
  });

  it("waits one stopped tick before finishing", () => {
    expect(
      advanceChatVoicePoll(
        { sawPlaying: true, stoppedTicks: 0 },
        fakeStatus(false, 400, 5000),
      ),
    ).toEqual({ sawPlaying: true, stoppedTicks: 1, finish: false });
  });

  it("finishes after two stopped ticks once playback was seen", () => {
    expect(
      advanceChatVoicePoll(
        { sawPlaying: true, stoppedTicks: 1 },
        fakeStatus(false, 400, 5000),
      ),
    ).toEqual({ sawPlaying: true, stoppedTicks: 2, finish: true });
  });

  it("finishes at the track end without ever seeing a stop", () => {
    expect(
      advanceChatVoicePoll(UNSTARTED, fakeStatus(false, 5000, 5000)).finish,
    ).toBe(true);
  });

  it("counts the last 200 ms of the track as the end", () => {
    expect(
      advanceChatVoicePoll(UNSTARTED, fakeStatus(false, 4800, 5000)).finish,
    ).toBe(true);
    expect(
      advanceChatVoicePoll(UNSTARTED, fakeStatus(false, 4799, 5000)).finish,
    ).toBe(false);
  });

  it("does not finish at the end position while playback is running", () => {
    expect(
      advanceChatVoicePoll(UNSTARTED, fakeStatus(true, 5000, 5000)).finish,
    ).toBe(false);
  });

  it("ignores the end rule when the duration is unknown", () => {
    expect(
      advanceChatVoicePoll(UNSTARTED, fakeStatus(false, 500, 0)).finish,
    ).toBe(false);
  });

  it("still finishes an unknown-duration track after two stopped ticks", () => {
    expect(
      advanceChatVoicePoll(
        { sawPlaying: true, stoppedTicks: 1 },
        fakeStatus(false, 500, 0),
      ).finish,
    ).toBe(true);
  });
});

describe("chat voice playback over flora-audio", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    pauseChatVoicePlayback();
  });

  it("propagates a failed start and keeps the error on the bubble session", async () => {
    createPlayerMock.mockRejectedValue(new Error("boom"));

    await expect(
      toggleChatVoicePlayback("bubble-error", "/tmp/voice.m4a"),
    ).rejects.toThrow("boom");

    expect(createPlayerMock).toHaveBeenCalledWith("file:///tmp/voice.m4a");
    const session = getChatVoiceSession();
    expect(session).toMatchObject({
      activeId: "bubble-error",
      shouldPlay: false,
      playing: false,
      error: "boom",
    });
  });

  it("plays a normalized file URI and mirrors the native status", async () => {
    createPlayerMock.mockResolvedValue({ playerId: "native-1", durationMs: 1800 });
    playMock.mockResolvedValue(undefined);
    pauseMock.mockResolvedValue(undefined);
    releasePlayerMock.mockResolvedValue(undefined);
    getPlayerStatusMock.mockResolvedValue(fakeStatus(true, 20, 1800));

    await toggleChatVoicePlayback("bubble-ok", "file:/tmp/voice.m4a");

    expect(createPlayerMock).toHaveBeenCalledWith("file:///tmp/voice.m4a");
    expect(playMock).toHaveBeenCalledWith("native-1");
    expect(getChatVoiceSession()).toMatchObject({
      activeId: "bubble-ok",
      uri: "file:///tmp/voice.m4a",
      shouldPlay: true,
      playing: true,
      error: null,
    });

    pauseChatVoicePlayback();

    expect(getChatVoiceSession()).toMatchObject({
      activeId: null,
      shouldPlay: false,
      playing: false,
      error: null,
    });
    await vi.waitFor(() => {
      expect(pauseMock).toHaveBeenCalledWith("native-1");
      expect(releasePlayerMock).toHaveBeenCalledWith("native-1");
    });
  });

  it("releases the native player once when paused twice", async () => {
    createPlayerMock.mockResolvedValue({ playerId: "native-2", durationMs: 1800 });
    playMock.mockResolvedValue(undefined);
    releasePlayerMock.mockResolvedValue(undefined);
    getPlayerStatusMock.mockResolvedValue(fakeStatus(true, 20, 1800));

    await toggleChatVoicePlayback("bubble-twice", "file:///tmp/voice.m4a");

    pauseChatVoicePlayback();
    pauseChatVoicePlayback();

    await vi.waitFor(() => {
      expect(releasePlayerMock).toHaveBeenCalledTimes(1);
    });
  });
});
