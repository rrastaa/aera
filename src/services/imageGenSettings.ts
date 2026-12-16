import { getAppSetting, setAppSetting } from "./settings";

export const IMAGE_GEN_SETTINGS_KEY = "image_gen.config";

export type ImageGenMode = "auto" | "custom";
export type ImageGenAspectRatio = "auto" | "1:1" | "16:9" | "9:16" | "4:3" | "3:4";

export interface ImageGenSettings {
  mode: ImageGenMode;
  provider: "openai" | "gemini" | "tokenmurah";
  variantId: string | null;
  model: string;
  customModel: string;
  autoFallback: boolean;
  defaultAspectRatio: ImageGenAspectRatio;
}

export const DEFAULT_IMAGE_GEN_SETTINGS: ImageGenSettings = {
  mode: "auto",
  provider: "openai",
  variantId: null,
  model: "",
  customModel: "",
  autoFallback: true,
  defaultAspectRatio: "auto",
};

export function normalizeImageGenSettings(
  raw: Partial<ImageGenSettings> | null | undefined,
): ImageGenSettings {
  const src = raw ?? {};
  const provider =
    src.provider === "gemini" || src.provider === "tokenmurah" || src.provider === "openai"
      ? src.provider
      : "openai";
  const defaultAspectRatio: ImageGenAspectRatio =
    src.defaultAspectRatio === "1:1" ||
    src.defaultAspectRatio === "16:9" ||
    src.defaultAspectRatio === "9:16" ||
    src.defaultAspectRatio === "4:3" ||
    src.defaultAspectRatio === "3:4"
      ? src.defaultAspectRatio
      : "auto";

  return {
    mode: src.mode === "custom" ? "custom" : "auto",
    provider,
    variantId:
      typeof src.variantId === "string" && src.variantId.trim()
        ? src.variantId.trim()
        : null,
    model: typeof src.model === "string" ? src.model.trim() : "",
    customModel: typeof src.customModel === "string" ? src.customModel.trim() : "",
    autoFallback: src.autoFallback !== false,
    defaultAspectRatio,
  };
}

export async function loadImageGenSettings(): Promise<ImageGenSettings> {
  const raw = await getAppSetting(IMAGE_GEN_SETTINGS_KEY).catch(() => null);
  if (!raw) return DEFAULT_IMAGE_GEN_SETTINGS;
  try {
    const parsed = JSON.parse(raw) as Partial<ImageGenSettings>;
    return normalizeImageGenSettings(parsed);
  } catch {
    return DEFAULT_IMAGE_GEN_SETTINGS;
  }
}

export async function saveImageGenSettings(
  next: ImageGenSettings,
): Promise<ImageGenSettings> {
  const normalized = normalizeImageGenSettings(next);
  await setAppSetting(IMAGE_GEN_SETTINGS_KEY, JSON.stringify(normalized));
  return normalized;
}
