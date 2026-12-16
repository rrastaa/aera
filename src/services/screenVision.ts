import { invoke } from "@tauri-apps/api/core";
import type { FileRecord } from "./files";
import {
  loadScreenVisionSettings,
  type ScreenCaptureMode,
} from "./screenVisionSettings";

export interface ScreenCaptureOutcome {
  captured: boolean;
  cancelled: boolean;
  permission_denied: boolean;
  file: FileRecord | null;
  error: string | null;
}

export async function checkScreenVisionPermission(): Promise<boolean> {
  return invoke<boolean>("check_screen_vision_permission");
}

export async function requestScreenVisionPermission(): Promise<boolean> {
  return invoke<boolean>("request_screen_vision_permission");
}

export async function openScreenVisionSettings(): Promise<void> {
  await invoke("open_screen_vision_settings");
}

export async function updateScreenVisionShortcut(
  shortcutStr: string | null,
): Promise<void> {
  await invoke("update_screen_vision_shortcut", {
    shortcutStr: shortcutStr && shortcutStr.trim() ? shortcutStr.trim() : null,
  });
}

export async function captureScreenVision(options: {
  mode?: ScreenCaptureMode;
  conversationId?: string | null;
  hideFloatingBar?: boolean;
}): Promise<ScreenCaptureOutcome> {
  const settings = loadScreenVisionSettings();
  const mode = options.mode ?? settings.defaultMode;
  return invoke<ScreenCaptureOutcome>("capture_screen_vision", {
    mode,
    maxDimensionPx: settings.maxDimensionPx,
    conversationId: options.conversationId ?? null,
    hideFloatingBar: options.hideFloatingBar ?? false,
  });
}
