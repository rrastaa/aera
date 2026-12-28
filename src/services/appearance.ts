import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { readStoredPreference, writeStoredPreference } from "./uiPreferences";

export type FontSizePreset = "small" | "default" | "large" | "xlarge";
export type DensityPreset = "compact" | "comfortable" | "spacious";
export type DesignStyleId = "glass" | "monochrome";
export type AccentPresetId =
  | "blue"
  | "emerald"
  | "violet"
  | "amber"
  | "rose"
  | "cyan"
  | "mono"
  | "custom";

export interface AppearancePreferences {
  designStyle: DesignStyleId;
  fontSize: FontSizePreset;
  zoom: number; // 0.75 .. 1.50
  accentId: AccentPresetId;
  customAccentHex: string;
  density: DensityPreset;
}

export interface DesignStylePreset {
  id: DesignStyleId;
  name: string;
  tagline: string;
}

export const DESIGN_STYLE_PRESETS: DesignStylePreset[] = [
  {
    id: "glass",
    name: "AERA Glass",
    tagline: "Midnight navy glassmorphic with ambient depth",
  },
  {
    id: "monochrome",
    name: "Monochrome Noir",
    tagline: "Minimalist obsidian & silver monochrome, calm & distraction-free",
  },
];

export interface AccentPreset {
  id: Exclude<AccentPresetId, "custom">;
  name: string;
  hex: string;
  hoverHex: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { id: "blue", name: "AERA Blue", hex: "#6b9cff", hoverHex: "#87b0ff" },
  { id: "emerald", name: "Emerald Mint", hex: "#4ad6a1", hoverHex: "#6de4b7" },
  { id: "violet", name: "Violet Nebula", hex: "#9b82ff", hoverHex: "#b39eff" },
  { id: "amber", name: "Amber Sunset", hex: "#f5a957", hoverHex: "#ffbe78" },
  { id: "rose", name: "Rose Quartz", hex: "#ff7d97", hoverHex: "#ff9bb0" },
  { id: "cyan", name: "Cyan Aurora", hex: "#4fd1e8", hoverHex: "#76e0f2" },
  { id: "mono", name: "Monochrome Silver", hex: "#e4e4e7", hoverHex: "#ffffff" },
];

export const FONT_SIZE_PX: Record<FontSizePreset, number> = {
  small: 13,
  default: 14,
  large: 15.5,
  xlarge: 17,
};

export const FONT_SCALE: Record<FontSizePreset, number> = {
  small: 0.93,
  default: 1,
  large: 1.11,
  xlarge: 1.22,
};

export const MIN_ZOOM = 0.75;
export const MAX_ZOOM = 1.5;
export const ZOOM_STEP = 0.1;

export const DEFAULT_APPEARANCE: AppearancePreferences = {
  designStyle: "glass",
  fontSize: "default",
  zoom: 1.0,
  accentId: "blue",
  customAccentHex: "#6b9cff",
  density: "comfortable",
};

const STORAGE_KEY = "appearance";

export function clampZoom(value: number): number {
  const clamped = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value));
  return Math.round(clamped * 100) / 100;
}

