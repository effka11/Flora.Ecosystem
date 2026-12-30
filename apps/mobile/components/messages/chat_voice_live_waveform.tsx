import { memo, useEffect, useReducer } from "react";

import { ChatVoiceWaveform } from "@/components/messages/chat_voice_waveform";
import {
  getLiveWaveformDisplay,
  subscribeLiveWaveformDisplay,
} from "@/lib/voice_waveform_live_bus";

type Props = {
  isFromMe?: boolean;
};

/** Live-волна: подписка на bus, ре-рендер только этого виджета. */
function ChatVoiceLiveWaveformInner({ isFromMe = true }: Props) {
  const [, bump] = useReducer((tick: number) => tick + 1, 0);

  useEffect(() => subscribeLiveWaveformDisplay(() => bump()), []);

  return <ChatVoiceWaveform levels={getLiveWaveformDisplay()} isFromMe={isFromMe} live />;
}

export const ChatVoiceLiveWaveform = memo(ChatVoiceLiveWaveformInner);
