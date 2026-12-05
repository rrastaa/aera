import { useEffect, useState } from "react";
import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";

export type ToastType = "success" | "error" | "info";

interface ToastItem {
  id: string;
  message: string;
  type: ToastType;
}

const TOAST_EVENT = "aera-toast";

// Mengirim notifikasi pop-up fixed dari komponen mana pun
export function emitToast(message: string, type: ToastType = "info") {
  if (!message.trim()) return;
  window.dispatchEvent(
    new CustomEvent<Omit<ToastItem, "id">>(TOAST_EVENT, {
      detail: { message, type },
    }),
  );
}

// Container notifikasi pop-up fixed yang otomatis hilang setelah beberapa detik
export default function ToastNotice() {
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  useEffect(() => {
    function handleToast(event: Event) {
      const custom = event as CustomEvent<Omit<ToastItem, "id">>;
      if (!custom.detail?.message) return;

      const id = crypto.randomUUID();
      const item: ToastItem = {
        id,
        message: custom.detail.message,
        type: custom.detail.type ?? "info",
      };

      setToasts((prev) => [...prev.slice(-2), item]);

      window.setTimeout(() => {
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 3600);
    }

    window.addEventListener(TOAST_EVENT, handleToast);
    return () => window.removeEventListener(TOAST_EVENT, handleToast);
  }, []);

  if (toasts.length === 0) return null;

  return (
    <div
      className="pointer-events-none fixed right-6 bottom-6 z-[1200] flex max-w-[min(380px,calc(100vw-48px))] flex-col gap-2.5"
      role="region"
      aria-label="Notifications"
    >
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={`pointer-events-auto flex animate-toast-slide-in items-center gap-2.5 rounded-xl border bg-[#0d1628] px-[14px] py-3 text-[12.5px] leading-[1.45] text-text shadow-[0_18px_40px_rgba(2,6,16,0.72)] ${
            toast.type === "success"
              ? "border-[rgba(101,214,164,0.42)]"
              : toast.type === "error"
                ? "border-[rgba(255,125,141,0.45)]"
                : "border-[#2b3c5e]"
          }`}
          role="status"
          aria-live="polite"
        >
          <span
            className={`flex shrink-0 ${
              toast.type === "success"
                ? "text-success"
                : toast.type === "error"
                  ? "text-danger"
                  : "text-accent"
            }`}
            aria-hidden="true"
          >
            {toast.type === "success" ? (
              <CheckCircle2 size={17} />
            ) : toast.type === "error" ? (
              <AlertCircle size={17} />
            ) : (
              <Info size={17} />
            )}
          </span>
          <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
            {toast.message}
          </span>
          <button
            type="button"
            className="grid h-[22px] w-[22px] shrink-0 place-items-center rounded-[6px] border-none bg-transparent text-text-secondary hover:bg-white/[0.08] hover:text-text"
            onClick={() =>
              setToasts((prev) => prev.filter((t) => t.id !== toast.id))
            }
            aria-label="Dismiss notification"
          >
            <X size={14} />
          </button>
        </div>
      ))}
    </div>
  );
}
