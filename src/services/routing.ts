import { invoke } from "@tauri-apps/api/core";
import type { AIProvider } from "./secureStorage";

export type ResponseMode = "quick" | "conversation" | "deep";
export type AttachmentRouteMode = "auto" | "custom";

export interface ModelRoute {
  provider: AIProvider;
  variant_id?: string | null;
  model: string;

  // Model & varian cadangan, boleh belum dipilih
  fallback_provider?: AIProvider | null;
  fallback_variant_id?: string | null;
  fallback_model?: string | null;

  // Preferensi model khusus ketika pesan menyertakan lampiran file
  attachment_mode?: AttachmentRouteMode;
  attachment_provider?: AIProvider | null;
  attachment_variant_id?: string | null;
  attachment_model?: string | null;
}

export type RoutingConfig = Record<ResponseMode, ModelRoute>;

// Preset multi-provider terverifikasi yang selaras dengan Rust RoutingConfig::recommended_defaults()
export const defaultRouting: RoutingConfig = {
  quick: {
    provider: "openai",
    variant_id: null,
    model: "gpt-6-luna",
    fallback_provider: "gemini",
    fallback_variant_id: null,
    fallback_model: "gemini-3.5-flash-lite",
  },
  conversation: {
    provider: "gemini",
    variant_id: null,
    model: "gemini-3.8-flash",
    fallback_provider: "openai",
    fallback_variant_id: null,
    fallback_model: "gpt-6-luna",
  },
  deep: {
    provider: "openai",
    variant_id: null,
    model: "gpt-6.1-sol",
    fallback_provider: "gemini",
    fallback_variant_id: null,
    fallback_model: "gemini-3.8-flash",
  },
};

// Membaca konfigurasi routing yang dikelola oleh Rust
export async function getRoutingConfig(): Promise<RoutingConfig> {
  return await invoke<RoutingConfig>("get_routing_config");
}

// Memvalidasi (termasuk varian aktif & kredensialnya) dan menyimpan konfigurasi routing melalui Rust
export async function saveRoutingConfig(
  config: RoutingConfig,
): Promise<RoutingConfig> {
  return await invoke<RoutingConfig>("save_routing_config", { config });
}
