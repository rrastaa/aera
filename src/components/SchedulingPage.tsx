import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Calendar as CalendarIcon,
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  FolderPlus,
  Plus,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import SolidSelect from "./SolidSelect";
import TimersAlarmsPanel from "./TimersAlarmsPanel";
import { emitToast } from "./ToastNotice";
import {
  emitProductivityUpdated,
  subscribeProductivityUpdated,
} from "../services/productivityEvents";
import { usePersistentState } from "../services/uiPreferences";
import {
  approveAIProposal,
  createCalendar,
  createCalendarEvent,
  deleteCalendarEvent,
  detectCalendarConflicts,
  generateAIScheduleProposal,
  listAIProposals,
  listCalendarEvents,
  listCalendars,
  rejectAIProposal,
  updateCalendar,
  updateCalendarEvent,
  type AIProposal,
  type Calendar,
  type CalendarEvent,
  type CalendarSource,
  type ScheduleConflict,
} from "../services/productivity";

type SubTab = "calendar" | "planner" | "timers";
type CalView = "day" | "week" | "month" | "agenda";

const SOURCE_BADGE: Record<CalendarSource, { label: string; color: string }> = {
  aera: { label: "AERA", color: "#6b9cff" },
  apple: { label: "Apple", color: "#ff7d8d" },
  google: { label: "Google", color: "#65d6a4" },
};

const RECURRENCE_OPTIONS = [
  { value: "", label: "Does not repeat" },
  { value: "FREQ=DAILY;INTERVAL=1", label: "Daily" },
  { value: "FREQ=WEEKLY;INTERVAL=1", label: "Weekly" },
  { value: "FREQ=MONTHLY;INTERVAL=1", label: "Monthly" },
  { value: "FREQ=YEARLY;INTERVAL=1", label: "Yearly" },
];

const inputClasses =
  "h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]";
const labelClasses = "mb-1.5 block text-[11px] font-semibold text-[#a1aec4]";
const primaryBtnClasses =
  "flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[10px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";
const secondaryBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11.5px] font-semibold text-text hover:bg-[#293b55] disabled:cursor-not-allowed disabled:opacity-50";
const dangerBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-[14px] text-[11.5px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.15)]";

function startOfDay(d: Date): Date {
  const copy = new Date(d);
  copy.setHours(0, 0, 0, 0);
  return copy;
}

function addDays(d: Date, days: number): Date {
  const copy = new Date(d);
  copy.setDate(copy.getDate() + days);
  return copy;
}

