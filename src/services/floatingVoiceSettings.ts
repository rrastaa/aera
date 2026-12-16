import { emit } from "@tauri-apps/api/event";
import type { AIResponseMode } from "./ai";
import { getAppSetting, setAppSetting } from "./settings";

export const FLOATING_VOICE_SETTINGS_KEY = "floating_voice.config";
export const FLOATING_VOICE_SETTINGS_EVENT = "aera:floating-voice-settings-updated";

export type VoiceCaptureMode = "manual" | "auto" | "meeting";
export type VoiceLocale = "id-ID" | "en-US";
export type TranscriptionMode = "auto" | "custom";
export type TtsEngine = "macos" | "elevenlabs";
export type MeetingProcessTiming = "after_stop" | "live_chunk";

export interface FloatingVoiceSettings {
  // Voice & Transcription Models
  transcriptionMode: TranscriptionMode;
  transcriptionProvider: string;
  transcriptionVariantId: string | null;
  transcriptionModel: string;
  voiceReplyMode: AIResponseMode;
  meetingSummaryMode: AIResponseMode;

  // Voice Capture & Meeting
  defaultCaptureMode: VoiceCaptureMode;
  defaultLocale: VoiceLocale;
  vadSilenceSeconds: number;
  meetingProcessTiming: MeetingProcessTiming;
  meetingChunkSeconds: number;
  meetingAutoSaveNotes: boolean;

  // Spoken Replies (TTS)
  ttsEngine: TtsEngine;
  ttsMuted: boolean;
  ttsRate: number;
  elevenLabsVoiceId: string;
  elevenLabsModelId: string;
  elevenLabsStability: number;
  elevenLabsSimilarityBoost: number;
  elevenLabsFallbackToMacOS: boolean;

  // Floating Bar Behavior
  floatingChatMode: AIResponseMode;
  autoMinimizeOnBlur: boolean;
  autoDockOnSend: boolean;
  floatingOpacity: number; // 0.70 .. 1.00
}

export const DEFAULT_FLOATING_VOICE_SETTINGS: FloatingVoiceSettings = {
  transcriptionMode: "auto",
  transcriptionProvider: "gemini",
  transcriptionVariantId: null,
  transcriptionModel: "gemini-2.5-flash-lite",
  voiceReplyMode: "quick",
  meetingSummaryMode: "conversation",

  defaultCaptureMode: "manual",
  defaultLocale: "id-ID",
  vadSilenceSeconds: 0.8,
  meetingProcessTiming: "after_stop",
  meetingChunkSeconds: 25,
  meetingAutoSaveNotes: false,

  ttsEngine: "macos",
  ttsMuted: false,
  ttsRate: 1.03,
  elevenLabsVoiceId: "21m00Tcm4TlvDq8ikWAM", // Rachel (premade default available on Free & Paid tiers)
  elevenLabsModelId: "eleven_flash_v2_5",
  elevenLabsStability: 0.5,
  elevenLabsSimilarityBoost: 0.75,
  elevenLabsFallbackToMacOS: true,

  floatingChatMode: "quick",
  autoMinimizeOnBlur: true,
  autoDockOnSend: false,
  floatingOpacity: 0.94,
};

function sanitizeMode(val: unknown, fallback: AIResponseMode): AIResponseMode {
  return val === "quick" || val === "conversation" || val === "deep" ? val : fallback;
}

