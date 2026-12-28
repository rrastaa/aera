import { useEffect, useState } from "react";
import {
  Brain,
  Check,
  Globe,
  KeyRound,
  Minus,
  Palette,
  Plus,
  RotateCcw,
  Save,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  Type,
  ZoomIn,
} from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  ACCENT_PRESETS,
  DEFAULT_APPEARANCE,
  DESIGN_STYLE_PRESETS,
  FONT_SIZE_PX,
  MAX_ZOOM,
  MIN_ZOOM,
  ZOOM_STEP,
  clampZoom,
  loadAppearancePreferences,
  resolveAccentColors,
  saveAndApplyAppearance,
  type AccentPresetId,
  type AppearancePreferences,
  type DensityPreset,
  type DesignStyleId,
  type FontSizePreset,
} from "../services/appearance";
import {
  defaultUserPreferences,
  getUserPreferences,
  updateUserPreferences,
  type CommunicationStyle,
  type LearningLevel,
  type PreferredLanguage,
  type ResponseDetail,
  type UserPreferences,
} from "../services/preferences";
import {
  getAppSetting,
  getWebSearchConfig,
  saveWebSearchConfig,
  setAppSetting,
  type WebSearchConfigStatus,
  type WebSearchProvider,
} from "../services/settings";

const WEB_ACCESS_SETTING_KEY = "ai.web_access_enabled";
const ALWAYS_RECALL_MEMORY_KEY = "ai.always_recall_memory";

const FONT_SIZE_OPTIONS: {
  id: FontSizePreset;
  label: string;
  sublabel: string;
}[] = [
  { id: "small", label: "Small", sublabel: `${FONT_SIZE_PX.small}px` },
  { id: "default", label: "Default", sublabel: `${FONT_SIZE_PX.default}px` },
  { id: "large", label: "Large", sublabel: `${FONT_SIZE_PX.large}px` },
  { id: "xlarge", label: "Extra Large", sublabel: `${FONT_SIZE_PX.xlarge}px` },
];

const DENSITY_OPTIONS: {
  id: DensityPreset;
  label: string;
  description: string;
}[] = [
  { id: "compact", label: "Compact", description: "Tighter line spacing" },
  {
    id: "comfortable",
    label: "Comfortable",
    description: "Balanced default spacing",
  },
  { id: "spacious", label: "Spacious", description: "Extra breathing room" },
];

