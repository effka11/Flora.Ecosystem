import {
  cancelRecording,
  FLORA_AUDIO_ERROR_CODES,
  FloraAudioError,
  getRecordingLevel,
  getRecordingStatus,
  requestMicrophonePermissions,
  startRecording,
  stopRecording,
} from "flora-audio";

import { useCallback, useEffect, useRef, useState } from "react";

import { AppState, type AppStateStatus } from "react-native";

import {
  buildInlineComposeWaveform,
  simpleWaveform,
  VOICE_INLINE_WAVE_BAR_COUNT,
  VOICE_LIVE_METER_INTERVAL_MS,
  VOICE_LIVE_WAVE_UI_INTERVAL_MS,
  VOICE_WAVE_MIN_LEVEL,
  waveLevelFromMeter,
} from "@/lib/voice_waveform";

import {
  publishLiveWaveformDisplay,
  resetLiveWaveformDisplay,
} from "@/lib/voice_waveform_live_bus";

import { warmVoiceTranscodeEngine } from "@/lib/voice_transcode";

import { VOICE_MAX_DURATION_MS } from "@/lib/voice_limits";

/** Native recorder status cadence: detects a capture finalized by duration or size. */
const VOICE_NATIVE_STATUS_CHECK_INTERVAL_MS = 1_000;

export type RecordedVoiceDraft = {
  uri: string;
  durationMs: number;
  contentType: string;
  waveform: number[];
};

type UseVoiceRecorderOptions = {
  onRecorded: (draft: RecordedVoiceDraft) => void;
};

/**
 * Native recorder failures carry English text and may embed file paths; the
 * user sees the existing Russian copy instead. Errors thrown by this hook are
 * already user-facing and keep their message.
 */
function voiceAudioErrorMessage(err: unknown, fallback: string): string {
  if (err instanceof FloraAudioError) {
    return err.code === FLORA_AUDIO_ERROR_CODES.notRecording ? "Запись пуста." : fallback;
  }
  return err instanceof Error && err.message.trim() ? err.message : fallback;
}

