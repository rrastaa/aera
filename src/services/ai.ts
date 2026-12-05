
import { Channel, invoke } from "@tauri-apps/api/core";

// Mode respons yang tersedia di Aera
export type AIResponseMode =
  | "quick"
  | "conversation"
  | "deep";

// Bentuk respons yang dikembalikan Rust AI Gateway
export interface AIResponse {
  content: string;
  model: string;
  provider: string;
}

export type StreamEvent =
  | { type: "chunk"; delta: string }
  | { type: "done"; response: AIResponse }
  | { type: "error"; message: string };

// Mengirim pesan ke backend Rust untuk diproses AI (non-streaming fallback)
export async function generateAIResponse(
  conversationId: string,
  mode: AIResponseMode,
): Promise<AIResponse> {
  return await invoke<AIResponse>("generate_ai_response", {
    conversationId,
    mode,
  });
}

// Mengirim pesan dengan streaming SSE melalui Tauri Channel
export async function generateAIResponseStream(
  streamId: string,
  conversationId: string,
  mode: AIResponseMode,
  onChunk: (delta: string) => void,
): Promise<AIResponse> {
  const channel = new Channel<StreamEvent>();

  channel.onmessage = (event) => {
    if (event.type === "chunk") {
      onChunk(event.delta);
    }
  };

  return await invoke<AIResponse>("generate_ai_response_stream", {
    streamId,
    conversationId,
    mode,
    onEvent: channel,
  });
}

// Membatalkan stream AI yang sedang berjalan
export async function cancelAIStream(streamId: string): Promise<boolean> {
  return await invoke<boolean>("cancel_ai_stream", { streamId });
}

// Mengambil daftar model dari TokenMurah
export async function listTokenMurahModels(): Promise<string[]> {
  return await invoke<string[]>("list_tokenmurah_models");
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