export default function PreferencesSettings() {
  const [preferences, setPreferences] = useState<UserPreferences>(
    defaultUserPreferences,
  );
  const [webAccessEnabled, setWebAccessEnabled] = useState(true);
  const [savingWebAccess, setSavingWebAccess] = useState(false);
  const [alwaysRecallMemory, setAlwaysRecallMemory] = useState(true);
  const [savingAlwaysRecall, setSavingAlwaysRecall] = useState(false);
  const [webSearchConfig, setWebSearchConfig] = useState<WebSearchConfigStatus>({
    provider: "auto",
    has_tavily_key: false,
    has_serper_key: false,
    has_brave_key: false,
  });
  const [searchApiKeyInput, setSearchApiKeyInput] = useState("");
  const [savingSearchConfig, setSavingSearchConfig] = useState(false);
  const [appearance, setAppearance] = useState<AppearancePreferences>(() =>
    loadAppearancePreferences(),
  );
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);

  // Muat preferensi tersimpan & toggle web access dari SQLite saat Settings dibuka
  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        const [saved, webSetting, memoryRecallSetting, searchCfg] = await Promise.all([
          getUserPreferences(),
          getAppSetting(WEB_ACCESS_SETTING_KEY).catch(() => null),
          getAppSetting(ALWAYS_RECALL_MEMORY_KEY).catch(() => null),
          getWebSearchConfig().catch(() => null),
        ]);
        if (!cancelled) {
          setPreferences(saved);
          if (searchCfg) {
            setWebSearchConfig(searchCfg);
          }
          if (memoryRecallSetting !== null) {
            const normalizedMem = memoryRecallSetting.trim().toLowerCase();
            setAlwaysRecallMemory(
              normalizedMem !== "false" &&
                normalizedMem !== "0" &&
                normalizedMem !== "off",
            );
          } else {
            setAlwaysRecallMemory(true);
          }
          if (webSetting !== null) {
            const normalized = webSetting.trim().toLowerCase();
            setWebAccessEnabled(
              normalized !== "false" && normalized !== "0" && normalized !== "off",
            );
          } else {
            setWebAccessEnabled(true);
          }
        }
      } catch (error) {
        if (!cancelled) {
          emitToast(`Failed to load preferences: ${String(error)}`, "error");
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  // Sinkronkan zoom & tampilan secara live (misal saat pengguna menekan Cmd+/Cmd-/Cmd0)
  useEffect(() => {
    const handleAppearanceChanged = (event: Event) => {
      const customEvent = event as CustomEvent<AppearancePreferences>;
      if (customEvent.detail) {
        setAppearance(customEvent.detail);
      } else {
        setAppearance(loadAppearancePreferences());
      }
    };

    window.addEventListener("aera-appearance-changed", handleAppearanceChanged);
    return () => {
      window.removeEventListener(
        "aera-appearance-changed",
        handleAppearanceChanged,
      );
    };
  }, []);

  function updateAppearance(patch: Partial<AppearancePreferences>) {
    const next = saveAndApplyAppearance({ ...appearance, ...patch }, true);
    setAppearance(next);
  }

  function handleResetAppearance() {
    const reset = saveAndApplyAppearance(DEFAULT_APPEARANCE, true);
    setAppearance(reset);
    emitToast("Appearance reset to AERA default.", "info");
  }

  async function handleToggleAlwaysRecallMemory(enabled: boolean) {
    setAlwaysRecallMemory(enabled);
    setSavingAlwaysRecall(true);
    try {
      await setAppSetting(ALWAYS_RECALL_MEMORY_KEY, enabled ? "true" : "false");
      emitToast(
        enabled
          ? "Always-on memory recall enabled for every AI response."
          : "Switched to keyword-relevant memory recall only.",
        "success",
      );
    } catch (error) {
      setAlwaysRecallMemory(!enabled);
      emitToast(`Failed to update memory recall setting: ${String(error)}`, "error");
    } finally {
      setSavingAlwaysRecall(false);
    }
  }

  async function handleToggleWebAccess(enabled: boolean) {
    setWebAccessEnabled(enabled);
    setSavingWebAccess(true);
    try {
      await setAppSetting(WEB_ACCESS_SETTING_KEY, enabled ? "true" : "false");
      emitToast(
        enabled
          ? "On-demand internet access enabled for AI Chat."
          : "On-demand internet access disabled.",
        "success",
      );
    } catch (error) {
      setWebAccessEnabled(!enabled);
      emitToast(`Failed to update web access setting: ${String(error)}`, "error");
    } finally {
      setSavingWebAccess(false);
    }
  }

  async function handleSaveSearchConfig(
    nextProvider: WebSearchProvider,
    options: { apiKey?: string; clearKey?: boolean } = {},
  ) {
    setSavingSearchConfig(true);
    try {
      const updated = await saveWebSearchConfig({
        provider: nextProvider,
        apiKey: options.apiKey,
        clearKey: options.clearKey,
      });
      setWebSearchConfig(updated);
      if (options.apiKey || options.clearKey) {
        setSearchApiKeyInput("");
      }
      emitToast(
        options.clearKey
          ? "Search API key removed from vault."
          : options.apiKey
            ? "Search API key saved to encrypted vault."
            : "Web search provider updated.",
        "success",
      );
    } catch (error) {
      emitToast(`Failed to update search provider: ${String(error)}`, "error");
    } finally {
      setSavingSearchConfig(false);
    }
  }

  async function handleSave() {
    if (saving) return;
    setSaving(true);

    try {
      const saved = await updateUserPreferences(preferences);
      setPreferences(saved);
      emitToast("Your personalization preferences have been saved.", "success");
    } catch (error) {
      emitToast(`Failed to save preferences: ${String(error)}`, "error");
    } finally {
      setSaving(false);
    }
  }

  if (loading) {
    return (
      <div className="py-5 text-[13px] text-text-secondary">
        Loading personalization preferences...
      </div>
    );
  }

  const activeAccent = resolveAccentColors(appearance);
  const zoomPercent = Math.round(appearance.zoom * 100);

  return (
    <section className="flex flex-col gap-6">
      {/* ========================================
          APPEARANCE, DISPLAY & IDENTITY COLOR
         ======================================== */}
      <div className="flex flex-col gap-[16px]">
        <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
          <div className="min-w-0 flex-1">
            <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-accent">
              <Palette size={14} />
              APPEARANCE &amp; DISPLAY
            </div>
            <h2 className="m-0 text-[22px] tracking-[-0.6px]">
              Interface &amp; Brand Identity
            </h2>
            <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
              Adjust text size, window zoom, spacing density, and AERA&apos;s
              identity accent color. Changes apply instantly.
            </p>
          </div>

          <button
            type="button"
            onClick={handleResetAppearance}
            className="flex cursor-pointer items-center gap-1.5 rounded-[9px] border border-white/[0.1] bg-white/[0.04] px-3 py-2 text-[11.5px] font-medium text-text-secondary transition-colors hover:border-white/[0.2] hover:bg-white/[0.08] hover:text-text"
          >
            <RotateCcw size={13} />
            Reset default
          </button>
        </div>

        <article className="relative flex flex-col gap-5 rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-[19px] backdrop-blur-md transition-[border-color,background-color] duration-150 hover:border-[rgba(var(--aera-accent-rgb),0.32)] hover:bg-[rgba(24,37,61,0.92)]">
          {/* Design Style */}
          <div>
            <div className="mb-2.5 flex items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-[12px] font-semibold text-text">
                <Palette size={14} className="text-accent" />
                Design style
              </span>
              <span className="text-[11px] text-text-muted">
                {DESIGN_STYLE_PRESETS.find((s) => s.id === appearance.designStyle)?.name ?? "AERA Glass"}
              </span>
            </div>
            <div className="grid grid-cols-2 gap-2.5 max-[680px]:grid-cols-1">
              {DESIGN_STYLE_PRESETS.map((stylePreset) => {
                const selected = appearance.designStyle === stylePreset.id;
                const isMono = stylePreset.id === "monochrome";
                return (
                  <button
                    key={stylePreset.id}
                    type="button"
                    onClick={() => {
                      const nextPatch: Partial<AppearancePreferences> = {
                        designStyle: stylePreset.id as DesignStyleId,
                      };
                      if (isMono) {
                        nextPatch.accentId = "mono";
                      } else if (appearance.accentId === "mono") {
                        nextPatch.accentId = "blue";
                      }
                      updateAppearance(nextPatch);
                    }}
                    style={
                      selected
                        ? {
                            borderColor: "rgba(var(--aera-accent-rgb), 0.65)",
                            backgroundColor: "rgba(var(--aera-accent-rgb), 0.12)",
                          }
                        : undefined
                    }
                    className={`flex cursor-pointer items-center gap-3 rounded-xl border px-3 py-2.5 text-left transition-all ${
                      selected
                        ? "text-text"
                        : "border-white/[0.08] bg-white/[0.025] text-text-secondary hover:border-white/[0.18] hover:bg-white/[0.05]"
                    }`}
                  >
                    {/* Mini visual swatch */}
                    <div
                      className="flex h-10 w-14 shrink-0 flex-col justify-between overflow-hidden rounded-lg border p-1.5"
                      style={
                        isMono
                          ? {
                              background: "#09090b",
                              borderColor: "rgba(255,255,255,0.14)",
                            }
                          : {
                              background:
                                "linear-gradient(145deg, #0d1421 0%, #162235 65%, #1e3154 100%)",
                              borderColor: "rgba(107,156,255,0.35)",
                            }
                      }
                    >
                      <div className="flex items-center gap-1">
                        <span
                          className="h-1.5 w-1.5 rounded-full"
                          style={{ background: isMono ? "#e4e4e7" : "#6b9cff" }}
                        />
                        <span
                          className="h-1 w-6 rounded-full"
                          style={{
                            background: isMono
                              ? "rgba(255,255,255,0.22)"
                              : "rgba(180,205,255,0.28)",
                          }}
                        />
                      </div>
                      <div
                        className="h-2.5 w-full rounded"
                        style={{
                          background: isMono ? "#18181d" : "rgba(255,255,255,0.08)",
                          border: isMono
                            ? "1px solid rgba(255,255,255,0.08)"
                            : "1px solid rgba(155,190,255,0.16)",
                        }}
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="text-[12.5px] font-semibold text-text">
                        {stylePreset.name}
                      </div>
                      <div className="mt-0.5 text-[10.5px] leading-[1.35] text-text-muted">
                        {stylePreset.tagline}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Text Size */}
          <div>
            <div className="mb-2.5 flex items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-[12px] font-semibold text-text">
                <Type size={14} className="text-accent" />
                Text size
              </span>
              <span className="text-[11px] text-text-muted">
                Base {FONT_SIZE_PX[appearance.fontSize]}px
              </span>
            </div>
            <div className="grid grid-cols-4 gap-2 max-[680px]:grid-cols-2">
              {FONT_SIZE_OPTIONS.map((option) => {
                const selected = appearance.fontSize === option.id;
                return (
                  <button
                    key={option.id}
                    type="button"
                    onClick={() => updateAppearance({ fontSize: option.id })}
                    style={
                      selected
                        ? {
                            borderColor: "rgba(var(--aera-accent-rgb), 0.65)",
                            backgroundColor:
                              "rgba(var(--aera-accent-rgb), 0.16)",
                          }
                        : undefined
                    }
                    className={`flex cursor-pointer flex-col items-start rounded-[10px] border px-3 py-2.5 text-left transition-all ${
                      selected
                        ? "text-text"
                        : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:border-white/[0.18] hover:bg-white/[0.06] hover:text-text"
                    }`}
                  >
                    <span className="text-[12.5px] font-semibold">
                      {option.label}
                    </span>
                    <span className="text-[10.5px] text-text-muted">
                      {option.sublabel}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Window Zoom */}
          <div className="border-t border-white/[0.07] pt-4">
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
              <span className="flex items-center gap-2 text-[12px] font-semibold text-text">
                <ZoomIn size={14} className="text-accent" />
                Window zoom
              </span>
              <span className="rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 text-[10.5px] font-medium text-text-secondary">
                Shortcuts: ⌘+ / ⌘- / ⌘0
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-3">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  aria-label="Zoom out"
                  disabled={appearance.zoom <= MIN_ZOOM}
                  onClick={() =>
                    updateAppearance({
                      zoom: clampZoom(appearance.zoom - ZOOM_STEP),
                    })
                  }
                  className="grid h-8 w-8 cursor-pointer place-items-center rounded-[8px] border border-white/[0.1] bg-white/[0.04] text-text-secondary transition-colors hover:border-white/[0.2] hover:bg-white/[0.08] hover:text-text disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Minus size={14} />
                </button>
                <button
                  type="button"
                  onClick={() => updateAppearance({ zoom: 1.0 })}
                  title="Reset zoom to 100%"
                  className="h-8 min-w-[62px] cursor-pointer rounded-[8px] border border-white/[0.1] bg-white/[0.04] px-2.5 text-[12px] font-semibold text-text tabular-nums transition-colors hover:border-white/[0.2] hover:bg-white/[0.08]"
                >
                  {zoomPercent}%
                </button>
                <button
                  type="button"
                  aria-label="Zoom in"
                  disabled={appearance.zoom >= MAX_ZOOM}
                  onClick={() =>
                    updateAppearance({
                      zoom: clampZoom(appearance.zoom + ZOOM_STEP),
                    })
                  }
                  className="grid h-8 w-8 cursor-pointer place-items-center rounded-[8px] border border-white/[0.1] bg-white/[0.04] text-text-secondary transition-colors hover:border-white/[0.2] hover:bg-white/[0.08] hover:text-text disabled:cursor-not-allowed disabled:opacity-40"
                >
                  <Plus size={14} />
                </button>
              </div>

              <input
                type="range"
                aria-label="Window zoom level"
                min={Math.round(MIN_ZOOM * 100)}
                max={Math.round(MAX_ZOOM * 100)}
                step={5}
                value={zoomPercent}
                onChange={(e) =>
                  updateAppearance({ zoom: clampZoom(Number(e.target.value) / 100) })
                }
                style={{ accentColor: activeAccent.hex }}
                className="h-1.5 min-w-[160px] flex-1 cursor-pointer rounded-lg bg-white/[0.12]"
              />
            </div>
          </div>

          {/* Interface Density */}
          <div className="border-t border-white/[0.07] pt-4">
            <div className="mb-2.5 flex items-center justify-between gap-2">
              <span className="text-[12px] font-semibold text-text">
                Interface density
              </span>
            </div>
            <div className="grid grid-cols-3 gap-2 max-[680px]:grid-cols-1">
              {DENSITY_OPTIONS.map((option) => {
                const selected = appearance.density === option.id;
                return (
                  <button
                    key={option.id}
                    type="button"
                    onClick={() => updateAppearance({ density: option.id })}
                    style={
                      selected
                        ? {
                            borderColor: "rgba(var(--aera-accent-rgb), 0.65)",
                            backgroundColor:
                              "rgba(var(--aera-accent-rgb), 0.16)",
                          }
                        : undefined
                    }
                    className={`flex cursor-pointer flex-col items-start rounded-[10px] border px-3 py-2.5 text-left transition-all ${
                      selected
                        ? "text-text"
                        : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:border-white/[0.18] hover:bg-white/[0.06] hover:text-text"
                    }`}
                  >
                    <span className="text-[12.5px] font-semibold">
                      {option.label}
                    </span>
                    <span className="text-[10.5px] text-text-muted">
                      {option.description}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Identity Accent Color */}
          <div className="border-t border-white/[0.07] pt-4">
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
              <span className="text-[12px] font-semibold text-text">
                Identity accent color
              </span>
              <span className="font-mono text-[11px] uppercase text-text-muted">
                {activeAccent.hex}
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              {ACCENT_PRESETS.map((preset) => {
                const selected = appearance.accentId === preset.id;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    onClick={() =>
                      updateAppearance({
                        accentId: preset.id as AccentPresetId,
                      })
                    }
                    title={preset.name}
                    style={
                      selected
                        ? {
                            borderColor: preset.hex,
                            backgroundColor: "rgba(255,255,255,0.08)",
                          }
                        : undefined
                    }
                    className={`flex cursor-pointer items-center gap-2 rounded-full border px-3 py-1.5 text-[11.5px] font-medium transition-all ${
                      selected
                        ? "text-text"
                        : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:border-white/[0.18] hover:text-text"
                    }`}
                  >
                    <span
                      className="grid h-4 w-4 place-items-center rounded-full shadow-sm"
                      style={{ backgroundColor: preset.hex }}
                    >
                      {selected && (
                        <Check size={10} strokeWidth={3} className="text-[#0a101d]" />
                      )}
                    </span>
                    {preset.name}
                  </button>
                );
              })}

              {/* Custom color picker */}
              <label
                style={
                  appearance.accentId === "custom"
                    ? {
                        borderColor: activeAccent.hex,
                        backgroundColor: "rgba(255,255,255,0.08)",
                      }
                    : undefined
                }
                className={`relative flex cursor-pointer items-center gap-2 rounded-full border px-3 py-1.5 text-[11.5px] font-medium transition-all ${
                  appearance.accentId === "custom"
                    ? "text-text"
                    : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:border-white/[0.18] hover:text-text"
                }`}
              >
                <span
                  className="grid h-4 w-4 place-items-center rounded-full border border-white/25"
                  style={{ backgroundColor: appearance.customAccentHex }}
                >
                  {appearance.accentId === "custom" && (
                    <Check size={10} strokeWidth={3} className="text-[#0a101d]" />
                  )}
                </span>
                Custom
                <input
                  type="color"
                  aria-label="Pick custom identity accent color"
                  value={appearance.customAccentHex}
                  onChange={(e) =>
                    updateAppearance({
                      accentId: "custom",
                      customAccentHex: e.target.value,
                    })
                  }
                  className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
                />
              </label>
            </div>
          </div>
        </article>
      </div>

      {/* ========================================
          RESPONSE PREFERENCES & ON-DEMAND WEB ACCESS
         ======================================== */}
      <div className="flex flex-col gap-[16px] border-t border-white/[0.08] pt-5">
        <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
          <div className="min-w-0 flex-1">
            <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-accent">
              <SlidersHorizontal size={14} />
              PERSONALIZATION &amp; AI CAPABILITIES
            </div>
            <h2 className="m-0 text-[22px] tracking-[-0.6px]">
              Response Preferences
            </h2>
            <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
              Tailor Aera&apos;s language, tone, depth, explanation style, and
              live internet access across every conversation.
            </p>
          </div>
        </div>

        <article className="relative rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-[19px] backdrop-blur-md transition-[border-color,background-color] duration-150 focus-within:z-20 hover:border-[rgba(var(--aera-accent-rgb),0.32)] hover:bg-[rgba(24,37,61,0.95)]">
          <div className="grid grid-cols-2 gap-[14px] max-[860px]:grid-cols-1">
            <div className="min-w-0">
              <label
                htmlFor="pref-language"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Preferred language
              </label>
              <SolidSelect
                id="pref-language"
                value={preferences.language}
                options={[
                  { value: "auto", label: "Auto (match conversation)" },
                  { value: "id", label: "Indonesian" },
                  { value: "en", label: "English" },
                ]}
                onChange={(val) =>
                  setPreferences((prev) => ({
                    ...prev,
                    language: val as PreferredLanguage,
                  }))
                }
              />
            </div>

            <div className="min-w-0">
              <label
                htmlFor="pref-style"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Communication style
              </label>
              <SolidSelect
                id="pref-style"
                value={preferences.communication_style}
                options={[
                  { value: "casual", label: "Casual" },
                  { value: "balanced", label: "Balanced" },
                  { value: "professional", label: "Professional" },
                ]}
                onChange={(val) =>
                  setPreferences((prev) => ({
                    ...prev,
                    communication_style: val as CommunicationStyle,
                  }))
                }
              />
            </div>

            <div className="min-w-0">
              <label
                htmlFor="pref-detail"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Response detail
              </label>
              <SolidSelect
                id="pref-detail"
                value={preferences.response_detail}
                options={[
                  { value: "concise", label: "Concise" },
                  { value: "balanced", label: "Balanced" },
                  { value: "detailed", label: "Detailed" },
                ]}
                onChange={(val) =>
                  setPreferences((prev) => ({
                    ...prev,
                    response_detail: val as ResponseDetail,
                  }))
                }
              />
            </div>

            <div className="min-w-0">
              <label
                htmlFor="pref-level"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Learning level
              </label>
              <SolidSelect
                id="pref-level"
                value={preferences.learning_level}
                options={[
                  { value: "beginner", label: "Beginner" },
                  { value: "intermediate", label: "Intermediate" },
                  { value: "advanced", label: "Advanced" },
                ]}
                onChange={(val) =>
                  setPreferences((prev) => ({
                    ...prev,
                    learning_level: val as LearningLevel,
                  }))
                }
              />
            </div>
          </div>

          <label
            className="mt-4 flex cursor-pointer items-center justify-between gap-4 rounded-[10px] border border-white/[0.07] bg-white/[0.03] px-[14px] py-[13px] transition-[border-color,background-color] duration-150 hover:border-[rgba(var(--aera-accent-rgb),0.28)] hover:bg-white/[0.045]"
            htmlFor="pref-step-by-step"
          >
            <div className="min-w-0">
              <strong className="block text-[13px] font-medium text-text">
                Step-by-step explanations
              </strong>
              <span className="mt-0.5 block text-[12px] text-text-secondary">
                Break complex topics and instructions into clear sequential
                steps.
              </span>
            </div>
            <span className="relative inline-flex h-[22px] w-10 shrink-0 items-center">
              <input
                id="pref-step-by-step"
                type="checkbox"
                className="peer absolute inset-0 z-[1] m-0 cursor-pointer opacity-0"
                checked={preferences.step_by_step}
                onChange={(event) =>
                  setPreferences((prev) => ({
                    ...prev,
                    step_by_step: event.target.checked,
                  }))
                }
              />
              <span
                className="relative h-[22px] w-10 rounded-full border border-white/12 bg-white/[0.14] transition-[background-color,border-color] duration-150 after:absolute after:top-[2px] after:left-[2px] after:h-4 after:w-4 after:rounded-full after:bg-[#e8edf8] after:shadow-[0_1px_4px_rgba(0,0,0,0.35)] after:transition-transform after:duration-150 peer-checked:border-[rgba(var(--aera-accent-rgb),0.65)] peer-checked:bg-accent peer-checked:after:translate-x-[18px] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent"
                aria-hidden="true"
              />
            </span>
          </label>

          {/* Always Recall Memory on Every Response Toggle */}
          <label
            className="mt-3 flex cursor-pointer items-center justify-between gap-4 rounded-[10px] border border-white/[0.07] bg-white/[0.03] px-[14px] py-[13px] transition-[border-color,background-color] duration-150 hover:border-[rgba(var(--aera-accent-rgb),0.28)] hover:bg-white/[0.045]"
            htmlFor="pref-always-recall-memory"
          >
            <div className="min-w-0">
              <strong className="flex items-center gap-2 text-[13px] font-medium text-text">
                <Brain size={14} className="text-accent" />
                Always recall memories on every response
              </strong>
              <span className="mt-0.5 block text-[12px] text-text-secondary">
                Pass every AI reply through your saved Memory first (prioritizing
                the most relevant items, then your core personal memories) so
                AERA consistently remembers your context.
              </span>
            </div>
            <span className="relative inline-flex h-[22px] w-10 shrink-0 items-center">
              <input
                id="pref-always-recall-memory"
                type="checkbox"
                disabled={savingAlwaysRecall}
                className="peer absolute inset-0 z-[1] m-0 cursor-pointer opacity-0"
                checked={alwaysRecallMemory}
                onChange={(event) =>
                  void handleToggleAlwaysRecallMemory(event.target.checked)
                }
              />
              <span
                className="relative h-[22px] w-10 rounded-full border border-white/12 bg-white/[0.14] transition-[background-color,border-color] duration-150 after:absolute after:top-[2px] after:left-[2px] after:h-4 after:w-4 after:rounded-full after:bg-[#e8edf8] after:shadow-[0_1px_4px_rgba(0,0,0,0.35)] after:transition-transform after:duration-150 peer-checked:border-[rgba(var(--aera-accent-rgb),0.65)] peer-checked:bg-accent peer-checked:after:translate-x-[18px] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent"
                aria-hidden="true"
              />
            </span>
          </label>

          {/* On-Demand Internet Access Toggle */}
          <label
            className="mt-3 flex cursor-pointer items-center justify-between gap-4 rounded-[10px] border border-white/[0.07] bg-white/[0.03] px-[14px] py-[13px] transition-[border-color,background-color] duration-150 hover:border-[rgba(var(--aera-accent-rgb),0.28)] hover:bg-white/[0.045]"
            htmlFor="pref-web-access"
          >
            <div className="min-w-0">
              <strong className="flex items-center gap-2 text-[13px] font-medium text-text">
                <Globe size={14} className="text-accent" />
                On-demand internet access
              </strong>
              <span className="mt-0.5 block text-[12px] text-text-secondary">
                Allow AI Chat to search the web and open public URLs when you
                ask for live information, datasets, or link verification.
              </span>
            </div>
            <span className="relative inline-flex h-[22px] w-10 shrink-0 items-center">
              <input
                id="pref-web-access"
                type="checkbox"
                disabled={savingWebAccess}
                className="peer absolute inset-0 z-[1] m-0 cursor-pointer opacity-0"
                checked={webAccessEnabled}
                onChange={(event) =>
                  void handleToggleWebAccess(event.target.checked)
                }
              />
              <span
                className="relative h-[22px] w-10 rounded-full border border-white/12 bg-white/[0.14] transition-[background-color,border-color] duration-150 after:absolute after:top-[2px] after:left-[2px] after:h-4 after:w-4 after:rounded-full after:bg-[#e8edf8] after:shadow-[0_1px_4px_rgba(0,0,0,0.35)] after:transition-transform after:duration-150 peer-checked:border-[rgba(var(--aera-accent-rgb),0.65)] peer-checked:bg-accent peer-checked:after:translate-x-[18px] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent"
                aria-hidden="true"
              />
            </span>
          </label>

          {/* Search Provider & Optional Encrypted API Key */}
          {webAccessEnabled && (
            <div className="mt-3 flex flex-col gap-3 rounded-[10px] border border-white/[0.07] bg-white/[0.02] p-3.5">
              <div className="grid grid-cols-2 gap-3 max-[760px]:grid-cols-1">
                <div className="min-w-0">
                  <label
                    htmlFor="pref-search-provider"
                    className="mb-1.5 flex items-center gap-1.5 text-[11px] font-semibold text-[#a1aec4]"
                  >
                    <KeyRound size={12} className="text-accent" />
                    Web search engine
                  </label>
                  <SolidSelect
                    id="pref-search-provider"
                    value={webSearchConfig.provider}
                    options={[
                      {
                        value: "auto",
                        label: "Auto (Free Built-in + saved API key)",
                      },
                      {
                        value: "tavily",
                        label: "Tavily API (Free 1,000/mo, no CAPTCHA)",
                      },
                      {
                        value: "serper",
                        label: "Serper (Google Search API)",
                      },
                      {
                        value: "brave",
                        label: "Brave Search API",
                      },
                    ]}
                    onChange={(val) => {
                      const next = val as WebSearchProvider;
                      setWebSearchConfig((prev) => ({ ...prev, provider: next }));
                      void handleSaveSearchConfig(next);
                    }}
                  />
                </div>

                {webSearchConfig.provider !== "auto" && (
                  <div className="min-w-0">
                    <label
                      htmlFor="pref-search-api-key"
                      className="mb-1.5 flex items-center justify-between gap-2 text-[11px] font-semibold text-[#a1aec4]"
                    >
                      <span>
                        {webSearchConfig.provider === "tavily"
                          ? "Tavily API Key"
                          : webSearchConfig.provider === "serper"
                            ? "Serper API Key"
                            : "Brave Search API Key"}
                      </span>
                      {((webSearchConfig.provider === "tavily" &&
                        webSearchConfig.has_tavily_key) ||
                        (webSearchConfig.provider === "serper" &&
                          webSearchConfig.has_serper_key) ||
                        (webSearchConfig.provider === "brave" &&
                          webSearchConfig.has_brave_key)) && (
                        <span className="text-[10.5px] font-medium text-success">
                          Saved in vault
                        </span>
                      )}
                    </label>
                    <div className="flex items-center gap-2">
                      <input
                        id="pref-search-api-key"
                        type="password"
                        value={searchApiKeyInput}
                        onChange={(e) => setSearchApiKeyInput(e.target.value)}
                        placeholder={
                          webSearchConfig.provider === "tavily"
                            ? "tvly-..."
                            : "Paste API key..."
                        }
                        autoComplete="off"
                        className="h-10 min-w-0 flex-1 rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-accent"
                      />
                      <button
                        type="button"
                        disabled={
                          savingSearchConfig || !searchApiKeyInput.trim()
                        }
                        onClick={() =>
                          void handleSaveSearchConfig(webSearchConfig.provider, {
                            apiKey: searchApiKeyInput.trim(),
                          })
                        }
                        className="h-10 shrink-0 cursor-pointer rounded-[9px] border border-white/[0.12] bg-white/[0.06] px-3 text-[11.5px] font-semibold text-text transition-colors hover:bg-white/[0.12] disabled:cursor-not-allowed disabled:opacity-40"
                      >
                        Save key
                      </button>
                      {((webSearchConfig.provider === "tavily" &&
                        webSearchConfig.has_tavily_key) ||
                        (webSearchConfig.provider === "serper" &&
                          webSearchConfig.has_serper_key) ||
                        (webSearchConfig.provider === "brave" &&
                          webSearchConfig.has_brave_key)) && (
                        <button
                          type="button"
                          disabled={savingSearchConfig}
                          title="Remove saved API key"
                          onClick={() =>
                            void handleSaveSearchConfig(
                              webSearchConfig.provider,
                              { clearKey: true },
                            )
                          }
                          className="grid h-10 w-10 shrink-0 cursor-pointer place-items-center rounded-[9px] border border-[rgba(255,125,141,0.22)] bg-[rgba(255,125,141,0.08)] text-danger transition-colors hover:bg-[rgba(255,125,141,0.16)]"
                        >
                          <Trash2 size={13} />
                        </button>
                      )}
                    </div>
                  </div>
                )}
              </div>

              <p className="m-0 text-[11px] leading-relaxed text-text-muted">
                Built-in free search uses Google News RSS &amp; Wikipedia (works
                without VPN or CAPTCHA). Add a free{" "}
                <strong className="text-text-secondary">Tavily</strong> key
                (1,000 searches/month, no credit card) for full real-time web
                tables and deep search results.
              </p>
            </div>
          )}
        </article>

        <div className="flex flex-wrap items-center justify-between gap-[14px] pt-1 max-[650px]:flex-col max-[650px]:items-stretch">
          <div className="flex items-center gap-2 text-[11px] text-[#8998b2]">
            <ShieldCheck size={16} className="text-accent" />
            Preferences are stored locally in SQLite and applied to all modes.
          </div>

          <button
            type="button"
            style={{
              borderColor: "rgba(var(--aera-accent-rgb), 0.45)",
              backgroundImage:
                "linear-gradient(135deg, var(--color-accent), var(--color-accent-hover))",
            }}
            className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border px-[17px] py-[11px] text-[12px] font-[650] text-[#0b1322] transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60"
            onClick={() => void handleSave()}
            disabled={saving}
          >
            <Save size={16} />
            {saving ? "Saving..." : "Save preferences"}
          </button>
        </div>
      </div>
    </section>
  );
}
