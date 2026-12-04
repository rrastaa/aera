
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
