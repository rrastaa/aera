import { useCallback, useEffect, useRef, useState } from "react";
import {
  Check,
  Download,
  ExternalLink,
  Eye,
  FileCode2,
  FileSpreadsheet,
  FileText,
  Image as ImageIcon,
  Pencil,
  Presentation,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import ConfirmDialog from "./ConfirmDialog";
import FilePreviewModal from "./FilePreviewModal";
import { emitToast } from "./ToastNotice";
import {
  ACCEPTED_FILE_EXTENSIONS,
  deleteStoredFile,
  exportStoredFile,
  formatFileSize,
  listFiles,
  openStoredFile,
  renameStoredFile,
  uploadBrowserFile,
  type FileCategory,
  type FileRecord,
  type FileSourceKind,
} from "../services/files";
import { usePersistentState } from "../services/uiPreferences";

const SOURCE_TABS: { id: "all" | FileSourceKind; label: string }[] = [
  { id: "all", label: "All Files" },
  { id: "uploaded", label: "Uploaded" },
  { id: "generated", label: "AI Generated" },
];

const CATEGORY_TABS: { id: "all" | FileCategory; label: string }[] = [
  { id: "all", label: "All Types" },
  { id: "document", label: "Documents" },
  { id: "spreadsheet", label: "Spreadsheets" },
  { id: "presentation", label: "Presentations" },
  { id: "image", label: "Images" },
  { id: "code", label: "Code" },
];

function CategoryIcon({ category }: { category: FileCategory }) {
  switch (category) {
    case "image":
      return <ImageIcon size={17} className="text-[#7ee3b7]" />;
    case "spreadsheet":
      return <FileSpreadsheet size={17} className="text-[#65d6a4]" />;
    case "presentation":
      return <Presentation size={17} className="text-[#f5b461]" />;
    case "code":
      return <FileCode2 size={17} className="text-[#c3b8ff]" />;
    default:
      return <FileText size={17} className="text-[#8fb4ff]" />;
  }
}

function formatDate(raw: string): string {
  const normalized = raw.includes("T") ? raw : `${raw.replace(" ", "T")}Z`;
  const d = new Date(normalized);
  if (Number.isNaN(d.getTime())) return raw;
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(d);
}

export default function FilesPage() {
  const [sourceFilter, setSourceFilter] = usePersistentState<"all" | FileSourceKind>(
    "files:sourceFilter",
    "all",
    (v): v is "all" | FileSourceKind =>
      v === "all" || v === "uploaded" || v === "generated",
  );
  const [categoryFilter, setCategoryFilter] = usePersistentState<"all" | FileCategory>(
    "files:categoryFilter",
    "all",
    (v): v is "all" | FileCategory =>
      v === "all" ||
      v === "document" ||
      v === "spreadsheet" ||
      v === "presentation" ||
      v === "image" ||
      v === "code" ||
      v === "other",
  );
  const [search, setSearch] = usePersistentState<string>(
    "files:search",
    "",
    (v): v is string => typeof v === "string",
  );

  const [files, setFiles] = useState<FileRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [uploading, setUploading] = useState(false);
  const [previewFileId, setPreviewFileId] = useState<string | null>(null);

  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");

  const [deleteTarget, setDeleteTarget] = useState<FileRecord | null>(null);
  const [deleting, setDeleting] = useState(false);

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const loadFiles = useCallback(async () => {
    try {
      const list = await listFiles({
        source_kind: sourceFilter,
        category: categoryFilter,
        search: search.trim() || undefined,
      });
      setFiles(list);
    } catch (err) {
      emitToast(`Failed to load files: ${String(err)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [sourceFilter, categoryFilter, search]);

  useEffect(() => {
    const t = window.setTimeout(() => void loadFiles(), 120);
    return () => window.clearTimeout(t);
  }, [loadFiles]);

  useEffect(() => {
    const onUpdated = () => void loadFiles();
    window.addEventListener("files-updated", onUpdated);
    return () => window.removeEventListener("files-updated", onUpdated);
  }, [loadFiles]);

  async function handleUpload(fileList: FileList) {
    const items = Array.from(fileList);
    if (items.length === 0) return;
    setUploading(true);
    let okCount = 0;
    try {
      for (const f of items) {
        try {
          const res = await uploadBrowserFile(f, null, null);
          okCount += 1;
          if (res.deduplicated) {
            emitToast(`"${f.name}" already exists in File Library (deduplicated).`, "info");
          }
        } catch (err) {
          emitToast(`Failed to import "${f.name}": ${String(err)}`, "error");
        }
      }
      if (okCount > 0) {
        emitToast(`Imported ${okCount} file${okCount > 1 ? "s" : ""}.`, "success");
        await loadFiles();
      }
    } finally {
      setUploading(false);
    }
  }

  async function handleCommitRename(fileId: string) {
    const trimmed = renameDraft.trim();
    if (!trimmed) {
      setRenamingId(null);
      return;
    }
    try {
      await renameStoredFile(fileId, trimmed);
      setRenamingId(null);
      await loadFiles();
      emitToast("File renamed.", "success");
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  async function handleConfirmDelete() {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    try {
      await deleteStoredFile(deleteTarget.id);
      setDeleteTarget(null);
      await loadFiles();
      emitToast("File deleted.", "info");
    } catch (err) {
      emitToast(`Delete failed: ${String(err)}`, "error");
    } finally {
      setDeleting(false);
    }
  }

  return (
    <div className="flex max-w-[1040px] flex-col gap-4 [[data-fullscreen=true]_&]:max-w-none">
      {/* Toolbar */}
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
            placeholder="Search uploaded & generated files..."
            className="h-10 w-full rounded-[10px] border border-[#2b3a57] bg-[#0c1424] pr-8 pl-9 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            autoComplete="off"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              className="absolute right-2 grid h-[22px] w-[22px] cursor-pointer place-items-center rounded-[6px] bg-elevated text-text-secondary"
              aria-label="Clear search"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept={ACCEPTED_FILE_EXTENSIONS}
          className="hidden"
          onChange={(e) => {
            if (e.target.files && e.target.files.length > 0) {
              void handleUpload(e.target.files);
            }
            e.target.value = "";
          }}
        />
        <button
          type="button"
          disabled={uploading}
          onClick={() => fileInputRef.current?.click()}
          className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[10px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60"
        >
          <Upload size={14} />
          {uploading ? "Uploading..." : "Upload files"}
        </button>
      </div>

      {/* Filter pills */}
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-1.5">
          {SOURCE_TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => setSourceFilter(tab.id)}
              className={`cursor-pointer rounded-full border px-3 py-1 text-[11.5px] font-medium transition-colors ${
                sourceFilter === tab.id
                  ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#e8edf8]"
                  : "border-border bg-surface text-text-secondary hover:text-text"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {CATEGORY_TABS.map((cat) => (
            <button
              key={cat.id}
              type="button"
              onClick={() => setCategoryFilter(cat.id)}
              className={`cursor-pointer rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                categoryFilter === cat.id
                  ? "border-[#3f5d96] bg-[#162745] text-[#dce8ff]"
                  : "border-border bg-surface text-text-muted hover:text-text"
              }`}
            >
              {cat.label}
            </button>
          ))}
        </div>
      </div>

      {/* File list */}
      <div className="flex flex-col gap-2.5">
        {loading ? (
          <div className="rounded-[14px] border border-border bg-surface p-8 text-center text-[13px] text-text-muted">
            Loading file library...
          </div>
        ) : files.length === 0 ? (
          <div className="rounded-[14px] border border-border bg-surface p-10 text-center text-[13px] text-text-muted">
            No files found. Upload files here or attach/generate files in AI Chat.
          </div>
        ) : (
          files.map((file) => {
            const isRenaming = renamingId === file.id;
            return (
              <div
                key={file.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-[14px] border border-border bg-surface px-4 py-3.5 transition-colors hover:border-border-strong hover:bg-surface-hover"
              >
                <div className="flex min-w-0 flex-1 items-center gap-3">
                  <div className="grid h-10 w-10 shrink-0 place-items-center rounded-[11px] border border-border bg-elevated">
                    <CategoryIcon category={file.category} />
                  </div>

                  <div className="min-w-0 flex-1">
                    {isRenaming ? (
                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          void handleCommitRename(file.id);
                        }}
                        className="flex items-center gap-2"
                      >
                        <input
                          type="text"
                          value={renameDraft}
                          onChange={(e) => setRenameDraft(e.target.value)}
                          autoFocus
                          className="h-8 w-full max-w-[340px] rounded-lg border border-[#7298ff] bg-[#0c1424] px-2.5 text-[12.5px] text-text outline-none"
                        />
                        <button
                          type="submit"
                          className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg bg-[#477ff5]/25 text-[#cfe0ff] hover:bg-[#477ff5]/35"
                          title="Save name"
                        >
                          <Check size={14} />
                        </button>
                        <button
                          type="button"
                          onClick={() => setRenamingId(null)}
                          className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg bg-elevated text-text-muted hover:text-text"
                          title="Cancel"
                        >
                          <X size={14} />
                        </button>
                      </form>
                    ) : (
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[13.5px] font-semibold text-text">
                          {file.display_name}
                        </span>
                        <span className="rounded bg-[#1a2945] px-1.5 py-0.5 text-[10px] font-semibold text-[#9ec0ff] uppercase">
                          {file.extension}
                        </span>
                        <span
                          className={`rounded-full border px-2 py-0.5 text-[10px] font-medium ${
                            file.source_kind === "generated"
                              ? "border-[rgba(101,214,164,0.35)] bg-[rgba(101,214,164,0.12)] text-[#7ee3b7]"
                              : "border-border bg-elevated text-text-secondary"
                          }`}
                        >
                          {file.source_kind === "generated" ? "AI Generated" : "Uploaded"}
                        </span>
                      </div>
                    )}

                    <div className="mt-1 flex flex-wrap items-center gap-2.5 text-[11px] text-text-muted">
                      <span>{formatFileSize(file.size_bytes)}</span>
                      {file.page_count != null && <span>{file.page_count} pages</span>}
                      {file.sheet_count != null && <span>{file.sheet_count} sheets</span>}
                      {file.slide_count != null && <span>{file.slide_count} slides</span>}
                      {file.image_width != null && file.image_height != null && (
                        <span>
                          {file.image_width}×{file.image_height}
                        </span>
                      )}
                      <span>· {formatDate(file.created_at)}</span>
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setPreviewFileId(file.id)}
                    className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[11px] font-medium text-text-secondary hover:bg-[#293b55] hover:text-text"
                    title="Preview"
                  >
                    <Eye size={13} />
                    Preview
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void openStoredFile(file.id).catch((e) =>
                        emitToast(`Open failed: ${String(e)}`, "error"),
                      )
                    }
                    className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-elevated text-text-secondary hover:bg-[#293b55] hover:text-text"
                    title="Open with default app"
                  >
                    <ExternalLink size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void exportStoredFile(file.id)
                        .then((savedPath) =>
                          emitToast(`Saved to ${savedPath}`, "success"),
                        )
                        .catch((e) =>
                          emitToast(`Export failed: ${String(e)}`, "error"),
                        )
                    }
                    className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-elevated text-text-secondary hover:bg-[#293b55] hover:text-text"
                    title="Save to Downloads"
                  >
                    <Download size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setRenamingId(file.id);
                      setRenameDraft(file.display_name);
                    }}
                    className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-elevated text-text-secondary hover:bg-[#293b55] hover:text-text"
                    title="Rename"
                  >
                    <Pencil size={13} />
                  </button>
                  <button
                    type="button"
                    onClick={() => setDeleteTarget(file)}
                    className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-elevated text-text-muted hover:border-danger/35 hover:bg-danger/15 hover:text-danger"
                    title="Delete"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>

      <FilePreviewModal
        fileId={previewFileId}
        onClose={() => setPreviewFileId(null)}
      />

      <ConfirmDialog
        open={deleteTarget !== null}
        title="Delete file?"
        description={`Permanently delete "${deleteTarget?.display_name ?? ""}" from AERA's local file storage and remove its conversation links?`}
        confirmLabel="Delete"
        cancelLabel="Cancel"
        destructive
        loading={deleting}
        onConfirm={handleConfirmDelete}
        onCancel={() => {
          if (!deleting) setDeleteTarget(null);
        }}
      />
    </div>
  );
}
