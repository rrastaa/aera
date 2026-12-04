
import { getAppSetting, setAppSetting } from "./settings";
import type { AIProvider } from "./secureStorage";

export type ResponseMode = "quick" | "conversation" | "deep";

export interface ModelRoute {
  provider: AIProvider;
  model: string;

  // Model cadangan, boleh belum dipilih
  fallback_provider?: AIProvider | null;
  fallback_model?: string | null;
}

export type RoutingConfig = Record<ResponseMode, ModelRoute>;

// Konfigurasi awal tanpa fallback
export const defaultRouting: RoutingConfig = {
  quick: {
    provider: "tokenmurah",
    model: "",
    fallback_provider: null,
    fallback_model: null,
  },
  conversation: {
    provider: "tokenmurah",
    model: "",
    fallback_provider: null,
    fallback_model: null,
  },
  deep: {
    provider: "tokenmurah",
    model: "",
    fallback_provider: null,
    fallback_model: null,
  },
};

const ROUTING_KEY = "ai.routing";

const validProviders: AIProvider[] = [
  "tokenmurah",
  "openai",
  "gemini",
];

// Memastikan konfigurasi utama dan fallback memiliki format benar
function isValidRoutingConfig(value: unknown): value is RoutingConfig {
  if (!value || typeof value !== "object") return false;

  const config = value as Record<string, unknown>;

  return (["quick", "conversation", "deep"] as const).every((mode) => {
    const route = config[mode];

    if (!route || typeof route !== "object") return false;

    const item = route as Record<string, unknown>;

    const primaryValid =
      typeof item.provider === "string" &&
      validProviders.includes(item.provider as AIProvider) &&
      typeof item.model === "string";

    if (!primaryValid) return false;

    // Fallback boleh tidak diisi
    const fallbackProvider = item.fallback_provider;
    const fallbackModel = item.fallback_model;

    const noFallback =
      fallbackProvider == null && fallbackModel == null;

    const validFallback =
      typeof fallbackProvider === "string" &&
      validProviders.includes(fallbackProvider as AIProvider) &&
      typeof fallbackModel === "string" &&
      fallbackModel.trim().length > 0;

    return noFallback || validFallback;
  });
}

// Membaca konfigurasi routing dari SQLite
export async function getRoutingConfig(): Promise<RoutingConfig> {
  const saved = await getAppSetting(ROUTING_KEY);

  if (!saved) {
    return defaultRouting;
  }

  try {
    const parsed: unknown = JSON.parse(saved);

    if (isValidRoutingConfig(parsed)) {
      return parsed;
    }
  } catch {
    // Gunakan konfigurasi default jika JSON tidak valid
  }

  return defaultRouting;
}

// Menyimpan konfigurasi routing ke SQLite
export async function saveRoutingConfig(
  config: RoutingConfig,
): Promise<void> {
  await setAppSetting(ROUTING_KEY, JSON.stringify(config));
}
