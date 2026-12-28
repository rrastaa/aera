import { useEffect, useState } from "react";
import {
  CheckCircle2,
  ExternalLink,
  Monitor,
  Plus,
  RotateCcw,
  ScanEye,
  ShieldAlert,
  Trash2,
} from "lucide-react";
import {
  DEFAULT_QUICK_ACTIONS,
  SHORTCUT_PRESETS,
  formatShortcutDisplay,
  loadScreenVisionSettings,
  saveScreenVisionSettings,
  type ScreenCaptureMode,
  type ScreenQualityDimension,
  type ScreenVisionQuickAction,
  type ScreenVisionSettings as ScreenVisionSettingsState,
} from "../services/screenVisionSettings";
import {
  checkScreenVisionPermission,
  openScreenVisionSettings,
  requestScreenVisionPermission,
  updateScreenVisionShortcut,
} from "../services/screenVision";
import ModelVariantPicker from "./ModelVariantPicker";

export default function ScreenVisionSettings() {
  const [settings, setSettings] = useState<ScreenVisionSettingsState>(() =>
    loadScreenVisionSettings(),
  );
  const [hasPermission, setHasPermission] = useState<boolean | null>(null);
  const [shortcutStatus, setShortcutStatus] = useState<string | null>(null);
  const [newLabel, setNewLabel] = useState("");
  const [newPrompt, setNewPrompt] = useState("");

  useEffect(() => {
    void checkScreenVisionPermission()
      .then(setHasPermission)
      .catch(() => setHasPermission(null));
  }, []);

  const persist = (next: ScreenVisionSettingsState) => {
    setSettings(next);
    saveScreenVisionSettings(next);
  };

  const applyShortcut = async (nextShortcut: string, enabled: boolean) => {
    setShortcutStatus(null);
    const effective = enabled ? nextShortcut : "";
    try {
      await updateScreenVisionShortcut(effective || null);
      setShortcutStatus(
        effective
          ? `Shortcut aktif: ${formatShortcutDisplay(effective)}`
          : "Global shortcut dinonaktifkan",
      );
    } catch (err) {
      setShortcutStatus(`Gagal set shortcut: ${String(err)}`);
    }
  };

  const handleToggleEnabled = () => {
    const next = { ...settings, enabled: !settings.enabled };
    persist(next);
    void applyShortcut(next.shortcut, next.enabled);
  };

  const handleShortcutChange = (val: string) => {
    const next = { ...settings, shortcut: val };
    persist(next);
    void applyShortcut(val, next.enabled);
  };

  const handleToggleAction = (id: string) => {
    persist({
      ...settings,
      quickActions: settings.quickActions.map((a) =>
        a.id === id ? { ...a, enabled: !a.enabled } : a,
      ),
    });
  };

  const handleDeleteAction = (id: string) => {
    persist({
      ...settings,
      quickActions: settings.quickActions.filter((a) => a.id !== id),
    });
  };

  const handleAddAction = () => {
    const label = newLabel.trim();
    const prompt = newPrompt.trim();
    if (!label || !prompt) return;
    const item: ScreenVisionQuickAction = {
      id: `custom-${Date.now()}`,
      label,
      prompt,
      enabled: true,
    };
    persist({
      ...settings,
      quickActions: [...settings.quickActions, item],
    });
    setNewLabel("");
    setNewPrompt("");
  };

  const handleResetQuickActions = () => {
    persist({
      ...settings,
      quickActions: DEFAULT_QUICK_ACTIONS,
    });
  };

  return (
    <section className="rounded-[18px] border border-border bg-card/85 p-5 shadow-sm">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div className="flex items-start gap-3">
          <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-accent/35 bg-accent/15 text-accent">
            <ScanEye size={19} />
          </div>
          <div>
            <h3 className="m-0 text-[15px] font-semibold text-text">Screen Vision (macOS)</h3>
            <p className="mt-0.5 text-[12px] text-text-muted">
              Tangkap layar (Pilih Area / Layar Penuh) dari Floating Bar, Minimized Bar, Desktop Chat, atau Global Shortcut.
            </p>
          </div>
        </div>

        <button
          type="button"
          onClick={handleToggleEnabled}
          className={`inline-flex cursor-pointer items-center gap-2 rounded-full border px-3 py-1 text-[11.5px] font-semibold transition ${
            settings.enabled
              ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
              : "border-border bg-white/[0.04] text-text-muted"
          }`}
        >
          <span
            className={`h-2 w-2 rounded-full ${
              settings.enabled ? "bg-emerald-400" : "bg-text-muted"
            }`}
          />
          <span>{settings.enabled ? "Aktif" : "Nonaktif"}</span>
        </button>
      </div>

      {/* macOS Screen Recording Permission Row */}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-border bg-elevated/70 px-3.5 py-2.5">
        <div className="flex items-center gap-2 text-[12px]">
          {hasPermission ? (
            <>
              <CheckCircle2 size={15} className="text-emerald-400" />
              <span className="text-text">Izin macOS Screen Recording aktif</span>
            </>
          ) : (
            <>
              <ShieldAlert size={15} className="text-amber-400" />
              <span className="text-text-secondary">
                Izin macOS Screen Recording belum terdeteksi
              </span>
            </>
          )}
        </div>
        <div className="flex items-center gap-2">
          {!hasPermission && (
            <button
              type="button"
              onClick={() =>
                void requestScreenVisionPermission().then((ok) => setHasPermission(ok))
              }
              className="cursor-pointer rounded-lg border border-accent/40 bg-accent/15 px-2.5 py-1 text-[11.5px] font-medium text-accent hover:bg-accent/25"
            >
              Minta Izin
            </button>
          )}
          <button
            type="button"
            onClick={() => void openScreenVisionSettings()}
            className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-white/[0.05] px-2.5 py-1 text-[11.5px] font-medium text-text-secondary hover:bg-white/[0.1] hover:text-text"
          >
            <ExternalLink size={12} />
            <span>System Settings</span>
          </button>
        </div>
      </div>

      {/* Shortcut, Default Mode & Image Quality */}
      <div className="grid grid-cols-1 gap-3.5 md:grid-cols-3">
        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Global Shortcut
          </label>
          <select
            value={settings.shortcut}
            disabled={!settings.enabled}
            onChange={(e) => handleShortcutChange(e.target.value)}
            className="rounded-xl border border-border bg-elevated px-3 py-2 text-[12.5px] text-text outline-none focus:border-accent disabled:opacity-50"
          >
            {SHORTCUT_PRESETS.map((p) => (
              <option key={p.value || "none"} value={p.value}>
                {p.label}
              </option>
            ))}
          </select>
          {shortcutStatus && (
            <span className="text-[10.5px] text-text-muted">{shortcutStatus}</span>
          )}
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Mode Default Shortcut
          </label>
          <div className="grid grid-cols-2 gap-1.5 rounded-xl border border-border bg-elevated p-1">
            {(
              [
                { id: "area" as ScreenCaptureMode, label: "Pilih Area" },
                { id: "fullscreen" as ScreenCaptureMode, label: "Layar Penuh" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                type="button"
                disabled={!settings.enabled}
                onClick={() => persist({ ...settings, defaultMode: opt.id })}
                className={`cursor-pointer rounded-lg px-2.5 py-1.5 text-[12px] font-medium transition ${
                  settings.defaultMode === opt.id
                    ? "bg-accent text-white"
                    : "text-text-secondary hover:text-text"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[11.5px] font-semibold text-text-secondary">
            Kualitas & Resolusi Gambar
          </label>
          <div className="grid grid-cols-3 gap-1 rounded-xl border border-border bg-elevated p-1">
            {(
              [
                { val: 1280 as ScreenQualityDimension, label: "Cepat" },
                { val: 1600 as ScreenQualityDimension, label: "Seimbang" },
                { val: 2400 as ScreenQualityDimension, label: "Tajam" },
              ] as const
            ).map((q) => (
              <button
                key={q.val}
                type="button"
                disabled={!settings.enabled}
                onClick={() => persist({ ...settings, maxDimensionPx: q.val })}
                className={`cursor-pointer rounded-lg px-2 py-1.5 text-[11.5px] font-medium transition ${
                  settings.maxDimensionPx === q.val
                    ? "bg-accent text-white"
                    : "text-text-secondary hover:text-text"
                }`}
                title={`Maks. sisi terpanjang ${q.val}px`}
              >
                {q.label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* Quick Action Chips Editor */}
      <div className="mt-4 border-t border-border pt-4">
        <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor size={14} className="text-accent" />
            <span className="text-[12.5px] font-semibold text-text">
              Quick Action Chips (1-Klik Setelah Jepret)
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() =>
                persist({ ...settings, showQuickActions: !settings.showQuickActions })
              }
              className={`cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-semibold ${
                settings.showQuickActions
                  ? "border-accent/40 bg-accent/15 text-accent"
                  : "border-border bg-white/[0.04] text-text-muted"
              }`}
            >
              {settings.showQuickActions ? "Tampilkan Chips: ON" : "Tampilkan Chips: OFF"}
            </button>
            <button
              type="button"
              onClick={handleResetQuickActions}
              className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-white/[0.04] px-2 py-1 text-[11px] text-text-muted hover:text-text"
              title="Reset Quick Actions ke bawaan"
            >
              <RotateCcw size={11} />
              <span>Reset</span>
            </button>
          </div>
        </div>

        <div className="space-y-2">
          {settings.quickActions.map((action) => (
            <div
              key={action.id}
              className="flex items-center justify-between gap-2.5 rounded-xl border border-border bg-elevated/60 px-3 py-2"
            >
              <label className="flex min-w-0 flex-1 cursor-pointer items-start gap-2.5">
                <input
                  type="checkbox"
                  checked={action.enabled}
                  onChange={() => handleToggleAction(action.id)}
                  className="mt-0.5 accent-accent"
                />
                <div className="min-w-0">
                  <div className="text-[12px] font-semibold text-text">{action.label}</div>
                  <div className="truncate text-[11px] text-text-muted">{action.prompt}</div>
                </div>
              </label>
              <button
                type="button"
                onClick={() => handleDeleteAction(action.id)}
                className="cursor-pointer rounded-md p-1 text-text-muted hover:bg-danger/15 hover:text-danger"
                title="Hapus chip"
              >
                <Trash2 size={13} />
              </button>
            </div>
          ))}
        </div>

        <div className="mt-2.5 grid grid-cols-1 gap-2 sm:grid-cols-[160px_1fr_auto]">
          <input
            type="text"
            value={newLabel}
            onChange={(e) => setNewLabel(e.target.value)}
            placeholder="Label chip baru..."
            className="rounded-xl border border-border bg-elevated px-3 py-1.5 text-[12px] text-text placeholder:text-text-muted outline-none focus:border-accent"
          />
          <input
            type="text"
            value={newPrompt}
            onChange={(e) => setNewPrompt(e.target.value)}
            placeholder="Prompt otomatis saat chip diklik..."
            className="rounded-xl border border-border bg-elevated px-3 py-1.5 text-[12px] text-text placeholder:text-text-muted outline-none focus:border-accent"
          />
          <button
            type="button"
            disabled={!newLabel.trim() || !newPrompt.trim()}
            onClick={handleAddAction}
            className="inline-flex cursor-pointer items-center justify-center gap-1 rounded-xl bg-accent px-3 py-1.5 text-[12px] font-semibold text-white hover:opacity-90 disabled:opacity-40"
          >
            <Plus size={13} />
            <span>Tambah</span>
          </button>
        </div>
      </div>
      {/* Optional Vision Model Picker */}
      <div className="mt-4 border-t border-border pt-4">
        <ModelVariantPicker
          label="Model AI Pilihan untuk Screen Vision"
          helperText="Tentukan provider & model multimodal pilihanmu untuk analisis tangkapan layar, atau biarkan mengikuti routing Chat default."
          value={settings.modelOverride}
          disabled={!settings.enabled}
          onChange={(nextModel) => persist({ ...settings, modelOverride: nextModel })}
        />
      </div>
    </section>
  );
}
