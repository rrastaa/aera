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
import {
  createMemory,
  deleteMemory,
  listMemories,
  updateMemory,
  type MemoryCategory,
  type PersonalMemory,
} from "../services/memory";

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

  // Filter & search
  const [selectedCategory, setSelectedCategory] = useState<MemoryCategory | "all">("all");
  const [searchQuery, setSearchQuery] = useState("");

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

  return (
    <div className="memory-page">
      {/* Toolbar: search + add button */}
      <div className="memory-toolbar">
        <div className="memory-search-box">
          <Search size={15} className="memory-search-icon" aria-hidden="true" />
          <input
            type="text"
            className="memory-search-input"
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
              className="memory-search-clear"
              onClick={() => setSearchQuery("")}
              aria-label="Clear search"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <button
          type="button"
          className="routing-save memory-add-btn"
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
      <div className="memory-filter-pills" role="tablist" aria-label="Memory categories">
        <button
          type="button"
          role="tab"
          aria-selected={selectedCategory === "all"}
          className={`memory-pill ${selectedCategory === "all" ? "active" : ""}`}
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
            className={`memory-pill ${selectedCategory === cat.id ? "active" : ""}`}
            onClick={() => setSelectedCategory(cat.id)}
          >
            {cat.label}
          </button>
        ))}
      </div>

      {error && (
        <div className="routing-notice error" role="alert">
          <span>{error}</span>
        </div>
      )}

      {/* Optional Add Memory Form */}
      {showAddForm && (
        <form className="routing-mode-card memory-add-form" onSubmit={(e) => void handleCreateMemory(e)}>
          <div className="memory-form-row">
            <label htmlFor="new-memory-content">Memory fact or context</label>
            <textarea
              id="new-memory-content"
              className="memory-textarea"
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

          <div className="routing-fields">
            <div className="routing-field">
              <label htmlFor="new-memory-category">Category</label>
              <select
                id="new-memory-category"
                value={newCategory}
                onChange={(event) => setNewCategory(event.target.value as MemoryCategory)}
              >
                {CATEGORY_OPTIONS.map((cat) => (
                  <option key={cat.id} value={cat.id}>
                    {cat.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="routing-field">
              <label htmlFor="new-memory-importance">Importance (1–5)</label>
              <select
                id="new-memory-importance"
                value={newImportance}
                onChange={(event) => setNewImportance(Number(event.target.value))}
              >
                {[1, 2, 3, 4, 5].map((lvl) => (
                  <option key={lvl} value={lvl}>
                    Level {lvl} {lvl >= 4 ? "(High)" : lvl === 3 ? "(Medium)" : "(Low)"}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="memory-form-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={() => setShowAddForm(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="routing-save"
              disabled={creating || !newContent.trim()}
            >
              <Check size={15} />
              {creating ? "Saving..." : "Save memory"}
            </button>
          </div>
        </form>
      )}

      {/* Main Split: List + Detail Inspector */}
      <div className="memory-workspace">
        <div className="memory-list">
          {loading ? (
            <div className="routing-loading">Loading saved memories...</div>
          ) : memories.length === 0 ? (
            <div className="memory-empty">
              <Brain size={28} />
              <h3>No memories found</h3>
              <p>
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
                  className={`memory-card ${isSelected ? "selected" : ""}`}
                >
                  <button
                    type="button"
                    className="memory-card-select"
                    onClick={() => {
                      setSelectedMemory(memory);
                      setIsEditing(false);
                    }}
                  >
                    <div className="memory-card-top">
                      <span className="memory-category-badge">{memory.category}</span>
                      <span className="memory-importance-badge">
                        Importance {memory.importance}/5
                      </span>
                    </div>
                    <p className="memory-card-content">{memory.content}</p>
                    <div className="memory-card-meta">
                      <span>{formatConfidence(memory.confidence)}</span>
                      <span>·</span>
                      <span>Updated {formatDate(memory.updated_at)}</span>
                    </div>
                  </button>

                  <div className="memory-card-actions">
                    <button
                      type="button"
                      className="memory-icon-btn"
                      onClick={() => startEdit(memory)}
                      title="Edit memory"
                      aria-label={`Edit memory: ${memory.content}`}
                    >
                      <Pencil size={14} />
                    </button>
                    <button
                      type="button"
                      className="memory-icon-btn danger"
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

        {/* Detail / Edit Inspector */}
        {selectedMemory && (
          <aside className="routing-mode-card memory-detail">
            <div className="memory-detail-header">
              <div className="routing-eyebrow">
                <Sparkles size={13} />
                MEMORY DETAILS
              </div>
              <button
                type="button"
                className="memory-icon-btn"
                onClick={() => {
                  setSelectedMemory(null);
                  setIsEditing(false);
                }}
                aria-label="Close memory details"
              >
                <X size={15} />
              </button>
            </div>

            {isEditing ? (
              <div className="memory-edit-form">
                <div className="memory-form-row">
                  <label htmlFor="edit-memory-content">Content</label>
                  <textarea
                    id="edit-memory-content"
                    className="memory-textarea"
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

                <div className="routing-field">
                  <label htmlFor="edit-memory-category">Category</label>
                  <select
                    id="edit-memory-category"
                    value={editCategory}
                    onChange={(event) =>
                      setEditCategory(event.target.value as MemoryCategory)
                    }
                  >
                    {CATEGORY_OPTIONS.map((cat) => (
                      <option key={cat.id} value={cat.id}>
                        {cat.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="routing-field">
                  <label htmlFor="edit-memory-importance">Importance (1–5)</label>
                  <select
                    id="edit-memory-importance"
                    value={editImportance}
                    onChange={(event) => setEditImportance(Number(event.target.value))}
                  >
                    {[1, 2, 3, 4, 5].map((lvl) => (
                      <option key={lvl} value={lvl}>
                        Level {lvl}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="memory-form-actions">
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => setIsEditing(false)}
                    disabled={savingEdit}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    className="routing-save"
                    onClick={() => void handleSaveEdit()}
                    disabled={savingEdit}
                  >
                    <Check size={15} />
                    {savingEdit ? "Saving..." : "Save changes"}
                  </button>
                </div>
              </div>
            ) : (
              <>
                <p className="memory-detail-content">{selectedMemory.content}</p>

                <dl className="memory-detail-stats">
                  <div>
                    <dt>Category</dt>
                    <dd>{selectedMemory.category}</dd>
                  </div>
                  <div>
                    <dt>Importance</dt>
                    <dd>{selectedMemory.importance} / 5</dd>
                  </div>
                  <div>
                    <dt>Confidence</dt>
                    <dd>{formatConfidence(selectedMemory.confidence)}</dd>
                  </div>
                  <div>
                    <dt>Created</dt>
                    <dd>
                      <Clock size={12} /> {formatDate(selectedMemory.created_at)}
                    </dd>
                  </div>
                  <div>
                    <dt>Last updated</dt>
                    <dd>
                      <Clock size={12} /> {formatDate(selectedMemory.updated_at)}
                    </dd>
                  </div>
                </dl>

                <div className="memory-sources-section">
                  <h4>Sources</h4>
                  {selectedMemory.sources.length === 0 &&
                  !selectedMemory.source_conversation_id ? (
                    <p className="memory-sources-empty">Added manually</p>
                  ) : (
                    <ul className="memory-sources-list">
                      {selectedMemory.sources.map((src) => (
                        <li key={src.id}>
                          <span className="memory-source-type">{src.source_type}</span>
                          <span className="memory-source-id">{src.source_id}</span>
                        </li>
                      ))}
                      {selectedMemory.sources.length === 0 &&
                        selectedMemory.source_conversation_id && (
                          <li>
                            <span className="memory-source-type">conversation</span>
                            <span className="memory-source-id">
                              {selectedMemory.source_conversation_id}
                            </span>
                          </li>
                        )}
                    </ul>
                  )}
                </div>

                <div className="memory-form-actions">
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => startEdit(selectedMemory)}
                  >
                    <Pencil size={14} /> Edit
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    onClick={() => {
                      setDeleteError("");
                      setDeleteTarget(selectedMemory);
                    }}
                  >
                    <Trash2 size={14} /> Delete
                  </button>
                </div>
              </>
            )}
          </aside>
        )}
      </div>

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
