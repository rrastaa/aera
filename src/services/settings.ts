
import { invoke } from "@tauri-apps/api/core";

export async function setAppSetting(
  key: string,
  value: string,
): Promise<void> {
  await invoke("set_app_setting", {
    key,
    value,
  });
}

export async function getAppSetting(
  key: string,
): Promise<string | null> {
  return await invoke<string | null>("get_app_setting", {
    key,
  });
}

export type WebSearchProvider = "auto" | "tavily" | "serper" | "brave";

export interface WebSearchConfigStatus {
  provider: WebSearchProvider;
  has_tavily_key: boolean;
  has_serper_key: boolean;
  has_brave_key: boolean;
}

export async function getWebSearchConfig(): Promise<WebSearchConfigStatus> {
  return await invoke<WebSearchConfigStatus>("get_web_search_config");
}

export async function saveWebSearchConfig(params: {
  provider: WebSearchProvider;
  apiKey?: string;
  clearKey?: boolean;
}): Promise<WebSearchConfigStatus> {
  return await invoke<WebSearchConfigStatus>("save_web_search_config", {
    provider: params.provider,
    apiKey: params.apiKey ?? null,
    clearKey: params.clearKey ?? false,
  });
}
