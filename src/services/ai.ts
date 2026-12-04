
import { invoke } from "@tauri-apps/api/core";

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

// Mengirim pesan ke backend Rust untuk diproses AI
export async function generateAIResponse(
  message: string,
  mode: AIResponseMode,
): Promise<AIResponse> {
  return await invoke<AIResponse>("generate_ai_response", {
    message,
    mode,
  });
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
