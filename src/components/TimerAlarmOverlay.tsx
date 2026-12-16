import { useCallback, useEffect, useState } from "react";
import { AlarmClock, BellOff, BellRing, Timer } from "lucide-react";

import {
  TIMERS_UPDATED_EVENT,
  dismissTimer,
  formatCountdown,
  listTimersAlarms,
  playAlarmSound,
  snoozeTimer,
  type TimerAlarmRecord,
} from "../services/timers";

interface TimerAlarmOverlayProps {
  /** Only the main Desktop window should trigger native macOS alerts to avoid duplicate chimes */
  isPrimaryWindow?: boolean;
  /** Compact variant for Floating / Minimized Bar */
  compact?: boolean;
  /** Optional click handler when user clicks the live countdown pill */
  onOpenTimers?: () => void;
}

export default function TimerAlarmOverlay({
  isPrimaryWindow = false,
  compact = false,
  onOpenTimers,
}: TimerAlarmOverlayProps) {
  const [items, setItems] = useState<TimerAlarmRecord[]>([]);

  const poll = useCallback(async () => {
    try {
      const list = await listTimersAlarms(isPrimaryWindow);
      setItems(list);
    } catch {
      // ignore outside Tauri runtime
    }
  }, [isPrimaryWindow]);

  useEffect(() => {
    void poll();
    const timer = window.setInterval(() => void poll(), 1000);
    const onUpdated = () => void poll();
    window.addEventListener(TIMERS_UPDATED_EVENT, onUpdated);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener(TIMERS_UPDATED_EVENT, onUpdated);
    };
  }, [poll]);

  const ringing = items.filter((i) => i.status === "ringing");
  const running = items.filter((i) => i.status === "running");

  // Repeat gentle chime every 4 seconds on the primary window while an alarm/timer is ringing
  useEffect(() => {
    if (!isPrimaryWindow || ringing.length === 0) return;
    const sound = ringing[0].sound_name || "Glass";
    const chime = window.setInterval(() => {
      void playAlarmSound(sound).catch(() => {});
    }, 4000);
    return () => window.clearInterval(chime);
  }, [isPrimaryWindow, ringing]);

  if (ringing.length === 0 && running.length === 0) {
    return null;
  }

  // Compact inline banner for Floating / Minimized Bar
  if (compact) {
    if (ringing.length > 0) {
      const top = ringing[0];
      return (
        <div className="flex shrink-0 items-center justify-between gap-2 rounded-xl border border-[rgba(255,125,141,0.6)] bg-[rgba(255,125,141,0.18)] px-2.5 py-1.5 text-[11px] text-[#ffd4da]">
          <div className="flex min-w-0 items-center gap-1.5 font-semibold">
            <BellRing size={12} className="shrink-0 animate-bounce text-[#ff9aa8]" />
            <span className="truncate">{top.label}</span>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => void snoozeTimer(top.id, 5)}
              className="cursor-pointer rounded-md bg-white/15 px-1.5 py-0.5 text-[10px] font-semibold text-white hover:bg-white/25"
            >
              +5m
            </button>
            <button
              type="button"
              onClick={() => void dismissTimer(top.id)}
              className="cursor-pointer rounded-md bg-danger px-2 py-0.5 text-[10px] font-semibold text-white hover:brightness-110"
            >
              Stop
            </button>
          </div>
        </div>
      );
    }

    const nearest = running[0];
    return (
      <div className="flex shrink-0 items-center justify-between gap-2 rounded-lg border border-[rgba(var(--aera-accent-rgb),0.28)] bg-[rgba(var(--aera-accent-rgb),0.1)] px-2.5 py-1 text-[10.5px] text-[#dce7fa]">
        <div className="flex min-w-0 items-center gap-1.5">
          {nearest.kind === "alarm" ? (
            <AlarmClock size={11} className="shrink-0 text-accent" />
          ) : (
            <Timer size={11} className="shrink-0 text-accent" />
          )}
          <span className="truncate">{nearest.label}</span>
        </div>
        <span className="shrink-0 font-mono font-semibold text-accent">
          {formatCountdown(nearest.remaining_seconds)}
        </span>
      </div>
    );
  }

  // Desktop floating toast/pill overlay (top-right, non-blocking)
  return (
    <div className="pointer-events-none fixed right-5 bottom-5 z-50 flex flex-col items-end gap-2">
      {ringing.map((item) => (
        <div
          key={item.id}
          className="pointer-events-auto flex w-[320px] items-center justify-between gap-3 rounded-2xl border border-[rgba(255,125,141,0.65)] bg-[rgba(24,14,26,0.96)] px-4 py-3 shadow-[0_20px_50px_rgba(0,0,0,0.6)] backdrop-blur-xl"
        >
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="grid h-9 w-9 shrink-0 place-items-center rounded-xl bg-danger/20 text-[#ff9aa8]">
              <BellRing size={17} className="animate-bounce" />
            </div>
            <div className="min-w-0">
              <div className="text-[10.5px] font-bold tracking-wide text-[#ff9aa8] uppercase">
                {item.kind === "alarm" ? "Alarm Ringing" : "Timer Finished"}
              </div>
              <div className="truncate text-[13px] font-semibold text-white">
                {item.label}
              </div>
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => void snoozeTimer(item.id, 5)}
              className="cursor-pointer rounded-lg border border-white/15 bg-white/10 px-2.5 py-1.5 text-[11px] font-semibold text-white hover:bg-white/20"
            >
              +5m
            </button>
            <button
              type="button"
              onClick={() => void dismissTimer(item.id)}
              className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-danger px-2.5 py-1.5 text-[11px] font-semibold text-white hover:brightness-110"
            >
              <BellOff size={12} />
              Stop
            </button>
          </div>
        </div>
      ))}

      {ringing.length === 0 && running.length > 0 && (
        <button
          type="button"
          onClick={onOpenTimers}
          className="pointer-events-auto inline-flex cursor-pointer items-center gap-2 rounded-full border border-[rgba(var(--aera-accent-rgb),0.4)] bg-[rgba(13,20,35,0.92)] px-3.5 py-1.5 text-[12px] font-medium text-text shadow-[0_10px_28px_rgba(0,0,0,0.45)] backdrop-blur-xl transition-colors hover:border-accent"
          title="Open Timers & Alarms"
        >
          {running[0].kind === "alarm" ? (
            <AlarmClock size={13} className="text-accent" />
          ) : (
            <Timer size={13} className="text-accent" />
          )}
          <span className="max-w-[140px] truncate">{running[0].label}</span>
          <span className="font-mono font-bold text-accent">
            {formatCountdown(running[0].remaining_seconds)}
          </span>
          {running.length > 1 && (
            <span className="rounded-full bg-white/10 px-1.5 py-0.5 text-[10px] text-text-secondary">
              +{running.length - 1}
            </span>
          )}
        </button>
      )}
    </div>
  );
}
