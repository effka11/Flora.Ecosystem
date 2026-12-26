package social.flora.mobile.feature.messages

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

private val ThreadVoiceStopColor: Color = Color(0xE6DC3C3C)
private val ThreadVoiceBarMeColor: Color = Color(0xFFF2F4F6)

/** RN `ChatVoiceWaveform` / `ChatVoiceLiveWaveform`: 48 bars, 6+level*22 dp. */
@Composable
internal fun ThreadVoiceWaveform(
    levels: List<Float>,
    isFromMe: Boolean,
    live: Boolean,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val bars = remember(levels, live) {
        when {
            levels.isEmpty() -> List(THREAD_VOICE_WAVE_BAR_COUNT) { THREAD_VOICE_WAVE_MIN_LEVEL }
            live && levels.size == THREAD_VOICE_WAVE_BAR_COUNT -> levels
            else -> threadVoiceBars(levels)
        }
    }
    val barColor = if (isFromMe) ThreadVoiceBarMeColor.copy(alpha = 0.58f) else palette.overlay(0.68f)
    val barAlpha = if (isFromMe) 0.95f else 0.9f
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(30).dp)
            .clipToBounds(),
        horizontalArrangement = Arrangement.spacedBy(sPx(2).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        bars.forEach { level ->
            Box(
                modifier = Modifier
                    .width(sPx(2).dp)
                    .height(threadVoiceBarHeightDp(level).dp)
                    .graphicsLayer { alpha = barAlpha }
                    .background(barColor, RoundedCornerShape(999.dp)),
            )
        }
    }
}

/**
 * RN `ChatVoiceComposeBar` overlay: discard, elapsed timer, live/draft waveform
 * and the stop (recording) or send (recorded draft) chrome.
 */
@Composable
internal fun ThreadVoiceComposeBar(
    state: ThreadVoiceState,
    strings: FloraStrings,
    onDiscard: () -> Unit,
    onStop: () -> Unit,
    onSend: () -> Unit,
    modifier: Modifier = Modifier,
    sending: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val discardLabel = strings.get("mobile.chat.voice.discard")
    val stopLabel = strings.get("mobile.chat.voice.stop")
    val sendLabel = strings.get("mobile.chat.voice.send")
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = THREAD_COMPOSE_FIELD_MIN_HEIGHT_DP.dp)
            .clip(RoundedCornerShape(THREAD_COMPOSE_RADIUS_DP.dp))
            .background(palette.bg)
            .border(
                1.dp,
                palette.greenDark,
                RoundedCornerShape(THREAD_COMPOSE_RADIUS_DP.dp),
            )
            .padding(horizontal = sPx(14).dp, vertical = 0.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        Box(
            modifier = Modifier
                .size(sPx(28).dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDiscard,
                )
                .semantics { contentDescription = discardLabel },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "trash-outline",
                size = sPx(20).sp,
                color = palette.gray,
            )
        }
        Text(
            text = formatThreadVoiceDuration(state.elapsedMs),
            modifier = Modifier.widthIn(min = sPx(36).dp),
            style = rnTextStyle(
                fontSize = THREAD_BUBBLE_TIME_FONT_SIZE,
                weight = FontWeight.Normal,
                color = palette.gray,
                includeFontPadding = false,
            ).copy(fontFeatureSettings = "tnum"),
            maxLines = 1,
            softWrap = false,
        )
        Box(
            modifier = Modifier
                .weight(1f)
                .height(sPx(30).dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            ThreadVoiceWaveform(
                levels = state.waveform,
                isFromMe = true,
                live = state.recording,
            )
        }
        if (state.recording) {
            Box(
                modifier = Modifier
                    .size(sPx(28).dp)
                    .clip(CircleShape)
                    .background(ThreadVoiceStopColor)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onStop,
                    )
                    .semantics { contentDescription = stopLabel },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .size(sPx(12).dp)
                        .clip(RoundedCornerShape(sPx(2).dp))
                        .background(palette.whiteTemplate),
                )
            }
        } else {
            Box(
                modifier = Modifier
                    .size(sPx(28).dp)
                    .clickable(
                        enabled = state.canSend && !sending,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onSend,
                    )
                    .semantics { contentDescription = sendLabel },
                contentAlignment = Alignment.Center,
            ) {
                if (sending) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(sPx(16).dp),
                        color = palette.greenLight,
                        strokeWidth = 2.dp,
                    )
                } else {
                    Ionicon(
                        name = "send",
                        size = sPx(18).sp,
                        color = if (state.canSend) palette.greenLight else palette.gray,
                    )
                }
            }
        }
    }
}

/**
 * RN `ChatVoiceMessageCard` inside a voice bubble: play/pause circle, waveform,
 * duration label and the send-time slot.
 */
@Composable
internal fun ThreadVoiceMessageCard(
    durationMs: Long,
    waveform: List<Float>,
    isFromMe: Boolean,
    playing: Boolean,
    strings: FloraStrings,
    onTogglePlay: () -> Unit,
    modifier: Modifier = Modifier,
    timeLabel: String = "",
    receipt: ThreadDeliveryState? = null,
    showTime: Boolean = true,
) {
    val palette = LocalFloraPalette.current
    val label = strings.get(
        if (playing) "mobile.chat.voice.pause" else "mobile.chat.voice.play",
    )
    val playBg = if (isFromMe) palette.whiteTemplate else palette.greenLight
    val durationColor = if (isFromMe) {
        palette.whiteTemplate.copy(alpha = 0.78f)
    } else {
        palette.gray
    }
    val timeColor = if (isFromMe) {
        palette.whiteTemplate.copy(alpha = 0.85f)
    } else {
        palette.messagesBubbleThemTime.copy(alpha = 0.85f)
    }
    Row(
        modifier = modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(
            modifier = Modifier
                .size(sPx(THREAD_VOICE_PLAY_DP.toInt()).dp)
                .clip(CircleShape)
                .background(playBg)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onTogglePlay,
                )
                .semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = if (playing) "pause" else "play",
                size = sPx(18).sp,
                color = palette.greenDark,
            )
        }
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
        ) {
            ThreadVoiceWaveform(
                levels = waveform,
                isFromMe = isFromMe,
                live = false,
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(THREAD_VOICE_ROW_HEIGHT_DP.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Text(
                    text = formatThreadVoiceDuration(durationMs),
                    style = rnTextStyle(
                        fontSize = THREAD_BUBBLE_TIME_FONT_SIZE,
                        weight = FontWeight.Normal,
                        color = durationColor,
                        letterSpacing = 0.36,
                        lineHeight = 15,
                        includeFontPadding = false,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (showTime && timeLabel.isNotEmpty()) {
                    Row(
                        modifier = Modifier.weight(1f),
                        horizontalArrangement = Arrangement.End,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = timeLabel,
                            style = rnTextStyle(
                                fontSize = THREAD_BUBBLE_TIME_FONT_SIZE,
                                weight = FontWeight.Normal,
                                color = timeColor,
                                lineHeight = 15,
                                includeFontPadding = false,
                            ),
                            maxLines = 1,
                            softWrap = false,
                        )
                        if (receipt != null) {
                            ThreadReadReceipt(
                                state = receipt,
                                modifier = Modifier.padding(start = 4.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}
