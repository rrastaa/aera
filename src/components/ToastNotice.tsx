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
    <div className="toast-stack" role="region" aria-label="Notifications">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={`toast-popup ${toast.type}`}
          role="status"
          aria-live="polite"
        >
          <span className="toast-popup-icon" aria-hidden="true">
            {toast.type === "success" ? (
              <CheckCircle2 size={17} />
            ) : toast.type === "error" ? (
              <AlertCircle size={17} />
            ) : (
              <Info size={17} />
            )}
          </span>
          <span className="toast-popup-message">{toast.message}</span>
          <button
            type="button"
            className="toast-popup-close"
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
