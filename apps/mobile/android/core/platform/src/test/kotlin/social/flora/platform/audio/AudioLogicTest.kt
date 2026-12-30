package social.flora.platform.audio

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioLogicTest {
    @Test
    fun `max duration clamps rounds and defaults on NaN`() {
        assertEquals(AudioLogic.DEFAULT_MAX_DURATION_MS, AudioLogic.clampMaxDurationMs(Double.NaN))
        assertEquals(AudioLogic.MIN_MAX_DURATION_MS, AudioLogic.clampMaxDurationMs(0.0))
        assertEquals(AudioLogic.MIN_MAX_DURATION_MS, AudioLogic.clampMaxDurationMs(500.4))
        assertEquals(5_001L, AudioLogic.clampMaxDurationMs(5_000.6))
        assertEquals(AudioLogic.DEFAULT_MAX_DURATION_MS, AudioLogic.clampMaxDurationMs(1.0e15))
    }

    @Test
    fun `output file name uses UTC timestamp and m4a extension`() {
        assertEquals("voice_19700101T000000000Z.m4a", AudioLogic.outputFileName(0L))
        assertEquals(
            "voice_20250113T174405006Z.m4a",
            AudioLogic.outputFileName(1_736_790_245_006L),
        )
    }

    @Test
    fun `amplitude converts to clamped dbfs`() {
        assertEquals(AudioLogic.MIN_LEVEL_DBFS, AudioLogic.amplitudeToDbfs(0), 0.0)
        assertEquals(AudioLogic.MIN_LEVEL_DBFS, AudioLogic.amplitudeToDbfs(-10), 0.0)
        assertEquals(0.0, AudioLogic.amplitudeToDbfs(32_767), 0.0001)
        assertEquals(-6.0206, AudioLogic.amplitudeToDbfs(16_384), 0.001)
        assertEquals(0.0, AudioLogic.amplitudeToDbfs(Int.MAX_VALUE), 0.0)
    }

    @Test
    fun `meter level applies RN gain and floor`() {
        assertEquals(AudioLogic.WAVE_MIN_LEVEL, AudioLogic.waveLevelFromMeter(AudioLogic.MIN_LEVEL_DBFS), 0.0001f)
        assertEquals(AudioLogic.WAVE_MIN_LEVEL, AudioLogic.waveLevelFromMeter(Double.NaN), 0.0001f)
        assertEquals(1.0f, AudioLogic.waveLevelFromMeter(0.0), 0.0001f)
        assertEquals(0.24f, AudioLogic.waveLevelFromMeter(-20.0), 0.0001f)
    }

    @Test
    fun `boost lifts live display peak to target without changing floor`() {
        val boosted = AudioLogic.boostLiveWaveformForDisplay(listOf(0.12f, 0.5f, 0.4f))
        assertEquals(0.12f, boosted[0], 0.0001f)
        assertEquals(0.78f, boosted[1], 0.0001f)
        assertEquals(0.6063f, boosted[2], 0.001f)
        val silent = listOf(0.12f, 0.13f)
        assertEquals(silent, AudioLogic.boostLiveWaveformForDisplay(silent))
    }

    @Test
    fun `scrolling inline waveform pads tails and buckets`() {
        assertEquals(
            listOf(0.12f, 0.12f, 0.5f, 0.6f),
            AudioLogic.buildScrollingInlineWaveform(listOf(0.5f, 0.6f), total = 4),
        )
        assertEquals(
            listOf(0.12f, 0.12f, 0.12f, 0.12f),
            AudioLogic.buildScrollingInlineWaveform(emptyList(), total = 4),
        )
        assertEquals(
            listOf(0.4f, 0.5f, 0.6f),
            AudioLogic.buildScrollingInlineWaveform(listOf(0.1f, 0.4f, 0.5f, 0.6f), total = 3),
        )
        val boosted = AudioLogic.buildScrollingInlineWaveform(
            listOf(0.12f, 0.5f),
            total = 2,
            matchExtractSensitivity = true,
        )
        assertEquals(0.78f, boosted[1], 0.0001f)
    }

    @Test
    fun `waveform bucket keeps segment peaks and handles empty input`() {
        assertEquals(
            listOf(0.9f, 0.4f),
            AudioLogic.bucketVoiceWaveformByMax(listOf(0.2f, 0.9f, 0.3f, 0.4f), 2),
        )
        assertEquals(
            listOf(0.12f, 0.12f, 0.12f),
            AudioLogic.bucketVoiceWaveformByMax(emptyList(), 3),
        )
        assertTrue(AudioLogic.bucketVoiceWaveformByMax(listOf(0.5f), 0).isEmpty())
    }

    @Test
    fun `voice duration formats m ss with rounding`() {
        assertEquals("0:00", AudioLogic.formatDuration(0L))
        assertEquals("0:01", AudioLogic.formatDuration(999L))
        assertEquals("0:01", AudioLogic.formatDuration(1_000L))
        assertEquals("0:02", AudioLogic.formatDuration(1_500L))
        assertEquals("0:07", AudioLogic.formatDuration(7_000L))
        assertEquals("1:00", AudioLogic.formatDuration(59_999L))
        assertEquals("0:00", AudioLogic.formatDuration(-5_000L))
    }

    @Test
    fun `local file uri accepts only plain file paths`() {
        assertTrue(AudioLogic.isValidLocalFileUri("file:///data/user/0/app/cache/flora_audio/a.m4a"))
        assertFalse(AudioLogic.isValidLocalFileUri(""))
        assertFalse(AudioLogic.isValidLocalFileUri("file://"))
        assertFalse(AudioLogic.isValidLocalFileUri("https://example.com/a.m4a"))
        assertFalse(AudioLogic.isValidLocalFileUri("content://media/external/audio/1"))
        assertFalse(AudioLogic.isValidLocalFileUri("file:///tmp/a\u0000b.m4a"))
    }

    @Test
    fun `auto finalize triggers on duration or size margin`() {
        assertFalse(AudioLogic.shouldAutoFinalize(999L, 1_000L, 0L))
        assertTrue(AudioLogic.shouldAutoFinalize(1_000L, 1_000L, 0L))
        val threshold = AudioLogic.MAX_UPLOAD_BYTES - AudioLogic.SIZE_STOP_MARGIN_BYTES
        assertFalse(AudioLogic.shouldAutoFinalize(10L, 1_000L, threshold - 1L))
        assertTrue(AudioLogic.shouldAutoFinalize(10L, 1_000L, threshold))
    }

    @Test
    fun `recording size validation rejects empty and oversized files`() {
        assertEquals(AudioLogic.ERROR_RECORDING_FAILED, AudioLogic.validateRecordingSize(0L))
        assertEquals(AudioLogic.ERROR_RECORDING_FAILED, AudioLogic.validateRecordingSize(-1L))
        assertNull(AudioLogic.validateRecordingSize(1L))
        assertNull(AudioLogic.validateRecordingSize(AudioLogic.MAX_UPLOAD_BYTES))
        assertEquals(
            AudioLogic.ERROR_TOO_LARGE,
            AudioLogic.validateRecordingSize(AudioLogic.MAX_UPLOAD_BYTES + 1L),
        )
    }

    @Test
    fun `seek target and player status clamp position`() {
        assertEquals(0L, AudioLogic.clampSeekTarget(Double.NaN, 1_000L))
        assertEquals(0L, AudioLogic.clampSeekTarget(-5.0, 1_000L))
        assertEquals(500L, AudioLogic.clampSeekTarget(500.4, 1_000L))
        assertEquals(1_000L, AudioLogic.clampSeekTarget(1_500.0, 1_000L))
        assertEquals(124L, AudioLogic.clampSeekTarget(123.6, 0L))

        val status = AudioLogic.playerStatus(playing = true, positionMs = 1_200L, durationMs = 1_000L)
        assertEquals(AudioPlayerStatus(true, 1_000L, 1_000L), status)
        val idle = AudioLogic.playerStatus(playing = false, positionMs = -10L, durationMs = -1L)
        assertEquals(AudioPlayerStatus(false, 0L, 0L), idle)
    }

    @Test
    fun `background policy cancels only active recording`() {
        assertEquals("idle", AudioLogic.statusLabel(false))
        assertEquals("recording", AudioLogic.statusLabel(true))
        assertTrue(AudioLogic.shouldCancelOnBackground(recording = true, appInForeground = false))
        assertFalse(AudioLogic.shouldCancelOnBackground(recording = true, appInForeground = true))
        assertFalse(AudioLogic.shouldCancelOnBackground(recording = false, appInForeground = false))
        assertEquals(
            "The voice recording exceeds the maximum allowed size.",
            AudioLogic.failureMessage(AudioLogic.ERROR_TOO_LARGE),
        )
        assertEquals(
            "The voice recording could not be finalized.",
            AudioLogic.failureMessage(AudioLogic.ERROR_RECORDING_FAILED),
        )
    }
}
