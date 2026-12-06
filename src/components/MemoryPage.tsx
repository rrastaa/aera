import { useEffect, useState } from "react";
import {
  Brain,
  Check,
  Clock,
  Pencil,
  Plus,
  Search,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";

import ConfirmDialog from "./ConfirmDialog";
import SolidSelect from "./SolidSelect";
import {
  createMemory,
  deleteMemory,
  listMemories,
  updateMemory,
  type MemoryCategory,
  type PersonalMemory,
} from "../services/memory";
import { usePersistentState } from "../services/uiPreferences";

const CATEGORY_OPTIONS: { id: MemoryCategory; label: string }[] = [
  { id: "personal", label: "Personal" },
  { id: "preferences", label: "Preferences" },
  { id: "projects", label: "Projects" },
  { id: "learning", label: "Learning" },
  { id: "goals", label: "Goals" },
  { id: "general", label: "General" },
];

function formatDate(rawTimestamp: string): string {
  if (!rawTimestamp) return "Unknown";
  const normalized = rawTimestamp.includes("T")
    ? rawTimestamp
    : `${rawTimestamp.replace(" ", "T")}Z`;
  const parsed = new Date(normalized);
  if (Number.isNaN(parsed.getTime())) return rawTimestamp;

  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(parsed);
}

function formatConfidence(confidence: number): string {
  const pct = Math.round(confidence * 100);
  if (confidence >= 0.85) return `High (${pct}%)`;
  if (confidence >= 0.65) return `Medium (${pct}%)`;
  return `Low (${pct}%)`;
}

export default function MemoryPage() {
  const [memories, setMemories] = useState<PersonalMemory[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  // Filter & search (persisted across tabs & restarts)
  const [selectedCategory, setSelectedCategory] = usePersistentState<MemoryCategory | "all">(
    "memory:category",
    "all",
    (v): v is MemoryCategory | "all" =>
      v === "all" ||
      v === "personal" ||
      v === "preferences" ||
      v === "projects" ||
      v === "learning" ||
      v === "goals" ||
      v === "general",
  );
  const [searchQuery, setSearchQuery] = usePersistentState<string>(
    "memory:search",
    "",
    (v): v is string => typeof v === "string",
  );

  // Add new memory form
  const [showAddForm, setShowAddForm] = useState(false);
  const [newContent, setNewContent] = useState("");
  const [newCategory, setNewCategory] = useState<MemoryCategory>("personal");
  const [newImportance, setNewImportance] = useState(3);
  const [creating, setCreating] = useState(false);

  // Selected memory detail / edit state
  const [selectedMemory, setSelectedMemory] = useState<PersonalMemory | null>(null);
  const [isEditing, setIsEditing] = useState(false);
  const [editContent, setEditContent] = useState("");
  const [editCategory, setEditCategory] = useState<MemoryCategory>("general");
  const [editImportance, setEditImportance] = useState(3);
  const [savingEdit, setSavingEdit] = useState(false);

  // Delete confirmation dialog state
  const [deleteTarget, setDeleteTarget] = useState<PersonalMemory | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");

  async function refreshMemories(
    cat: MemoryCategory | "all" = selectedCategory,
    query: string = searchQuery,
  ) {
    setError("");
    try {
      const result = await listMemories(cat, query);
      setMemories(result);

      setSelectedMemory((current) => {
        if (!current) return null;
        return result.find((m) => m.id === current.id) ?? null;
      });
    } catch (err) {
      setError(`Failed to load memories: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void refreshMemories(selectedCategory, searchQuery);
    }, 150);

    return () => window.clearTimeout(timer);
  }, [selectedCategory, searchQuery]);

  async function handleCreateMemory(event: React.FormEvent) {
    event.preventDefault();
    const trimmed = newContent.trim();
    if (!trimmed || creating) return;

    setCreating(true);
    setError("");
    try {
      const created = await createMemory(trimmed, newCategory, newImportance, 0.9);
      setNewContent("");
      setNewImportance(3);
      setShowAddForm(false);
      await refreshMemories();
      setSelectedMemory(created);
    } catch (err) {
      setError(`Failed to save memory: ${String(err)}`);
    } finally {
      setCreating(false);
    }
  }

  function startEdit(memory: PersonalMemory) {
    setSelectedMemory(memory);
    setEditContent(memory.content);
    setEditCategory(memory.category);
    setEditImportance(memory.importance);
    setIsEditing(true);
    setError("");
  }

  async function handleSaveEdit() {
    if (!selectedMemory || savingEdit) return;
    const trimmed = editContent.trim();
    if (!trimmed) {
      setError("Memory content cannot be empty.");
      return;
    }

    setSavingEdit(true);
    setError("");
    try {
      const updated = await updateMemory(
        selectedMemory.id,
        trimmed,
        editCategory,
        editImportance,
        selectedMemory.confidence,
      );
      setIsEditing(false);
      setSelectedMemory(updated);
      await refreshMemories();
    } catch (err) {
      setError(`Failed to update memory: ${String(err)}`);
    } finally {
      setSavingEdit(false);
    }
  }

  async function handleConfirmDelete() {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setDeleteError("");
    try {
      await deleteMemory(deleteTarget.id);
      if (selectedMemory?.id === deleteTarget.id) {
        setSelectedMemory(null);
        setIsEditing(false);
      }
      setDeleteTarget(null);
      await refreshMemories();
    } catch (err) {
      setDeleteError(`Failed to delete memory: ${String(err)}`);
    } finally {
      setDeleting(false);
    }
  }

  const categorySelectOptions = CATEGORY_OPTIONS.map((cat) => ({
    value: cat.id,
    label: cat.label,
  }));
  const importanceSelectOptions = [1, 2, 3, 4, 5].map((lvl) => ({
    value: String(lvl),
    label: `Level ${lvl} ${lvl >= 4 ? "(High)" : lvl === 3 ? "(Medium)" : "(Low)"}`,
  }));

  // Tutup bottom pop-up saat menekan Escape (jika dialog hapus tidak sedang terbuka)
  useEffect(() => {
    if (!selectedMemory || deleteTarget !== null) return;

    function handleEscape(event: KeyboardEvent) {
      if (event.key === "Escape" && !savingEdit) {
        setSelectedMemory(null);
        setIsEditing(false);
      }
    }

    window.addEventListener("keydown", handleEscape);
    return () => window.removeEventListener("keydown", handleEscape);
  }, [selectedMemory, deleteTarget, savingEdit]);

  const primaryBtnClasses =
    "flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[11px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";
  const secondaryBtnClasses =
    "inline-flex min-h-9 items-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11px] font-semibold text-text hover:bg-[#293b55]";
  const dangerBtnClasses =
    "inline-flex min-h-9 items-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-[14px] text-[11px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.15)]";

  return (
    <div className="flex max-w-[1020px] flex-col gap-4 [[data-fullscreen=true]_&]:max-w-none">
      {/* Toolbar: search + add button */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="relative flex min-w-[220px] flex-1 items-center">
          <Search
            size={15}
            className="pointer-events-none absolute left-3 text-text-muted"
            aria-hidden="true"
          />
          <input
            type="text"
            className="h-10 w-full rounded-[10px] border border-[rgba(155,190,255,0.14)] bg-[rgba(16,25,45,0.65)] pr-[34px] pl-9 text-[13px] text-text outline-none focus:border-accent"
            value={searchQuery}
            onChange={(event) => setSearchQuery(event.target.value)}
            placeholder="Search saved memories..."
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-label="Search saved memories"
          />
          {searchQuery && (
            <button
              type="button"
              className="absolute right-2 grid h-[22px] w-[22px] place-items-center rounded-[6px] border-none bg-white/[0.08] text-text-secondary"
              onClick={() => setSearchQuery("")}
              aria-label="Clear search"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <button
          type="button"
          className={primaryBtnClasses}
          onClick={() => {
            setShowAddForm((prev) => !prev);
            setError("");
          }}
        >
          <Plus size={15} />
          {showAddForm ? "Close" : "Add memory"}
        </button>
      </div>

      {/* Category filter pills */}
      <div className="flex flex-wrap gap-1.5" role="tablist" aria-label="Memory categories">
        <button
          type="button"
          role="tab"
          aria-selected={selectedCategory === "all"}
          className={`rounded-full border px-3 py-1.5 text-[11px] font-medium ${
            selectedCategory === "all"
              ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
              : "border-[rgba(155,190,255,0.12)] bg-white/[0.03] text-text-secondary"
          }`}
          onClick={() => setSelectedCategory("all")}
        >
          All
        </button>
        {CATEGORY_OPTIONS.map((cat) => (
          <button
            key={cat.id}
            type="button"
            role="tab"
            aria-selected={selectedCategory === cat.id}
            className={`rounded-full border px-3 py-1.5 text-[11px] font-medium ${
              selectedCategory === cat.id
                ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                : "border-[rgba(155,190,255,0.12)] bg-white/[0.03] text-text-secondary"
            }`}
            onClick={() => setSelectedCategory(cat.id)}
          >
            {cat.label}
          </button>
        ))}
      </div>

      {error && (
        <div
          className="flex items-start gap-[9px] rounded-[10px] border border-[rgba(255,100,120,0.2)] bg-[rgba(255,100,120,0.07)] px-[14px] py-3 text-[11px] leading-[1.5] text-[#ff9ba8] [overflow-wrap:anywhere]"
          role="alert"
        >
          <span>{error}</span>
        </div>
      )}

      {/* Optional Add Memory Form */}
      {showAddForm && (
        <form
          className="relative flex flex-col gap-[14px] rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
          onSubmit={(e) => void handleCreateMemory(e)}
        >
          <div className="flex flex-col gap-1.5">
            <label
              htmlFor="new-memory-content"
              className="text-[11px] font-semibold text-[#a1aec4]"
            >
              Memory fact or context
            </label>
            <textarea
              id="new-memory-content"
              className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2.5 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff] focus:shadow-[0_0_0_3px_rgba(114,152,255,0.14)]"
              value={newContent}
              onChange={(event) => setNewContent(event.target.value)}
              placeholder="e.g., User is building a macOS AI assistant in Rust and React"
              rows={2}
              maxLength={500}
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              required
            />
          </div>

          <div className="grid grid-cols-2 gap-[14px] max-[860px]:grid-cols-1">
            <div className="min-w-0">
              <label
                htmlFor="new-memory-category"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Category
              </label>
              <SolidSelect
                id="new-memory-category"
                value={newCategory}
                options={categorySelectOptions}
                onChange={(val) => setNewCategory(val as MemoryCategory)}
              />
            </div>

            <div className="min-w-0">
              <label
                htmlFor="new-memory-importance"
                className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
              >
                Importance (1–5)
              </label>
              <SolidSelect
                id="new-memory-importance"
                value={String(newImportance)}
                options={importanceSelectOptions}
                onChange={(val) => setNewImportance(Number(val))}
              />
            </div>
          </div>

          <div className="flex justify-end gap-2.5">
            <button
              type="button"
              className={secondaryBtnClasses}
              onClick={() => setShowAddForm(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              className={primaryBtnClasses}
              disabled={creating || !newContent.trim()}
            >
              <Check size={15} />
              {creating ? "Saving..." : "Save memory"}
            </button>
          </div>
        </form>
      )}

      {/* Full-width Memory List (tidak terpotong saat pop-up edit/detail dibuka) */}
      <div className="flex min-w-0 flex-col gap-2.5">
        {loading ? (
          <div className="py-5 text-[13px] text-text-secondary">
            Loading saved memories...
          </div>
        ) : memories.length === 0 ? (
          <div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-[rgba(155,190,255,0.18)] px-6 py-12 text-center text-text-secondary">
            <Brain size={28} />
            <h3 className="mt-1 mb-0 text-[15px] text-text">No memories found</h3>
            <p className="m-0 max-w-[380px] text-[12px]">
              {searchQuery || selectedCategory !== "all"
                ? "Try clearing your search or switching category filters."
                : "Aera will remember helpful, stable context from your conversations—or you can add one manually."}
            </p>
          </div>
        ) : (
          memories.map((memory) => {
            const isSelected = selectedMemory?.id === memory.id;
            return (
              <article
                key={memory.id}
                className={`flex items-start gap-2.5 rounded-[14px] border px-4 py-[14px] transition-[border-color,background-color] duration-150 ${
                  isSelected
                    ? "border-[rgba(107,156,255,0.55)] bg-[#16233d]"
                    : "border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] hover:border-[rgba(120,157,255,0.32)]"
                }`}
              >
                <button
                  type="button"
                  className="min-w-0 flex-1 border-none bg-transparent p-0 text-left"
                  onClick={() => {
                    setSelectedMemory(memory);
                    setIsEditing(false);
                  }}
                >
                  <div className="mb-2 flex items-center gap-2">
                    <span className="rounded-full bg-[rgba(107,156,255,0.16)] px-2 py-0.5 text-[10px] font-semibold capitalize text-[#a9c4ff]">
                      {memory.category}
                    </span>
                    <span className="text-[10px] text-text-muted">
                      Importance {memory.importance}/5
                    </span>
                  </div>
                  <p className="mt-0 mb-2 text-[13px] leading-[1.5] text-text [overflow-wrap:anywhere]">
                    {memory.content}
                  </p>
                  <div className="flex flex-wrap gap-1.5 text-[11px] text-text-muted">
                    <span>{formatConfidence(memory.confidence)}</span>
                    <span>·</span>
                    <span>Updated {formatDate(memory.updated_at)}</span>
                  </div>
                </button>

                <div className="flex shrink-0 gap-1">
                  <button
                    type="button"
                    className="grid h-7 w-7 place-items-center rounded-[7px] border-none bg-transparent text-text-secondary hover:bg-[rgba(110,160,255,0.16)] hover:text-[#9ec2ff]"
                    onClick={() => startEdit(memory)}
                    title="Edit memory"
                    aria-label={`Edit memory: ${memory.content}`}
                  >
                    <Pencil size={14} />
                  </button>
                  <button
                    type="button"
                    className="grid h-7 w-7 place-items-center rounded-[7px] border-none bg-transparent text-text-secondary hover:bg-[rgba(255,90,90,0.15)] hover:text-[#ff8a8a]"
                    onClick={() => {
                      setDeleteError("");
                      setDeleteTarget(memory);
                    }}
                    title="Delete memory"
                    aria-label={`Delete memory: ${memory.content}`}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </article>
            );
          })
        )}
      </div>

      {/* Focused Bottom Pop-up untuk Detail / Edit Memory sejajar persis dengan konten tab Memory */}
      {selectedMemory && (
        <div
          className="fixed top-0 right-0 bottom-0 left-[var(--sidebar-offset,230px)] z-[900] flex items-end justify-start bg-[rgba(5,8,16,0.72)] px-10 py-6 max-[1050px]:px-6"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget && !savingEdit) {
              setSelectedMemory(null);
              setIsEditing(false);
            }
          }}
        >
          <aside
            role="dialog"
            aria-modal="true"
            aria-label={isEditing ? "Edit memory" : "Memory details"}
            className="relative flex w-full max-w-[1020px] animate-toast-slide-in flex-col gap-4 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-5 shadow-[0_24px_60px_rgba(2,6,16,0.85)]"
          >
            <div className="flex items-center justify-between border-b border-[#1e2b45] pb-3">
              <div className="flex items-center gap-2 text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
                <Sparkles size={14} />
                {isEditing ? "EDIT MEMORY" : "MEMORY DETAILS"}
              </div>
              <button
                type="button"
                className="grid h-7 w-7 place-items-center rounded-[7px] border-none bg-transparent text-text-secondary hover:bg-white/[0.08] hover:text-text"
                onClick={() => {
                  if (!savingEdit) {
                    setSelectedMemory(null);
                    setIsEditing(false);
                  }
                }}
                aria-label="Close memory details"
              >
                <X size={15} />
              </button>
            </div>

            {isEditing ? (
              <div className="flex flex-col gap-4">
                <div className="flex flex-col gap-2">
                  <label
                    htmlFor="edit-memory-content"
                    className="text-[11px] font-semibold text-[#a1aec4]"
                  >
                    Content
                  </label>
                  <textarea
                    id="edit-memory-content"
                    className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2.5 text-[13px] leading-[1.5] text-[#e8edf8] outline-none focus:border-[#7298ff] focus:shadow-[0_0_0_3px_rgba(114,152,255,0.14)]"
                    value={editContent}
                    onChange={(event) => setEditContent(event.target.value)}
                    rows={3}
                    maxLength={500}
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="off"
                    spellCheck={false}
                  />
                </div>

                <div className="grid grid-cols-2 gap-[14px] max-[640px]:grid-cols-1">
                  <div className="min-w-0">
                    <label
                      htmlFor="edit-memory-category"
                      className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                    >
                      Category
                    </label>
                    <SolidSelect
                      id="edit-memory-category"
                      value={editCategory}
                      options={categorySelectOptions}
                      menuPlacement="top"
                      onChange={(val) => setEditCategory(val as MemoryCategory)}
                    />
                  </div>

                  <div className="min-w-0">
                    <label
                      htmlFor="edit-memory-importance"
                      className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                    >
                      Importance (1–5)
                    </label>
                    <SolidSelect
                      id="edit-memory-importance"
                      value={String(editImportance)}
                      options={importanceSelectOptions}
                      menuPlacement="top"
                      onChange={(val) => setEditImportance(Number(val))}
                    />
                  </div>
                </div>

                <div className="flex justify-end gap-2.5 border-t border-[#1e2b45] pt-3">
                  <button
                    type="button"
                    className={secondaryBtnClasses}
                    onClick={() => setIsEditing(false)}
                    disabled={savingEdit}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    className={primaryBtnClasses}
                    onClick={() => void handleSaveEdit()}
                    disabled={savingEdit}
                  >
                    <Check size={15} />
                    {savingEdit ? "Saving..." : "Save changes"}
                  </button>
                </div>
              </div>
            ) : (
              <div className="flex max-h-[68vh] flex-col gap-4 overflow-y-auto pr-1">
                <p className="m-0 text-[14px] leading-[1.6] text-text [overflow-wrap:anywhere]">
                  {selectedMemory.content}
                </p>

                <dl className="m-0 grid grid-cols-2 gap-3 rounded-xl border border-[#1e2b45] bg-[#0a111f] p-3.5 sm:grid-cols-3">
                  <div>
                    <dt className="text-[10px] tracking-[0.06em] text-text-muted uppercase">
                      Category
                    </dt>
                    <dd className="mt-[3px] ml-0 flex items-center gap-[5px] text-[12px] capitalize text-text">
                      {selectedMemory.category}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[10px] tracking-[0.06em] text-text-muted uppercase">
                      Importance
                    </dt>
                    <dd className="mt-[3px] ml-0 flex items-center gap-[5px] text-[12px] capitalize text-text">
                      {selectedMemory.importance} / 5
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[10px] tracking-[0.06em] text-text-muted uppercase">
                      Confidence
                    </dt>
                    <dd className="mt-[3px] ml-0 flex items-center gap-[5px] text-[12px] capitalize text-text">
                      {formatConfidence(selectedMemory.confidence)}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[10px] tracking-[0.06em] text-text-muted uppercase">
                      Created
                    </dt>
                    <dd className="mt-[3px] ml-0 flex items-center gap-[5px] text-[12px] capitalize text-text">
                      <Clock size={12} /> {formatDate(selectedMemory.created_at)}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[10px] tracking-[0.06em] text-text-muted uppercase">
                      Last updated
                    </dt>
                    <dd className="mt-[3px] ml-0 flex items-center gap-[5px] text-[12px] capitalize text-text">
                      <Clock size={12} /> {formatDate(selectedMemory.updated_at)}
                    </dd>
                  </div>
                </dl>

                <div>
                  <h4 className="mt-0 mb-2 text-[12px] text-text-secondary">
                    Sources
                  </h4>
                  {selectedMemory.sources.length === 0 &&
                  !selectedMemory.source_conversation_id ? (
                    <p className="m-0 text-[12px] text-text-muted">
                      Added manually
                    </p>
                  ) : (
                    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                      {selectedMemory.sources.map((src) => (
                        <li
                          key={src.id}
                          className="flex items-center gap-2 rounded-lg border border-[#1e2b45] bg-[#0a111f] px-2.5 py-1.5 text-[11px]"
                        >
                          <span className="shrink-0 rounded-[5px] bg-[rgba(107,156,255,0.14)] px-1.5 py-[1px] capitalize text-[#9ec2ff]">
                            {src.source_type}
                          </span>
                          <span className="truncate font-mono text-text-muted">
                            {src.source_id}
                          </span>
                        </li>
                      ))}
                      {selectedMemory.sources.length === 0 &&
                        selectedMemory.source_conversation_id && (
                          <li className="flex items-center gap-2 rounded-lg border border-[#1e2b45] bg-[#0a111f] px-2.5 py-1.5 text-[11px]">
                            <span className="shrink-0 rounded-[5px] bg-[rgba(107,156,255,0.14)] px-1.5 py-[1px] capitalize text-[#9ec2ff]">
                              conversation
                            </span>
                            <span className="truncate font-mono text-text-muted">
                              {selectedMemory.source_conversation_id}
                            </span>
                          </li>
                        )}
                    </ul>
                  )}
                </div>

                <div className="flex justify-end gap-2.5 border-t border-[#1e2b45] pt-3">
                  <button
                    type="button"
                    className={secondaryBtnClasses}
                    onClick={() => startEdit(selectedMemory)}
                  >
                    <Pencil size={14} /> Edit
                  </button>
                  <button
                    type="button"
                    className={dangerBtnClasses}
                    onClick={() => {
                      setDeleteError("");
                      setDeleteTarget(selectedMemory);
                    }}
                  >
                    <Trash2 size={14} /> Delete
                  </button>
                </div>
              </div>
            )}
          </aside>
        </div>
      )}

      <ConfirmDialog
        open={deleteTarget !== null}
        title="Delete memory?"
        description={`Delete "${deleteTarget?.content ?? ""}"? This removes the saved memory permanently without affecting your conversation history.`}
        confirmLabel="Delete"
        cancelLabel="Cancel"
        destructive
        loading={deleting}
        error={deleteError}
        onConfirm={handleConfirmDelete}
        onCancel={() => {
          if (!deleting) {
            setDeleteTarget(null);
            setDeleteError("");
          }
        }}
      />
    </div>
  );
}