export function normalizeFloatingVoiceSettings(
  raw: Partial<FloatingVoiceSettings> | null | undefined,
): FloatingVoiceSettings {
  const src = raw ?? {};
  const chunkRaw = Number(src.meetingChunkSeconds);
  const meetingChunkSeconds = [15, 25, 45, 60].includes(chunkRaw) ? chunkRaw : 25;

  const vadRaw = Number(src.vadSilenceSeconds);
  const vadSilenceSeconds = Number.isFinite(vadRaw)
    ? Math.round(Math.max(0.6, Math.min(2.0, vadRaw)) * 10) / 10
    : 0.8;

  const rateRaw = Number(src.ttsRate);
  const ttsRate = Number.isFinite(rateRaw)
    ? Math.round(Math.max(0.8, Math.min(1.4, rateRaw)) * 100) / 100
    : 1.03;

  const stabRaw = Number(src.elevenLabsStability);
  const elevenLabsStability = Number.isFinite(stabRaw)
    ? Math.round(Math.max(0.0, Math.min(1.0, stabRaw)) * 100) / 100
    : 0.5;

  const simRaw = Number(src.elevenLabsSimilarityBoost);
  const elevenLabsSimilarityBoost = Number.isFinite(simRaw)
    ? Math.round(Math.max(0.0, Math.min(1.0, simRaw)) * 100) / 100
    : 0.75;

  return {
    transcriptionMode: src.transcriptionMode === "custom" ? "custom" : "auto",
    transcriptionProvider:
      typeof src.transcriptionProvider === "string" && src.transcriptionProvider.trim()
        ? src.transcriptionProvider.trim()
        : DEFAULT_FLOATING_VOICE_SETTINGS.transcriptionProvider,
    transcriptionVariantId:
      typeof src.transcriptionVariantId === "string" && src.transcriptionVariantId.trim()
        ? src.transcriptionVariantId.trim()
        : null,
    transcriptionModel:
      typeof src.transcriptionModel === "string" && src.transcriptionModel.trim()
        ? src.transcriptionModel.trim()
        : DEFAULT_FLOATING_VOICE_SETTINGS.transcriptionModel,
    voiceReplyMode: sanitizeMode(src.voiceReplyMode, "quick"),
    meetingSummaryMode: sanitizeMode(src.meetingSummaryMode, "conversation"),

    defaultCaptureMode:
      src.defaultCaptureMode === "auto" ||
      src.defaultCaptureMode === "meeting" ||
      src.defaultCaptureMode === "manual"
        ? src.defaultCaptureMode
        : "manual",
    defaultLocale: src.defaultLocale === "en-US" ? "en-US" : "id-ID",
    vadSilenceSeconds,
    meetingProcessTiming:
      src.meetingProcessTiming === "live_chunk" ? "live_chunk" : "after_stop",
    meetingChunkSeconds,
    meetingAutoSaveNotes: Boolean(src.meetingAutoSaveNotes),

    ttsEngine: src.ttsEngine === "elevenlabs" ? "elevenlabs" : "macos",
    ttsMuted: Boolean(src.ttsMuted),
    ttsRate,
    elevenLabsVoiceId:
      typeof src.elevenLabsVoiceId === "string" && src.elevenLabsVoiceId.trim()
        ? src.elevenLabsVoiceId.trim()
        : DEFAULT_FLOATING_VOICE_SETTINGS.elevenLabsVoiceId,
    elevenLabsModelId:
      typeof src.elevenLabsModelId === "string" && src.elevenLabsModelId.trim()
        ? src.elevenLabsModelId.trim()
        : DEFAULT_FLOATING_VOICE_SETTINGS.elevenLabsModelId,
    elevenLabsStability,
    elevenLabsSimilarityBoost,
    elevenLabsFallbackToMacOS:
      typeof src.elevenLabsFallbackToMacOS === "boolean"
        ? src.elevenLabsFallbackToMacOS
        : true,

    floatingChatMode: sanitizeMode(src.floatingChatMode, "quick"),
    autoMinimizeOnBlur:
      typeof src.autoMinimizeOnBlur === "boolean" ? src.autoMinimizeOnBlur : true,
    autoDockOnSend: Boolean(src.autoDockOnSend),
    floatingOpacity: Number.isFinite(Number(src.floatingOpacity))
      ? Math.round(Math.max(0.7, Math.min(1.0, Number(src.floatingOpacity))) * 100) / 100
      : 0.94,
  };
}

export async function loadFloatingVoiceSettings(): Promise<FloatingVoiceSettings> {
  try {
    const raw = await getAppSetting(FLOATING_VOICE_SETTINGS_KEY);
    if (!raw) return { ...DEFAULT_FLOATING_VOICE_SETTINGS };
    const parsed = JSON.parse(raw) as Partial<FloatingVoiceSettings>;
    return normalizeFloatingVoiceSettings(parsed);
  } catch {
    return { ...DEFAULT_FLOATING_VOICE_SETTINGS };
  }
}

export async function saveFloatingVoiceSettings(
  next: FloatingVoiceSettings,
): Promise<FloatingVoiceSettings> {
  const normalized = normalizeFloatingVoiceSettings(next);
  await setAppSetting(FLOATING_VOICE_SETTINGS_KEY, JSON.stringify(normalized));
  try {
    await emit(FLOATING_VOICE_SETTINGS_EVENT, normalized);
  } catch {
    // ignore outside Tauri runtime
  }
  return normalized;
}
