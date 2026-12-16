import { useCallback, useEffect, useRef, useState } from "react";
import {
  BookmarkPlus,
  Check,
  ChevronDown,
  ChevronUp,
  Download,
  ExternalLink,
  Eye,
  FileCode2,
  FileSpreadsheet,
  FileText,
  Image as ImageIcon,
  LayoutTemplate,
  MessageSquare,
  Pencil,
  Presentation,
  Search,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import ConfirmDialog from "./ConfirmDialog";
import FilePreviewModal from "./FilePreviewModal";
import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  ACCEPTED_FILE_EXTENSIONS,
  REPORT_TEMPLATES_UPDATED_EVENT,
  SELECT_REPORT_TEMPLATE_EVENT,
  deleteReportTemplate,
  deleteStoredFile,
  exportStoredFile,
  formatFileSize,
  generateImageFile,
  listFiles,
  listReportTemplates,
  openStoredFile,
  parseTemplateProfile,
  renameStoredFile,
  saveReportTemplate,
  uploadBrowserFile,
  type FileCategory,
  type FileRecord,
  type FileSourceKind,
  type ReportOutputFormat,
  type ReportTemplateRecord,
} from "../services/files";
import { usePersistentState } from "../services/uiPreferences";

type ExtendedSourceFilter = "all" | FileSourceKind | "templates";

