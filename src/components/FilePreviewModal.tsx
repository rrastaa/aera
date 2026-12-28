import { useEffect, useState } from "react";
import { Code2, Download, ExternalLink, Eye, FileText, Loader2, X } from "lucide-react";
import {
  exportStoredFile,
  formatFileSize,
  getFilePreview,
  openStoredFile,
  type FilePreviewResponse,
} from "../services/files";
import { emitToast } from "./ToastNotice";

interface FilePreviewModalProps {
  fileId: string | null;
  onClose: () => void;
}

export default function FilePreviewModal({ fileId, onClose }: FilePreviewModalProps) {
  const [preview, setPreview] = useState<FilePreviewResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [htmlViewMode, setHtmlViewMode] = useState<"preview" | "source">("preview");

  useEffect(() => {
    if (!fileId) {
      setPreview(null);
      setError("");
      return;
    }

    let cancelled = false;
    setLoading(true);
    setError("");
    void getFilePreview(fileId)
      .then((res) => {
        if (!cancelled) setPreview(res);
      })
      .catch((err) => {
        if (!cancelled) setError(String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [fileId]);

  useEffect(() => {
    if (!fileId) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [fileId, onClose]);

  if (!fileId) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6 backdrop-blur-sm"
      onClick={onClose}
    >
      <div
        className="flex max-h-[84vh] w-full max-w-[780px] flex-col overflow-hidden rounded-2xl border border-[#2c3d5e] bg-[#0e1729] shadow-[0_24px_80px_rgba(0,0,0,0.65)]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between gap-3 border-b border-border px-5 py-3.5">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-border bg-elevated text-accent">
              <FileText size={15} />
            </div>
            <div className="min-w-0">
              <div className="truncate text-[13.5px] font-semibold text-text">
                {preview?.file.display_name ?? "File Preview"}
              </div>
              {preview && (
                <div className="text-[11px] text-text-muted">
                  {preview.file.extension.toUpperCase()} · {formatFileSize(preview.file.size_bytes)}
                  {preview.provenance_note ? ` · ${preview.provenance_note}` : ""}
                </div>
              )}
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            {preview && (
              <>
                <button
                  type="button"
                  onClick={() =>
                    void openStoredFile(preview.file.id).catch((e) =>
                      emitToast(`Failed to open file: ${String(e)}`, "error"),
                    )
                  }
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-2.5 py-1.5 text-[11px] font-semibold text-text hover:bg-[#293b55]"
                >
                  <ExternalLink size={13} />
                  Open
                </button>
                <button
                  type="button"
                  onClick={() =>
                    void exportStoredFile(preview.file.id)
                      .then((savedPath) =>
                        emitToast(`Saved to ${savedPath}`, "success"),
                      )
                      .catch((e) =>
                        emitToast(`Export failed: ${String(e)}`, "error"),
                      )
                  }
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[rgba(130,163,255,0.35)] bg-[#477ff5]/25 px-2.5 py-1.5 text-[11px] font-semibold text-[#cfe0ff] hover:bg-[#477ff5]/35"
                >
                  <Download size={13} />
                  Save to Downloads
                </button>
              </>
            )}
            <button
              type="button"
              onClick={onClose}
              className="cursor-pointer rounded-lg p-1.5 text-text-muted hover:bg-surface-hover hover:text-text"
              aria-label="Close preview"
            >
              <X size={15} />
            </button>
          </div>
        </div>

        <div className="min-h-[220px] flex-1 overflow-auto p-5">
          {loading ? (
            <div className="flex h-48 items-center justify-center gap-2 text-[13px] text-text-muted">
              <Loader2 size={16} className="animate-spin text-accent" />
              Loading file preview...
            </div>
          ) : error ? (
            <div className="rounded-xl border border-danger/30 bg-danger/10 p-4 text-[12.5px] text-[#ffb0ba]">
              {error}
            </div>
          ) : preview?.preview_kind === "image" && preview.data_url ? (
            <div className="flex flex-col items-center gap-3">
              <img
                src={preview.data_url}
                alt={preview.file.display_name}
                className="max-h-[62vh] max-w-full rounded-xl border border-border object-contain"
              />
            </div>
          ) : preview?.preview_kind === "html" && preview.text_preview ? (
            <div className="flex h-full flex-col gap-3">
              <div className="flex items-center justify-between gap-2">
                <div className="inline-flex rounded-lg border border-border bg-[#0a111f] p-0.5">
                  <button
                    type="button"
                    onClick={() => setHtmlViewMode("preview")}
                    className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                      htmlViewMode === "preview"
                        ? "bg-[rgba(110,151,255,0.2)] text-[#dbe6ff]"
                        : "text-text-muted hover:text-text"
                    }`}
                  >
                    <Eye size={12} />
                    Live Preview
                  </button>
                  <button
                    type="button"
                    onClick={() => setHtmlViewMode("source")}
                    className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                      htmlViewMode === "source"
                        ? "bg-[rgba(110,151,255,0.2)] text-[#dbe6ff]"
                        : "text-text-muted hover:text-text"
                    }`}
                  >
                    <Code2 size={12} />
                    Source Code
                  </button>
                </div>
                <span className="text-[11px] text-text-muted">
                  Sandboxed preview (scripts allowed, no host access)
                </span>
              </div>

              {htmlViewMode === "preview" ? (
                <iframe
                  title={preview.file.display_name}
                  sandbox="allow-scripts"
                  srcDoc={preview.text_preview}
                  className="h-[60vh] w-full rounded-xl border border-border bg-white"
                />
              ) : (
                <pre className="m-0 max-h-[60vh] overflow-auto whitespace-pre-wrap break-words rounded-xl border border-border bg-[#0a111f] p-4 font-mono text-[12px] leading-[1.6] text-[#d9e4f5] select-text">
                  {preview.text_preview}
                </pre>
              )}
            </div>
          ) : preview?.text_preview ? (
            <pre className="m-0 whitespace-pre-wrap break-words rounded-xl border border-border bg-[#0a111f] p-4 font-mono text-[12px] leading-[1.6] text-[#d9e4f5] select-text">
              {preview.text_preview}
            </pre>
          ) : (
            <div className="text-center text-[13px] text-text-muted">
              No inline preview available for this format. Use Open or Save to Downloads above.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
