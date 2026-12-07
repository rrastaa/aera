import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CheckSquare,
  Eye,
  FileText,
  Pencil,
  Pin,
  Plus,
  Save,
  Search,
  Trash2,
  X,
} from "lucide-react";

import MarkdownMessage from "./MarkdownMessage";
import SmoothCollapse from "./SmoothCollapse";
import SolidSelect from "./SolidSelect";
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

const labelClasses = "mb-1.5 block text-[11px] font-semibold text-[#a1aec4]";
const primaryBtnClasses =
  "flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[10px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";
const secondaryBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11.5px] font-semibold text-text hover:bg-[#293b55] disabled:cursor-not-allowed disabled:opacity-50";
const dangerBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-[14px] text-[11.5px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.15)]";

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

interface NotesTabProps {
  projects: Project[];
  onNoteConvertedToTask?: () => void;
}

export default function NotesTab({
  projects,
  onNoteConvertedToTask,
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

  // Inline editor panel state ("closed" | "new" | existing note id)
  const [editorMode, setEditorMode] = useState<"closed" | "new" | string>("closed");
  const [editorView, setEditorView] = useState<"edit" | "preview">("edit");
  const [draftTitle, setDraftTitle] = useState("");
  const [draftContent, setDraftContent] = useState("");
  const [draftProjectId, setDraftProjectId] = useState<string>("");
  const [draftAccent, setDraftAccent] = useState<string | null>(null);
  const [draftPinned, setDraftPinned] = useState(false);
  const [saving, setSaving] = useState(false);
  const [convertingId, setConvertingId] = useState<string | null>(null);

  const titleInputRef = useRef<HTMLInputElement | null>(null);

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

  const projectById = useMemo(() => {
    const map = new Map<string, Project>();
    for (const p of projects) map.set(p.id, p);
    return map;
  }, [projects]);

  const projectOptions = useMemo(
    () => [
      { value: "", label: "No Project" },
      ...projects.map((p) => ({ value: p.id, label: p.name })),
    ],
    [projects],
  );

  const editingNote = useMemo(() => {
    if (editorMode === "closed" || editorMode === "new") return null;
    return notes.find((n) => n.id === editorMode) ?? null;
  }, [editorMode, notes]);

  function openNewNoteEditor() {
    if (editorMode === "new") {
      setEditorMode("closed");
      return;
    }
    setEditorMode("new");
    setEditorView("edit");
    setDraftTitle("");
    setDraftContent("");
    setDraftProjectId(selectedProjectId ?? "");
    setDraftAccent(null);
    setDraftPinned(onlyPinned);
    window.setTimeout(() => titleInputRef.current?.focus(), 60);
  }

  function openExistingNote(note: TaskNote) {
    if (editorMode === note.id) {
      setEditorMode("closed");
      return;
    }
    setEditorMode(note.id);
    setEditorView("edit");
    setDraftTitle(note.title);
    setDraftContent(note.content);
    setDraftProjectId(note.project_id ?? "");
    setDraftAccent(note.accent_color);
    setDraftPinned(note.is_pinned);
  }

  function closeEditor() {
    setEditorMode("closed");
    setEditorView("edit");
  }

  async function handleSaveNote(e?: React.FormEvent) {
    if (e) e.preventDefault();
    if (saving) return;
    if (!draftTitle.trim() && !draftContent.trim()) {
      emitToast("Write a title or some content first.", "info");
      return;
    }

    setSaving(true);
    try {
      if (editorMode === "new") {
        const created = await createNote({
          title: draftTitle.trim(),
          content: draftContent,
          project_id: draftProjectId || null,
          accent_color: draftAccent,
          is_pinned: draftPinned,
        });
        await loadNotes();
        setEditorMode(created.id);
        setDraftTitle(created.title);
        emitProductivityUpdated(["notes"]);
        emitToast("Note saved.", "success");
      } else if (editorMode !== "closed") {
        const updated = await updateNote(editorMode, {
          title: draftTitle.trim(),
          content: draftContent,
          project_id: draftProjectId || null,
          accent_color: draftAccent,
          is_pinned: draftPinned,
        });
        await loadNotes();
        setDraftTitle(updated.title);
        emitProductivityUpdated(["notes"]);
        emitToast("Note updated.", "success");
      }
    } catch (error) {
      emitToast(String(error), "error");
    } finally {
      setSaving(false);
    }
  }

  async function handleTogglePin(note: TaskNote) {
    try {
      const updated = await updateNote(note.id, { is_pinned: !note.is_pinned });
      if (editorMode === note.id) {
        setDraftPinned(updated.is_pinned);
      }
      await loadNotes();
      emitProductivityUpdated(["notes"]);
    } catch (error) {
      emitToast(String(error), "error");
    }
  }

  async function handleDeleteNote(note: TaskNote) {
    try {
      await deleteNote(note.id);
      if (editorMode === note.id) {
        closeEditor();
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
    setConvertingId(note.id);
    try {
      // Save unsaved edits first if converting the currently open note
      if (
        editorMode === note.id &&
        (draftTitle.trim() !== note.title ||
          draftContent !== note.content ||
          (draftProjectId || null) !== note.project_id)
      ) {
        await updateNote(note.id, {
          title: draftTitle.trim() || note.title,
          content: draftContent,
          project_id: draftProjectId || null,
          accent_color: draftAccent,
          is_pinned: draftPinned,
        });
        await loadNotes();
        emitProductivityUpdated(["notes"]);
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

  const editorOpen = editorMode !== "closed";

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
          {editorMode === "new" ? "Close" : "Add note"}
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
          className={`cursor-pointer rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${
            !onlyPinned && !selectedProjectId
              ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
              : "border-border bg-surface text-text-secondary hover:text-text"
          }`}
        >
          All Notes
        </button>

        <button
          type="button"
          onClick={() => setOnlyPinned((prev) => !prev)}
          className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${
            onlyPinned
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
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1.5 text-[11px] font-medium transition-colors ${
                active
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

      {/* Inline Full Editor Panel (opens smoothly on "+ Add note" or clicking any card) */}
      <SmoothCollapse open={editorOpen}>
        <form
          onSubmit={(e) => void handleSaveNote(e)}
          onKeyDown={(e) => {
            if ((e.metaKey || e.ctrlKey) && (e.key === "Enter" || e.key.toLowerCase() === "s")) {
              e.preventDefault();
              void handleSaveNote();
            } else if (e.key === "Escape") {
              closeEditor();
            }
          }}
          style={
            draftAccent
              ? { borderColor: `${draftAccent}66` }
              : undefined
          }
          className="flex flex-col gap-3.5 rounded-[16px] border border-[#2b3c5e] bg-[#0d1628] p-4 shadow-[0_12px_32px_rgba(4,9,20,0.45)]"
        >
          {/* Editor Header Bar */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="text-[11px] font-bold tracking-[0.08em] text-accent uppercase">
                {editorMode === "new" ? "New Note" : "Edit Note"}
              </span>

              {/* Edit / Preview Segmented Toggle */}
              <div className="inline-flex rounded-[8px] border border-white/[0.08] bg-[#0a111f] p-0.5">
                <button
                  type="button"
                  onClick={() => setEditorView("edit")}
                  className={`inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                    editorView === "edit"
                      ? "bg-[rgba(107,156,255,0.2)] text-[#e8edf8]"
                      : "text-text-muted hover:text-text"
                  }`}
                >
                  <Pencil size={11} />
                  Edit
                </button>
                <button
                  type="button"
                  onClick={() => setEditorView("preview")}
                  className={`inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                    editorView === "preview"
                      ? "bg-[rgba(107,156,255,0.2)] text-[#e8edf8]"
                      : "text-text-muted hover:text-text"
                  }`}
                >
                  <Eye size={11} />
                  Preview
                </button>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => setDraftPinned((v) => !v)}
                className={`inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border px-2.5 text-[11px] font-semibold transition-colors ${
                  draftPinned
                    ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                    : "border-border-strong bg-elevated text-text-secondary hover:text-text"
                }`}
                title={draftPinned ? "Unpin note" : "Pin to top"}
              >
                <Pin size={12} />
                {draftPinned ? "Pinned" : "Pin"}
              </button>

              {editingNote && (
                <button
                  type="button"
                  disabled={convertingId === editingNote.id}
                  onClick={() => void handleConvertToTask(editingNote)}
                  className={secondaryBtnClasses}
                  title="Create a Task from this note"
                >
                  <CheckSquare size={13} className="text-accent" />
                  {convertingId === editingNote.id ? "Converting..." : "Convert to Task"}
                </button>
              )}

              {editingNote && (
                <button
                  type="button"
                  onClick={() => void handleDeleteNote(editingNote)}
                  className={dangerBtnClasses}
                  title="Delete note"
                >
                  <Trash2 size={13} />
                </button>
              )}

              <button
                type="button"
                onClick={closeEditor}
                className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-text-secondary hover:bg-white/[0.09] hover:text-text"
                aria-label="Close editor"
              >
                <X size={14} />
              </button>
            </div>
          </div>

          {/* Title Input */}
          <input
            ref={titleInputRef}
            type="text"
            value={draftTitle}
            onChange={(e) => setDraftTitle(e.target.value)}
            placeholder="Note title..."
            className="h-11 w-full rounded-[10px] border border-[#2b3a57] bg-[#0a111f] px-3.5 text-[15px] font-semibold text-[#edf2fa] outline-none focus:border-[#7298ff]"
            autoComplete="off"
          />

          {/* Body Editor or Live Markdown Preview */}
          {editorView === "edit" ? (
            <textarea
              value={draftContent}
              onChange={(e) => setDraftContent(e.target.value)}
              rows={7}
              placeholder="Write your thoughts, meeting notes, checklists, or ideas in Markdown..."
              className="min-h-[160px] w-full resize-y rounded-[10px] border border-[#2b3a57] bg-[#0a111f] p-3.5 font-sans text-[13px] leading-[1.65] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            />
          ) : (
            <div className="min-h-[160px] rounded-[10px] border border-[#25344f] bg-[#0a111f] p-4">
              {draftContent.trim() ? (
                <MarkdownMessage content={draftContent} />
              ) : (
                <p className="m-0 text-[12.5px] text-text-muted italic">
                  Nothing to preview yet. Switch to Edit to write Markdown content.
                </p>
              )}
            </div>
          )}

          {/* Metadata & Save Footer */}
          <div className="flex flex-wrap items-end justify-between gap-3 pt-1">
            <div className="flex flex-wrap items-end gap-4">
              <div className="w-[190px]">
                <label htmlFor="note-project-select" className={labelClasses}>
                  Project
                </label>
                <SolidSelect
                  id="note-project-select"
                  value={draftProjectId}
                  options={projectOptions}
                  onChange={setDraftProjectId}
                />
              </div>

              <div>
                <span className={labelClasses}>Accent tint</span>
                <div className="flex h-10 items-center gap-2 rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-2.5">
                  {NOTE_ACCENTS.map((swatch) => {
                    const selected = draftAccent === swatch.hex;
                    return (
                      <button
                        key={swatch.id}
                        type="button"
                        onClick={() => setDraftAccent(swatch.hex)}
                        title={swatch.label}
                        className={`grid h-5 w-5 cursor-pointer place-items-center rounded-full border transition-transform ${
                          selected
                            ? "scale-110 border-white ring-2 ring-white/25"
                            : "border-white/20 hover:scale-105"
                        }`}
                        style={{
                          backgroundColor: swatch.hex ?? "#25344f",
                        }}
                      />
                    );
                  })}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-2">
              <span className="hidden text-[10.5px] text-text-muted sm:inline">
                ⌘S / ⌘↵ to save
              </span>
              <button
                type="button"
                onClick={closeEditor}
                className={secondaryBtnClasses}
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={saving || (!draftTitle.trim() && !draftContent.trim())}
                className={primaryBtnClasses}
              >
                <Save size={14} />
                {saving
                  ? "Saving..."
                  : editorMode === "new"
                    ? "Create note"
                    : "Save changes"}
              </button>
            </div>
          </div>
        </form>
      </SmoothCollapse>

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
                className={`group relative flex cursor-pointer flex-col justify-between gap-3 overflow-hidden rounded-[14px] border p-4 text-left transition-all duration-150 ${
                  isSelected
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
                        className={`grid h-6 w-6 cursor-pointer place-items-center rounded-md transition-all ${
                          note.is_pinned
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
