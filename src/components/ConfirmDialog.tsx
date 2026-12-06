import { useEffect, useId, useRef } from "react";
import { AlertTriangle, X } from "lucide-react";

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  destructive?: boolean;
  loading?: boolean;
  error?: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}

// Dialog konfirmasi reusable dengan aksesibilitas keyboard dan manajemen fokus
export default function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  destructive = false,
  loading = false,
  error = "",
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const titleId = useId();
  const descriptionId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const cancelButtonRef = useRef<HTMLButtonElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  // Simpan fokus sebelumnya saat dibuka dan kembalikan saat ditutup
  useEffect(() => {
    if (open) {
      previousFocusRef.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;

      // Fokuskan tombol Cancel secara default untuk keamanan aksi destruktif
      const frame = requestAnimationFrame(() => {
        cancelButtonRef.current?.focus();
      });

      return () => cancelAnimationFrame(frame);
    }

    if (previousFocusRef.current) {
      previousFocusRef.current.focus();
      previousFocusRef.current = null;
    }
  }, [open]);

  // Tangani tombol Escape dan focus trap di dalam dialog
  useEffect(() => {
    if (!open) return;

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        if (!loading) {
          onCancel();
        }
        return;
      }

      if (event.key === "Tab" && dialogRef.current) {
        const focusable = Array.from(
          dialogRef.current.querySelectorAll<HTMLElement>(
            'button:not([disabled]), [href], input:not([disabled]), [tabindex]:not([tabindex="-1"])',
          ),
        );

        if (focusable.length === 0) return;

        const first = focusable[0];
        const last = focusable[focusable.length - 1];

        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [open, loading, onCancel]);

  if (!open) return null;

  return (
    <div
      className="fixed top-0 right-0 bottom-0 left-[var(--sidebar-offset,230px)] z-[1000] flex items-center justify-center bg-[rgba(5,8,16,0.68)] p-5 backdrop-blur-[8px]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !loading) {
          onCancel();
        }
      }}
    >
      <div
        ref={dialogRef}
        className="w-full max-w-[400px] rounded-[14px] border border-white/12 bg-[rgba(16,23,41,0.94)] p-5 text-text shadow-[0_24px_48px_rgba(0,0,0,0.5)]"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
      >
        <div className="flex items-start gap-3">
          <div
            className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] ${
              destructive
                ? "bg-[rgba(255,90,90,0.14)] text-[#ff7777]"
                : "bg-[rgba(110,160,255,0.14)] text-[#8ab4ff]"
            }`}
            aria-hidden="true"
          >
            <AlertTriangle size={18} />
          </div>

          <div className="min-w-0 flex-1">
            <h2
              id={titleId}
              className="m-0 mb-1.5 text-[15px] font-semibold text-text"
            >
              {title}
            </h2>
            <p
              id={descriptionId}
              className="m-0 text-[13px] leading-[1.5] text-text-secondary"
            >
              {description}
            </p>
          </div>

          <button
            type="button"
            className="flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-lg border-none bg-transparent text-text-secondary hover:enabled:bg-white/[0.08] hover:enabled:text-text focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[rgba(110,160,255,0.85)] disabled:cursor-not-allowed disabled:opacity-55"
            onClick={onCancel}
            disabled={loading}
            aria-label="Close dialog"
          >
            <X size={16} />
          </button>
        </div>

        {error && (
          <div
            className="mt-3 rounded-lg border border-[rgba(255,90,90,0.25)] bg-[rgba(255,90,90,0.12)] px-2.5 py-2 text-[12px] text-[#ff8a8a]"
            role="alert"
          >
            {error}
          </div>
        )}

        <div className="mt-[18px] flex justify-end gap-2.5">
          <button
            ref={cancelButtonRef}
            type="button"
            className="cursor-pointer rounded-lg border border-white/10 bg-white/[0.06] px-[14px] py-2 font-inherit text-[13px] font-medium text-text transition-all duration-200 hover:enabled:bg-white/[0.12] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[rgba(110,160,255,0.85)] disabled:cursor-not-allowed disabled:opacity-55"
            onClick={onCancel}
            disabled={loading}
          >
            {cancelLabel}
          </button>

          <button
            type="button"
            className={`cursor-pointer rounded-lg border px-[14px] py-2 font-inherit text-[13px] font-medium transition-all duration-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[rgba(110,160,255,0.85)] disabled:cursor-not-allowed disabled:opacity-55 ${
              destructive
                ? "border-transparent bg-[rgba(229,72,77,0.88)] text-white hover:enabled:bg-[rgba(229,72,77,1)]"
                : "border-[rgba(110,160,255,0.4)] bg-[rgba(110,160,255,0.22)] text-[#dbe8ff]"
            }`}
            onClick={() => void onConfirm()}
            disabled={loading}
          >
            {loading ? "Deleting..." : confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