function toLocalInput(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export default function SchedulingPage() {
  const [subTab, setSubTab] = usePersistentState<SubTab>(
    "scheduling:subTab",
    "calendar",
    (v): v is SubTab => v === "calendar" || v === "planner",
  );
  const [calView, setCalView] = usePersistentState<CalView>(
    "scheduling:calView",
    "week",
    (v): v is CalView => v === "day" || v === "week" || v === "month" || v === "agenda",
  );
  const [anchorDate, setAnchorDate] = useState<Date>(() => startOfDay(new Date()));
  const [activeSources, setActiveSources] = usePersistentState<CalendarSource[]>(
    "scheduling:activeSources",
    ["aera", "apple", "google"],
    (v): v is CalendarSource[] =>
      Array.isArray(v) && v.every((s) => s === "aera" || s === "apple" || s === "google"),
  );

  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [conflicts, setConflicts] = useState<ScheduleConflict[]>([]);

  // Clean collapsible forms (MemoryPage pattern)
  const [activeForm, setActiveForm] = useState<"none" | "event" | "calendar">("none");
  const [editingEvent, setEditingEvent] = useState<CalendarEvent | null>(null);
  const [evTitle, setEvTitle] = useState("");
  const [evCalendarId, setEvCalendarId] = useState("");
  const [evStart, setEvStart] = useState("");
  const [evEnd, setEvEnd] = useState("");
  const [evAllDay, setEvAllDay] = useState(false);
  const [evLocation, setEvLocation] = useState("");
  const [evDesc, setEvDesc] = useState("");
  const [evRecurrence, setEvRecurrence] = useState("");

  const [newCalName, setNewCalName] = useState("");
  const [newCalColor, setNewCalColor] = useState("#6b9cff");

  // Planner & Proposals
  const [proposals, setProposals] = useState<AIProposal[]>([]);
  const [planningBusy, setPlanningBusy] = useState(false);

  const { rangeStart, rangeEnd, rangeLabel } = useMemo(() => {
    const base = startOfDay(anchorDate);
    if (calView === "day") {
      return {
        rangeStart: base,
        rangeEnd: addDays(base, 1),
        rangeLabel: base.toLocaleDateString([], {
          weekday: "long",
          month: "long",
          day: "numeric",
          year: "numeric",
        }),
      };
    }
    if (calView === "week") {
      const dow = (base.getDay() + 6) % 7;
      const start = addDays(base, -dow);
      const end = addDays(start, 7);
      return {
        rangeStart: start,
        rangeEnd: end,
        rangeLabel: `${start.toLocaleDateString([], { month: "short", day: "numeric" })} – ${addDays(end, -1).toLocaleDateString([], { month: "short", day: "numeric", year: "numeric" })}`,
      };
    }
    if (calView === "month") {
      const first = new Date(base.getFullYear(), base.getMonth(), 1);
      const nextMonth = new Date(base.getFullYear(), base.getMonth() + 1, 1);
      return {
        rangeStart: first,
        rangeEnd: nextMonth,
        rangeLabel: first.toLocaleDateString([], { month: "long", year: "numeric" }),
      };
    }
    return {
      rangeStart: base,
      rangeEnd: addDays(base, 30),
      rangeLabel: `Next 30 Days (${base.toLocaleDateString([], { month: "short", day: "numeric" })})`,
    };
  }, [anchorDate, calView]);

  const loadCalendarData = useCallback(async () => {
    try {
      const [cals, evs, confs] = await Promise.all([
        listCalendars(),
        listCalendarEvents({
          rangeStart: rangeStart.toISOString(),
          rangeEnd: rangeEnd.toISOString(),
          sources: activeSources,
        }),
        detectCalendarConflicts(rangeStart.toISOString(), rangeEnd.toISOString()),
      ]);
      setCalendars(cals);
      setEvents(evs);
      setConflicts(confs);
    } catch (error) {
      emitToast(`Failed to load calendar: ${String(error)}`, "error");
    }
  }, [rangeStart, rangeEnd, activeSources]);

  const loadProposals = useCallback(async () => {
    try {
      setProposals(await listAIProposals("pending"));
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadCalendarData();
  }, [loadCalendarData]);

  useEffect(() => {
    void loadProposals();
  }, [loadProposals]);

  useEffect(() => {
    return subscribeProductivityUpdated(["calendar", "tasks", "all"], () => {
      void loadCalendarData();
      void loadProposals();
    });
  }, [loadCalendarData, loadProposals]);

  const writableCalendarOptions = useMemo(
    () =>
      calendars
        .filter((c) => !c.is_read_only)
        .map((c) => ({ value: c.id, label: `${c.name} (${c.source.toUpperCase()})` })),
    [calendars],
  );

  function openNewEventForm() {
    if (activeForm === "event" && !editingEvent) {
      setActiveForm("none");
      return;
    }
    setEditingEvent(null);
    setEvTitle("");
    setEvCalendarId(calendars.find((c) => c.is_default)?.id ?? calendars[0]?.id ?? "");
    const start = new Date();
    start.setMinutes(0, 0, 0);
    start.setHours(start.getHours() + 1);
    const end = new Date(start.getTime() + 60 * 60_000);
    setEvStart(toLocalInput(start.toISOString()));
    setEvEnd(toLocalInput(end.toISOString()));
    setEvAllDay(false);
    setEvLocation("");
    setEvDesc("");
    setEvRecurrence("");
    setActiveForm("event");
  }

  function openEditEventForm(ev: CalendarEvent) {
    setEditingEvent(ev);
    setEvTitle(ev.title);
    setEvCalendarId(ev.calendar_id);
    setEvStart(toLocalInput(ev.start_at));
    setEvEnd(toLocalInput(ev.end_at));
    setEvAllDay(ev.all_day);
    setEvLocation(ev.location ?? "");
    setEvDesc(ev.description ?? "");
    setEvRecurrence(ev.recurrence_rule ?? "");
    setActiveForm("event");
  }

  async function handleSaveEvent(e: React.FormEvent) {
    e.preventDefault();
    if (!evTitle.trim() || !evStart || !evEnd) return;
    const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
    try {
      if (editingEvent) {
        await updateCalendarEvent(editingEvent.id, {
          title: evTitle.trim(),
          calendar_id: evCalendarId || undefined,
          start_at: new Date(evStart).toISOString(),
          end_at: new Date(evEnd).toISOString(),
          all_day: evAllDay,
          timezone: tz,
          location: evLocation.trim() || null,
          description: evDesc.trim() || null,
          recurrence_rule: evRecurrence || null,
        });
        emitToast("Event updated.", "success");
      } else {
        await createCalendarEvent({
          title: evTitle.trim(),
          calendar_id: evCalendarId || null,
          start_at: new Date(evStart).toISOString(),
          end_at: new Date(evEnd).toISOString(),
          all_day: evAllDay,
          timezone: tz,
          location: evLocation.trim() || null,
          description: evDesc.trim() || null,
          recurrence_rule: evRecurrence || null,
        });
        emitToast("Event created.", "success");
      }
      setActiveForm("none");
      setEditingEvent(null);
      await loadCalendarData();
      emitProductivityUpdated(["calendar", "insights"]);
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  async function handleGeneratePlan(horizon: "daily" | "weekly") {
    setPlanningBusy(true);
    try {
      await generateAIScheduleProposal(horizon, anchorDate.toISOString());
      await loadProposals();
      emitToast(`AI ${horizon} schedule proposal created for review.`, "info");
    } catch (error) {
      emitToast(String(error), "error");
    } finally {
      setPlanningBusy(false);
    }
  }

  function stepRange(dir: -1 | 1) {
    if (calView === "day") setAnchorDate((d) => addDays(d, dir));
    else if (calView === "week") setAnchorDate((d) => addDays(d, dir * 7));
    else if (calView === "month")
      setAnchorDate((d) => new Date(d.getFullYear(), d.getMonth() + dir, 1));
    else setAnchorDate((d) => addDays(d, dir * 14));
  }

  function toggleSource(src: CalendarSource) {
    setActiveSources((prev) =>
      prev.includes(src) ? prev.filter((s) => s !== src) : [...prev, src],
    );
  }

  const weekDays = useMemo(() => {
    const count = calView === "day" ? 1 : calView === "week" ? 7 : 0;
    return Array.from({ length: count }, (_, i) => addDays(rangeStart, i));
  }, [calView, rangeStart]);

  const monthDays = useMemo(() => {
    if (calView !== "month") return [];
    const first = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), 1);
    const startOffset = (first.getDay() + 6) % 7;
    const gridStart = addDays(first, -startOffset);
    return Array.from({ length: 42 }, (_, i) => addDays(gridStart, i));
  }, [calView, anchorDate]);

  return (
    <div className="flex max-w-[1040px] flex-col gap-4 [[data-fullscreen=true]_&]:max-w-none">
      {/* Top Toolbar (MemoryPage pattern) */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1.5">
          {[
            { id: "calendar" as SubTab, label: "Unified Calendar" },
            { id: "planner" as SubTab, label: `AI Planner (${proposals.length})` },
            { id: "timers" as SubTab, label: "Timers & Alarms" },
          ].map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => setSubTab(tab.id)}
              className={`cursor-pointer rounded-full border px-3.5 py-1.5 text-[11.5px] font-medium transition-colors ${
                subTab === tab.id
                  ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                  : "border-border bg-surface text-text-secondary hover:text-text"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>

        {subTab === "calendar" && (
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() =>
                setActiveForm((prev) => (prev === "calendar" ? "none" : "calendar"))
              }
              className={secondaryBtnClasses}
            >
              <FolderPlus size={14} />
              Calendar
            </button>
            <button
              type="button"
              onClick={openNewEventForm}
              className={primaryBtnClasses}
            >
              <Plus size={15} />
              {activeForm === "event" && !editingEvent ? "Close" : "Add event"}
            </button>
          </div>
        )}
      </div>

      {/* Collapsible Clean Event Form (MemoryPage style — roomy, zero clutter) */}
      {subTab === "calendar" && activeForm === "event" && (
        <form
          onSubmit={(e) => void handleSaveEvent(e)}
          className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div className="flex items-center justify-between">
            <span className="text-[13.5px] font-semibold text-[#e8edf8]">
              {editingEvent ? "Edit Event" : "New Calendar Event"}
            </span>
            <button
              type="button"
              onClick={() => {
                setActiveForm("none");
                setEditingEvent(null);
              }}
              className="rounded-lg p-1 text-text-muted hover:text-text"
            >
              <X size={15} />
            </button>
          </div>

          <div className="grid grid-cols-2 gap-3.5 max-[760px]:grid-cols-1">
            <div>
              <label htmlFor="ev-title" className={labelClasses}>
                Event title
              </label>
              <input
                id="ev-title"
                type="text"
                required
                value={evTitle}
                onChange={(e) => setEvTitle(e.target.value)}
                placeholder="e.g., Belajar Kriptografi"
                className={inputClasses}
                autoComplete="off"
              />
            </div>

            <div>
              <label className={labelClasses}>Calendar</label>
              <SolidSelect
                id="ev-calendar-select"
                value={evCalendarId}
                options={writableCalendarOptions}
                onChange={setEvCalendarId}
              />
            </div>

            <div>
              <label htmlFor="ev-start" className={labelClasses}>
                Start
              </label>
              <input
                id="ev-start"
                type="datetime-local"
                required
                value={evStart}
                onChange={(e) => setEvStart(e.target.value)}
                className={inputClasses}
              />
            </div>

            <div>
              <label htmlFor="ev-end" className={labelClasses}>
                End
              </label>
              <input
                id="ev-end"
                type="datetime-local"
                required
                value={evEnd}
                onChange={(e) => setEvEnd(e.target.value)}
                className={inputClasses}
              />
            </div>

            <div>
              <label className={labelClasses}>Recurrence</label>
              <SolidSelect
                id="ev-recurrence-select"
                value={evRecurrence}
                options={RECURRENCE_OPTIONS}
                onChange={setEvRecurrence}
              />
            </div>

            <div>
              <label htmlFor="ev-loc" className={labelClasses}>
                Location <span className="font-normal text-[#7f8da7]">Optional</span>
              </label>
              <input
                id="ev-loc"
                type="text"
                value={evLocation}
                onChange={(e) => setEvLocation(e.target.value)}
                placeholder="Room, link, or address"
                className={inputClasses}
              />
            </div>
          </div>

          <div>
            <label htmlFor="ev-desc" className={labelClasses}>
              Description <span className="font-normal text-[#7f8da7]">Optional</span>
            </label>
            <textarea
              id="ev-desc"
              rows={2}
              value={evDesc}
              onChange={(e) => setEvDesc(e.target.value)}
              placeholder="Add event notes..."
              className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <label className="flex cursor-pointer items-center gap-2 text-[12px] text-[#c7d4eb]">
              <input
                type="checkbox"
                checked={evAllDay}
                onChange={(e) => setEvAllDay(e.target.checked)}
              />
              <span>All-day event</span>
            </label>

            <div className="flex items-center gap-2">
              {editingEvent && (
                <button
                  type="button"
                  onClick={() =>
                    void deleteCalendarEvent(editingEvent.id).then(() => {
                      setActiveForm("none");
                      setEditingEvent(null);
                      void loadCalendarData();
                      emitProductivityUpdated(["calendar", "insights"]);
                      emitToast("Event deleted.", "info");
                    })
                  }
                  className={dangerBtnClasses}
                >
                  <Trash2 size={13} />
                  Delete
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setActiveForm("none");
                  setEditingEvent(null);
                }}
                className={secondaryBtnClasses}
              >
                Cancel
              </button>
              <button type="submit" className={primaryBtnClasses}>
                {editingEvent ? "Save changes" : "Save event"}
              </button>
            </div>
          </div>
        </form>
      )}

      {/* Collapsible New Calendar Form */}
      {subTab === "calendar" && activeForm === "calendar" && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!newCalName.trim()) return;
            void createCalendar({
              name: newCalName.trim(),
              color: newCalColor,
              timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
            }).then(() => {
              setNewCalName("");
              setActiveForm("none");
              void loadCalendarData();
              emitToast("Native AERA calendar added.", "success");
            });
          }}
          className="flex flex-wrap items-end gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div className="min-w-[220px] flex-1">
            <label htmlFor="new-cal-name" className={labelClasses}>
              New AERA calendar name
            </label>
            <input
              id="new-cal-name"
              type="text"
              required
              value={newCalName}
              onChange={(e) => setNewCalName(e.target.value)}
              placeholder="e.g., Deep Work"
              className={inputClasses}
            />
          </div>
          <div>
            <label htmlFor="new-cal-color" className={labelClasses}>
              Color
            </label>
            <input
              id="new-cal-color"
              type="color"
              value={newCalColor}
              onChange={(e) => setNewCalColor(e.target.value)}
              className="h-10 w-14 cursor-pointer rounded-[9px] border border-[#2b3a57] bg-[#0c1424] p-1"
            />
          </div>
          <button type="submit" className={primaryBtnClasses}>
            Create calendar
          </button>
        </form>
      )}

      {/* TAB 1: UNIFIED CALENDAR */}
      {subTab === "calendar" && (
        <div className="flex flex-col gap-3.5">
          {/* Source & Calendar Visibility Pills (MemoryPage filter pill style) */}
          <div className="flex flex-wrap items-center gap-1.5">
            {(["aera", "apple", "google"] as CalendarSource[]).map((src) => {
              const active = activeSources.includes(src);
              return (
                <button
                  key={src}
                  type="button"
                  onClick={() => toggleSource(src)}
                  className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1 text-[11px] font-medium transition-opacity ${
                    active
                      ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                      : "border-border bg-surface text-text-muted opacity-55"
                  }`}
                >
                  <span
                    className="h-2 w-2 rounded-full"
                    style={{ backgroundColor: SOURCE_BADGE[src].color }}
                  />
                  {SOURCE_BADGE[src].label}
                </button>
              );
            })}

            <span className="mx-1 text-border-strong">|</span>

            {calendars.map((cal) => (
              <button
                key={cal.id}
                type="button"
                onClick={() =>
                  void updateCalendar(cal.id, { is_visible: !cal.is_visible }).then(() =>
                    loadCalendarData(),
                  )
                }
                className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium ${
                  cal.is_visible
                    ? "border-border bg-surface text-text-secondary hover:text-text"
                    : "border-border bg-bg text-text-muted line-through opacity-55"
                }`}
              >
                <span
                  className="h-2 w-2 rounded-full"
                  style={{ backgroundColor: cal.color }}
                />
                <span>{cal.name}</span>
                {cal.is_visible ? <Eye size={11} /> : <EyeOff size={11} />}
              </button>
            ))}
          </div>

          {/* Calendar Navigation & View Switcher */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[14px] border border-border bg-surface px-4 py-2.5">
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setAnchorDate(startOfDay(new Date()))}
                className={secondaryBtnClasses}
              >
                Today
              </button>
              <button
                type="button"
                onClick={() => stepRange(-1)}
                className="rounded-lg p-1.5 text-text-secondary hover:bg-surface-hover"
              >
                <ChevronLeft size={15} />
              </button>
              <button
                type="button"
                onClick={() => stepRange(1)}
                className="rounded-lg p-1.5 text-text-secondary hover:bg-surface-hover"
              >
                <ChevronRight size={15} />
              </button>
              <span className="ml-1 text-[13.5px] font-semibold text-text">{rangeLabel}</span>
            </div>

            <div className="flex items-center gap-1 rounded-lg border border-border bg-bg p-0.5 text-[12px]">
              {(["day", "week", "month", "agenda"] as CalView[]).map((v) => (
                <button
                  key={v}
                  type="button"
                  onClick={() => setCalView(v)}
                  className={`cursor-pointer rounded-md px-2.5 py-1 capitalize ${
                    calView === v
                      ? "bg-elevated font-semibold text-text"
                      : "text-text-secondary hover:text-text"
                  }`}
                >
                  {v}
                </button>
              ))}
            </div>
          </div>

          {conflicts.length > 0 && (
            <div className="flex items-center gap-2.5 rounded-xl border border-[rgba(255,180,90,0.4)] bg-surface px-3.5 py-2.5 text-[12px] text-[#ffd49e]">
              <AlertTriangle size={15} className="shrink-0" />
              <span>
                {conflicts.length} scheduling conflict(s) detected:{" "}
                {conflicts
                  .slice(0, 2)
                  .map(
                    (c) =>
                      `"${c.event_a_title}" overlaps "${c.event_b_title}" (${c.overlap_minutes}m)`,
                  )
                  .join("; ")}
              </span>
            </div>
          )}

          {/* Day / Week View */}
          {(calView === "day" || calView === "week") && (
            <div
              className={`grid gap-2.5 ${calView === "week" ? "grid-cols-7 max-[1100px]:grid-cols-2" : "grid-cols-1"}`}
            >
              {weekDays.map((day) => {
                const dayEnd = addDays(day, 1);
                const dayEvents = events.filter((e) => {
                  const s = new Date(e.start_at);
                  const en = new Date(e.end_at);
                  return en > day && s < dayEnd;
                });
                const isToday = day.toDateString() === new Date().toDateString();
                return (
                  <div
                    key={day.toISOString()}
                    className={`flex min-h-[260px] min-w-0 flex-col gap-2 overflow-hidden rounded-[14px] border p-2.5 ${
                      isToday ? "border-accent bg-surface-hover" : "border-border bg-surface"
                    }`}
                  >
                    <div className="flex items-baseline justify-between border-b border-border pb-1.5">
                      <span className="text-[11px] font-medium text-text-muted uppercase">
                        {day.toLocaleDateString([], { weekday: "short" })}
                      </span>
                      <span
                        className={`text-[13px] font-bold ${isToday ? "text-accent" : "text-text"}`}
                      >
                        {day.getDate()}
                      </span>
                    </div>
                    {dayEvents.length === 0 ? (
                      <span className="py-4 text-center text-[11px] text-text-muted">No events</span>
                    ) : (
                      dayEvents.map((ev) => (
                        <button
                          key={ev.occurrence_id ?? ev.id}
                          type="button"
                          title={ev.title}
                          onClick={() => openEditEventForm(ev)}
                          className="flex w-full min-w-0 cursor-pointer flex-col gap-0.5 overflow-hidden rounded-lg border border-border bg-bg p-2 text-left transition-colors hover:border-border-strong"
                          style={{
                            borderLeft: `3px solid ${ev.calendar_color ?? SOURCE_BADGE[ev.source].color}`,
                          }}
                        >
                          <span className="block w-full truncate text-[11.5px] font-semibold text-text">
                            {ev.title}
                          </span>
                          <span className="block w-full truncate text-[10px] text-text-muted">
                            {ev.all_day
                              ? "All day"
                              : `${new Date(ev.start_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })} – ${new Date(ev.end_at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`}
                          </span>
                          <span className="block w-full truncate text-[9.5px] tracking-wider text-text-muted uppercase">
                            {SOURCE_BADGE[ev.source].label}
                            {ev.is_task_session ? " · Task Session" : ""}
                          </span>
                        </button>
                      ))
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {/* Month View */}
          {calView === "month" && (
            <div className="grid grid-cols-7 gap-1.5">
              {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((d) => (
                <div
                  key={d}
                  className="px-2 py-1 text-center text-[11px] font-semibold text-text-muted"
                >
                  {d}
                </div>
              ))}
              {monthDays.map((day) => {
                const dayEnd = addDays(day, 1);
                const dayEvents = events.filter((e) => {
                  const s = new Date(e.start_at);
                  const en = new Date(e.end_at);
                  return en > day && s < dayEnd;
                });
                const inMonth = day.getMonth() === anchorDate.getMonth();
                const isToday = day.toDateString() === new Date().toDateString();
                return (
                  <div
                    key={day.toISOString()}
                    className={`min-h-[92px] min-w-0 overflow-hidden rounded-xl border p-1.5 ${
                      isToday
                        ? "border-accent bg-surface-hover"
                        : inMonth
                          ? "border-border bg-surface"
                          : "border-border bg-bg opacity-55"
                    }`}
                  >
                    <div
                      className={`mb-1 text-[11px] font-semibold ${isToday ? "text-accent" : "text-text-secondary"}`}
                    >
                      {day.getDate()}
                    </div>
                    <div className="flex min-w-0 flex-col gap-1">
                      {dayEvents.slice(0, 3).map((ev) => (
                        <button
                          key={ev.occurrence_id ?? ev.id}
                          type="button"
                          title={ev.title}
                          onClick={() => openEditEventForm(ev)}
                          className="block w-full min-w-0 cursor-pointer truncate rounded border border-border bg-elevated px-1.5 py-0.5 text-left text-[10px] font-medium text-text"
                          style={{
                            borderLeft: `3px solid ${ev.calendar_color ?? SOURCE_BADGE[ev.source].color}`,
                          }}
                        >
                          {ev.title}
                        </button>
                      ))}
                      {dayEvents.length > 3 && (
                        <span className="px-1 text-[9.5px] text-text-muted">
                          +{dayEvents.length - 3} more
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {/* Agenda View */}
          {calView === "agenda" && (
            <div className="flex flex-col gap-2">
              {events.length === 0 ? (
                <div className="rounded-[14px] border border-border bg-surface p-8 text-center text-[13px] text-text-muted">
                  No events scheduled in the next 30 days.
                </div>
              ) : (
                events.map((ev) => (
                  <div
                    key={ev.occurrence_id ?? ev.id}
                    onClick={() => openEditEventForm(ev)}
                    className="flex cursor-pointer items-center justify-between gap-4 rounded-[14px] border border-border bg-surface p-4 hover:border-border-strong hover:bg-surface-hover"
                    style={{
                      borderLeft: `4px solid ${ev.calendar_color ?? SOURCE_BADGE[ev.source].color}`,
                    }}
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="truncate text-[13.5px] font-semibold text-text">
                          {ev.title}
                        </span>
                        <span className="rounded-full border border-border bg-elevated px-2 py-0.5 text-[10px] text-text-secondary">
                          {SOURCE_BADGE[ev.source].label}
                        </span>
                        {ev.is_task_session && (
                          <span className="rounded-full border border-border bg-elevated px-2 py-0.5 text-[10px] text-accent">
                            Task Session
                          </span>
                        )}
                      </div>
                      <div className="mt-1 text-[11.5px] text-text-muted">
                        {new Date(ev.start_at).toLocaleString([], {
                          weekday: "short",
                          month: "short",
                          day: "numeric",
                          hour: "2-digit",
                          minute: "2-digit",
                        })}{" "}
                        –{" "}
                        {new Date(ev.end_at).toLocaleTimeString([], {
                          hour: "2-digit",
                          minute: "2-digit",
                        })}
                        {ev.location ? ` · ${ev.location}` : ""}
                      </div>
                    </div>
                    <CalendarIcon size={15} className="shrink-0 text-text-muted" />
                  </div>
                ))
              )}
            </div>
          )}
        </div>
      )}

      {/* TAB 2: AI PLANNER & PROPOSALS */}
      {subTab === "planner" && (
        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-5">
            <div className="flex items-center gap-2 text-[14px] font-semibold text-[#e8edf8]">
              <Sparkles size={16} className="text-accent" />
              AI Schedule Generator
            </div>
            <p className="m-0 text-[12px] text-[#8998b2]">
              Analyzes your active tasks, deadlines, durations, and calendar availability using your
              working hours in Settings. Every proposal requires your approval before being applied.
            </p>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                disabled={planningBusy}
                onClick={() => void handleGeneratePlan("daily")}
                className={primaryBtnClasses}
              >
                {planningBusy ? "Planning..." : "Propose Daily Plan"}
              </button>
              <button
                type="button"
                disabled={planningBusy}
                onClick={() => void handleGeneratePlan("weekly")}
                className={secondaryBtnClasses}
              >
                Propose Weekly Plan
              </button>
            </div>
          </div>

          <div className="flex flex-col gap-3">
            <h3 className="m-0 text-[14px] font-semibold">
              Pending Proposals ({proposals.length})
            </h3>
            {proposals.length === 0 ? (
              <div className="rounded-[14px] border border-border bg-surface p-6 text-center text-[12.5px] text-text-muted">
                No pending proposals. Click &quot;Propose Daily Plan&quot; or &quot;Propose Weekly
                Plan&quot; above to generate reviewable time blocks.
              </div>
            ) : (
              proposals.map((prop) => {
                let blocks: {
                  task_title: string;
                  start_at: string;
                  end_at: string;
                  planned_minutes: number;
                  rationale: string;
                }[] = [];
                let warnings: string[] = [];
                try {
                  const parsed = JSON.parse(prop.payload_json);
                  blocks = parsed.blocks ?? [];
                  warnings = parsed.warnings ?? [];
                } catch {
                  // ignore
                }
                return (
                  <div
                    key={prop.id}
                    className="flex flex-col gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div>
                        <div className="text-[13.5px] font-semibold text-[#e8edf8]">
                          {prop.title}
                        </div>
                        <div className="text-[12px] text-[#8998b2]">{prop.summary}</div>
                      </div>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => void rejectAIProposal(prop.id).then(() => loadProposals())}
                          className={secondaryBtnClasses}
                        >
                          Reject
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            void approveAIProposal(prop.id)
                              .then(async () => {
                                await Promise.all([loadCalendarData(), loadProposals()]);
                                emitProductivityUpdated(["calendar", "tasks", "insights"]);
                                emitToast("Schedule proposal approved and applied.", "success");
                              })
                              .catch((e) => emitToast(String(e), "error"))
                          }
                          className={primaryBtnClasses}
                        >
                          Approve &amp; Schedule
                        </button>
                      </div>
                    </div>

                    {warnings.length > 0 && (
                      <div className="rounded-lg border border-[rgba(255,180,90,0.35)] bg-[#0c1424] p-2.5 text-[11.5px] text-[#ffd49e]">
                        {warnings.map((w, i) => (
                          <div key={i}>• {w}</div>
                        ))}
                      </div>
                    )}

                    {blocks.length > 0 && (
                      <div className="flex flex-col gap-1.5">
                        {blocks.map((b, i) => (
                          <div
                            key={i}
                            className="flex items-center justify-between rounded-xl border border-[#25344f] bg-[#0c1424] px-3 py-2 text-[12px]"
                          >
                            <div>
                              <div className="font-medium text-text">{b.task_title}</div>
                              <div className="text-[11px] text-text-muted">{b.rationale}</div>
                            </div>
                            <div className="shrink-0 text-right text-[11px] text-accent">
                              {new Date(b.start_at).toLocaleString([], {
                                weekday: "short",
                                hour: "2-digit",
                                minute: "2-digit",
                              })}{" "}
                              ({b.planned_minutes}m)
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}
      {subTab === "timers" && <TimersAlarmsPanel />}
    </div>
  );
}
