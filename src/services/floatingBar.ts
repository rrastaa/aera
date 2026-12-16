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
  audio_wav_base64: string | null;
  has_speech: boolean;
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

export async function resetFloatingBarPositions(): Promise<void> {
  await invoke("floating_bar_reset_positions");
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

export async function startVoiceListening(
  locale = "id-ID",
  autoFinalize = true,
  silenceTimeout = 0.8,
): Promise<string> {
  return await invoke<string>("voice_start_listening", {
    locale,
    autoFinalize,
    silenceTimeout,
  });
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

export async function speakVoiceText(
  text: string,
  locale = "id-ID",
  rate = 1.03,
  enqueue = false,
): Promise<void> {
  await invoke("voice_speak_text", { text, locale, rate, enqueue });
}

export async function stopVoiceSpeaking(): Promise<void> {
  await invoke("voice_stop_speaking");
}

export interface NativeVoiceChunk {
  has_chunk: boolean;
  transcript: string | null;
  audio_wav_base64: string | null;
}

export async function finishVoiceUtterance(): Promise<boolean> {
  return await invoke<boolean>("voice_finish_utterance");
}

export async function flushVoiceChunk(): Promise<NativeVoiceChunk> {
  return await invoke<NativeVoiceChunk>("voice_flush_chunk");
}

export async function transcribeVoiceAudio(
  audioWavBase64: string,
  locale = "id-ID",
  options?: {
    provider?: string | null;
    variantId?: string | null;
    model?: string | null;
  },
): Promise<string> {
  return await invoke<string>("voice_transcribe_audio", {
    audioWavBase64,
    locale,
    provider: options?.provider ?? null,
    variantId: options?.variantId ?? null,
    model: options?.model ?? null,
  });
}

export interface ElevenLabsVoiceItem {
  voice_id: string;
  name: string;
  category: string;
  accent?: string | null;
  description?: string | null;
}

export interface ElevenLabsSubscriptionInfo {
  configured: boolean;
  tier: string;
  character_count: number;
  character_limit: number;
  remaining_characters: number;
  next_reset_unix?: number | null;
}

export interface ElevenLabsSpeakOutcome {
  engine_used: "elevenlabs" | "macos_fallback" | string;
  fallback_reason?: string | null;
}

export async function saveElevenLabsApiKey(apiKey: string): Promise<boolean> {
  return await invoke<boolean>("save_elevenlabs_api_key", { apiKey });
}

export async function deleteElevenLabsApiKey(): Promise<boolean> {
  return await invoke<boolean>("delete_elevenlabs_api_key");
}

export async function hasElevenLabsApiKey(): Promise<boolean> {
  return await invoke<boolean>("has_elevenlabs_api_key");
}

export async function listElevenLabsVoices(): Promise<ElevenLabsVoiceItem[]> {
  return await invoke<ElevenLabsVoiceItem[]>("elevenlabs_list_voices");
}

export async function getElevenLabsSubscription(): Promise<ElevenLabsSubscriptionInfo> {
  return await invoke<ElevenLabsSubscriptionInfo>("elevenlabs_get_subscription");
}

export async function speakElevenLabs(params: {
  text: string;
  voiceId: string;
  modelId?: string;
  stability?: number;
  similarityBoost?: number;
  locale?: string;
  rate?: number;
  enqueue?: boolean;
  fallbackToMacos?: boolean;
}): Promise<ElevenLabsSpeakOutcome> {
  return await invoke<ElevenLabsSpeakOutcome>("voice_speak_elevenlabs", {
    text: params.text,
    voiceId: params.voiceId,
    modelId: params.modelId ?? "eleven_flash_v2_5",
    stability: params.stability ?? 0.5,
    similarityBoost: params.similarityBoost ?? 0.75,
    locale: params.locale ?? "id-ID",
    rate: params.rate ?? 1.03,
    enqueue: params.enqueue ?? false,
    fallbackToMacos: params.fallbackToMacos ?? true,
  });
}
