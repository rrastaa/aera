
import { invoke } from "@tauri-apps/api/core";

export interface AppStatus {
  name: string;
  version: string;
  status: string;
  uptime_seconds: number;
}

export async function getAppStatus(): Promise<AppStatus> {
  return await invoke<AppStatus>("get_app_status");
}
