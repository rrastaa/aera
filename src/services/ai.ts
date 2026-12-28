import { Channel, invoke } from "@tauri-apps/api/core";
import type { FileRecord } from "./files";
import type { AIProvider } from "./secureStorage";
import type { ContextRef } from "./contextMentions";

// Mode respons yang tersedia di Aera
export type AIResponseMode = "quick" | "conversation" | "deep";

export interface FallbackMetadata {
  primary_provider: string;
  primary_variant_id?: string | null;
  primary_model: string;
  fallback_provider?: string | null;
  fallback_variant_id?: string | null;
  fallback_model?: string | null;
  fallback_used: boolean;
  fallback_reason?: string | null;
  final_outcome: string;
}

export interface ProviderCapabilities {
  text_generation: boolean;
  streaming: boolean;
  cancellation: boolean;
  system_instruction: boolean;
  dynamic_model_listing: boolean;
  vision?: boolean;
  image_input?: boolean;
  document_input?: boolean;
  pdf_input?: boolean;
  structured_output?: boolean;
  tool_calling?: boolean;
  long_context?: boolean;
}

export interface RoutingDecisionMetadata {
  user_mode: AIResponseMode;
  actual_provider: string;
  actual_variant_id?: string | null;
  actual_variant_name?: string | null;
  actual_model: string;
  actual_model_display_name: string;
  is_attachment_route: boolean;
  auto_selected: boolean;
  required_capabilities: string[];
  routing_label: string;
  routing_reason: string;
}

export interface ProviderMetadata {
  id: AIProvider;
  display_name: string;
  capabilities: ProviderCapabilities;
  configured: boolean;
  available: boolean;
}

export interface ModelCatalogEntry {
  id: string;
  provider: AIProvider;
  variant_id?: string | null;
  api_model_id: string;
  display_name: string;
  capabilities: ProviderCapabilities;
  available: boolean;
  verified: boolean;
  context_window?: number;
  notes?: string;
}

export interface MemoryUpdateSummary {
  action: "saved" | "updated" | "deleted" | string;
  id: string;
  content: string;
  category: string;
}

// Bentuk respons yang dikembalikan Rust AI Gateway
export interface AIResponse {
  content: string;
  model: string;
  provider: string;
  variant_id?: string | null;
  variant_name?: string | null;
  fallback?: FallbackMetadata;
  routing?: RoutingDecisionMetadata;
  generated_files?: FileRecord[];
  memory_updates?: MemoryUpdateSummary[];
  notes_updated?: boolean;
}

export type StreamEvent =
  | { type: "chunk"; delta: string }
  | { type: "status"; status: string }
  | { type: "done"; response: AIResponse }
  | { type: "error"; message: string };

// Mengirim pesan ke backend Rust untuk diproses AI (non-streaming fallback)
export async function generateAIResponse(
  conversationId: string,
  mode: AIResponseMode,
  attachmentFileIds?: string[],
  contextRefs?: ContextRef[],
): Promise<AIResponse> {
  return await invoke<AIResponse>("generate_ai_response", {
    conversationId,
    mode,
    attachmentFileIds: attachmentFileIds && attachmentFileIds.length > 0 ? attachmentFileIds : null,
    contextRefs: contextRefs && contextRefs.length > 0 ? contextRefs : null,
  });
}

// Mengirim pesan dengan streaming SSE melalui Tauri Channel
export async function generateAIResponseStream(
  streamId: string,
  conversationId: string,
  mode: AIResponseMode,
  onChunk: (delta: string) => void,
  attachmentFileIds?: string[],
  onStatus?: (status: string) => void,
  contextRefs?: ContextRef[],
): Promise<AIResponse> {
  const channel = new Channel<StreamEvent>();

  channel.onmessage = (event) => {
    if (event.type === "chunk") {
      onChunk(event.delta);
    } else if (event.type === "status") {
      onStatus?.(event.status);
    }
  };

  return await invoke<AIResponse>("generate_ai_response_stream", {
    streamId,
    conversationId,
    mode,
    attachmentFileIds: attachmentFileIds && attachmentFileIds.length > 0 ? attachmentFileIds : null,
    contextRefs: contextRefs && contextRefs.length > 0 ? contextRefs : null,
    onEvent: channel,
  });
}

// Membatalkan stream AI yang sedang berjalan
export async function cancelAIStream(streamId: string): Promise<boolean> {
  return await invoke<boolean>("cancel_ai_stream", { streamId });
}

// Mengambil metadata seluruh provider terdaftar di Rust ProviderRegistry
export async function listProvidersMetadata(): Promise<ProviderMetadata[]> {
  return await invoke<ProviderMetadata[]>("list_providers_metadata");
}

// Mengambil katalog model terpadu (statis + cache dinamis) lintas semua provider tanpa network polling
export async function listUnifiedModelCatalog(): Promise<ModelCatalogEntry[]> {
  return await invoke<ModelCatalogEntry[]>("list_unified_model_catalog");
}

// Mengambil katalog model untuk provider dan varian tertentu (dan menyegarkan dari endpoint resmi bila refresh = true)
export async function listProviderModels(
  provider: AIProvider,
  refresh = false,
  variantId?: string | null,
): Promise<ModelCatalogEntry[]> {
  return await invoke<ModelCatalogEntry[]>("list_provider_models", {
    provider,
    variantId: variantId ?? null,
    refresh,
  });
}

// Mengambil daftar model dari TokenMurah
export async function listTokenMurahModels(
  variantId?: string | null,
): Promise<string[]> {
  return await invoke<string[]>("list_tokenmurah_models", {
    variantId: variantId ?? null,
  });
}

// Memanggil Mock AI dari Rust untuk pengujian tanpa API key
export async function generateMockAIResponse(
  message: string,
  mode: AIResponseMode,
): Promise<AIResponse> {
  return await invoke<AIResponse>("generate_mock_ai_response", {
    message,
    mode,
  });
}
