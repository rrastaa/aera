import { useCallback, useEffect, useMemo, useState } from "react";
import {
  FileText,
  KeyRound,
  Keyboard,
  Mic,
  Play,
  RefreshCw,
  RotateCcw,
  Save,
  Sparkles,
  Trash2,
  Volume2,
} from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  listProviderModels,
  type AIResponseMode,
  type ModelCatalogEntry,
} from "../services/ai";
import {
  listProviderVariants,
  type AIProvider,
  type ProviderVariant,
} from "../services/secureStorage";
import {
  deleteElevenLabsApiKey,
  getElevenLabsSubscription,
  hasElevenLabsApiKey,
  listElevenLabsVoices,
  resetFloatingBarPositions,
  saveElevenLabsApiKey,
  speakElevenLabs,
  speakVoiceText,
  type ElevenLabsSubscriptionInfo,
  type ElevenLabsVoiceItem,
} from "../services/floatingBar";
import {
  DEFAULT_FLOATING_VOICE_SETTINGS,
  loadFloatingVoiceSettings,
  saveFloatingVoiceSettings,
  type FloatingVoiceSettings,
  type MeetingProcessTiming,
  type VoiceCaptureMode,
  type VoiceLocale,
} from "../services/floatingVoiceSettings";

const providerLabels: Record<AIProvider, string> = {
  gemini: "Google Gemini",
  tokenmurah: "TokenMurah",
  openai: "OpenAI Direct",
  custom: "Custom (OpenAI-Compatible)",
};

const orderedProviders: AIProvider[] = ["gemini", "tokenmurah", "openai", "custom"];

const responseModeOptions: { value: AIResponseMode; label: string }[] = [
  { value: "quick", label: "Quick (Fastest)" },
  { value: "conversation", label: "Conversation (Balanced)" },
  { value: "deep", label: "Deep (Thorough)" },
];

