import { invoke } from "@tauri-apps/api/core";

export type FloatingBarMode = "text" | "voice" | "notes" | "minimized";

export interface NativeVoicePermissions {
  microphone: string;
  speech: string;
  ready: boolean;
}

export interface NativeVoiceState {
  state: "idle" | "listening" | "user_speaking" | "paused" | "speaking" | string;
  audio_level: number;
  waveform: number[];
  partial_transcript: string;
  final_transcript: string;
  utterance_ready: boolean;
  is_speaking: boolean;
  speech_finished: boolean;
  error: string | null;
}

export async function setFloatingBarLayout(
  mode: FloatingBarMode,
  width: number,
  height: number,
  focus = false,
): Promise<void> {
  await invoke("floating_bar_set_layout", { mode, width, height, focus });
}

export async function hideFloatingBar(): Promise<void> {
  await invoke("floating_bar_hide");
}

export async function startFloatingBarDrag(): Promise<void> {
  await invoke("floating_bar_start_drag");
}

export async function getClipboardFilePaths(): Promise<string[]> {
  return await invoke<string[]>("clipboard_get_file_paths");
}

export async function openConversationInMain(conversationId: string): Promise<void> {
  await invoke("floating_bar_open_in_main", { conversationId });
}

export async function getVoicePermissions(): Promise<NativeVoicePermissions> {
  return await invoke<NativeVoicePermissions>("voice_get_permissions");
}

export async function requestVoicePermissions(): Promise<NativeVoicePermissions> {
  return await invoke<NativeVoicePermissions>("voice_request_permissions");
}

export async function startVoiceListening(locale = "id-ID"): Promise<string> {
  return await invoke<string>("voice_start_listening", { locale });
}

export async function pauseVoiceListening(): Promise<string> {
  return await invoke<string>("voice_pause_listening");
}

export async function stopVoiceSession(): Promise<void> {
  await invoke("voice_stop_session");
}

export async function pollVoiceState(): Promise<NativeVoiceState> {
  return await invoke<NativeVoiceState>("voice_poll_state");
}

export async function speakVoiceText(text: string, locale = "id-ID"): Promise<void> {
  await invoke("voice_speak_text", { text, locale });
}

export async function stopVoiceSpeaking(): Promise<void> {
  await invoke("voice_stop_speaking");
}