export function useVoiceRecorder({ onRecorded }: UseVoiceRecorderOptions) {
  const [recording, setRecording] = useState(false);
  const [starting, setStarting] = useState(false);
  const [recordingStartedAt, setRecordingStartedAt] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  const liveLevelsRef = useRef<number[]>([]);
  const meterIntervalRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const meterWindowPeakRef = useRef(VOICE_WAVE_MIN_LEVEL);
  const meterLastPushAtRef = useRef(0);
  const levelInFlightRef = useRef(false);
  const statusInFlightRef = useRef(false);
  const lastStatusCheckAtRef = useRef(0);
  const startedAtRef = useRef(0);
  const cancelledRef = useRef(false);
  const recordingRef = useRef(false);
  const startingRef = useRef(false);
  const stoppingRef = useRef(false);
  const stopRequestedRef = useRef(false);
  const stopRef = useRef<(() => Promise<void>) | null>(null);
  /** Bumped on every start and stop so late bridge replies stay in their session. */
  const sessionRef = useRef(0);

  const clearMeterInterval = useCallback(() => {
    if (meterIntervalRef.current) {
      clearInterval(meterIntervalRef.current);
      meterIntervalRef.current = null;
    }
  }, []);

  const pushMeterWindow = useCallback(() => {
    const next = [...liveLevelsRef.current, meterWindowPeakRef.current];
    liveLevelsRef.current =
      next.length > VOICE_INLINE_WAVE_BAR_COUNT * 4
        ? next.slice(-VOICE_INLINE_WAVE_BAR_COUNT * 4)
        : next;
    meterWindowPeakRef.current = VOICE_WAVE_MIN_LEVEL;
    publishLiveWaveformDisplay(liveLevelsRef.current);
  }, []);

  const startMeterLoop = useCallback(() => {
    clearMeterInterval();
    meterWindowPeakRef.current = VOICE_WAVE_MIN_LEVEL;
    meterLastPushAtRef.current = Date.now();
    lastStatusCheckAtRef.current = Date.now();
    levelInFlightRef.current = false;
    statusInFlightRef.current = false;
    resetLiveWaveformDisplay();
    const session = sessionRef.current;

    meterIntervalRef.current = setInterval(() => {
      if (!recordingRef.current) return;
      const now = Date.now();

      // One bridge level call in flight at a time: a slow reply skips a tick
      // instead of stacking polls.
      if (!levelInFlightRef.current) {
        levelInFlightRef.current = true;
        void getRecordingLevel()
          .then((dbfs) => {
            if (sessionRef.current !== session || !recordingRef.current) return;
            const framePeak = waveLevelFromMeter(dbfs);
            meterWindowPeakRef.current = Math.max(meterWindowPeakRef.current, framePeak);
          })
          .catch(() => {
            // A metering failure reads as silence and never aborts the recording.
          })
          .finally(() => {
            levelInFlightRef.current = false;
          });
      }

      if (now - meterLastPushAtRef.current >= VOICE_LIVE_WAVE_UI_INTERVAL_MS) {
        meterLastPushAtRef.current = now;
        pushMeterWindow();
      }

      if (now - startedAtRef.current >= VOICE_MAX_DURATION_MS) {
        void stopRef.current?.();
      }

      // The native recorder finalizes on its own at the duration or size cap;
      // the hook then collects the pending asset through the normal stop path.
      if (
        !statusInFlightRef.current &&
        now - lastStatusCheckAtRef.current >= VOICE_NATIVE_STATUS_CHECK_INTERVAL_MS
      ) {
        lastStatusCheckAtRef.current = now;
        statusInFlightRef.current = true;
        void getRecordingStatus()
          .then((status) => {
            if (status === "idle" && sessionRef.current === session && recordingRef.current) {
              void stopRef.current?.();
            }
          })
          .catch(() => {
            // The wrapper already maps a status failure to "idle"; a late
            // rejection has nothing left to decide.
          })
          .finally(() => {
            statusInFlightRef.current = false;
          });
      }
    }, VOICE_LIVE_METER_INTERVAL_MS);
  }, [clearMeterInterval, pushMeterWindow]);

  useEffect(() => {
    if (!recording) return;
    const onAppState = (state: AppStateStatus) => {
      if (state !== "active") {
        cancelledRef.current = true;
        void stopRef.current?.();
      }
    };
    const sub = AppState.addEventListener("change", onAppState);
    return () => sub.remove();
  }, [recording]);

  const start = useCallback(async () => {
    if (recordingRef.current || startingRef.current) return;

    setError(null);
    cancelledRef.current = false;
    stopRequestedRef.current = false;
    warmVoiceTranscodeEngine();

    startingRef.current = true;
    setStarting(true);

    try {
      const permission = await requestMicrophonePermissions();
      if (!permission.granted) {
        throw new Error("Нет доступа к микрофону.");
      }

      liveLevelsRef.current = [];
      resetLiveWaveformDisplay();

      if (stopRequestedRef.current || cancelledRef.current) return;

      await startRecording({ maxDurationMs: VOICE_MAX_DURATION_MS });

      if (stopRequestedRef.current || cancelledRef.current) {
        try {
          await cancelRecording();
        } catch {
          // The capture is already gone; nothing else to release.
        }
        return;
      }

      sessionRef.current += 1;
      recordingRef.current = true;
      startedAtRef.current = Date.now();
      setRecordingStartedAt(startedAtRef.current);
      setRecording(true);
      startMeterLoop();
    } catch (err) {
      setError(voiceAudioErrorMessage(err, "Не удалось начать запись."));
      recordingRef.current = false;
      setRecording(false);
      setRecordingStartedAt(null);
      clearMeterInterval();
    } finally {
      startingRef.current = false;
      setStarting(false);
    }
  }, [clearMeterInterval, startMeterLoop]);

  const stop = useCallback(async () => {
    if (startingRef.current) {
      // The capture is still being prepared; cancel it once start() resolves.
      stopRequestedRef.current = true;
      cancelledRef.current = true;
      return;
    }
    if (stoppingRef.current) return;
    if (!recordingRef.current) return;

    stoppingRef.current = true;
    recordingRef.current = false;
    sessionRef.current += 1;
    clearMeterInterval();
    setRecording(false);
    setRecordingStartedAt(null);

    try {
      if (cancelledRef.current) {
        try {
          await cancelRecording();
        } catch {
          // A cancelled capture is best-effort cleanup.
        }
        return;
      }

      pushMeterWindow();

      const recordingAsset = await stopRecording();
      if (cancelledRef.current) return;
      if (recordingAsset === null) throw new Error("Запись пуста.");

      const elapsedMs = Math.max(1, Date.now() - startedAtRef.current);
      // The native watchdog stops at the cap and can overshoot it by a tick;
      // the draft duration must never exceed the product limit.
      const durationMs = Math.min(
        VOICE_MAX_DURATION_MS,
        recordingAsset.durationMs > 0 ? Math.round(recordingAsset.durationMs) : elapsedMs,
      );

      const waveform =
        liveLevelsRef.current.length > 0
          ? buildInlineComposeWaveform(liveLevelsRef.current, false)
          : simpleWaveform(VOICE_INLINE_WAVE_BAR_COUNT, durationMs);

      onRecorded({
        uri: recordingAsset.uri,
        durationMs,
        contentType: "audio/mp4",
        waveform,
      });
    } catch (err) {
      setError(voiceAudioErrorMessage(err, "Не удалось сохранить запись."));
    } finally {
      stoppingRef.current = false;
    }
  }, [clearMeterInterval, onRecorded, pushMeterWindow]);

  stopRef.current = stop;

  const discard = useCallback(async () => {
    cancelledRef.current = true;
    stopRequestedRef.current = true;
    recordingRef.current = false;
    startingRef.current = false;
    sessionRef.current += 1;

    setStarting(false);
    clearMeterInterval();
    setRecording(false);
    setRecordingStartedAt(null);
    liveLevelsRef.current = [];
    resetLiveWaveformDisplay();

    try {
      await cancelRecording();
    } catch {
      // Cancel is best-effort: the bridge may already have released the capture.
    }
  }, [clearMeterInterval]);

  const showStopControl = recording || starting;

  return {
    recording,
    starting,
    showStopControl,
    recordingStartedAt,
    error,
    start,
    stop,
    discard,
    setError,
  };
}