const SOURCE_TABS: { id: ExtendedSourceFilter; label: string }[] = [
  { id: "all", label: "All Files" },
  { id: "uploaded", label: "Uploaded" },
  { id: "generated", label: "AI Generated" },
  { id: "templates", label: "Report Templates" },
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
  const [sourceFilter, setSourceFilter] = usePersistentState<ExtendedSourceFilter>(
    "files:sourceFilter",
    "all",
    (v): v is ExtendedSourceFilter =>
      v === "all" || v === "uploaded" || v === "generated" || v === "templates",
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

  // Saved Report Templates state
  const [templates, setTemplates] = useState<ReportTemplateRecord[]>([]);
  const [loadingTemplates, setLoadingTemplates] = useState(false);
  const [savingTemplateFileId, setSavingTemplateFileId] = useState<string | null>(null);
  const [expandedTemplateId, setExpandedTemplateId] = useState<string | null>(null);
  const [uploadingTemplate, setUploadingTemplate] = useState(false);
  const [newTplName, setNewTplName] = useState("");
  const [newTplOutput, setNewTplOutput] = useState<ReportOutputFormat>("same");
  const templateUploadInputRef = useRef<HTMLInputElement | null>(null);

  const loadTemplates = useCallback(async () => {
    setLoadingTemplates(true);
    try {
      const list = await listReportTemplates();
      setTemplates(list);
    } catch {
      // ignore
    } finally {
      setLoadingTemplates(false);
    }
  }, []);

  useEffect(() => {
    void loadTemplates();
    const onTplUpdated = () => void loadTemplates();
    window.addEventListener(REPORT_TEMPLATES_UPDATED_EVENT, onTplUpdated);
    return () => window.removeEventListener(REPORT_TEMPLATES_UPDATED_EVENT, onTplUpdated);
  }, [loadTemplates]);

  async function handleSaveExistingAsTemplate(file: FileRecord) {
    setSavingTemplateFileId(file.id);
    try {
      const cleanName = file.display_name.replace(/\.(docx|pdf)$/i, "");
      await saveReportTemplate(file.id, cleanName, null, "same");
      emitToast(`Saved "${cleanName}" as a Report Template (auto-inspected).`, "success");
      await loadTemplates();
    } catch (err) {
      emitToast(`Failed saving template: ${String(err)}`, "error");
    } finally {
      setSavingTemplateFileId(null);
    }
  }

  async function handleUploadNewTemplate(fileList: FileList) {
    const file = fileList[0];
    if (!file) return;
    setUploadingTemplate(true);
    try {
      const uploaded = await uploadBrowserFile(file, null, null);
      const label =
        newTplName.trim() || uploaded.file.display_name.replace(/\.(docx|pdf)$/i, "");
      await saveReportTemplate(uploaded.file.id, label, null, newTplOutput);
      setNewTplName("");
      emitToast(`Report template "${label}" uploaded & analyzed!`, "success");
      await loadTemplates();
    } catch (err) {
      emitToast(`Failed adding template: ${String(err)}`, "error");
    } finally {
      setUploadingTemplate(false);
    }
  }

  function handleUseTemplateInChat(tpl: ReportTemplateRecord) {
    window.dispatchEvent(
      new CustomEvent<ReportTemplateRecord>(SELECT_REPORT_TEMPLATE_EVENT, {
        detail: tpl,
      }),
    );
  }

  // Direct AI Image Generation form
  const [showImageGenForm, setShowImageGenForm] = useState(false);
  const [imgPrompt, setImgPrompt] = useState("");
  const [imgAspect, setImgAspect] = useState<"1:1" | "16:9" | "9:16" | "4:3" | "3:4">("1:1");
  const [imgStyle, setImgStyle] = useState("");
  const [generatingImg, setGeneratingImg] = useState(false);

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const loadFiles = useCallback(async () => {
    try {
      const list = await listFiles({
        source_kind: sourceFilter === "templates" ? "all" : sourceFilter,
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

  async function handleGenerateImage(e: React.FormEvent) {
    e.preventDefault();
    const prompt = imgPrompt.trim();
    if (!prompt || generatingImg) return;
    setGeneratingImg(true);
    try {
      const outcome = await generateImageFile({
        prompt,
        aspect_ratio: imgAspect,
        style: imgStyle.trim() || undefined,
      });
      setImgPrompt("");
      setImgStyle("");
      setShowImageGenForm(false);
      await loadFiles();
      setPreviewFileId(outcome.file.id);
      emitToast(
        `Generated "${outcome.file.display_name}" via ${outcome.provider_used} (${outcome.model_used}).`,
        "success",
      );
    } catch (err) {
      emitToast(`Image generation failed: ${String(err)}`, "error");
    } finally {
      setGeneratingImg(false);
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
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowImageGenForm((prev) => !prev)}
            className="inline-flex min-h-10 cursor-pointer items-center justify-center gap-1.5 rounded-[10px] border border-border-strong bg-elevated px-[14px] text-[12px] font-semibold text-text hover:bg-[#293b55]"
          >
            <Sparkles size={14} className="text-accent" />
            Generate Image
          </button>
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
      </div>

      {/* Collapsible AI Image Generation Form */}
      {showImageGenForm && (
        <form
          onSubmit={(e) => void handleGenerateImage(e)}
          className="flex flex-col gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-[19px]"
        >
          <div>
            <label
              htmlFor="img-gen-prompt"
              className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
            >
              Image prompt
            </label>
            <textarea
              id="img-gen-prompt"
              rows={2}
              required
              value={imgPrompt}
              onChange={(e) => setImgPrompt(e.target.value)}
              placeholder='e.g., "Minimalist Apple-inspired dark blue mountain landscape under starry sky, ultra sharp"'
              className="w-full resize-y rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 py-2 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
            />
          </div>

          <div className="grid grid-cols-2 gap-3 max-[680px]:grid-cols-1">
            <div>
              <label className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]">
                Aspect Ratio
              </label>
              <SolidSelect
                id="img-gen-aspect"
                value={imgAspect}
                options={[
                  { value: "1:1", label: "Square (1:1)" },
                  { value: "16:9", label: "Landscape (16:9)" },
                  { value: "9:16", label: "Portrait (9:16)" },
                  { value: "4:3", label: "Classic (4:3)" },
                  { value: "3:4", label: "Vertical (3:4)" },
                ]}
                onChange={(v) => setImgAspect(v as typeof imgAspect)}
              />
            </div>

            <div>
              <label
                htmlFor="img-gen-style"
                className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
              >
                Style (optional)
              </label>
              <input
                id="img-gen-style"
                type="text"
                value={imgStyle}
                onChange={(e) => setImgStyle(e.target.value)}
                placeholder="e.g., Photorealistic, Isometric 3D, Watercolor"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[13px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
              />
            </div>
          </div>

          <div className="flex items-center justify-between gap-2 pt-1">
            <span className="text-[11px] text-text-muted">
              Uses your active OpenAI, Google Gemini, or TokenMurah image generation model automatically.
            </span>
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => setShowImageGenForm(false)}
                className="inline-flex min-h-9 cursor-pointer items-center justify-center rounded-lg border border-border-strong bg-elevated px-[14px] text-[11.5px] font-semibold text-text hover:bg-[#293b55]"
              >
                Cancel
              </button>
              <button
                type="submit"
                disabled={generatingImg || !imgPrompt.trim()}
                className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[9px] text-[12px] font-[650] text-white disabled:cursor-not-allowed disabled:opacity-60"
              >
                <Sparkles size={14} />
                {generatingImg ? "Generating..." : "Generate Image"}
              </button>
            </div>
          </div>
        </form>
      )}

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

        {sourceFilter !== "templates" && (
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
        )}
      </div>

      {/* Report Templates Tab */}
      {sourceFilter === "templates" ? (
        <div className="flex flex-col gap-3.5">
          <div className="flex flex-wrap items-end justify-between gap-3 rounded-[14px] border border-border bg-surface p-4">
            <div className="flex min-w-[220px] flex-1 flex-col gap-1">
              <label className="text-[11px] font-semibold text-text-secondary">
                Template Name (optional)
              </label>
              <input
                type="text"
                value={newTplName}
                onChange={(e) => setNewTplName(e.target.value)}
                placeholder="e.g. Laporan Praktikum, Laporan Magang..."
                className="h-9 rounded-lg border border-border bg-bg/70 px-3 text-[12.5px] text-text outline-none focus:border-accent"
              />
            </div>

            <div className="flex w-[180px] flex-col gap-1">
              <label className="text-[11px] font-semibold text-text-secondary">
                Default Output
              </label>
              <SolidSelect
                id="tpl-default-output"
                value={newTplOutput}
                options={[
                  { value: "same", label: "Match Template" },
                  { value: "docx", label: "Word (.docx)" },
                  { value: "pdf", label: "PDF (.pdf)" },
                  { value: "both", label: "Both (.docx + .pdf)" },
                ]}
                onChange={(v) => setNewTplOutput(v as ReportOutputFormat)}
              />
            </div>

            <input
              ref={templateUploadInputRef}
              type="file"
              accept=".docx,.pdf"
              className="hidden"
              onChange={(e) => {
                if (e.target.files && e.target.files.length > 0) {
                  void handleUploadNewTemplate(e.target.files);
                }
                e.target.value = "";
              }}
            />
            <button
              type="button"
              disabled={uploadingTemplate}
              onClick={() => templateUploadInputRef.current?.click()}
              className="inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3.5 text-[12px] font-semibold text-white hover:brightness-110 disabled:opacity-50"
            >
              <Upload size={13} />
              {uploadingTemplate ? "Inspecting..." : "Add Template (.docx / .pdf)"}
            </button>
          </div>

          {loadingTemplates ? (
            <div className="rounded-[14px] border border-border bg-surface p-8 text-center text-[13px] text-text-muted">
              Loading report templates...
            </div>
          ) : templates.length === 0 ? (
            <div className="rounded-[14px] border border-dashed border-border bg-surface/60 p-10 text-center text-[13px] text-text-muted">
              Belum ada Report Template tersimpan. Upload contoh laporan <code>.docx</code> atau <code>.pdf</code> di atas, atau klik <strong>Template</strong> pada file di tab All Files.
            </div>
          ) : (
            <div className="flex flex-col gap-2.5">
              {templates.map((tpl) => {
                const profile = parseTemplateProfile(tpl.profile_json);
                const isExpanded = expandedTemplateId === tpl.id;
                return (
                  <div
                    key={tpl.id}
                    className="flex flex-col gap-2.5 rounded-[14px] border border-border bg-surface px-4 py-3.5"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-3">
                      <div className="flex min-w-0 flex-1 items-center gap-3">
                        <div className="grid h-10 w-10 shrink-0 place-items-center rounded-[11px] border border-accent/30 bg-accent/15 text-accent">
                          <LayoutTemplate size={17} />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="truncate text-[13.5px] font-semibold text-text">
                              {tpl.name}
                            </span>
                            <span className="rounded bg-[#1a2945] px-1.5 py-0.5 text-[10px] font-semibold text-[#9ec0ff] uppercase">
                              {tpl.template_format}
                            </span>
                            <span className="rounded-full border border-border bg-elevated px-2 py-0.5 text-[10px] text-text-secondary">
                              Output: {tpl.default_output_format.toUpperCase()}
                            </span>
                          </div>
                          <div className="mt-1 text-[11px] text-text-muted">
                            {profile
                              ? profile.summary
                              : "Ready to inspect & use in AI Chat"}
                          </div>
                        </div>
                      </div>

                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => handleUseTemplateInChat(tpl)}
                          className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[11.5px] font-semibold text-white hover:brightness-110"
                        >
                          <MessageSquare size={12} />
                          Use in Chat
                        </button>
                        {profile && (
                          <button
                            type="button"
                            onClick={() =>
                              setExpandedTemplateId(isExpanded ? null : tpl.id)
                            }
                            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[11px] text-text-secondary hover:text-text"
                          >
                            {isExpanded ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                            Details
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() =>
                            void deleteReportTemplate(tpl.id)
                              .then(() => {
                                emitToast(`Removed template "${tpl.name}".`, "info");
                                void loadTemplates();
                              })
                              .catch((e) => emitToast(String(e), "error"))
                          }
                          className="grid h-8 w-8 cursor-pointer place-items-center rounded-lg border border-border bg-elevated text-text-secondary hover:bg-danger/15 hover:text-danger"
                          title="Delete template"
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    </div>

                    {isExpanded && profile && (
                      <div className="rounded-xl border border-border/70 bg-bg/50 p-3 text-[11.5px] text-text-secondary">
                        <div className="flex flex-wrap gap-3 text-[11px]">
                          <span><strong>Page:</strong> {profile.page_size}</span>
                          <span><strong>Font:</strong> {profile.primary_font}</span>
                          <span><strong>Spacing:</strong> {profile.line_spacing}</span>
                          <span>
                            <strong>Margins (cm):</strong> T:{profile.margins_cm.top ?? "-"} B:{profile.margins_cm.bottom ?? "-"} L:{profile.margins_cm.left ?? "-"} R:{profile.margins_cm.right ?? "-"}
                          </span>
                        </div>
                        {profile.headings.length > 0 && (
                          <div className="mt-2">
                            <div className="mb-1 text-[10.5px] font-semibold text-text-muted uppercase">
                              Detected Outline ({profile.headings.length})
                            </div>
                            <div className="flex flex-wrap gap-1.5">
                              {profile.headings.slice(0, 14).map((h, i) => (
                                <span
                                  key={i}
                                  className="rounded-md border border-border bg-white/[0.03] px-2 py-0.5 text-[11px] text-text"
                                >
                                  {h.text}
                                </span>
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      ) : (
      /* File list */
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
                  {(file.extension.toLowerCase() === "docx" ||
                    file.extension.toLowerCase() === "pdf") && (
                    <button
                      type="button"
                      disabled={savingTemplateFileId === file.id}
                      onClick={() => void handleSaveExistingAsTemplate(file)}
                      className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-accent/30 bg-accent/10 px-2.5 py-1.5 text-[11px] font-medium text-accent hover:bg-accent/20 disabled:opacity-50"
                      title="Save as Report Template"
                    >
                      <BookmarkPlus size={12} />
                      {savingTemplateFileId === file.id ? "Saving..." : "Template"}
                    </button>
                  )}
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
      )}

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
