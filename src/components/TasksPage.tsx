import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  Archive,
  Check,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  Circle,
  FileText,
  FolderPlus,
  Plus,
  Repeat,
  Search,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import NotesTab from "./NotesTab";
import SmoothCollapse from "./SmoothCollapse";
import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  emitProductivityUpdated,
  subscribeProductivityUpdated,
} from "../services/productivityEvents";
import { usePersistentState } from "../services/uiPreferences";
import {
  approveAIProposal,
  archiveTask,
  createProject,
  createSubtask,
  createTask,
  deleteProject,
  deleteSubtask,
  deleteTask,
  listAIProposals,
  listNotes,
  listProjects,
  listTasks,
  listTaskSessions,
  proposeTasksFromText,
  rejectAIProposal,
  scheduleTaskSession,
  transitionTaskStatus,
  updateSubtask,
  updateTask,
  updateTaskSessionStatus,
  type AIProposal,
  type Project,
  type Task,
  type TaskPriority,
  type TaskSession,
  type TaskStatus,
} from "../services/productivity";

type TasksPageTab = "tasks" | "notes";
type SmartView = "all" | "inbox" | "today" | "upcoming" | "completed" | "archived";

const VIEW_PILLS: { id: SmartView; label: string }[] = [
  { id: "all", label: "All Tasks" },
  { id: "inbox", label: "Inbox" },
  { id: "today", label: "Today" },
  { id: "upcoming", label: "Upcoming" },
  { id: "completed", label: "Completed" },
  { id: "archived", label: "Archived" },
];

const PRIORITY_OPTIONS = [
  { value: "low", label: "Low" },
  { value: "medium", label: "Medium" },
  { value: "high", label: "High" },
  { value: "urgent", label: "Urgent" },
];

const STATUS_OPTIONS = [
  { value: "inbox", label: "Inbox" },
  { value: "todo", label: "To Do" },
  { value: "in_progress", label: "In Progress" },
  { value: "done", label: "Done" },
  { value: "cancelled", label: "Cancelled" },
];

const RECURRENCE_OPTIONS = [
  { value: "", label: "Does not repeat" },
  { value: "FREQ=DAILY;INTERVAL=1", label: "Daily" },
  { value: "FREQ=WEEKLY;INTERVAL=1", label: "Weekly" },
  { value: "FREQ=MONTHLY;INTERVAL=1", label: "Monthly" },
  { value: "FREQ=YEARLY;INTERVAL=1", label: "Yearly" },
];

const SORT_OPTIONS = [
  { value: "due_at", label: "Sort: Due Date" },
  { value: "priority", label: "Sort: Priority" },
  { value: "created_at", label: "Sort: Newest" },
  { value: "title", label: "Sort: Title" },
];

const PRIORITY_BADGE: Record<TaskPriority, string> = {
  urgent: "border-[rgba(255,125,141,0.4)] bg-[rgba(255,125,141,0.12)] text-[#ff9aa7]",
  high: "border-[rgba(255,180,90,0.4)] bg-[rgba(255,180,90,0.12)] text-[#ffd091]",
  medium: "border-[rgba(107,156,255,0.35)] bg-[rgba(107,156,255,0.12)] text-[#a8c5ff]",
  low: "border-[#2b3a57] bg-[#101a2e] text-text-secondary",
};

function getFocusGroupRank(task: Task): number {
  switch (task.status) {
    case "in_progress":
      return 0;
    case "todo":
      return task.priority === "urgent" || task.priority === "high" ? 1 : 2;
    case "inbox":
      return 3;
    case "done":
      return 4;
    case "cancelled":
      return 5;
  }
}

const PRIORITY_RANK: Record<TaskPriority, number> = {
  urgent: 0,
  high: 1,
  medium: 2,
  low: 3,
};

const inputClasses =
  "h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]";
const labelClasses = "mb-1.5 block text-[11px] font-semibold text-[#a1aec4]";
const primaryBtnClasses =
  "flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[10px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";
const secondaryBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11.5px] font-semibold text-text hover:bg-[#293b55] disabled:cursor-not-allowed disabled:opacity-50";
const dangerBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-[14px] text-[11.5px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.15)]";

