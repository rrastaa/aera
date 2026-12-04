
import { invoke } from "@tauri-apps/api/core";

export type AIProvider = "tokenmurah" | "openai" | "gemini";

export async function saveApiKey(
  provider: AIProvider,
  apiKey: string,
): Promise<void> {
  await invoke("save_api_key", {
    provider,
    apiKey,
  });
}

export async function hasApiKey(
  provider: AIProvider,
): Promise<boolean> {
  return await invoke<boolean>("has_api_key", {
    provider,
  });
}

export async function deleteApiKey(
  provider: AIProvider,
): Promise<void> {
  await invoke("delete_api_key", {
    provider,
  });
}
