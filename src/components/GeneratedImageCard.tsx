import { useEffect, useState } from "react";
import { Download, ExternalLink, Eye, Image as ImageIcon, Loader2 } from "lucide-react";
import {
  exportStoredFile,
  formatFileSize,
  getFilePreview,
  openStoredFile,
  type FileRecord,
} from "../services/files";
import { emitToast } from "./ToastNotice";

interface GeneratedImageCardProps {
  file: FileRecord;
  onPreview: (fileId: string) => void;
}

export default function GeneratedImageCard({
  file,
  onPreview,
}: GeneratedImageCardProps) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    void getFilePreview(file.id)
      .then((res) => {
        if (!cancelled && res.data_url) {
          setDataUrl(res.data_url);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [file.id]);

  return (
    <div className="overflow-hidden rounded-2xl border border-[#2b426b] bg-[#0e192e]">
      <button
        type="button"
        onClick={() => onPreview(file.id)}
        className="group relative flex w-full cursor-pointer items-center justify-center bg-[#09101f] p-2 text-left focus-visible:outline-none"
        title="Click to inspect full image"
      >
        {loading ? (
          <div className="flex h-48 w-full items-center justify-center gap-2 text-[12px] text-text-muted">
            <Loader2 size={16} className="animate-spin text-accent" />
            Loading generated image...
          </div>
        ) : dataUrl ? (
          <img
            src={dataUrl}
            alt={file.display_name}
            className="max-h-[360px] w-full rounded-xl object-contain transition-transform duration-200 group-hover:scale-[1.01]"
          />
        ) : (
          <div className="flex h-36 w-full items-center justify-center gap-2 text-[12px] text-text-muted">
            <ImageIcon size={16} />
            Image ready
          </div>
        )}
      </button>

      <div className="flex flex-wrap items-center justify-between gap-2.5 border-t border-border px-3.5 py-2.5">
        <div className="min-w-0">
          <div className="truncate text-[12.5px] font-semibold text-text">
            {file.display_name}
          </div>
          <div className="flex flex-wrap items-center gap-1.5 text-[10.5px] text-text-muted">
            <span className="rounded bg-[#1a2945] px-1.5 py-0.5 font-semibold text-[#7ee3b7] uppercase">
              {file.extension}
            </span>
            <span>{formatFileSize(file.size_bytes)}</span>
            {file.image_width != null && file.image_height != null && (
              <span>
                · {file.image_width}×{file.image_height}
              </span>
            )}
            {file.summary_text && <span className="truncate">· {file.summary_text}</span>}
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => onPreview(file.id)}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-surface px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-surface-hover hover:text-text"
          >
            <Eye size={12} />
            Zoom
          </button>
          <button
            type="button"
            onClick={() =>
              void openStoredFile(file.id).catch((e) =>
                emitToast(`Open failed: ${String(e)}`, "error"),
              )
            }
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-surface px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-surface-hover hover:text-text"
          >
            <ExternalLink size={12} />
            Open
          </button>
          <button
            type="button"
            onClick={() =>
              void exportStoredFile(file.id)
                .then((savedPath) => emitToast(`Saved to ${savedPath}`, "success"))
                .catch((e) => emitToast(`Save failed: ${String(e)}`, "error"))
            }
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-[rgba(130,163,255,0.35)] bg-[#477ff5]/20 px-2.5 py-1 text-[11px] font-semibold text-[#cfe0ff] hover:bg-[#477ff5]/30"
          >
            <Download size={12} />
            Save
          </button>
        </div>
      </div>
    </div>
  );
}