export default function FloatingVoiceSettings() {
  const [settings, setSettings] = useState<FloatingVoiceSettings>(
    DEFAULT_FLOATING_VOICE_SETTINGS,
  );
  const [savedSnapshot, setSavedSnapshot] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  const [modelsByProvider, setModelsByProvider] = useState<
    Record<string, ModelCatalogEntry[]>
  >({});
  const [refreshingModels, setRefreshingModels] = useState(false);

  // ElevenLabs TTS state
  const [elHasKey, setElHasKey] = useState(false);
  const [elKeyInput, setElKeyInput] = useState("");
  const [elSavingKey, setElSavingKey] = useState(false);
  const [elVoices, setElVoices] = useState<ElevenLabsVoiceItem[]>([]);
  const [elFetchingVoices, setElFetchingVoices] = useState(false);
  const [elSub, setElSub] = useState<ElevenLabsSubscriptionInfo | null>(null);
  const [elTestingVoice, setElTestingVoice] = useState(false);

  const loadModelsForProvider = useCallback(
    async (providerId: string, variantId: string | null, forceRefresh = false) => {
      try {
        const list = await listProviderModels(
          providerId as AIProvider,
          forceRefresh,
          variantId ?? undefined,
        );
        setModelsByProvider((prev) => ({
          ...prev,
          [`${providerId}:${variantId ?? "default"}`]: list,
        }));
      } catch {
        // ignore fetch errors for unconfigured providers
      }
    },
    [],
  );

  useEffect(() => {
    let active = true;
    async function init() {
      setLoading(true);
      try {
        const [loaded, allVariants, hasEl] = await Promise.all([
          loadFloatingVoiceSettings(),
          listProviderVariants().catch(() => [] as ProviderVariant[]),
          hasElevenLabsApiKey().catch(() => false),
        ]);
        if (!active) return;
        setSettings(loaded);
        setSavedSnapshot(JSON.stringify(loaded));
        setVariants(allVariants);
        setElHasKey(hasEl);
        if (hasEl) {
          void getElevenLabsSubscription()
            .then((sub) => {
              if (active) setElSub(sub);
            })
            .catch(() => {});
          void listElevenLabsVoices()
            .then((v) => {
              if (active) setElVoices(v);
            })
            .catch(() => {});
        }
        void loadModelsForProvider(
          loaded.transcriptionProvider,
          loaded.transcriptionVariantId,
          false,
        );
      } finally {
        if (active) setLoading(false);
      }
    }
    void init();
    return () => {
      active = false;
    };
  }, [loadModelsForProvider]);

  const providerVariants = useMemo(
    () =>
      variants.filter(
        (v) => v.provider_id === settings.transcriptionProvider && v.enabled,
      ),
    [variants, settings.transcriptionProvider],
  );

  const currentCatalogKey = `${settings.transcriptionProvider}:${settings.transcriptionVariantId ?? "default"}`;
  const catalogModels = modelsByProvider[currentCatalogKey] ?? [];

  const modelOptions = useMemo(() => {
    // Prefer audio-capable models (Gemini & GPT-4o Audio) at the top
    const isAudioFriendly = (id: string) => {
      const lower = id.toLowerCase();
      return lower.includes("gemini") || lower.includes("audio") || lower.includes("whisper");
    };
    const seen = new Set<string>();
    const sorted = [...catalogModels].sort((a, b) => {
      const aAudio = isAudioFriendly(a.api_model_id) ? 0 : 1;
      const bAudio = isAudioFriendly(b.api_model_id) ? 0 : 1;
      return aAudio - bAudio;
    });
    const opts: { value: string; label: string }[] = [];
    for (const m of sorted) {
      const rawId = m.api_model_id || m.id;
      if (seen.has(rawId)) continue;
      seen.add(rawId);
      const tag = isAudioFriendly(rawId) ? "" : " (text-only)";
      opts.push({
        value: rawId,
        label: `${m.display_name || rawId}${tag}`,
      });
    }
    const cleanCurrent = settings.transcriptionModel.includes(":")
      ? settings.transcriptionModel.split(":").slice(2).join(":") || settings.transcriptionModel
      : settings.transcriptionModel;
    if (cleanCurrent && !seen.has(cleanCurrent)) {
      opts.unshift({
        value: cleanCurrent,
        label: cleanCurrent,
      });
    }
    if (opts.length === 0) {
      const defaults =
        settings.transcriptionProvider === "gemini"
          ? ["gemini-2.5-flash-lite", "gemini-2.5-flash", "gemini-2.0-flash"]
          : settings.transcriptionProvider === "tokenmurah"
            ? ["c/gemini-3.5-flash-lite", "gemini-2.5-flash", "gpt-4o-audio-preview"]
            : ["gpt-4o-mini-audio-preview", "gpt-4o-audio-preview"];
      return defaults.map((id) => ({ value: id, label: id }));
    }
    return opts;
  }, [catalogModels, settings.transcriptionModel, settings.transcriptionProvider]);

  const isDirty = JSON.stringify(settings) !== savedSnapshot;

  async function handleSave() {
    setSaving(true);
    try {
      const saved = await saveFloatingVoiceSettings(settings);
      setSettings(saved);
      setSavedSnapshot(JSON.stringify(saved));
      emitToast("Floating Bar & Voice settings saved and applied live.", "success");
    } catch (err) {
      emitToast(`Failed to save settings: ${String(err)}`, "error");
    } finally {
      setSaving(false);
    }
  }

  async function handleSaveElevenLabsKey() {
    const trimmed = elKeyInput.trim();
    if (!trimmed) return;
    setElSavingKey(true);
    try {
      await saveElevenLabsApiKey(trimmed);
      setElKeyInput("");
      setElHasKey(true);
      emitToast("ElevenLabs API key saved to encrypted vault.", "success");
      const [sub, voices] = await Promise.all([
        getElevenLabsSubscription().catch(() => null),
        listElevenLabsVoices().catch(() => [] as ElevenLabsVoiceItem[]),
      ]);
      if (sub) setElSub(sub);
      if (voices.length > 0) setElVoices(voices);
    } catch (err) {
      emitToast(`Failed to save ElevenLabs key: ${String(err)}`, "error");
    } finally {
      setElSavingKey(false);
    }
  }

  async function handleDeleteElevenLabsKey() {
    try {
      await deleteElevenLabsApiKey();
      setElHasKey(false);
      setElSub(null);
      setElVoices([]);
      emitToast("ElevenLabs API key removed.", "info");
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  async function handleFetchElevenLabs() {
    setElFetchingVoices(true);
    try {
      const [voices, sub] = await Promise.all([
        listElevenLabsVoices(),
        getElevenLabsSubscription().catch(() => null),
      ]);
      setElVoices(voices);
      if (sub) setElSub(sub);
      emitToast(`Loaded ${voices.length} ElevenLabs voices.`, "success");
    } catch (err) {
      emitToast(String(err), "error");
    } finally {
      setElFetchingVoices(false);
    }
  }

  async function handleTestVoice() {
    setElTestingVoice(true);
    try {
      const sample =
        settings.defaultLocale === "id-ID"
          ? "Halo! Ini suara Aera. Senang bisa membantu hari ini."
          : "Hello! This is Aera's voice. Ready to help you today.";
      if (settings.ttsEngine === "elevenlabs") {
        const res = await speakElevenLabs({
          text: sample,
          voiceId: settings.elevenLabsVoiceId,
          modelId: settings.elevenLabsModelId,
          stability: settings.elevenLabsStability,
          similarityBoost: settings.elevenLabsSimilarityBoost,
          locale: settings.defaultLocale,
          rate: settings.ttsRate,
          enqueue: false,
          fallbackToMacos: settings.elevenLabsFallbackToMacOS,
        });
        if (res.engine_used === "macos_fallback") {
          emitToast(`Fallback ke macOS Built-in: ${res.fallback_reason ?? ""}`, "info");
        } else {
          void getElevenLabsSubscription().then(setElSub).catch(() => {});
        }
      } else {
        await speakVoiceText(sample, settings.defaultLocale, settings.ttsRate, false);
      }
    } catch (err) {
      emitToast(String(err), "error");
    } finally {
      setElTestingVoice(false);
    }
  }

  async function handleResetPositions() {
    try {
      await resetFloatingBarPositions();
      emitToast("Floating Bar & Minimized Bar positions reset to default.", "info");
    } catch (err) {
      emitToast(`Failed to reset positions: ${String(err)}`, "error");
    }
  }

  if (loading) {
    return (
      <div className="py-4 text-[12.5px] text-text-muted">
        Loading Floating Bar &amp; Voice settings...
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-5">
      {/* 1. Voice & Transcription Models */}
      <div className="rounded-[14px] border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Sparkles size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              Voice &amp; Transcription Models
            </h4>
          </div>
          {settings.transcriptionMode === "custom" && (
            <button
              type="button"
              disabled={refreshingModels}
              onClick={() => {
                setRefreshingModels(true);
                void loadModelsForProvider(
                  settings.transcriptionProvider,
                  settings.transcriptionVariantId,
                  true,
                ).finally(() => setRefreshingModels(false));
              }}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-white/[0.08]"
            >
              <RefreshCw size={11} className={refreshingModels ? "animate-spin" : ""} />
              Refresh Models
            </button>
          )}
        </div>

        {/* Transcription Engine Mode */}
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Speech-to-Text (Transcription)
              </div>
              <div className="text-[11.5px] text-text-muted">
                Choose Smart Auto Fallback or pin a specific Provider, Variant, and audio-capable model.
              </div>
            </div>
            <div className="inline-flex rounded-lg border border-border bg-bg p-0.5 text-[11.5px]">
              {(
                [
                  { id: "auto", label: "Auto (Smart Fallback)" },
                  { id: "custom", label: "Custom Model" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    setSettings((prev) => ({ ...prev, transcriptionMode: opt.id }))
                  }
                  className={`cursor-pointer rounded-md px-3 py-1 font-semibold transition-colors ${
                    settings.transcriptionMode === opt.id
                      ? "bg-accent-soft text-accent"
                      : "text-text-muted hover:text-text"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          {settings.transcriptionMode === "custom" && (
            <div className="grid grid-cols-1 gap-3 rounded-xl border border-border/70 bg-bg/50 p-3 sm:grid-cols-3">
              <div className="flex flex-col gap-1">
                <label className="text-[11px] font-medium text-text-muted">
                  Provider
                </label>
                <SolidSelect
                  id="fv-transcription-provider"
                  value={settings.transcriptionProvider}
                  options={orderedProviders.map((p) => ({
                    value: p,
                    label: providerLabels[p],
                  }))}
                  onChange={(nextProvider) => {
                    const matching = variants.filter(
                      (v) => v.provider_id === nextProvider && v.enabled,
                    );
                    const nextVariantId = matching[0]?.id ?? null;
                    setSettings((prev) => ({
                      ...prev,
                      transcriptionProvider: nextProvider,
                      transcriptionVariantId: nextVariantId,
                    }));
                    void loadModelsForProvider(nextProvider, nextVariantId, false);
                  }}
                />
              </div>

              <div className="flex flex-col gap-1">
                <label className="text-[11px] font-medium text-text-muted">
                  Variant / Key
                </label>
                <SolidSelect
                  id="fv-transcription-variant"
                  value={settings.transcriptionVariantId ?? "__default__"}
                  options={[
                    { value: "__default__", label: "Default Enabled Key" },
                    ...providerVariants.map((v) => ({
                      value: v.id,
                      label: v.name,
                    })),
                  ]}
                  onChange={(val) => {
                    const nextVariantId = val === "__default__" ? null : val;
                    setSettings((prev) => ({
                      ...prev,
                      transcriptionVariantId: nextVariantId,
                    }));
                    void loadModelsForProvider(
                      settings.transcriptionProvider,
                      nextVariantId,
                      false,
                    );
                  }}
                />
              </div>

              <div className="flex flex-col gap-1">
                <label className="text-[11px] font-medium text-text-muted">
                  Audio Model
                </label>
                <SolidSelect
                  id="fv-transcription-model"
                  value={
                    settings.transcriptionModel.includes(":")
                      ? settings.transcriptionModel.split(":").slice(2).join(":") ||
                        settings.transcriptionModel
                      : settings.transcriptionModel
                  }
                  options={modelOptions}
                  onChange={(nextModel) =>
                    setSettings((prev) => ({
                      ...prev,
                      transcriptionModel: nextModel,
                    }))
                  }
                />
              </div>
              <div className="text-[11px] text-text-muted sm:col-span-3">
                Tip: Gunakan <strong className="text-text-secondary">Google Gemini Direct</strong> (<code className="text-accent">gemini-2.5-flash-lite</code> / <code className="text-accent">gemini-2.5-flash</code>) atau <strong className="text-text-secondary">Auto</strong> agar audio benar-benar didengar (model text-only seperti GPT-5.4 tidak menerima audio).
              </div>
            </div>
          )}

          {/* Voice Reply & Meeting Summary Routing Modes */}
          <div className="grid grid-cols-1 gap-3 pt-1 sm:grid-cols-2">
            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                Voice Reply Routing Mode
              </label>
              <SolidSelect
                id="fv-voice-reply-mode"
                value={settings.voiceReplyMode}
                options={responseModeOptions}
                onChange={(val) =>
                  setSettings((prev) => ({
                    ...prev,
                    voiceReplyMode: val as AIResponseMode,
                  }))
                }
              />
              <span className="text-[11px] text-text-muted">
                Uses your configured Model Routing &amp; Fallback for Voice answers.
              </span>
            </div>

            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                Meeting Summary Routing Mode
              </label>
              <SolidSelect
                id="fv-meeting-summary-mode"
                value={settings.meetingSummaryMode}
                options={responseModeOptions}
                onChange={(val) =>
                  setSettings((prev) => ({
                    ...prev,
                    meetingSummaryMode: val as AIResponseMode,
                  }))
                }
              />
              <span className="text-[11px] text-text-muted">
                Mode used when generating structured Meeting Summaries.
              </span>
            </div>
          </div>
        </div>
      </div>

      {/* 2. Voice Capture & Meeting Mode */}
      <div className="rounded-[14px] border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center gap-2">
          <Mic size={15} className="text-accent" />
          <h4 className="m-0 text-[13.5px] font-semibold text-text">
            Voice Capture &amp; Meeting Mode
          </h4>
        </div>

        <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-text">
              Default Capture Mode
            </label>
            <SolidSelect
              id="fv-default-capture-mode"
              value={settings.defaultCaptureMode}
              options={[
                { value: "manual", label: "Manual (Start / Stop & Send)" },
                { value: "auto", label: "Auto (Hands-free Auto-VAD)" },
                { value: "meeting", label: "Meeting (Continuous + Summary)" },
              ]}
              onChange={(val) =>
                setSettings((prev) => ({
                  ...prev,
                  defaultCaptureMode: val as VoiceCaptureMode,
                }))
              }
            />
          </div>

          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-text">
              Default Speech Language
            </label>
            <SolidSelect
              id="fv-default-locale"
              value={settings.defaultLocale}
              options={[
                { value: "id-ID", label: "Bahasa Indonesia (id-ID)" },
                { value: "en-US", label: "English (en-US)" },
              ]}
              onChange={(val) =>
                setSettings((prev) => ({
                  ...prev,
                  defaultLocale: val as VoiceLocale,
                }))
              }
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-medium text-text">Auto-VAD Silence Timeout</span>
              <span className="font-semibold text-accent">
                {settings.vadSilenceSeconds.toFixed(1)}s
              </span>
            </div>
            <input
              type="range"
              min={0.6}
              max={2.0}
              step={0.1}
              value={settings.vadSilenceSeconds}
              onChange={(e) =>
                setSettings((prev) => ({
                  ...prev,
                  vadSilenceSeconds: parseFloat(e.target.value),
                }))
              }
              className="w-full accent-[var(--color-accent)]"
            />
            <span className="text-[11px] text-text-muted">
              Wait time after you stop speaking in Auto mode before sending.
            </span>
          </div>

          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-text">
              Meeting Processing Timing
            </label>
            <SolidSelect
              id="fv-meeting-process-timing"
              value={settings.meetingProcessTiming}
              options={[
                {
                  value: "after_stop",
                  label: "Transcribe All First, Process After Stop (Smooth flow)",
                },
                {
                  value: "live_chunk",
                  label: "Process Chunks Periodically While Recording",
                },
              ]}
              onChange={(val) =>
                setSettings((prev) => ({
                  ...prev,
                  meetingProcessTiming: val as MeetingProcessTiming,
                }))
              }
            />
            <span className="text-[11px] text-text-muted">
              {settings.meetingProcessTiming === "after_stop"
                ? "Fokus transkrip penuh dulu tanpa jeda/rotasi chunk, lalu proses & ringkas setelah Stop."
                : "Transkrip & proses potongan audio berkala selama rekaman berlangsung."}
            </span>
          </div>

          {settings.meetingProcessTiming === "live_chunk" && (
            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                Meeting Chunk Interval
              </label>
              <SolidSelect
                id="fv-meeting-chunk-seconds"
                value={String(settings.meetingChunkSeconds)}
                options={[
                  { value: "15", label: "Every 15 seconds (faster live updates)" },
                  { value: "25", label: "Every 25 seconds (balanced)" },
                  { value: "45", label: "Every 45 seconds (fewer API calls)" },
                  { value: "60", label: "Every 60 seconds (longest chunks)" },
                ]}
                onChange={(val) =>
                  setSettings((prev) => ({
                    ...prev,
                    meetingChunkSeconds: Number(val),
                  }))
                }
              />
            </div>
          )}
        </div>

        <label className="mt-3.5 flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
          <div className="flex items-center gap-2">
            <FileText size={14} className="shrink-0 text-accent" />
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Auto-save Meeting Summary to Notes
              </div>
              <div className="text-[11px] text-text-muted">
                Automatically create a new AERA Note whenever a Meeting Summary finishes.
              </div>
            </div>
          </div>
          <input
            type="checkbox"
            checked={settings.meetingAutoSaveNotes}
            onChange={(e) =>
              setSettings((prev) => ({
                ...prev,
                meetingAutoSaveNotes: e.target.checked,
              }))
            }
            className="h-4 w-4 accent-[var(--color-accent)]"
          />
        </label>
      </div>

      {/* 3. Spoken Replies (TTS): macOS Built-in (Free) vs ElevenLabs (Free & Paid) */}
      <div className="rounded-[14px] border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Volume2 size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              Spoken Replies (TTS / Voiceover)
            </h4>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={elTestingVoice}
              onClick={() => void handleTestVoice()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-white/[0.08] disabled:opacity-50"
            >
              <Play size={11} />
              {elTestingVoice ? "Testing..." : "Test Voice"}
            </button>
            <div className="inline-flex rounded-lg border border-border bg-bg p-0.5 text-[11px]">
              {(
                [
                  { id: "macos", label: "macOS Built-in (Gratis)" },
                  { id: "elevenlabs", label: "ElevenLabs (Free & Paid)" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() =>
                    setSettings((prev) => ({ ...prev, ttsEngine: opt.id }))
                  }
                  className={`cursor-pointer rounded-md px-2.5 py-1 font-semibold transition-colors ${
                    settings.ttsEngine === opt.id
                      ? "bg-accent-soft text-accent"
                      : "text-text-muted hover:text-text"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Mute Spoken Replies by Default
              </div>
              <div className="text-[11px] text-text-muted">
                AERA replies with text only without reading aloud.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.ttsMuted}
              onChange={(e) =>
                setSettings((prev) => ({ ...prev, ttsMuted: e.target.checked }))
              }
              className="h-4 w-4 accent-[var(--color-accent)]"
            />
          </label>

          <div className="flex flex-col justify-center gap-1.5 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-medium text-text">macOS TTS Speech Rate</span>
              <span className="font-semibold text-accent">
                {settings.ttsRate.toFixed(2)}x
              </span>
            </div>
            <input
              type="range"
              min={0.8}
              max={1.4}
              step={0.05}
              value={settings.ttsRate}
              onChange={(e) =>
                setSettings((prev) => ({
                  ...prev,
                  ttsRate: parseFloat(e.target.value),
                }))
              }
              className="w-full accent-[var(--color-accent)]"
            />
          </div>
        </div>

        {settings.ttsEngine === "elevenlabs" && (
          <div className="mt-3.5 flex flex-col gap-3 rounded-xl border border-border/80 bg-bg/50 p-3.5">
            {/* API Key Input + Vault Status */}
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between">
                <label className="flex items-center gap-1.5 text-[12px] font-medium text-text">
                  <KeyRound size={12} className="text-accent" />
                  ElevenLabs API Key (Encrypted Vault)
                </label>
                {elHasKey ? (
                  <span className="rounded-full bg-[rgba(101,214,164,0.16)] px-2 py-0.5 text-[10px] font-semibold text-success">
                    Configured
                  </span>
                ) : (
                  <span className="text-[10.5px] text-text-muted">Not configured</span>
                )}
              </div>
              <div className="flex items-center gap-2">
                <input
                  type="password"
                  value={elKeyInput}
                  onChange={(e) => setElKeyInput(e.target.value)}
                  placeholder={
                    elHasKey
                      ? "•••••••••••••••• (enter new key to replace)"
                      : "sk_... (Free or Paid ElevenLabs API key)"
                  }
                  className="h-9 flex-1 rounded-lg border border-border bg-bg px-3 text-[12px] text-text outline-none focus:border-accent"
                />
                <button
                  type="button"
                  disabled={elSavingKey || !elKeyInput.trim()}
                  onClick={() => void handleSaveElevenLabsKey()}
                  className="h-9 cursor-pointer rounded-lg bg-accent px-3 text-[12px] font-semibold text-white hover:brightness-110 disabled:opacity-45"
                >
                  {elSavingKey ? "Saving..." : "Save Key"}
                </button>
                {elHasKey && (
                  <button
                    type="button"
                    onClick={() => void handleDeleteElevenLabsKey()}
                    className="grid h-9 w-9 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-text-muted hover:text-danger"
                    title="Remove ElevenLabs API key"
                  >
                    <Trash2 size={13} />
                  </button>
                )}
              </div>
            </div>

            {/* Quota / Subscription Info */}
            {elSub && elSub.configured && (
              <div className="flex flex-col gap-1.5 rounded-lg border border-border/70 bg-white/[0.025] px-3 py-2">
                <div className="flex items-center justify-between text-[11.5px]">
                  <span className="font-medium text-text-secondary">
                    Plan:{" "}
                    <span className="font-semibold text-accent uppercase">
                      {elSub.tier}
                    </span>
                  </span>
                  <span className="text-text-secondary">
                    Sisa{" "}
                    <strong className="text-text">
                      {elSub.remaining_characters.toLocaleString()}
                    </strong>{" "}
                    / {elSub.character_limit.toLocaleString()} karakter
                  </span>
                </div>
                {elSub.character_limit > 0 && (
                  <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/10">
                    <div
                      className="h-full rounded-full bg-accent transition-all"
                      style={{
                        width: `${Math.min(
                          100,
                          Math.round(
                            (elSub.character_count / elSub.character_limit) * 100,
                          ),
                        )}%`,
                      }}
                    />
                  </div>
                )}
              </div>
            )}

            {/* Voice Selection + Manual Voice ID + Model */}
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="flex flex-col gap-1">
                <div className="flex items-center justify-between">
                  <label className="text-[11.5px] font-medium text-text-muted">
                    ElevenLabs Voice
                  </label>
                  <button
                    type="button"
                    disabled={!elHasKey || elFetchingVoices}
                    onClick={() => void handleFetchElevenLabs()}
                    className="inline-flex cursor-pointer items-center gap-1 text-[10.5px] font-semibold text-accent hover:underline disabled:opacity-45"
                  >
                    <RefreshCw
                      size={10}
                      className={elFetchingVoices ? "animate-spin" : ""}
                    />
                    Fetch Voices &amp; Quota
                  </button>
                </div>
                <SolidSelect
                  id="fv-elevenlabs-voice"
                  value={settings.elevenLabsVoiceId}
                  options={
                    elVoices.length > 0
                      ? [
                          ...(elVoices.some(
                            (v) => v.voice_id === settings.elevenLabsVoiceId,
                          )
                            ? []
                            : [
                                {
                                  value: settings.elevenLabsVoiceId,
                                  label: `Custom (${settings.elevenLabsVoiceId})`,
                                },
                              ]),
                          ...elVoices.map((v) => ({
                            value: v.voice_id,
                            label: `${v.name} (${v.category})`,
                          })),
                        ]
                      : [
                          {
                            value: settings.elevenLabsVoiceId,
                            label:
                              settings.elevenLabsVoiceId === "21m00Tcm4TlvDq8ikWAM"
                                ? "Rachel (Default)"
                                : settings.elevenLabsVoiceId,
                          },
                          { value: "EXAVITQu4vr4xnSDxMaL", label: "Sarah (Premade)" },
                          { value: "pNInz6obpgDQGcFmaJgB", label: "Adam (Premade)" },
                        ]
                  }
                  onChange={(val) =>
                    setSettings((prev) => ({ ...prev, elevenLabsVoiceId: val }))
                  }
                />
              </div>

              <div className="flex flex-col gap-1">
                <label className="text-[11.5px] font-medium text-text-muted">
                  Model ElevenLabs
                </label>
                <SolidSelect
                  id="fv-elevenlabs-model"
                  value={settings.elevenLabsModelId}
                  options={[
                    {
                      value: "eleven_flash_v2_5",
                      label: "Flash v2.5 (Tercepat & Hemat Kuota)",
                    },
                    {
                      value: "eleven_multilingual_v2",
                      label: "Multilingual v2 (Paling Natural ID/EN)",
                    },
                    {
                      value: "eleven_turbo_v2_5",
                      label: "Turbo v2.5 (Seimbang)",
                    },
                  ]}
                  onChange={(val) =>
                    setSettings((prev) => ({ ...prev, elevenLabsModelId: val }))
                  }
                />
              </div>

              <div className="flex flex-col gap-1 sm:col-span-2">
                <label className="text-[11.5px] font-medium text-text-muted">
                  Custom Voice ID (opsional — tempel Voice ID dari ElevenLabs Voice Library)
                </label>
                <input
                  type="text"
                  value={settings.elevenLabsVoiceId}
                  onChange={(e) =>
                    setSettings((prev) => ({
                      ...prev,
                      elevenLabsVoiceId: e.target.value,
                    }))
                  }
                  placeholder="21m00Tcm4TlvDq8ikWAM"
                  className="h-8.5 rounded-lg border border-border bg-bg px-3 font-mono text-[11.5px] text-text outline-none focus:border-accent"
                />
              </div>

              <div className="flex flex-col gap-1">
                <div className="flex items-center justify-between text-[11.5px]">
                  <span className="text-text-muted">Stability</span>
                  <span className="font-semibold text-accent">
                    {settings.elevenLabsStability.toFixed(2)}
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.elevenLabsStability}
                  onChange={(e) =>
                    setSettings((prev) => ({
                      ...prev,
                      elevenLabsStability: parseFloat(e.target.value),
                    }))
                  }
                  className="w-full accent-[var(--color-accent)]"
                />
              </div>

              <div className="flex flex-col gap-1">
                <div className="flex items-center justify-between text-[11.5px]">
                  <span className="text-text-muted">Similarity Boost</span>
                  <span className="font-semibold text-accent">
                    {settings.elevenLabsSimilarityBoost.toFixed(2)}
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.05}
                  value={settings.elevenLabsSimilarityBoost}
                  onChange={(e) =>
                    setSettings((prev) => ({
                      ...prev,
                      elevenLabsSimilarityBoost: parseFloat(e.target.value),
                    }))
                  }
                  className="w-full accent-[var(--color-accent)]"
                />
              </div>
            </div>

            <label className="flex cursor-pointer items-center justify-between gap-3 rounded-lg border border-border/60 bg-white/[0.02] px-3 py-2">
              <div>
                <div className="text-[12px] font-medium text-text">
                  Auto-fallback ke macOS Built-in jika ElevenLabs gagal / kuota habis
                </div>
                <div className="text-[11px] text-text-muted">
                  AERA tetap bisa berbicara tanpa error saat offline atau kuota Free Tier habis.
                </div>
              </div>
              <input
                type="checkbox"
                checked={settings.elevenLabsFallbackToMacOS}
                onChange={(e) =>
                  setSettings((prev) => ({
                    ...prev,
                    elevenLabsFallbackToMacOS: e.target.checked,
                  }))
                }
                className="h-4 w-4 accent-[var(--color-accent)]"
              />
            </label>
          </div>
        )}
      </div>

      {/* 4. Floating Bar Behavior */}
      <div className="rounded-[14px] border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Keyboard size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              Floating Bar Behavior
            </h4>
          </div>
          <button
            type="button"
            onClick={() => void handleResetPositions()}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11.5px] font-medium text-text-secondary hover:bg-white/[0.08]"
          >
            <RotateCcw size={12} />
            Reset Positions
          </button>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div className="flex flex-col gap-1 sm:col-span-2">
            <label className="text-[12px] font-medium text-text">
              Floating Chat Response Mode
            </label>
            <SolidSelect
              id="fv-floating-chat-mode"
              value={settings.floatingChatMode}
              options={responseModeOptions}
              onChange={(val) =>
                setSettings((prev) => ({
                  ...prev,
                  floatingChatMode: val as AIResponseMode,
                }))
              }
            />
          </div>

          <div className="flex flex-col gap-1.5 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5 sm:col-span-2">
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-medium text-text">
                Floating &amp; Minimized Bar Background Opacity
              </span>
              <span className="font-semibold text-accent">
                {Math.round(settings.floatingOpacity * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={0.7}
              max={1.0}
              step={0.02}
              value={settings.floatingOpacity}
              onChange={(e) =>
                setSettings((prev) => ({
                  ...prev,
                  floatingOpacity: parseFloat(e.target.value),
                }))
              }
              className="w-full accent-[var(--color-accent)]"
            />
            <span className="text-[11px] text-text-muted">
              Mengatur transparansi gradient AERA Desktop pada Floating Bar &amp; Minimized Bar (Accent, Text Size, dan Density otomatis mengikuti Personalization &amp; Preferences).
            </span>
          </div>

          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Auto-minimize on click outside
              </div>
              <div className="text-[11px] text-text-muted">
                Dock to Minimized Bar when switching to another app.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.autoMinimizeOnBlur}
              onChange={(e) =>
                setSettings((prev) => ({
                  ...prev,
                  autoMinimizeOnBlur: e.target.checked,
                }))
              }
              className="h-4 w-4 accent-[var(--color-accent)]"
            />
          </label>

          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Auto-dock after sending
              </div>
              <div className="text-[11px] text-text-muted">
                Minimize right after pressing Enter in Text Mode.
              </div>
            </div>
            <input
              type="checkbox"
              checked={settings.autoDockOnSend}
              onChange={(e) =>
                setSettings((prev) => ({
                  ...prev,
                  autoDockOnSend: e.target.checked,
                }))
              }
              className="h-4 w-4 accent-[var(--color-accent)]"
            />
          </label>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-2 text-[11px] text-text-muted">
          <span className="rounded-md border border-border bg-bg px-2 py-0.5 font-medium text-text-secondary">
            ⌥A — Floating Text
          </span>
          <span className="rounded-md border border-border bg-bg px-2 py-0.5 font-medium text-text-secondary">
            ⌥⌘A — Voice Mode
          </span>
          <span className="rounded-md border border-border bg-bg px-2 py-0.5 font-medium text-text-secondary">
            Space — Start / Stop Voice
          </span>
          <span className="rounded-md border border-border bg-bg px-2 py-0.5 font-medium text-text-secondary">
            Esc — Hide Bar
          </span>
        </div>
      </div>

      {/* Save Action Bar */}
      <div className="flex items-center justify-end gap-2.5 pt-1">
        <button
          type="button"
          disabled={saving || !isDirty}
          onClick={() => void handleSave()}
          className="inline-flex cursor-pointer items-center gap-2 rounded-xl bg-accent px-4 py-2 text-[12.5px] font-semibold text-white transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
        >
          <Save size={14} />
          {saving ? "Saving..." : isDirty ? "Save Floating & Voice Settings" : "Saved"}
        </button>
      </div>
    </div>
  );
}
