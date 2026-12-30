import { pauseChatVoicePlayback } from "@/lib/chat_voice_player";

/** Stop shared chat-voice playback (navigate away, open another media, etc.). */
export function stopActiveVoicePlayback(): void {
  pauseChatVoicePlayback();
}
