import { useCallback, useEffect, useState } from "react";
import {
  AlarmClock,
  Bell,
  BellOff,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Timer,
  Trash2,
  Volume2,
} from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  ALARM_SOUNDS,
  TIMERS_UPDATED_EVENT,
  createAlarm,
  createTimer,
  deleteTimer,
  dismissTimer,
  formatCountdown,
  listTimersAlarms,
  pauseTimer,
  playAlarmSound,
  resetTimer,
  resumeTimer,
  snoozeTimer,
  type TimerAlarmRecord,
} from "../services/timers";

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;

const QUICK_TIMERS = [
  { label: "Pomodoro Focus", seconds: 25 * 60, tag: "25m" },
  { label: "Short Break", seconds: 5 * 60, tag: "5m" },
  { label: "Long Break", seconds: 15 * 60, tag: "15m" },
  { label: "Quick Sprint", seconds: 10 * 60, tag: "10m" },
  { label: "Deep Study", seconds: 45 * 60, tag: "45m" },
] as const;

export default function TimersAlarmsPanel() {
  const [items, setItems] = useState<TimerAlarmRecord[]>([]);
  const [loading, setLoading] = useState(true);

  // New Timer form
  const [timerLabel, setTimerLabel] = useState("Focus Session");
  const [timerHours, setTimerHours] = useState(0);
  const [timerMins, setTimerMins] = useState(25);
  const [timerSecs, setTimerSecs] = useState(0);
  const [timerSound, setTimerSound] = useState<string>("Glass");

  // New Alarm form
  const [alarmLabel, setAlarmLabel] = useState("Wake Up / Reminder");
  const [alarmTime, setAlarmTime] = useState("07:00");
  const [alarmDays, setAlarmDays] = useState<string[]>([]);
  const [alarmSound, setAlarmSound] = useState<string>("Glass");

  const refresh = useCallback(async () => {
    try {
      const list = await listTimersAlarms(false);
      setItems(list);
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const interval = window.setInterval(() => void refresh(), 1000);
    const onUpdated = () => void refresh();
    window.addEventListener(TIMERS_UPDATED_EVENT, onUpdated);
    return () => {
      window.clearInterval(interval);
      window.removeEventListener(TIMERS_UPDATED_EVENT, onUpdated);
    };
  }, [refresh]);

  async function handleCreateTimer(e: React.FormEvent) {
    e.preventDefault();
    const totalSeconds =
      Math.max(0, timerHours) * 3600 +
      Math.max(0, timerMins) * 60 +
      Math.max(0, timerSecs);
    if (totalSeconds <= 0) {
      emitToast("Durasi timer harus lebih dari 0 detik.", "error");
      return;
    }
    try {
      await createTimer(timerLabel.trim() || "Timer", totalSeconds, timerSound);
      emitToast(`Timer "${timerLabel.trim() || "Timer"}" dimulai!`, "success");
      await refresh();
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  async function handleQuickTimer(label: string, seconds: number) {
    try {
      await createTimer(label, seconds, timerSound);
      emitToast(`Timer "${label}" (${formatCountdown(seconds)}) dimulai!`, "success");
      await refresh();
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  async function handleCreateAlarm(e: React.FormEvent) {
    e.preventDefault();
    if (!alarmTime.trim()) return;
    try {
      const repeat = alarmDays.length > 0 ? alarmDays.join(",") : null;
      await createAlarm(
        alarmLabel.trim() || `Alarm ${alarmTime}`,
        alarmTime,
        repeat,
        alarmSound,
      );
      emitToast(`Alarm "${alarmLabel.trim() || alarmTime}" dipasang untuk ${alarmTime}.`, "success");
      await refresh();
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  function toggleDay(day: string) {
    setAlarmDays((prev) =>
      prev.includes(day) ? prev.filter((d) => d !== day) : [...prev, day],
    );
  }

  return (
    <div className="flex flex-col gap-5">
      {/* Quick Presets (Pomodoro & Study) */}
      <div className="rounded-2xl border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Timer size={16} className="text-accent" />
            <h3 className="m-0 text-[14px] font-semibold text-text">
              Quick Timers &amp; Pomodoro
            </h3>
          </div>
          <span className="text-[11px] text-text-muted">
            Atau suruh AERA via chat/suara: &ldquo;set timer 25 menit&rdquo; / &ldquo;pasang alarm jam 06:30&rdquo;
          </span>
        </div>

        <div className="flex flex-wrap gap-2">
          {QUICK_TIMERS.map((preset) => (
            <button
              key={preset.label}
              type="button"
              onClick={() => void handleQuickTimer(preset.label, preset.seconds)}
              className="inline-flex cursor-pointer items-center gap-2 rounded-xl border border-border bg-white/[0.04] px-3.5 py-2 text-[12px] font-medium text-text transition-colors hover:border-accent/50 hover:bg-accent/15"
            >
              <Play size={12} className="text-accent" />
              <span>{preset.label}</span>
              <span className="rounded-md bg-white/[0.08] px-1.5 py-0.5 text-[10.5px] font-semibold text-accent">
                {preset.tag}
              </span>
            </button>
          ))}
        </div>
      </div>

      {/* Active Timers & Alarms List */}
      <div className="rounded-2xl border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Bell size={15} className="text-accent" />
            <h3 className="m-0 text-[14px] font-semibold text-text">
              Active Timers &amp; Alarms ({items.length})
            </h3>
          </div>
        </div>

        {loading ? (
          <div className="py-5 text-center text-[12.5px] text-text-muted">
            Loading timers &amp; alarms...
          </div>
        ) : items.length === 0 ? (
          <div className="rounded-xl border border-dashed border-border/70 py-7 text-center text-[12.5px] text-text-muted">
            Belum ada timer atau alarm aktif. Pilih preset Pomodoro di atas atau buat timer/alarm baru di bawah.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
            {items.map((item) => {
              const isRinging = item.status === "ringing";
              const isPaused = item.status === "paused";
              const isAlarm = item.kind === "alarm";

              return (
                <div
                  key={item.id}
                  className={`flex items-center justify-between gap-3 rounded-xl border p-3.5 transition-all ${
                    isRinging
                      ? "animate-pulse border-[rgba(255,125,141,0.65)] bg-[rgba(255,125,141,0.14)]"
                      : "border-border bg-bg/50"
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      {isAlarm ? (
                        <AlarmClock size={14} className="shrink-0 text-accent" />
                      ) : (
                        <Timer size={14} className="shrink-0 text-accent" />
                      )}
                      <span className="truncate text-[13px] font-semibold text-text">
                        {item.label}
                      </span>
                      {isRinging && (
                        <span className="rounded-full bg-danger/25 px-2 py-0.5 text-[10px] font-bold text-[#ffb0ba]">
                          RINGING
                        </span>
                      )}
                      {isPaused && (
                        <span className="rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-semibold text-text-muted">
                          PAUSED
                        </span>
                      )}
                    </div>

                    <div className="mt-1 flex items-baseline gap-2.5">
                      <span className="font-mono text-[22px] font-bold tracking-tight text-white">
                        {isAlarm && item.alarm_time_hm
                          ? item.alarm_time_hm
                          : formatCountdown(item.remaining_seconds)}
                      </span>
                      {isAlarm && !isRinging && (
                        <span className="text-[11px] text-text-muted">
                          in {formatCountdown(item.remaining_seconds)}
                          {item.repeat_days ? ` · ${item.repeat_days}` : ""}
                        </span>
                      )}
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    {isRinging ? (
                      <>
                        <button
                          type="button"
                          onClick={() => void snoozeTimer(item.id, 5)}
                          className="cursor-pointer rounded-lg border border-white/15 bg-white/10 px-2.5 py-1.5 text-[11px] font-semibold text-white hover:bg-white/20"
                          title="Snooze 5 minutes"
                        >
                          +5m
                        </button>
                        <button
                          type="button"
                          onClick={() => void dismissTimer(item.id)}
                          className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-danger px-2.5 py-1.5 text-[11px] font-semibold text-white hover:brightness-110"
                          title="Stop alarm"
                        >
                          <BellOff size={12} />
                          Stop
                        </button>
                      </>
                    ) : (
                      <>
                        {!isAlarm && (
                          <>
                            <button
                              type="button"
                              onClick={() =>
                                void (isPaused
                                  ? resumeTimer(item.id)
                                  : pauseTimer(item.id))
                              }
                              className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.05] text-text hover:bg-white/[0.12]"
                              title={isPaused ? "Resume" : "Pause"}
                            >
                              {isPaused ? <Play size={13} /> : <Pause size={13} />}
                            </button>
                            <button
                              type="button"
                              onClick={() => void resetTimer(item.id)}
                              className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.05] text-text-secondary hover:bg-white/[0.12] hover:text-text"
                              title="Reset timer"
                            >
                              <RotateCcw size={13} />
                            </button>
                          </>
                        )}
                        <button
                          type="button"
                          onClick={() => void deleteTimer(item.id)}
                          className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.05] text-text-secondary hover:bg-danger/15 hover:text-danger"
                          title="Delete"
                        >
                          <Trash2 size={13} />
                        </button>
                      </>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Create Custom Timer & Alarm */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        {/* Custom Countdown Timer */}
        <form
          onSubmit={(e) => void handleCreateTimer(e)}
          className="flex flex-col gap-3 rounded-2xl border border-border bg-white/[0.02] p-4"
        >
          <div className="flex items-center gap-2">
            <Timer size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              New Countdown Timer
            </h4>
          </div>

          <input
            type="text"
            value={timerLabel}
            onChange={(e) => setTimerLabel(e.target.value)}
            placeholder="Label (e.g. Belajar Algoritma)"
            className="h-9 rounded-lg border border-border bg-bg/70 px-3 text-[12.5px] text-text outline-none focus:border-accent"
          />

          <div className="grid grid-cols-3 gap-2">
            {[
              { label: "Hours", val: timerHours, set: setTimerHours, max: 23 },
              { label: "Minutes", val: timerMins, set: setTimerMins, max: 59 },
              { label: "Seconds", val: timerSecs, set: setTimerSecs, max: 59 },
            ].map((f) => (
              <label key={f.label} className="flex flex-col gap-1 text-[11px] text-text-muted">
                <span>{f.label}</span>
                <input
                  type="number"
                  min={0}
                  max={f.max}
                  value={f.val}
                  onChange={(e) =>
                    f.set(Math.max(0, Math.min(f.max, parseInt(e.target.value || "0", 10) || 0)))
                  }
                  className="h-9 rounded-lg border border-border bg-bg/70 px-2.5 text-center font-mono text-[13px] text-text outline-none focus:border-accent"
                />
              </label>
            ))}
          </div>

          <div className="flex items-center gap-2">
            <div className="flex-1">
              <SolidSelect
                id="timer-sound"
                value={timerSound}
                options={ALARM_SOUNDS.map((s) => ({ value: s, label: `Sound: ${s}` }))}
                onChange={setTimerSound}
              />
            </div>
            <button
              type="button"
              onClick={() => void playAlarmSound(timerSound)}
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-text-secondary hover:bg-white/[0.1] hover:text-text"
              title="Preview sound"
            >
              <Volume2 size={14} />
            </button>
          </div>

          <button
            type="submit"
            className="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-[12.5px] font-semibold text-white hover:brightness-110"
          >
            <Plus size={14} />
            Start Timer
          </button>
        </form>

        {/* New Alarm */}
        <form
          onSubmit={(e) => void handleCreateAlarm(e)}
          className="flex flex-col gap-3 rounded-2xl border border-border bg-white/[0.02] p-4"
        >
          <div className="flex items-center gap-2">
            <AlarmClock size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              New Alarm
            </h4>
          </div>

          <div className="grid grid-cols-[1fr_130px] gap-2">
            <input
              type="text"
              value={alarmLabel}
              onChange={(e) => setAlarmLabel(e.target.value)}
              placeholder="Alarm label..."
              className="h-9 rounded-lg border border-border bg-bg/70 px-3 text-[12.5px] text-text outline-none focus:border-accent"
            />
            <input
              type="time"
              value={alarmTime}
              onChange={(e) => setAlarmTime(e.target.value)}
              className="h-9 rounded-lg border border-border bg-bg/70 px-2.5 font-mono text-[13px] text-text outline-none focus:border-accent"
            />
          </div>

          <div className="flex flex-wrap items-center gap-1">
            {WEEKDAYS.map((day) => {
              const active = alarmDays.includes(day);
              return (
                <button
                  key={day}
                  type="button"
                  onClick={() => toggleDay(day)}
                  className={`cursor-pointer rounded-md border px-2 py-1 text-[11px] font-medium transition-colors ${
                    active
                      ? "border-accent/60 bg-accent/20 text-white"
                      : "border-border bg-white/[0.03] text-text-muted hover:text-text"
                  }`}
                >
                  {day}
                </button>
              );
            })}
          </div>

          <div className="flex items-center gap-2">
            <div className="flex-1">
              <SolidSelect
                id="alarm-sound"
                value={alarmSound}
                options={ALARM_SOUNDS.map((s) => ({ value: s, label: `Sound: ${s}` }))}
                onChange={setAlarmSound}
              />
            </div>
            <button
              type="button"
              onClick={() => void playAlarmSound(alarmSound)}
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-lg border border-border bg-white/[0.04] text-text-secondary hover:bg-white/[0.1] hover:text-text"
              title="Preview sound"
            >
              <Volume2 size={14} />
            </button>
          </div>

          <button
            type="submit"
            className="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-[12.5px] font-semibold text-white hover:brightness-110"
          >
            <Plus size={14} />
            Set Alarm
          </button>
        </form>
      </div>
    </div>
  );
}
