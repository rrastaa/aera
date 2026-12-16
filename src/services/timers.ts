import { invoke } from "@tauri-apps/api/core";

export type TimerAlarmKind = "timer" | "alarm";
export type TimerAlarmStatus = "running" | "paused" | "ringing" | "completed" | "dismissed";

export interface TimerAlarmRecord {
  id: string;
  kind: TimerAlarmKind;
  label: string;
  duration_seconds: number;
  remaining_seconds: number;
  target_at_ms: number | null;
  alarm_time_hm: string | null;
  repeat_days: string | null;
  status: TimerAlarmStatus;
  sound_name: string;
  created_at: string;
  updated_at: string;
}

export const ALARM_SOUNDS = ["Glass", "Ping", "Submarine", "Hero", "Funk", "Purr"] as const;

export const TIMERS_UPDATED_EVENT = "aera:timers-updated";

export function emitTimersUpdated(): void {
  window.dispatchEvent(new Event(TIMERS_UPDATED_EVENT));
}

export function listTimersAlarms(triggerAlerts = true): Promise<TimerAlarmRecord[]> {
  return invoke<TimerAlarmRecord[]>("list_timers_alarms", { triggerAlerts });
}

export async function createTimer(
  label: string,
  durationSeconds: number,
  soundName = "Glass",
): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("create_timer_command", {
    label,
    durationSeconds,
    soundName,
  });
  emitTimersUpdated();
  return rec;
}

export async function createAlarm(
  label: string,
  alarmTimeHm: string,
  repeatDays: string | null = null,
  soundName = "Glass",
): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("create_alarm_command", {
    label,
    alarmTimeHm,
    repeatDays,
    soundName,
  });
  emitTimersUpdated();
  return rec;
}

export async function pauseTimer(id: string): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("pause_timer_command", { id });
  emitTimersUpdated();
  return rec;
}

export async function resumeTimer(id: string): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("resume_timer_command", { id });
  emitTimersUpdated();
  return rec;
}

export async function resetTimer(id: string): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("reset_timer_command", { id });
  emitTimersUpdated();
  return rec;
}

export async function snoozeTimer(id: string, snoozeMinutes = 5): Promise<TimerAlarmRecord> {
  const rec = await invoke<TimerAlarmRecord>("snooze_timer_command", {
    id,
    snoozeMinutes,
  });
  emitTimersUpdated();
  return rec;
}

export async function dismissTimer(id: string): Promise<void> {
  await invoke<void>("dismiss_timer_command", { id });
  emitTimersUpdated();
}

export async function deleteTimer(id: string): Promise<void> {
  await invoke<void>("delete_timer_command", { id });
  emitTimersUpdated();
}

export function playAlarmSound(soundName = "Glass"): Promise<void> {
  return invoke<void>("play_alarm_sound_command", { soundName });
}

export function formatCountdown(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(totalSeconds));
  const hrs = Math.floor(clamped / 3600);
  const mins = Math.floor((clamped % 3600) / 60);
  const secs = clamped % 60;
  if (hrs > 0) {
    return `${String(hrs).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}