function normalizeHex(hex: string): string {
  const trimmed = hex.trim();
  if (/^#[0-9a-fA-F]{6}$/.test(trimmed)) return trimmed.toLowerCase();
  return "#6b9cff";
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = normalizeHex(hex).slice(1);
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return [r, g, b];
}

function lightenHex(hex: string, amount = 0.18): string {
  const [r, g, b] = hexToRgb(hex);
  const mix = (c: number) => Math.min(255, Math.round(c + (255 - c) * amount));
  return `#${[mix(r), mix(g), mix(b)]
    .map((n) => n.toString(16).padStart(2, "0"))
    .join("")}`;
}

export function resolveAccentColors(prefs: AppearancePreferences): {
  hex: string;
  hoverHex: string;
  rgb: string;
} {
  if (prefs.accentId === "custom") {
    const hex = normalizeHex(prefs.customAccentHex);
    const [r, g, b] = hexToRgb(hex);
    return { hex, hoverHex: lightenHex(hex), rgb: `${r}, ${g}, ${b}` };
  }
  const preset =
    ACCENT_PRESETS.find((p) => p.id === prefs.accentId) ?? ACCENT_PRESETS[0];
  const [r, g, b] = hexToRgb(preset.hex);
  return { hex: preset.hex, hoverHex: preset.hoverHex, rgb: `${r}, ${g}, ${b}` };
}

export function loadAppearancePreferences(): AppearancePreferences {
  const stored = readStoredPreference<Partial<AppearancePreferences>>(
    STORAGE_KEY,
    DEFAULT_APPEARANCE,
  );
  return {
    designStyle:
      stored.designStyle === "monochrome" || stored.designStyle === "glass"
        ? stored.designStyle
        : DEFAULT_APPEARANCE.designStyle,
    fontSize:
      stored.fontSize && stored.fontSize in FONT_SIZE_PX
        ? stored.fontSize
        : DEFAULT_APPEARANCE.fontSize,
    zoom:
      typeof stored.zoom === "number" && Number.isFinite(stored.zoom)
        ? clampZoom(stored.zoom)
        : DEFAULT_APPEARANCE.zoom,
    accentId:
      stored.accentId === "custom" ||
      ACCENT_PRESETS.some((p) => p.id === stored.accentId)
        ? (stored.accentId as AccentPresetId)
        : DEFAULT_APPEARANCE.accentId,
    customAccentHex: normalizeHex(
      stored.customAccentHex ?? DEFAULT_APPEARANCE.customAccentHex,
    ),
    density:
      stored.density === "compact" ||
      stored.density === "comfortable" ||
      stored.density === "spacious"
        ? stored.density
        : DEFAULT_APPEARANCE.density,
  };
}

export function applyAppearanceToDocument(
  prefs: AppearancePreferences,
  options: { applyNativeZoom?: boolean; broadcast?: boolean } = {},
): void {
  const { applyNativeZoom = false, broadcast = false } = options;
  const root = document.documentElement;
  const { hex, hoverHex, rgb } =
    prefs.designStyle === "monochrome"
      ? { hex: "#e4e4e7", hoverHex: "#ffffff", rgb: "228, 228, 231" }
      : resolveAccentColors(prefs);

  root.style.fontSize = `${FONT_SIZE_PX[prefs.fontSize]}px`;
  root.style.setProperty("--aera-font-scale", String(FONT_SCALE[prefs.fontSize]));
  root.style.setProperty("--color-accent", hex);
  root.style.setProperty("--color-accent-hover", hoverHex);
  root.style.setProperty("--color-accent-soft", `rgba(${rgb}, 0.14)`);
  root.style.setProperty("--aera-accent-rgb", rgb);
  root.style.setProperty("--aera-zoom", String(clampZoom(prefs.zoom)));
  root.dataset.density = prefs.density;
  root.dataset.designStyle = prefs.designStyle;

  if (applyNativeZoom) {
    void invoke("set_window_zoom", { zoom: clampZoom(prefs.zoom) }).catch(() => {});
  }

  if (broadcast) {
    window.dispatchEvent(
      new CustomEvent<AppearancePreferences>("aera-appearance-changed", {
        detail: prefs,
      }),
    );
    void emit("aera:appearance-changed", prefs).catch(() => {});
  }
}

export function saveAndApplyAppearance(
  next: AppearancePreferences,
  applyNativeZoom = true,
): AppearancePreferences {
  const normalized: AppearancePreferences = {
    ...next,
    zoom: clampZoom(next.zoom),
    customAccentHex: normalizeHex(next.customAccentHex),
  };
  writeStoredPreference(STORAGE_KEY, normalized);
  applyAppearanceToDocument(normalized, {
    applyNativeZoom,
    broadcast: true,
  });
  return normalized;
}
