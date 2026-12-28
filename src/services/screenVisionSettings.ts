import {
  DEFAULT_MODEL_OVERRIDE,
  type ModelOverrideSelection,
} from "../components/ModelVariantPicker";

export type ScreenCaptureMode = "area" | "fullscreen";
export type ScreenQualityDimension = 1280 | 1600 | 2400;

export interface ScreenVisionQuickAction {
  id: string;
  label: string;
  prompt: string;
  enabled: boolean;
}

export interface ScreenVisionSettings {
  enabled: boolean;
  shortcut: string; // e.g. "Alt+Shift+KeyS" or "" when disabled
  defaultMode: ScreenCaptureMode;
  maxDimensionPx: ScreenQualityDimension;
  showQuickActions: boolean;
  quickActions: ScreenVisionQuickAction[];
  modelOverride: ModelOverrideSelection;
}

export const SCREEN_VISION_SETTINGS_KEY = "aera:screen-vision-settings";
export const SCREEN_VISION_SETTINGS_EVENT = "aera:screen-vision-settings-changed";

export const DEFAULT_QUICK_ACTIONS: ScreenVisionQuickAction[] = [
  {
    id: "explain",
    label: "Jelaskan ini",
    prompt: "Jelaskan secara ringkas dan jelas apa yang terlihat pada tangkapan layar ini.",
    enabled: true,
  },
  {
    id: "fix-error",
    label: "Perbaiki error",
    prompt:
      "Analisis error atau masalah yang terlihat pada tangkapan layar ini dan berikan solusi langkah demi langkah.",
    enabled: true,
  },
  {
    id: "ocr",
    label: "Ambil teks (OCR)",
    prompt: "Ekstrak seluruh teks yang terbaca pada tangkapan layar ini secara rapi dan akurat.",
    enabled: true,
  },
  {
    id: "translate",
    label: "Terjemahkan",
    prompt: "Terjemahkan teks pada tangkapan layar ini ke bahasa Indonesia yang natural.",
    enabled: true,
  },
];

export const DEFAULT_SCREEN_VISION_SETTINGS: ScreenVisionSettings = {
  enabled: true,
  shortcut: "Alt+Shift+KeyS",
  defaultMode: "area",
  maxDimensionPx: 1600,
  showQuickActions: true,
  quickActions: DEFAULT_QUICK_ACTIONS,
  modelOverride: DEFAULT_MODEL_OVERRIDE,
};

export const SHORTCUT_PRESETS: { value: string; label: string }[] = [
  { value: "Alt+Shift+KeyS", label: "⌥⇧S (Option + Shift + S)" },
  { value: "Alt+Shift+KeyX", label: "⌥⇧X (Option + Shift + X)" },
  { value: "Alt+Super+KeyS", label: "⌥⌘S (Option + Cmd + S)" },
  { value: "Control+Shift+KeyS", label: "⌃⇧S (Control + Shift + S)" },
  { value: "", label: "Nonaktif (Tanpa Shortcut)" },
];

export function formatShortcutDisplay(shortcut: string): string {
  if (!shortcut) return "Nonaktif";
  return shortcut
    .replace(/Alt\+/g, "⌥")
    .replace(/Super\+/g, "⌘")
    .replace(/Shift\+/g, "⇧")
    .replace(/Control\+/g, "⌃")
    .replace(/Key([A-Z])/g, "$1")
    .replace(/Digit([0-9])/g, "$1");
}

export function loadScreenVisionSettings(): ScreenVisionSettings {
  try {
    const raw = window.localStorage.getItem(SCREEN_VISION_SETTINGS_KEY);
    if (!raw) return DEFAULT_SCREEN_VISION_SETTINGS;
    const parsed = JSON.parse(raw) as Partial<ScreenVisionSettings>;
    const maxDim: ScreenQualityDimension =
      parsed.maxDimensionPx === 1280 || parsed.maxDimensionPx === 2400
        ? parsed.maxDimensionPx
        : 1600;
    const defaultMode: ScreenCaptureMode =
      parsed.defaultMode === "fullscreen" ? "fullscreen" : "area";
    const quickActions =
      Array.isArray(parsed.quickActions) && parsed.quickActions.length > 0
        ? parsed.quickActions
            .filter((a) => a && typeof a.label === "string" && typeof a.prompt === "string")
            .map((a, idx) => ({
              id: a.id || `qa-${idx}`,
              label: a.label.trim(),
              prompt: a.prompt.trim(),
              enabled: a.enabled !== false,
            }))
        : DEFAULT_QUICK_ACTIONS;

    return {
      enabled: parsed.enabled !== false,
      shortcut: typeof parsed.shortcut === "string" ? parsed.shortcut : "Alt+Shift+KeyS",
      defaultMode,
      maxDimensionPx: maxDim,
      showQuickActions: parsed.showQuickActions !== false,
      quickActions,
      modelOverride: {
        provider:
          typeof parsed.modelOverride?.provider === "string" ? parsed.modelOverride.provider : "",
        variantId:
          typeof parsed.modelOverride?.variantId === "string"
            ? parsed.modelOverride.variantId
            : null,
        model: typeof parsed.modelOverride?.model === "string" ? parsed.modelOverride.model : "",
      },
    };
  } catch {
    return DEFAULT_SCREEN_VISION_SETTINGS;
  }
}

export function saveScreenVisionSettings(next: ScreenVisionSettings): void {
  try {
    window.localStorage.setItem(SCREEN_VISION_SETTINGS_KEY, JSON.stringify(next));
    window.dispatchEvent(new CustomEvent(SCREEN_VISION_SETTINGS_EVENT, { detail: next }));
  } catch {
    // Ignore storage quota errors
  }
}
