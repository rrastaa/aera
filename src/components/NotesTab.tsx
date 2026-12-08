import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  ArrowLeft,
  Check,
  CheckSquare,
  Eye,
  FileText,
  MoreHorizontal,
  Pencil,
  Pin,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";

import MarkdownMessage from "./MarkdownMessage";
import { emitToast } from "./ToastNotice";
import {
  convertNoteToTask,
  createNote,
  deleteNote,
  listNotes,
  updateNote,
  type Project,
  type TaskNote,
} from "../services/productivity";
import {
  emitProductivityUpdated,
  subscribeProductivityUpdated,
} from "../services/productivityEvents";
import { usePersistentState } from "../services/uiPreferences";

const NOTE_ACCENTS: { id: string; label: string; hex: string | null }[] = [
  { id: "none", label: "Default", hex: null },
  { id: "blue", label: "Blue", hex: "#6b9cff" },
  { id: "emerald", label: "Emerald", hex: "#4ad6a1" },
  { id: "violet", label: "Violet", hex: "#9b82ff" },
  { id: "amber", label: "Amber", hex: "#f5a957" },
  { id: "rose", label: "Rose", hex: "#ff7d97" },
];

const primaryBtnClasses =
  "flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[10px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";

function formatRelativeDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const diffMs = Date.now() - date.getTime();
  const diffMins = Math.floor(diffMs / 60_000);
  if (diffMins < 1) return "Just now";
  if (diffMins < 60) return `${diffMins}m ago`;
  const diffHours = Math.floor(diffMins / 60);
  if (diffHours < 24) return `${diffHours}h ago`;
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function formatFullNoteDate(iso?: string): string {
  const date = iso ? new Date(iso) : new Date();
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

interface NoteSnapshot {
  title: string;
  content: string;
  projectId: string;
  accent: string | null;
  pinned: boolean;
}

interface NotesTabProps {
  projects: Project[];
  onNoteConvertedToTask?: () => void;
  onEditorOpenChange?: (open: boolean) => void;
}

export default function NotesTab({
  projects,
  onNoteConvertedToTask,
  onEditorOpenChange,
}: NotesTabProps) {
  const [search, setSearch] = usePersistentState<string>(
    "notes:search",
    "",
    (v): v is string => typeof v === "string",
  );
  const [onlyPinned, setOnlyPinned] = usePersistentState<boolean>(
    "notes:onlyPinned",
    false,
    (v): v is boolean => typeof v === "boolean",
  );
  const [selectedProjectId, setSelectedProjectId] = usePersistentState<string | null>(
    "notes:projectId",
    null,
    (v): v is string | null => v === null || typeof v === "string",
  );

  const [notes, setNotes] = useState<TaskNote[]>([]);
  const [loading, setLoading] = useState(true);

  // Full-page Apple Notes-style editor state ("closed" | "new" | existing note id)
  const [editorMode, setEditorMode] = useState<"closed" | "new" | string>("closed");
  const [editorView, setEditorView] = useState<"edit" | "preview">("edit");
  const [draftTitle, setDraftTitle] = useState("");
  const [draftContent, setDraftContent] = useState("");
  const [draftProjectId, setDraftProjectId] = useState<string>("");
  const [draftAccent, setDraftAccent] = useState<string | null>(null);
  const [draftPinned, setDraftPinned] = useState(false);
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved">("idle");
  const [convertingId, setConvertingId] = useState<string | null>(null);

  // Portal-anchored 3-dot configuration menu
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ top: number; left: number } | null>(null);
  const menuBtnRef = useRef<HTMLButtonElement | null>(null);
  const menuPopoverRef = useRef<HTMLDivElement | null>(null);

  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const bodyTextareaRef = useRef<HTMLTextAreaElement | null>(null);
  const savingInFlightRef = useRef(false);
  const lastSavedRef = useRef<NoteSnapshot>({
    title: "",
    content: "",
    projectId: "",
    accent: null,
    pinned: false,
  });

  const loadNotes = useCallback(async () => {
    try {
      const items = await listNotes({
        search: search.trim() || undefined,
        project_id: selectedProjectId,
        only_pinned: onlyPinned,
        include_archived: false,
      });
      setNotes(items);
    } catch (error) {
      emitToast(`Failed to load notes: ${String(error)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [search, selectedProjectId, onlyPinned]);

  useEffect(() => {
    void loadNotes();
  }, [loadNotes]);

  useEffect(() => {
    return subscribeProductivityUpdated(["notes", "all"], () => {
      void loadNotes();
    });
  }, [loadNotes]);

  const editorOpen = editorMode !== "closed";

  useEffect(() => {
    onEditorOpenChange?.(editorOpen);
    return () => {
      onEditorOpenChange?.(false);
    };
  }, [editorOpen, onEditorOpenChange]);

  const projectById = useMemo(() => {
    const map = new Map<string, Project>();
    for (const p of projects) map.set(p.id, p);
    return map;
  }, [projects]);

  const editingNote = useMemo(() => {
    if (editorMode === "closed" || editorMode === "new") return null;
    return notes.find((n) => n.id === editorMode) ?? null;
  }, [editorMode, notes]);

  // Auto-resize full-page textarea to fit note content smoothly
  useEffect(() => {
    const el = bodyTextareaRef.current;
    if (!el || !editorOpen || editorView !== "edit") return;
    el.style.height = "auto";
    el.style.height = `${Math.max(el.scrollHeight, 360)}px`;
  }, [draftContent, editorOpen, editorView]);

  // Position & dismiss the portal-anchored 3-dot configuration menu
  useEffect(() => {
    if (!menuOpen) return;
    const updatePosition = () => {
      const btn = menuBtnRef.current;
      if (!btn) return;
      const rect = btn.getBoundingClientRect();
      const width = 248;
      const left = Math.max(12, Math.min(rect.right - width, window.innerWidth - width - 12));
      setMenuPos({ top: rect.bottom + 8, left });
    };
    updatePosition();

    const handlePointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        menuPopoverRef.current?.contains(target) ||
        menuBtnRef.current?.contains(target)
      ) {
        return;
      }
      setMenuOpen(false);
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("resize", updatePosition);
    window.addEventListener("scroll", updatePosition, true);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("resize", updatePosition);
      window.removeEventListener("scroll", updatePosition, true);
    };
  }, [menuOpen]);

  const hasUnsavedChanges = useCallback(() => {
    const last = lastSavedRef.current;
    return (
      draftTitle !== last.title ||
      draftContent !== last.content ||
      draftProjectId !== last.projectId ||
      draftAccent !== last.accent ||
      draftPinned !== last.pinned
    );
  }, [draftTitle, draftContent, draftProjectId, draftAccent, draftPinned]);

  const persistCurrentDraft = useCallback(async () => {
    if (editorMode === "closed" || savingInFlightRef.current) return;
    if (!hasUnsavedChanges()) return;
    if (!draftTitle.trim() && !draftContent.trim()) return;

    savingInFlightRef.current = true;
    setSaveState("saving");
    try {
      const snapshot: NoteSnapshot = {
        title: draftTitle,
        content: draftContent,
        projectId: draftProjectId,
        accent: draftAccent,
        pinned: draftPinned,
      };
      if (editorMode === "new") {
        const created = await createNote({
          title: draftTitle.trim(),
          content: draftContent,
          project_id: draftProjectId || null,
          accent_color: draftAccent,
          is_pinned: draftPinned,
        });
        lastSavedRef.current = { ...snapshot, title: draftTitle || created.title };
        setEditorMode(created.id);
        await loadNotes();
        emitProductivityUpdated(["notes"]);
      } else {
        await updateNote(editorMode, {
          title: draftTitle.trim(),
          content: draftContent,
          project_id: draftProjectId || null,
          accent_color: draftAccent,
          is_pinned: draftPinned,
        });
        lastSavedRef.current = snapshot;
        await loadNotes();
        emitProductivityUpdated(["notes"]);
      }
      setSaveState("saved");
    } catch (error) {
      setSaveState("idle");
      emitToast(String(error), "error");
    } finally {
      savingInFlightRef.current = false;
    }
  }, [
    editorMode,
    hasUnsavedChanges,
    draftTitle,
    draftContent,
    draftProjectId,
    draftAccent,
    draftPinned,
    loadNotes,
  ]);

  // Debounced auto-save (600ms) while editing
  useEffect(() => {
    if (!editorOpen) return;
    if (!hasUnsavedChanges()) return;
    if (!draftTitle.trim() && !draftContent.trim()) return;

    const timer = window.setTimeout(() => {
      void persistCurrentDraft();
    }, 600);
    return () => window.clearTimeout(timer);
  }, [
    editorOpen,
    draftTitle,
    draftContent,
    draftProjectId,
    draftAccent,
    draftPinned,
    hasUnsavedChanges,
    persistCurrentDraft,
  ]);

  function openNewNoteEditor() {
    const initial: NoteSnapshot = {
      title: "",
      content: "",
      projectId: selectedProjectId ?? "",
      accent: null,
      pinned: onlyPinned,
    };
    lastSavedRef.current = initial;
    setEditorMode("new");
    setEditorView("edit");
    setMenuOpen(false);
    setSaveState("idle");
    setDraftTitle(initial.title);
    setDraftContent(initial.content);
    setDraftProjectId(initial.projectId);
    setDraftAccent(initial.accent);
    setDraftPinned(initial.pinned);
    window.setTimeout(() => titleInputRef.current?.focus(), 40);
  }

  function openExistingNote(note: TaskNote) {
    const initial: NoteSnapshot = {
      title: note.title,
      content: note.content,
      projectId: note.project_id ?? "",
      accent: note.accent_color,
      pinned: note.is_pinned,
    };
    lastSavedRef.current = initial;
    setEditorMode(note.id);
    setEditorView("edit");
    setMenuOpen(false);
    setSaveState("saved");
    setDraftTitle(initial.title);
    setDraftContent(initial.content);
    setDraftProjectId(initial.projectId);
    setDraftAccent(initial.accent);
    setDraftPinned(initial.pinned);
  }

  async function closeEditor() {
    setMenuOpen(false);
    await persistCurrentDraft();
    setEditorMode("closed");
    setEditorView("edit");
    setSaveState("idle");
  }

  async function handleTogglePin(note: TaskNote) {
    try {
      const updated = await updateNote(note.id, { is_pinned: !note.is_pinned });
      if (editorMode === note.id) {
        setDraftPinned(updated.is_pinned);
        lastSavedRef.current = { ...lastSavedRef.current, pinned: updated.is_pinned };
      }
      await loadNotes();
      emitProductivityUpdated(["notes"]);
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  async function handleDeleteNote(note: TaskNote) {
    try {
      setMenuOpen(false);
      await deleteNote(note.id);
      if (editorMode === note.id) {
        setEditorMode("closed");
        setEditorView("edit");
        setSaveState("idle");
      }
      await loadNotes();
      emitProductivityUpdated(["notes"]);
      emitToast(`Deleted "${note.title}".`, "info");
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  async function handleConvertToTask(note: TaskNote) {
    if (convertingId) return;
    setMenuOpen(false);
    setConvertingId(note.id);
    try {
      if (editorMode === note.id) {
        await persistCurrentDraft();
      }
      const created = await convertNoteToTask(note.id, "medium");
      emitProductivityUpdated(["tasks", "insights"]);
      emitToast(`Converted "${created.title}" into a task!`, "success");
      onNoteConvertedToTask?.();
    } catch (error) {
      emitToast(`Failed to convert note: ${String(error)}`, "error");
    } finally {
      setConvertingId(null);
    }
  }

  // Full-Page Apple Notes-style View when a note is opened or being created
  if (editorOpen) {
    const activeProject = draftProjectId ? projectById.get(draftProjectId) : null;

    return (
      <div
        className="animate-page-enter flex min-h-[calc(100vh-110px)] flex-col"
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
            e.preventDefault();
            void persistCurrentDraft();
          } else if (e.key === "Escape" && !menuOpen) {
            void closeEditor();
          }
        }}
      >
        {/* Minimal Apple Notes-style Top Bar */}
        <div className="flex items-center justify-between gap-3 border-b border-white/[0.07] pb-3">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => void closeEditor()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2 py-1.5 text-[12.5px] font-semibold text-accent transition-colors hover:bg-white/[0.06]"
            >
              <ArrowLeft size={15} />
              <span>Notes</span>
            </button>

            <span className="text-[11px] text-text-muted">
              {saveState === "saving"
                ? "Saving..."
                : saveState === "saved"
                  ? "Saved"
                  : editorMode === "new"
                    ? "Draft"
                    : ""}
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            {/* Compact Edit / Preview Segmented Toggle */}
            <div className="inline-flex rounded-[8px] border border-white/[0.08] bg-[#0b1322] p-0.5">
              <button
                type="button"
                onClick={() => setEditorView("edit")}
                className={`inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${editorView === "edit"
                  ? "bg-[rgba(107,156,255,0.2)] text-[#edf2fa]"
                  : "text-text-muted hover:text-text"
                  }`}
              >
                <Pencil size={11} />
                Edit
              </button>
              <button
                type="button"
                onClick={() => setEditorView("preview")}
                className={`inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${editorView === "preview"
                  ? "bg-[rgba(107,156,255,0.2)] text-[#edf2fa]"
                  : "text-text-muted hover:text-text"
                  }`}
              >
                <Eye size={11} />
                Preview
              </button>
            </div>

            {/* Quick Pin Button */}
            <button
              type="button"
              onClick={() => setDraftPinned((v) => !v)}
              title={draftPinned ? "Unpin note" : "Pin to top"}
              aria-label={draftPinned ? "Unpin note" : "Pin to top"}
              className={`grid h-8 w-8 cursor-pointer place-items-center rounded-lg border transition-colors ${draftPinned
                ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-accent"
                : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:bg-white/[0.08] hover:text-text"
                }`}
            >
              <Pin size={14} />
            </button>

            {/* 3-Dot Configuration Menu Trigger */}
            <button
              ref={menuBtnRef}
              type="button"
              onClick={() => setMenuOpen((prev) => !prev)}
              aria-label="Note options"
              title="Note options"
              aria-expanded={menuOpen}
              className={`grid h-8 w-8 cursor-pointer place-items-center rounded-lg border transition-colors ${menuOpen
                ? "border-[rgba(107,156,255,0.5)] bg-[rgba(107,156,255,0.18)] text-[#edf2fa]"
                : "border-white/[0.08] bg-white/[0.03] text-text-secondary hover:bg-white/[0.08] hover:text-text"
                }`}
            >
              <MoreHorizontal size={16} />
            </button>
          </div>
        </div>

        {/* Distraction-Free Full-Page Note Canvas */}
        <div className="
  mx-auto flex w-full flex-1 flex-col
  pt-6 pb-16 px-6 mt-6
  rounded-2xl
  bg-gradient-to-br from-[#1B2638] via-[#151E2D] to-[#101827]
  border border-white/[0.10]
  shadow-[0_8px_32px_rgba(0,0,0,0.22)]
">
          {draftAccent && (
            <div
              aria-hidden="true"
              className="mb-4 h-[3px] w-14 rounded-full"
              style={{ backgroundColor: draftAccent }}
            />
          )}

          {/* Borderless Apple Notes-style Title */}
          <input
            ref={titleInputRef}
            type="text"
            value={draftTitle}
            onChange={(e) => setDraftTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                bodyTextareaRef.current?.focus();
              }
            }}
            placeholder="Title"
            className="w-full border-none bg-transparent p-0 text-[26px] font-bold tracking-[-0.02em] text-[#f1f5fd] outline-none placeholder:text-white/22"
            autoComplete="off"
          />

          {/* Subtle Timestamp & Project Metadata Line */}
          <div className="mt-2 mb-6 flex flex-wrap items-center gap-2 text-[11.5px] text-text-muted">
            <span>{formatFullNoteDate(editingNote?.updated_at)}</span>
            {activeProject && (
              <>
                <span>·</span>
                <span className="inline-flex items-center gap-1.5 text-[#b9ceff]">
                  <span
                    className="h-1.5 w-1.5 rounded-full"
                    style={{ backgroundColor: activeProject.color }}
                  />
                  {activeProject.name}
                </span>
              </>
            )}
          </div>

          {/* Direct Full-Height Body Editor or Clean Markdown Preview */}
          {editorView === "edit" ? (
            <textarea
              ref={bodyTextareaRef}
              value={draftContent}
              onChange={(e) => setDraftContent(e.target.value)}
              placeholder="Start writing..."
              className="min-h-[360px] w-full flex-1 resize-none border-none bg-transparent p-0 font-sans text-[14.5px] leading-[1.78] text-[#e6ecf8] outline-none placeholder:text-white/22"
            />
          ) : (
            <div className="min-h-[360px] flex-1 text-[14.5px] leading-[1.78]">
              {draftContent.trim() ? (
                <MarkdownMessage content={draftContent} />
              ) : (
                <p className="m-0 text-[13.5px] text-text-muted italic">
                  Nothing to preview yet. Switch to Edit to start writing.
                </p>
              )}
            </div>
          )}
        </div>

        {/* Portal-Anchored 3-Dot Configuration Popover */}
        {menuOpen &&
          menuPos &&
          createPortal(
            <div
              ref={menuPopoverRef}
              style={{
                position: "fixed",
                top: menuPos.top,
                left: menuPos.left,
                width: 248,
                zIndex: 9999,
              }}
              className="flex flex-col gap-3 rounded-[14px] border border-[#2b3c5e] bg-[#0f182c] p-3.5 shadow-[0_18px_48px_rgba(2,6,18,0.65)]"
            >
              {/* Accent Tint Swatches */}
              <div>
                <div className="mb-2 text-[10.5px] font-semibold tracking-[0.06em] text-text-muted uppercase">
                  Accent Color
                </div>
                <div className="flex items-center justify-between gap-1.5">
                  {NOTE_ACCENTS.map((swatch) => {
                    const selected = draftAccent === swatch.hex;
                    return (
                      <button
                        key={swatch.id}
                        type="button"
                        onClick={() => setDraftAccent(swatch.hex)}
                        title={swatch.label}
                        className={`grid h-6 w-6 cursor-pointer place-items-center rounded-full border transition-transform ${selected
                          ? "scale-110 border-white ring-2 ring-white/25"
                          : "border-white/20 hover:scale-105"
                          }`}
                        style={{ backgroundColor: swatch.hex ?? "#25344f" }}
                      >
                        {selected && <Check size={11} className="text-white" />}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Project Picker */}
              <div className="border-t border-white/[0.08] pt-2.5">
                <div className="mb-1.5 text-[10.5px] font-semibold tracking-[0.06em] text-text-muted uppercase">
                  Project
                </div>
                <div className="flex max-h-[140px] flex-col gap-0.5 overflow-y-auto">
                  <button
                    type="button"
                    onClick={() => setDraftProjectId("")}
                    className={`flex cursor-pointer items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors ${draftProjectId === ""
                      ? "bg-[rgba(107,156,255,0.18)] font-medium text-[#edf2fa]"
                      : "text-text-secondary hover:bg-white/[0.06] hover:text-text"
                      }`}
                  >
                    <span>No Project</span>
                    {draftProjectId === "" && <Check size={12} className="text-accent" />}
                  </button>
                  {projects.map((proj) => {
                    const active = draftProjectId === proj.id;
                    return (
                      <button
                        key={proj.id}
                        type="button"
                        onClick={() => setDraftProjectId(proj.id)}
                        className={`flex cursor-pointer items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors ${active
                          ? "bg-[rgba(107,156,255,0.18)] font-medium text-[#edf2fa]"
                          : "text-text-secondary hover:bg-white/[0.06] hover:text-text"
                          }`}
                      >
                        <span className="flex items-center gap-2 truncate">
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{ backgroundColor: proj.color }}
                          />
                          <span className="truncate">{proj.name}</span>
                        </span>
                        {active && <Check size={12} className="shrink-0 text-accent" />}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Note Actions */}
              {editingNote && (
                <div className="flex flex-col gap-1 border-t border-white/[0.08] pt-2.5">
                  <button
                    type="button"
                    disabled={convertingId === editingNote.id}
                    onClick={() => void handleConvertToTask(editingNote)}
                    className="flex cursor-pointer items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] font-medium text-[#dce7fa] transition-colors hover:bg-white/[0.07] disabled:opacity-50"
                  >
                    <CheckSquare size={13} className="text-accent" />
                    <span>
                      {convertingId === editingNote.id
                        ? "Converting..."
                        : "Convert to Task"}
                    </span>
                  </button>

                  <button
                    type="button"
                    onClick={() => void handleDeleteNote(editingNote)}
                    className="flex cursor-pointer items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] font-medium text-danger transition-colors hover:bg-[rgba(255,125,141,0.12)]"
                  >
                    <Trash2 size={13} />
                    <span>Delete Note</span>
                  </button>
                </div>
              )}
            </div>,
            document.body,
          )}
      </div>
    );
  }

  return (
    <div className="animate-page-enter flex flex-col gap-4">
      {/* Top Toolbar (matching TasksPage layout) */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="relative flex min-w-[220px] flex-1 items-center">
          <Search
            size={15}
            className="pointer-events-none absolute left-3 text-text-muted"
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search notes..."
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

        <button
          type="button"
          onClick={openNewNoteEditor}
          className={primaryBtnClasses}
        >
          <Plus size={15} />
          Add note
        </button>
      </div>

      {/* Filter Pills (All Notes | Pinned | Projects) */}
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          onClick={() => {
            setOnlyPinned(false);
            setSelectedProjectId(null);
          }}
          className={`cursor-pointer rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${!onlyPinned && !selectedProjectId
            ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
            : "border-border bg-surface text-text-secondary hover:text-text"
            }`}
        >
          All Notes
        </button>

        <button
          type="button"
          onClick={() => setOnlyPinned((prev) => !prev)}
          className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${onlyPinned
            ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
            : "border-border bg-surface text-text-secondary hover:text-text"
            }`}
        >
          <Pin size={11} />
          Pinned
        </button>

        {projects.map((proj) => {
          const active = selectedProjectId === proj.id;
          return (
            <button
              key={proj.id}
              type="button"
              onClick={() => setSelectedProjectId(active ? null : proj.id)}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${active
                ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                : "border-border bg-surface text-text-secondary hover:text-text"
                }`}
            >
              <span
                className="h-2 w-2 rounded-full"
                style={{ backgroundColor: proj.color }}
              />
              <span>{proj.name}</span>
            </button>
          );
        })}
      </div>

      {/* 2-Column Note Cards Grid */}
      {loading ? (
        <div className="py-10 text-center text-[13px] text-text-muted">
          Loading notes...
        </div>
      ) : notes.length === 0 ? (
        <div className="flex flex-col items-center justify-center rounded-[16px] border border-border bg-surface px-6 py-14 text-center">
          <div className="mb-3 grid h-11 w-11 place-items-center rounded-[13px] bg-accent-soft text-accent">
            <FileText size={20} />
          </div>
          <h3 className="m-0 text-[15px] text-text">
            {search.trim() || onlyPinned || selectedProjectId
              ? "No matching notes"
              : "No notes yet"}
          </h3>
          <p className="mt-1.5 mb-4 max-w-[340px] text-[12px] text-text-muted">
            {search.trim() || onlyPinned || selectedProjectId
              ? "Try clearing your search or filter to see all notes."
              : "Capture ideas, meeting notes, or Markdown checklists — and convert any note into a task in one click."}
          </p>
          {!search.trim() && !onlyPinned && !selectedProjectId && (
            <button
              type="button"
              onClick={openNewNoteEditor}
              className={primaryBtnClasses}
            >
              <Plus size={14} />
              Create your first note
            </button>
          )}
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3 max-[760px]:grid-cols-1">
          {notes.map((note) => {
            const isSelected = editorMode === note.id;
            const proj = note.project_id ? projectById.get(note.project_id) : null;
            const previewText = note.content.trim();

            return (
              <article
                key={note.id}
                onClick={() => openExistingNote(note)}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    openExistingNote(note);
                  }
                }}
                style={
                  note.accent_color
                    ? {
                      borderColor: isSelected
                        ? note.accent_color
                        : `${note.accent_color}45`,
                      backgroundImage: `linear-gradient(180deg, ${note.accent_color}12 0%, transparent 48%)`,
                    }
                    : undefined
                }
                className={`group relative flex cursor-pointer flex-col justify-between gap-3 overflow-hidden rounded-[14px] border p-4 text-left transition-all duration-150 ${isSelected
                  ? "border-[rgba(107,156,255,0.65)] bg-[#14223d] shadow-[0_6px_22px_rgba(12,24,48,0.4)]"
                  : "border-[#25344f] bg-[#0e172a] hover:-translate-y-[1px] hover:border-[rgba(120,157,255,0.4)] hover:bg-[#132038]"
                  }`}
              >
                {/* Top Accent Bar (if accent color chosen) */}
                {note.accent_color && (
                  <span
                    aria-hidden="true"
                    className="pointer-events-none absolute inset-x-0 top-0 h-[3px]"
                    style={{ backgroundColor: note.accent_color }}
                  />
                )}

                <div className="flex flex-col gap-2">
                  {/* Card Title & Quick Hover Actions */}
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="m-0 line-clamp-1 text-[14px] font-semibold text-[#edf2fa]">
                      {note.title}
                    </h3>

                    <div className="flex shrink-0 items-center gap-1">
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleTogglePin(note);
                        }}
                        title={note.is_pinned ? "Unpin note" : "Pin to top"}
                        className={`grid h-6 w-6 cursor-pointer place-items-center rounded-md transition-all ${note.is_pinned
                          ? "bg-[rgba(107,156,255,0.18)] text-accent"
                          : "text-text-muted opacity-0 group-hover:opacity-100 hover:bg-white/[0.08] hover:text-text"
                          }`}
                      >
                        <Pin size={12} />
                      </button>

                      <button
                        type="button"
                        disabled={convertingId === note.id}
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleConvertToTask(note);
                        }}
                        title="Convert to Task"
                        className="grid h-6 w-6 cursor-pointer place-items-center rounded-md text-text-muted opacity-0 transition-all group-hover:opacity-100 hover:bg-white/[0.08] hover:text-accent"
                      >
                        <CheckSquare size={12} />
                      </button>

                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void handleDeleteNote(note);
                        }}
                        title="Delete note"
                        className="grid h-6 w-6 cursor-pointer place-items-center rounded-md text-text-muted opacity-0 transition-all group-hover:opacity-100 hover:bg-[rgba(255,125,141,0.15)] hover:text-danger"
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  </div>

                  {/* Body Preview Excerpt */}
                  {previewText ? (
                    <p className="m-0 line-clamp-4 whitespace-pre-line text-[12px] leading-[1.6] text-text-secondary">
                      {previewText}
                    </p>
                  ) : (
                    <p className="m-0 text-[12px] text-text-muted italic">
                      Empty note — click to start writing...
                    </p>
                  )}
                </div>

                {/* Card Footer: Project Tag + Updated Timestamp */}
                <div className="flex items-center justify-between gap-2 pt-1 text-[10.5px] text-text-muted">
                  <div className="flex items-center gap-1.5">
                    {proj && (
                      <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.09] bg-white/[0.04] px-2 py-0.5 text-[10px] font-medium text-[#c5d4ef]">
                        <span
                          className="h-1.5 w-1.5 rounded-full"
                          style={{ backgroundColor: proj.color }}
                        />
                        {proj.name}
                      </span>
                    )}
                  </div>
                  <span>{formatRelativeDate(note.updated_at)}</span>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