function toDateTimeLocal(iso: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fromDateTimeLocal(val: string): string | null {
  if (!val.trim()) return null;
  const d = new Date(val);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

export default function TasksPage() {
  const [activeTab, setActiveTab] = usePersistentState<TasksPageTab>(
    "tasks:activeTab",
    "tasks",
    (v): v is TasksPageTab => v === "tasks" || v === "notes",
  );
  const [isNoteEditorOpen, setIsNoteEditorOpen] = useState(false);
  const [notesCount, setNotesCount] = useState<number>(0);
  const [view, setView] = usePersistentState<SmartView>(
    "tasks:view",
    "all",
    (v): v is SmartView =>
      v === "all" ||
      v === "inbox" ||
      v === "today" ||
      v === "upcoming" ||
      v === "completed" ||
      v === "archived",
  );
  const [selectedProjectId, setSelectedProjectId] = usePersistentState<string | null>(
    "tasks:projectId",
    null,
    (v): v is string | null => v === null || typeof v === "string",
  );
  const [search, setSearch] = usePersistentState<string>(
    "tasks:search",
    "",
    (v): v is string => typeof v === "string",
  );
  const [priorityFilter, setPriorityFilter] = usePersistentState<TaskPriority | "">(
    "tasks:priorityFilter",
    "",
    (v): v is TaskPriority | "" =>
      v === "" || v === "low" || v === "medium" || v === "high" || v === "urgent",
  );
  const [sortBy, setSortBy] = usePersistentState<"due_at" | "priority" | "created_at" | "title">(
    "tasks:sortBy",
    "due_at",
    (v): v is "due_at" | "priority" | "created_at" | "title" =>
      v === "due_at" || v === "priority" || v === "created_at" || v === "title",
  );

  const [projects, setProjects] = useState<Project[]>([]);
  const [tasks, setTasks] = useState<Task[]>([]);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [sessions, setSessions] = useState<TaskSession[]>([]);
  const [proposals, setProposals] = useState<AIProposal[]>([]);
  const [loading, setLoading] = useState(true);

  // Clean collapsible forms (MemoryPage pattern)
  const [activeForm, setActiveForm] = useState<"none" | "task" | "ai" | "project">("none");
  const [newTitle, setNewTitle] = useState("");
  const [newDesc, setNewDesc] = useState("");
  const [newPriority, setNewPriority] = useState<TaskPriority>("medium");
  const [newDue, setNewDue] = useState("");
  const [newProjectForTask, setNewProjectForTask] = useState("");
  const [newEstMinutes, setNewEstMinutes] = useState("");
  const [creating, setCreating] = useState(false);

  const [aiPrompt, setAiPrompt] = useState("");
  const [aiWorking, setAiWorking] = useState(false);

  const [newProjectName, setNewProjectName] = useState("");
  const [newProjectColor, setNewProjectColor] = useState("#6b9cff");

  // Detail drawer forms
  const [newSubtaskTitle, setNewSubtaskTitle] = useState("");
  const [sessionStart, setSessionStart] = useState("");
  const [sessionDuration, setSessionDuration] = useState(45);

  // Delayed completion reorder + FLIP smooth movement
  const [pinnedRanks, setPinnedRanks] = useState<Record<string, number>>({});
  const completionTimersRef = useRef<Record<string, number>>({});
  const cardRefs = useRef<Map<string, HTMLElement>>(new Map());
  const flipSnapshotRef = useRef<Map<string, number> | null>(null);

  const captureFlipSnapshot = useCallback(() => {
    const snapshot = new Map<string, number>();
    cardRefs.current.forEach((el, id) => {
      snapshot.set(id, el.getBoundingClientRect().top);
    });
    flipSnapshotRef.current = snapshot;
  }, []);

  useEffect(() => {
    return () => {
      Object.values(completionTimersRef.current).forEach((timerId) => {
        window.clearTimeout(timerId);
      });
    };
  }, []);

  const loadData = useCallback(async () => {
    try {
      const [projList, taskList, propList, noteList] = await Promise.all([
        listProjects(false),
        listTasks({
          view: selectedProjectId ? "all" : view,
          project_id: selectedProjectId,
          priority: priorityFilter || null,
          search: search.trim() || undefined,
          sort_by: sortBy,
        }),
        listAIProposals("pending"),
        listNotes({ include_archived: false }).catch(() => []),
      ]);
      setProjects(projList);
      setTasks(taskList);
      setNotesCount(noteList.length);
      setProposals(
        propList.filter(
          (p) => p.proposal_type === "task_creation" || p.proposal_type === "task_breakdown",
        ),
      );
    } catch (error) {
      emitToast(`Failed to load tasks: ${String(error)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [view, selectedProjectId, priorityFilter, search, sortBy]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  useEffect(() => {
    return subscribeProductivityUpdated(["tasks", "notes", "all"], () => {
      void loadData();
    });
  }, [loadData]);

  const orderedTasks = useMemo(() => {
    return [...tasks].sort((a, b) => {
      const rankA = pinnedRanks[a.id] ?? getFocusGroupRank(a);
      const rankB = pinnedRanks[b.id] ?? getFocusGroupRank(b);
      const groupDiff = rankA - rankB;
      if (groupDiff !== 0) return groupDiff;
      if (sortBy === "priority") {
        return PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
      }
      return 0;
    });
  }, [tasks, sortBy, pinnedRanks]);

  // Smooth FLIP animation whenever task cards reorder (e.g. completed task gliding down)
  useLayoutEffect(() => {
    const prevTops = flipSnapshotRef.current;
    if (!prevTops) return;
    flipSnapshotRef.current = null;

    cardRefs.current.forEach((el, id) => {
      const oldTop = prevTops.get(id);
      if (oldTop === undefined) return;
      const newTop = el.getBoundingClientRect().top;
      const deltaY = oldTop - newTop;
      if (Math.abs(deltaY) < 1) return;

      el.style.transition = "none";
      el.style.transform = `translateY(${deltaY}px)`;
      if (deltaY < -20) {
        el.style.position = "relative";
        el.style.zIndex = "20";
      }

      // Force reflow so browser registers the inverted starting position
      void el.offsetHeight;

      window.requestAnimationFrame(() => {
        el.style.transition = "transform 560ms cubic-bezier(0.16, 1, 0.3, 1)";
        el.style.transform = "";
      });

      const cleanup = () => {
        el.style.transition = "";
        el.style.transform = "";
        el.style.position = "";
        el.style.zIndex = "";
        el.removeEventListener("transitionend", cleanup);
      };
      el.addEventListener("transitionend", cleanup);
      window.setTimeout(cleanup, 620);
    });
  }, [orderedTasks]);

  const selectedTask = useMemo(
    () => orderedTasks.find((t) => t.id === selectedTaskId) ?? null,
    [orderedTasks, selectedTaskId],
  );

  useEffect(() => {
    if (!selectedTaskId) {
      setSessions([]);
      return;
    }
    void listTaskSessions(selectedTaskId)
      .then(setSessions)
      .catch(() => setSessions([]));
  }, [selectedTaskId]);

  const projectOptions = useMemo(
    () => [
      { value: "", label: "No Project" },
      ...projects.map((p) => ({ value: p.id, label: p.name })),
    ],
    [projects],
  );

  async function handleCreateTask(e: React.FormEvent) {
    e.preventDefault();
    const title = newTitle.trim();
    if (!title || creating) return;
    setCreating(true);
    try {
      const created = await createTask({
        title,
        description: newDesc.trim() || null,
        priority: newPriority,
        status: view === "inbox" ? "inbox" : "todo",
        project_id: (newProjectForTask || selectedProjectId) || null,
        due_at: fromDateTimeLocal(newDue),
        estimated_minutes: newEstMinutes.trim() ? Number(newEstMinutes) : null,
      });
      setNewTitle("");
      setNewDesc("");
      setNewDue("");
      setNewEstMinutes("");
      setActiveForm("none");
      setSelectedTaskId(created.id);
      await loadData();
      emitProductivityUpdated(["tasks", "insights"]);
      emitToast("Task created.", "success");
    } catch (error) {
      emitToast(String(error), "error");
    } finally {
      setCreating(false);
    }
  }

  async function handleAIPropose(e: React.FormEvent) {
    e.preventDefault();
    const instruction = aiPrompt.trim();
    if (!instruction || aiWorking) return;
    setAiWorking(true);
    try {
      await proposeTasksFromText(instruction);
      setAiPrompt("");
      setActiveForm("none");
      await loadData();
      emitToast("AI task proposal ready for your review.", "info");
    } catch (error) {
      emitToast(`AI proposal failed: ${String(error)}`, "error");
    } finally {
      setAiWorking(false);
    }
  }

  async function handleCreateProject(e: React.FormEvent) {
    e.preventDefault();
    if (!newProjectName.trim()) return;
    try {
      const proj = await createProject({
        name: newProjectName.trim(),
        color: newProjectColor,
      });
      setNewProjectName("");
      setActiveForm("none");
      setSelectedProjectId(proj.id);
      await loadData();
      emitToast("Project created.", "success");
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  async function handleToggleDone(task: Task) {
    const nextStatus: TaskStatus = task.status === "done" ? "todo" : "done";

    // Cancel any existing delayed-move timer for this task
    if (completionTimersRef.current[task.id] !== undefined) {
      window.clearTimeout(completionTimersRef.current[task.id]);
      delete completionTimersRef.current[task.id];
    }

    if (nextStatus === "done") {
      const currentRank = pinnedRanks[task.id] ?? getFocusGroupRank(task);
      setPinnedRanks((prev) => ({ ...prev, [task.id]: currentRank }));
      setTasks((prev) =>
        prev.map((item) => (item.id === task.id ? { ...item, status: "done" } : item)),
      );
      emitToast(`"${task.title}" completed.`, "success");

      try {
        await transitionTaskStatus(task.id, "done");
        await loadData();
        emitProductivityUpdated(["tasks", "insights"]);

        completionTimersRef.current[task.id] = window.setTimeout(() => {
          delete completionTimersRef.current[task.id];
          captureFlipSnapshot();
          setPinnedRanks((prev) => {
            if (!(task.id in prev)) return prev;
            const next = { ...prev };
            delete next[task.id];
            return next;
          });
        }, 1800);
      } catch (error) {
        setPinnedRanks((prev) => {
          const next = { ...prev };
          delete next[task.id];
          return next;
        });
        await loadData();
        emitToast(String(error), "error");
      }
    } else {
      captureFlipSnapshot();
      setPinnedRanks((prev) => {
        if (!(task.id in prev)) return prev;
        const next = { ...prev };
        delete next[task.id];
        return next;
      });
      setTasks((prev) =>
        prev.map((item) => (item.id === task.id ? { ...item, status: "todo" } : item)),
      );
      try {
        await transitionTaskStatus(task.id, "todo");
        await loadData();
        emitProductivityUpdated(["tasks", "insights"]);
      } catch (error) {
        await loadData();
        emitToast(String(error), "error");
      }
    }
  }

  async function handleScheduleSession(e: React.FormEvent) {
    e.preventDefault();
    if (!selectedTask || !sessionStart) return;
    const startDate = new Date(sessionStart);
    if (Number.isNaN(startDate.getTime())) return;
    const endDate = new Date(startDate.getTime() + sessionDuration * 60_000);
    try {
      await scheduleTaskSession({
        task_id: selectedTask.id,
        start_at: startDate.toISOString(),
        end_at: endDate.toISOString(),
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      });
      setSessionStart("");
      setSessions(await listTaskSessions(selectedTask.id));
      emitProductivityUpdated(["calendar", "tasks", "insights"]);
      emitToast("Work session scheduled on calendar.", "success");
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  return (
    <div className="flex max-w-[1040px] flex-col gap-4 [[data-fullscreen=true]_&]:max-w-none">
      {/* Top-Level Segmented Switch: Tasks | Notes (hidden when Apple Notes-style full-page editor is open) */}
      {!(activeTab === "notes" && isNoteEditorOpen) && (
      <div className="flex items-center justify-between gap-3">
        <div
          role="tablist"
          aria-label="Tasks workspace views"
          className="inline-flex items-center gap-1 rounded-[12px] border border-[#25344f] bg-[#0c1424]/90 p-1"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "tasks"}
            onClick={() => {
              setIsNoteEditorOpen(false);
              setActiveTab("tasks");
            }}
            className={`inline-flex cursor-pointer items-center gap-2 rounded-[9px] px-3.5 py-1.5 text-[12px] font-semibold transition-all duration-150 ${
              activeTab === "tasks"
                ? "border border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#edf2fa] shadow-sm"
                : "border border-transparent text-text-secondary hover:text-text"
            }`}
          >
            <CheckSquare size={13} className={activeTab === "tasks" ? "text-accent" : ""} />
            <span>Tasks</span>
            <span className="rounded-full bg-white/[0.08] px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-text-secondary">
              {tasks.length}
            </span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "notes"}
            onClick={() => setActiveTab("notes")}
            className={`inline-flex cursor-pointer items-center gap-2 rounded-[9px] px-3.5 py-1.5 text-[12px] font-semibold transition-all duration-150 ${
              activeTab === "notes"
                ? "border border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#edf2fa] shadow-sm"
                : "border border-transparent text-text-secondary hover:text-text"
            }`}
          >
            <FileText size={13} className={activeTab === "notes" ? "text-accent" : ""} />
            <span>Notes</span>
            <span className="rounded-full bg-white/[0.08] px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-text-secondary">
              {notesCount}
            </span>
          </button>
        </div>
      </div>
      )}

      {activeTab === "notes" ? (
        <NotesTab
          projects={projects}
          onEditorOpenChange={setIsNoteEditorOpen}
          onNoteConvertedToTask={() => {
            void loadData();
          }}
        />
      ) : (
      <div className="animate-page-enter flex flex-col gap-4">
      {/* Top Toolbar (MemoryPage pattern: Search + Primary & Secondary Actions) */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="relative flex min-w-[220px] flex-1 items-center">
          <Search size={15} className="pointer-events-none absolute left-3 text-text-muted" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search tasks & subtasks..."
            className="h-10 w-full rounded-[10px] border border-[#2b3a57] bg-[#0c1424] pr-8 pl-9 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            autoComplete="off"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              className="absolute right-2 grid h-[22px] w-[22px] place-items-center rounded-[6px] bg-elevated text-text-secondary"
              aria-label="Clear search"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setActiveForm((prev) => (prev === "project" ? "none" : "project"))}
            className={secondaryBtnClasses}
          >
            <FolderPlus size={14} />
            Project
          </button>
          <button
            type="button"
            onClick={() => setActiveForm((prev) => (prev === "ai" ? "none" : "ai"))}
            className={secondaryBtnClasses}
          >
            <Sparkles size={14} className="text-accent" />
            AI Propose
          </button>
          <button
            type="button"
            onClick={() => setActiveForm((prev) => (prev === "task" ? "none" : "task"))}
            className={primaryBtnClasses}
          >
            <Plus size={15} />
            {activeForm === "task" ? "Close" : "Add task"}
          </button>
        </div>
      </div>

      {/* View & Project Filter Pills + SolidSelect Filters */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1.5">
          {VIEW_PILLS.map((pill) => {
            const active = !selectedProjectId && view === pill.id;
            return (
              <button
                key={pill.id}
                type="button"
                onClick={() => {
                  setSelectedProjectId(null);
                  setView(pill.id);
                }}
                className={`cursor-pointer rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${
                  active
                    ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                    : "border-border bg-surface text-text-secondary hover:text-text"
                }`}
              >
                {pill.label}
              </button>
            );
          })}

          {projects.map((proj) => {
            const active = selectedProjectId === proj.id;
            return (
              <div
                key={proj.id}
                className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-[11px] font-medium ${
                  active
                    ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                    : "border-border bg-surface text-text-secondary"
                }`}
              >
                <button
                  type="button"
                  onClick={() => setSelectedProjectId(active ? null : proj.id)}
                  className="inline-flex cursor-pointer items-center gap-1.5"
                >
                  <span
                    className="h-2 w-2 rounded-full"
                    style={{ backgroundColor: proj.color }}
                  />
                  <span>{proj.name}</span>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void deleteProject(proj.id).then(() => {
                      if (selectedProjectId === proj.id) setSelectedProjectId(null);
                      void loadData();
                    });
                  }}
                  className="ml-0.5 text-text-muted hover:text-danger"
                  title="Delete project"
                >
                  <X size={11} />
                </button>
              </div>
            );
          })}
        </div>

        <div className="flex items-center gap-2">
          <div className="w-[140px]">
            <SolidSelect
              id="tasks-filter-priority"
              value={priorityFilter}
              options={[{ value: "", label: "All Priorities" }, ...PRIORITY_OPTIONS]}
              onChange={(val) => setPriorityFilter(val as TaskPriority | "")}
            />
          </div>
          <div className="w-[155px]">
            <SolidSelect
              id="tasks-sort-by"
              value={sortBy}
              options={SORT_OPTIONS}
              onChange={(val) => setSortBy(val as typeof sortBy)}
            />
          </div>
        </div>
      </div>

      {/* Collapsible Clean Add Task Form (MemoryPage style) */}
      {activeForm === "task" && (
        <form
          onSubmit={(e) => void handleCreateTask(e)}
          className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div>
            <label htmlFor="new-task-title" className={labelClasses}>
              Task title
            </label>
            <input
              id="new-task-title"
              type="text"
              required
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
              placeholder="e.g., Prepare database normalization slides"
              className={inputClasses}
              autoComplete="off"
            />
          </div>

          <div>
            <label htmlFor="new-task-desc" className={labelClasses}>
              Notes <span className="font-normal text-[#7f8da7]">Optional</span>
            </label>
            <textarea
              id="new-task-desc"
              rows={2}
              value={newDesc}
              onChange={(e) => setNewDesc(e.target.value)}
              placeholder="Add context, links, or checklist details..."
              className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            />
          </div>

          <div className="grid grid-cols-4 gap-3 max-[760px]:grid-cols-2">
            <div>
              <label className={labelClasses}>Priority</label>
              <SolidSelect
                id="new-task-priority"
                value={newPriority}
                options={PRIORITY_OPTIONS}
                onChange={(val) => setNewPriority(val as TaskPriority)}
              />
            </div>
            <div>
              <label className={labelClasses}>Project</label>
              <SolidSelect
                id="new-task-project"
                value={newProjectForTask}
                options={projectOptions}
                onChange={setNewProjectForTask}
              />
            </div>
            <div>
              <label htmlFor="new-task-due" className={labelClasses}>
                Due Date
              </label>
              <input
                id="new-task-due"
                type="datetime-local"
                value={newDue}
                onChange={(e) => setNewDue(e.target.value)}
                className={inputClasses}
              />
            </div>
            <div>
              <label htmlFor="new-task-est" className={labelClasses}>
                Est. Minutes
              </label>
              <input
                id="new-task-est"
                type="number"
                min={0}
                value={newEstMinutes}
                onChange={(e) => setNewEstMinutes(e.target.value)}
                placeholder="45"
                className={inputClasses}
              />
            </div>
          </div>

          <div className="flex justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setActiveForm("none")}
              className={secondaryBtnClasses}
            >
              Cancel
            </button>
            <button type="submit" disabled={creating || !newTitle.trim()} className={primaryBtnClasses}>
              {creating ? "Saving..." : "Save task"}
            </button>
          </div>
        </form>
      )}

      {/* Collapsible AI Proposal Form */}
      {activeForm === "ai" && (
        <form
          onSubmit={(e) => void handleAIPropose(e)}
          className="flex flex-col gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div>
            <label htmlFor="ai-task-prompt" className={labelClasses}>
              Describe your goal or task in natural language
            </label>
            <textarea
              id="ai-task-prompt"
              rows={2}
              value={aiPrompt}
              onChange={(e) => setAiPrompt(e.target.value)}
              placeholder='e.g., "Break database final project into smaller tasks due Friday urgent 2 hours"'
              className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            />
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setActiveForm("none")}
              className={secondaryBtnClasses}
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={aiWorking || !aiPrompt.trim()}
              className={primaryBtnClasses}
            >
              <Sparkles size={14} />
              {aiWorking ? "Analyzing..." : "Generate Proposal"}
            </button>
          </div>
        </form>
      )}

      {/* Collapsible New Project Form */}
      {activeForm === "project" && (
        <form
          onSubmit={(e) => void handleCreateProject(e)}
          className="flex flex-wrap items-end gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div className="min-w-[220px] flex-1">
            <label htmlFor="new-proj-name" className={labelClasses}>
              Project name
            </label>
            <input
              id="new-proj-name"
              type="text"
              required
              value={newProjectName}
              onChange={(e) => setNewProjectName(e.target.value)}
              placeholder="e.g., Semester Finals"
              className={inputClasses}
            />
          </div>
          <div>
            <label htmlFor="new-proj-color" className={labelClasses}>
              Color
            </label>
            <input
              id="new-proj-color"
              type="color"
              value={newProjectColor}
              onChange={(e) => setNewProjectColor(e.target.value)}
              className="h-10 w-14 cursor-pointer rounded-[9px] border border-[#2b3a57] bg-[#0c1424] p-1"
            />
          </div>
          <button type="submit" className={primaryBtnClasses}>
            Create project
          </button>
        </form>
      )}

      {/* Pending AI Task Proposals */}
      {proposals.length > 0 && (
        <div className="flex flex-col gap-2.5">
          {proposals.map((prop) => {
            let parsedTasks: {
              title: string;
              priority: string;
              subtasks?: string[];
              due_at?: string | null;
            }[] = [];
            try {
              const payload = JSON.parse(prop.payload_json);
              parsedTasks = payload.tasks ?? [];
            } catch {
              // ignore
            }
            return (
              <div
                key={prop.id}
                className="rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4"
              >
                <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-[13px] font-semibold text-[#e8edf8]">
                    <Sparkles size={14} className="text-accent" />
                    <span>{prop.title}</span>
                  </div>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => void rejectAIProposal(prop.id).then(() => loadData())}
                      className={secondaryBtnClasses}
                    >
                      Reject
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void approveAIProposal(prop.id).then(async () => {
                          await loadData();
                          emitProductivityUpdated(["tasks", "calendar", "insights"]);
                          emitToast("Proposal approved and tasks created.", "success");
                        })
                      }
                      className={primaryBtnClasses}
                    >
                      Approve &amp; Create
                    </button>
                  </div>
                </div>
                <div className="flex flex-col gap-1.5 text-[12px] text-text-secondary">
                  {parsedTasks.map((t, i) => (
                    <div key={i} className="rounded-lg border border-border bg-[#0c1424] px-3 py-2">
                      <span className="font-medium text-text">{t.title}</span>{" "}
                      <span className="text-[11px] text-accent">({t.priority})</span>
                      {t.subtasks && t.subtasks.length > 0 && (
                        <ul className="mt-1 list-disc pl-5 text-[11px]">
                          {t.subtasks.map((st, idx) => (
                            <li key={idx}>{st}</li>
                          ))}
                        </ul>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Main Content: Full-width Inline Expandable Task Cards */}
      <div className="flex min-w-0 flex-col gap-2.5">
        {loading ? (
          <div className="rounded-[14px] border border-border bg-surface p-8 text-center text-[13px] text-text-muted">
            Loading tasks...
          </div>
        ) : orderedTasks.length === 0 ? (
          <div className="rounded-[14px] border border-border bg-surface p-8 text-center text-[13px] text-text-muted">
            No tasks in this view. Click &quot;Add task&quot; above to create one.
          </div>
        ) : (
          orderedTasks.map((task) => {
            const isSelected = task.id === selectedTaskId;
            const isDone = task.status === "done";
            const isCancelled = task.status === "cancelled";
            const completedSubs = task.subtasks.filter((s) => s.completed).length;

            return (
              <article
                key={task.id}
                ref={(el) => {
                  if (el) {
                    cardRefs.current.set(task.id, el);
                  } else {
                    cardRefs.current.delete(task.id);
                  }
                }}
                className={`rounded-[14px] border transition-colors duration-200 ${
                  isSelected
                    ? "border-accent bg-surface-hover"
                    : "border-border bg-surface hover:border-border-strong hover:bg-surface-hover"
                }`}
              >
                {/* Card Header Row: Left zone completes, Right zone opens inline edit */}
                <div
                  className={`relative flex items-stretch overflow-hidden ${
                    isSelected ? "rounded-t-[13px]" : "rounded-[13px]"
                  }`}
                >
                  {/* Enlarged Checkbutton Hitbox */}
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleToggleDone(task);
                    }}
                    className="peer/check group/check relative z-10 flex w-[56px] shrink-0 cursor-pointer items-center justify-center self-stretch bg-transparent text-text-secondary transition-colors duration-200 hover:text-success focus-visible:outline-none"
                    title={isDone ? "Mark as To Do" : "Mark as Done"}
                    aria-label={isDone ? `Mark "${task.title}" as To Do` : `Mark "${task.title}" as Done`}
                  >
                    {isDone ? (
                      <CheckCircle2
                        size={20}
                        className="text-success transition-transform duration-200 group-hover/check:scale-110"
                      />
                    ) : (
                      <Circle
                        size={20}
                        className="transition-all duration-200 group-hover/check:scale-110 group-hover/check:text-success"
                      />
                    )}
                  </button>

                  {/* Subtle green gradient glow from left on checkbutton hover (localized around check area) */}
                  <span
                    aria-hidden="true"
                    className="pointer-events-none absolute inset-y-0 left-0 z-0 w-[150px] bg-gradient-to-r from-[rgba(101,214,164,0.24)] via-[rgba(101,214,164,0.09)] to-transparent opacity-0 transition-opacity duration-200 peer-hover/check:opacity-100"
                  />

                  {/* Right clickable area: single click opens/closes inline edit */}
                  <button
                    type="button"
                    onClick={() =>
                      setSelectedTaskId((prev) => (prev === task.id ? null : task.id))
                    }
                    className="relative z-10 flex min-w-0 flex-1 cursor-pointer items-start justify-between gap-3 bg-transparent py-3.5 pr-4 pl-1 text-left focus-visible:outline-none"
                    aria-expanded={isSelected}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className={`truncate text-[13.5px] font-semibold ${
                            isDone || isCancelled ? "text-text-muted line-through" : "text-text"
                          }`}
                        >
                          {task.title}
                        </span>
                        <span
                          className={`shrink-0 rounded-full border px-2.5 py-0.5 text-[10px] font-semibold uppercase ${PRIORITY_BADGE[task.priority]}`}
                        >
                          {task.priority}
                        </span>
                      </div>

                      {task.description && (
                        <p className="mt-1 mb-0 line-clamp-1 text-[12px] text-text-muted">
                          {task.description}
                        </p>
                      )}

                      <div className="mt-2 flex flex-wrap items-center gap-3 text-[11px] text-text-muted">
                        <span className="capitalize">{task.status.replace("_", " ")}</span>
                        {task.due_at && (
                          <span>
                            Due{" "}
                            {new Date(task.due_at).toLocaleString([], {
                              month: "short",
                              day: "numeric",
                              hour: "2-digit",
                              minute: "2-digit",
                            })}
                          </span>
                        )}
                        {task.estimated_minutes != null && (
                          <span>Est. {task.estimated_minutes}m</span>
                        )}
                        {task.subtasks.length > 0 && (
                          <span>
                            Subtasks {completedSubs}/{task.subtasks.length}
                          </span>
                        )}
                        {task.recurrence_rule && (
                          <span className="inline-flex items-center gap-1 text-accent">
                            <Repeat size={11} />
                            Recurring
                          </span>
                        )}
                      </div>
                    </div>

                    <ChevronDown
                      size={16}
                      className={`mt-1 shrink-0 text-text-muted transition-transform duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] ${
                        isSelected ? "rotate-180 text-accent" : ""
                      }`}
                    />
                  </button>
                </div>

                {/* Inline Expandable Edit Form */}
                <SmoothCollapse open={isSelected} durationMs={360}>
                  <div
                    onClick={(e) => e.stopPropagation()}
                    className="flex flex-col gap-4 rounded-b-[13px] border-t border-border bg-[#0c1424]/95 p-5"
                  >
                    <div className="flex items-center justify-between gap-2 border-b border-border/80 pb-3">
                      <span className="text-[11px] font-semibold tracking-[0.06em] text-[#a1aec4] uppercase">
                        Edit Task · Auto-saved
                      </span>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            void archiveTask(task.id, !task.archived).then(() => {
                              void loadData();
                              emitToast(
                                task.archived ? "Task restored." : "Task archived.",
                                "info",
                              );
                            });
                          }}
                          className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-surface px-2.5 py-1.5 text-[11px] font-medium text-text-secondary hover:bg-surface-hover hover:text-text"
                          title={task.archived ? "Unarchive" : "Archive"}
                        >
                          <Archive size={13} />
                          {task.archived ? "Restore" : "Archive"}
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            void deleteTask(task.id).then(() => {
                              setSelectedTaskId(null);
                              void loadData();
                              emitProductivityUpdated(["tasks", "insights"]);
                              emitToast("Task deleted.", "info");
                            });
                          }}
                          className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-2.5 py-1.5 text-[11px] font-medium text-danger hover:bg-[rgba(255,125,141,0.16)]"
                          title="Delete Task"
                        >
                          <Trash2 size={13} />
                          Delete
                        </button>
                        <button
                          type="button"
                          onClick={() => setSelectedTaskId(null)}
                          className="cursor-pointer rounded-lg p-1.5 text-text-muted hover:bg-surface-hover hover:text-text"
                          title="Close editor"
                        >
                          <X size={14} />
                        </button>
                      </div>
                    </div>

                    <div className="grid grid-cols-2 gap-3.5 max-[760px]:grid-cols-1">
                      <div className="col-span-2 max-[760px]:col-span-1">
                        <label className={labelClasses}>Title</label>
                        <input
                          type="text"
                          defaultValue={task.title}
                          key={`title-${task.id}`}
                          onBlur={(e) => {
                            const v = e.target.value.trim();
                            if (v && v !== task.title) {
                              void updateTask(task.id, { title: v }).then(() => loadData());
                            }
                          }}
                          className={inputClasses}
                        />
                      </div>

                      <div className="col-span-2 max-[760px]:col-span-1">
                        <label className={labelClasses}>Notes</label>
                        <textarea
                          defaultValue={task.description ?? ""}
                          key={`desc-${task.id}`}
                          rows={2}
                          placeholder="Add notes..."
                          onBlur={(e) => {
                            const v = e.target.value.trim();
                            if (v !== (task.description ?? "")) {
                              void updateTask(task.id, { description: v || null }).then(() =>
                                loadData(),
                              );
                            }
                          }}
                          className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2 text-[12.5px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                        />
                      </div>

                      <div>
                        <label className={labelClasses}>Status</label>
                        <SolidSelect
                          id={`task-detail-status-${task.id}`}
                          value={task.status}
                          options={STATUS_OPTIONS}
                          onChange={(val) =>
                            void transitionTaskStatus(task.id, val as TaskStatus).then(() => {
                              void loadData();
                              emitProductivityUpdated(["tasks", "insights"]);
                            })
                          }
                        />
                      </div>

                      <div>
                        <label className={labelClasses}>Priority</label>
                        <SolidSelect
                          id={`task-detail-priority-${task.id}`}
                          value={task.priority}
                          options={PRIORITY_OPTIONS}
                          onChange={(val) =>
                            void updateTask(task.id, { priority: val as TaskPriority }).then(() =>
                              loadData(),
                            )
                          }
                        />
                      </div>

                      <div>
                        <label className={labelClasses}>Project</label>
                        <SolidSelect
                          id={`task-detail-project-${task.id}`}
                          value={task.project_id ?? ""}
                          options={projectOptions}
                          onChange={(val) =>
                            void updateTask(task.id, { project_id: val || null }).then(() =>
                              loadData(),
                            )
                          }
                        />
                      </div>

                      <div>
                        <label className={labelClasses}>Recurrence</label>
                        <SolidSelect
                          id={`task-detail-recurrence-${task.id}`}
                          value={task.recurrence_rule ?? ""}
                          options={RECURRENCE_OPTIONS}
                          onChange={(val) =>
                            void updateTask(task.id, { recurrence_rule: val || null }).then(() =>
                              loadData(),
                            )
                          }
                        />
                      </div>

                      <div>
                        <label className={labelClasses}>Due Date</label>
                        <input
                          type="datetime-local"
                          value={toDateTimeLocal(task.due_at)}
                          onChange={(e) =>
                            void updateTask(task.id, {
                              due_at: fromDateTimeLocal(e.target.value),
                            }).then(() => loadData())
                          }
                          className={inputClasses}
                        />
                      </div>

                      <div className="grid grid-cols-2 gap-3">
                        <div>
                          <label className={labelClasses}>Est. Minutes</label>
                          <input
                            type="number"
                            min={0}
                            defaultValue={task.estimated_minutes ?? ""}
                            key={`est-${task.id}`}
                            onBlur={(e) => {
                              const val = e.target.value.trim();
                              void updateTask(task.id, {
                                estimated_minutes: val ? Number(val) : null,
                              }).then(() => loadData());
                            }}
                            className={inputClasses}
                          />
                        </div>

                        <div>
                          <label className={labelClasses}>Actual Minutes</label>
                          <input
                            type="number"
                            min={0}
                            defaultValue={task.actual_minutes ?? ""}
                            key={`act-${task.id}`}
                            onBlur={(e) => {
                              const val = e.target.value.trim();
                              void updateTask(task.id, {
                                actual_minutes: val ? Number(val) : null,
                              }).then(() => loadData());
                            }}
                            className={inputClasses}
                          />
                        </div>
                      </div>
                    </div>

                    {/* Subtasks & Scheduled Sessions side-by-side on wide screens */}
                    <div className="grid grid-cols-2 gap-5 border-t border-border/80 pt-4 max-[820px]:grid-cols-1">
                      {/* Subtasks */}
                      <div className="flex flex-col gap-2">
                        <span className={labelClasses}>Subtasks ({task.subtasks.length})</span>
                        {task.subtasks.map((sub) => (
                          <div
                            key={sub.id}
                            className="flex items-center justify-between gap-2 text-[12px]"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                void updateSubtask(sub.id, { completed: !sub.completed }).then(() =>
                                  loadData(),
                                )
                              }
                              className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left"
                            >
                              {sub.completed ? (
                                <Check size={13} className="shrink-0 text-success" />
                              ) : (
                                <Circle size={13} className="shrink-0 text-text-muted" />
                              )}
                              <span
                                className={
                                  sub.completed
                                    ? "truncate text-text-muted line-through"
                                    : "truncate"
                                }
                              >
                                {sub.title}
                              </span>
                            </button>
                            <button
                              type="button"
                              onClick={() => void deleteSubtask(sub.id).then(() => loadData())}
                              className="cursor-pointer text-text-muted hover:text-danger"
                            >
                              <X size={12} />
                            </button>
                          </div>
                        ))}
                        <form
                          onSubmit={(e) => {
                            e.preventDefault();
                            if (!newSubtaskTitle.trim()) return;
                            void createSubtask(task.id, newSubtaskTitle.trim()).then(() => {
                              setNewSubtaskTitle("");
                              void loadData();
                            });
                          }}
                          className="flex items-center gap-2 pt-1"
                        >
                          <input
                            type="text"
                            value={newSubtaskTitle}
                            onChange={(e) => setNewSubtaskTitle(e.target.value)}
                            placeholder="Add subtask..."
                            className={inputClasses}
                          />
                          <button type="submit" className={secondaryBtnClasses}>
                            Add
                          </button>
                        </form>
                      </div>

                      {/* Scheduled Work Sessions */}
                      <div className="flex flex-col gap-2">
                        <span className={labelClasses}>
                          Scheduled Sessions ({sessions.length})
                        </span>
                        {sessions.map((s) => (
                          <div
                            key={s.id}
                            className="flex items-center justify-between gap-2 rounded-lg border border-[#25344f] bg-[#0a111f] px-3 py-2 text-[11.5px]"
                          >
                            <div className="min-w-0">
                              <div className="truncate font-medium text-text">
                                {new Date(s.start_at).toLocaleString([], {
                                  month: "short",
                                  day: "numeric",
                                  hour: "2-digit",
                                  minute: "2-digit",
                                })}
                              </div>
                              <div className="text-[10.5px] text-text-muted">
                                {s.planned_minutes}m · {s.status}
                              </div>
                            </div>
                            {s.status !== "completed" && (
                              <button
                                type="button"
                                onClick={() =>
                                  void updateTaskSessionStatus(
                                    s.id,
                                    "completed",
                                    s.planned_minutes,
                                  ).then(async () => {
                                    setSessions(await listTaskSessions(task.id));
                                    await loadData();
                                    emitProductivityUpdated(["tasks", "calendar", "insights"]);
                                    emitToast("Session completed.", "success");
                                  })
                                }
                                className={secondaryBtnClasses}
                              >
                                Done
                              </button>
                            )}
                          </div>
                        ))}
                        <form
                          onSubmit={(e) => void handleScheduleSession(e)}
                          className="flex flex-col gap-2"
                        >
                          <div className="grid grid-cols-3 gap-2">
                            <input
                              type="datetime-local"
                              value={sessionStart}
                              onChange={(e) => setSessionStart(e.target.value)}
                              className={`col-span-2 ${inputClasses}`}
                            />
                            <input
                              type="number"
                              min={15}
                              max={240}
                              value={sessionDuration}
                              onChange={(e) => setSessionDuration(Number(e.target.value) || 45)}
                              className={inputClasses}
                              title="Minutes"
                            />
                          </div>
                          <button
                            type="submit"
                            disabled={!sessionStart}
                            className={secondaryBtnClasses}
                          >
                            Schedule Work Session
                          </button>
                        </form>
                      </div>
                    </div>

                    {task.archived && (
                      <div className="flex justify-end border-t border-border/80 pt-3">
                        <button
                          type="button"
                          onClick={() =>
                            void deleteTask(task.id).then(() => {
                              setSelectedTaskId(null);
                              void loadData();
                            })
                          }
                          className={dangerBtnClasses}
                        >
                          Delete Permanently
                        </button>
                      </div>
                    )}
                  </div>
                </SmoothCollapse>
              </article>
            );
          })
        )}
      </div>
      </div>
      )}
    </div>
  );
}
