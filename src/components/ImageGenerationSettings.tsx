import { useCallback, useEffect, useMemo, useState } from "react";
import { Image as ImageIcon, RefreshCw, Save, ShieldCheck, Sparkles } from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import { listProviderModels, type ModelCatalogEntry } from "../services/ai";
import {
  listProviderVariants,
  type AIProvider,
  type ProviderVariant,
} from "../services/secureStorage";
import {
  DEFAULT_IMAGE_GEN_SETTINGS,
  loadImageGenSettings,
  saveImageGenSettings,
  type ImageGenAspectRatio,
  type ImageGenMode,
  type ImageGenSettings,
} from "../services/imageGenSettings";

const PROVIDER_LABELS: Record<"openai" | "gemini" | "tokenmurah", string> = {
  openai: "OpenAI Direct",
  gemini: "Google Gemini",
  tokenmurah: "TokenMurah",
};

const FALLBACK_MODELS: Record<"openai" | "gemini" | "tokenmurah", string[]> = {
  openai: ["gpt-image-1", "dall-e-3", "dall-e-2"],
  gemini: [
    "imagen-4.0-generate-001",
    "imagen-3.0-generate-002",
    "gemini-2.5-flash-image",
    "gemini-2.0-flash-exp-image-generation",
  ],
  tokenmurah: ["gpt-image-1", "dall-e-3", "flux-pro", "imagen-3"],
};

function isLikelyImageModel(entry: ModelCatalogEntry): boolean {
  const caps = entry.capabilities as { image_generation?: boolean } | undefined;
  if (caps?.image_generation) return true;
  const lower = (entry.api_model_id || entry.id).toLowerCase();
  return (
    lower.includes("image") ||
    lower.includes("imagen") ||
    lower.includes("dall-e") ||
    lower.includes("flux") ||
    lower.includes("sdxl") ||
    lower.includes("stable-diffusion")
  );
}

export default function ImageGenerationSettings() {
  const [settings, setSettings] = useState<ImageGenSettings>(DEFAULT_IMAGE_GEN_SETTINGS);
  const [savedSnapshot, setSavedSnapshot] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  const [modelsByKey, setModelsByKey] = useState<Record<string, ModelCatalogEntry[]>>({});

  const loadModelsForProvider = useCallback(
    async (provider: AIProvider, variantId: string | null, forceRefresh = false) => {
      const key = `${provider}:${variantId ?? "default"}`;
      try {
        const res = await listProviderModels(provider, forceRefresh, variantId);
        setModelsByKey((prev) => ({ ...prev, [key]: res }));
      } catch {
        setModelsByKey((prev) => ({ ...prev, [key]: prev[key] ?? [] }));
      }
    },
    [],
  );

  useEffect(() => {
    let active = true;
    async function init() {
      setLoading(true);
      try {
        const [loaded, allVariants] = await Promise.all([
          loadImageGenSettings(),
          listProviderVariants().catch(() => [] as ProviderVariant[]),
        ]);
        if (!active) return;
        setSettings(loaded);
        setSavedSnapshot(JSON.stringify(loaded));
        setVariants(allVariants);
        void loadModelsForProvider(loaded.provider, loaded.variantId, false);
      } finally {
        if (active) setLoading(false);
      }
    }
    void init();
    return () => {
      active = false;
    };
  }, [loadModelsForProvider]);

  useEffect(() => {
    if (loading) return;
    void loadModelsForProvider(settings.provider, settings.variantId, false);
  }, [loading, settings.provider, settings.variantId, loadModelsForProvider]);

  const providerVariants = useMemo(
    () => variants.filter((v) => v.provider_id === settings.provider && v.enabled),
    [variants, settings.provider],
  );

  const catalogKey = `${settings.provider}:${settings.variantId ?? "default"}`;
  const catalogModels = modelsByKey[catalogKey] ?? [];

  const modelOptions = useMemo(() => {
    const seen = new Set<string>();
    const imageModels = catalogModels.filter(isLikelyImageModel);
    const otherModels = catalogModels.filter((m) => !isLikelyImageModel(m));
    const opts: { value: string; label: string }[] = [
      { value: "", label: "Auto-select best image model for this provider" },
    ];

    for (const m of imageModels) {
      const id = m.api_model_id || m.id;
      if (seen.has(id)) continue;
      seen.add(id);
      opts.push({
        value: id,
        label: m.display_name && m.display_name !== id ? `${m.display_name} (${id})` : id,
      });
    }

    for (const fallbackId of FALLBACK_MODELS[settings.provider]) {
      if (!seen.has(fallbackId)) {
        seen.add(fallbackId);
        opts.push({ value: fallbackId, label: `${fallbackId} (preset)` });
      }
    }

    // Include remaining catalog models below in case a proxy exposes an image model with an unusual name
    for (const m of otherModels.slice(0, 40)) {
      const id = m.api_model_id || m.id;
      if (seen.has(id)) continue;
      seen.add(id);
      opts.push({
        value: id,
        label: `${m.display_name || id} (other)`,
      });
    }

    if (settings.model && !seen.has(settings.model)) {
      opts.splice(1, 0, { value: settings.model, label: settings.model });
    }

    return opts;
  }, [catalogModels, settings.provider, settings.model]);

  const isDirty = JSON.stringify(settings) !== savedSnapshot;

  async function handleRefreshCatalog() {
    setRefreshing(true);
    try {
      await loadModelsForProvider(settings.provider, settings.variantId, true);
      emitToast(`Refreshed ${PROVIDER_LABELS[settings.provider]} model catalog.`, "success");
    } finally {
      setRefreshing(false);
    }
  }

  async function handleSave() {
    setSaving(true);
    try {
      const saved = await saveImageGenSettings(settings);
      setSettings(saved);
      setSavedSnapshot(JSON.stringify(saved));
      emitToast("Image Generation settings saved.", "success");
    } catch (err) {
      emitToast(`Failed to save Image Generation settings: ${String(err)}`, "error");
    } finally {
      setSaving(false);
    }
  }

  if (loading) {
    return (
      <div className="py-6 text-center text-[13px] text-text-muted">
        Loading Image Generation settings...
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      {/* Mode & Provider/Model Selection */}
      <div className="rounded-[14px] border border-border bg-white/[0.02] p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <ImageIcon size={15} className="text-accent" />
            <h4 className="m-0 text-[13.5px] font-semibold text-text">
              Image Generation Model
            </h4>
          </div>
          {settings.mode === "custom" && (
            <button
              type="button"
              disabled={refreshing}
              onClick={() => void handleRefreshCatalog()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11.5px] font-medium text-text-secondary hover:bg-white/[0.08] hover:text-text disabled:opacity-50"
              title="Refresh models from selected provider"
            >
              <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} />
              Refresh Models
            </button>
          )}
        </div>

        <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-text">
              Model Selection Mode
            </label>
            <SolidSelect
              id="ig-mode"
              value={settings.mode}
              options={[
                { value: "auto", label: "Auto (OpenAI → Gemini → TokenMurah)" },
                { value: "custom", label: "Custom Provider & Model" },
              ]}
              onChange={(val) =>
                setSettings((prev) => ({ ...prev, mode: val as ImageGenMode }))
              }
            />
            <span className="text-[11px] text-text-muted">
              {settings.mode === "auto"
                ? "Otomatis memilih model gambar terbaik dari provider aktifmu."
                : "Gunakan provider, varian key, dan model gambar tertentu pilihanmu."}
            </span>
          </div>

          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-text">
              Default Aspect Ratio
            </label>
            <SolidSelect
              id="ig-aspect-ratio"
              value={settings.defaultAspectRatio}
              options={[
                { value: "auto", label: "Auto (Follow AI / prompt)" },
                { value: "1:1", label: "1:1 — Square" },
                { value: "16:9", label: "16:9 — Landscape / Widescreen" },
                { value: "9:16", label: "9:16 — Portrait / Story" },
                { value: "4:3", label: "4:3 — Standard Landscape" },
                { value: "3:4", label: "3:4 — Standard Portrait" },
              ]}
              onChange={(val) =>
                setSettings((prev) => ({
                  ...prev,
                  defaultAspectRatio: val as ImageGenAspectRatio,
                }))
              }
            />
            <span className="text-[11px] text-text-muted">
              Dipakai otomatis jika prompt tidak menyebutkan rasio gambar.
            </span>
          </div>
        </div>

        {settings.mode === "custom" && (
          <div className="mt-3.5 grid grid-cols-1 gap-3.5 border-t border-border/60 pt-3.5 sm:grid-cols-2">
            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">Provider</label>
              <SolidSelect
                id="ig-provider"
                value={settings.provider}
                options={[
                  { value: "openai", label: "OpenAI Direct" },
                  { value: "gemini", label: "Google Gemini" },
                  { value: "tokenmurah", label: "TokenMurah" },
                ]}
                onChange={(val) => {
                  const nextProv = val as "openai" | "gemini" | "tokenmurah";
                  const firstVar = variants.find(
                    (v) => v.provider_id === nextProv && v.enabled,
                  );
                  setSettings((prev) => ({
                    ...prev,
                    provider: nextProv,
                    variantId: firstVar ? firstVar.id : null,
                    model: "",
                  }));
                }}
              />
            </div>

            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                API Key Variant
              </label>
              <SolidSelect
                id="ig-variant"
                value={settings.variantId ?? ""}
                options={[
                  { value: "", label: "Default active variant" },
                  ...providerVariants.map((v) => ({
                    value: v.id,
                    label: v.name || v.id,
                  })),
                ]}
                onChange={(val) =>
                  setSettings((prev) => ({
                    ...prev,
                    variantId: val || null,
                  }))
                }
              />
            </div>

            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                Image Model (Catalog)
              </label>
              <SolidSelect
                id="ig-model"
                value={settings.model}
                options={modelOptions}
                onChange={(val) =>
                  setSettings((prev) => ({ ...prev, model: val }))
                }
              />
            </div>

            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-text">
                Custom Model ID (Optional Override)
              </label>
              <input
                type="text"
                value={settings.customModel}
                onChange={(e) =>
                  setSettings((prev) => ({ ...prev, customModel: e.target.value }))
                }
                placeholder="e.g. gpt-image-1, flux-1.1-pro, imagen-4..."
                autoComplete="off"
                spellCheck={false}
                className="w-full rounded-xl border border-border bg-bg/60 px-3 py-2 text-[12.5px] text-text outline-none placeholder:text-text-muted/60 focus:border-accent"
              />
              <span className="text-[11px] text-text-muted">
                Jika diisi, ID ini meng-override pilihan dropdown di sebelah kiri (berguna untuk model proxy baru).
              </span>
            </div>
          </div>
        )}

        {/* Auto-fallback toggle */}
        <label className="mt-3.5 flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-border/70 bg-bg/40 px-3 py-2.5">
          <div className="flex items-center gap-2">
            <ShieldCheck size={14} className="shrink-0 text-accent" />
            <div>
              <div className="text-[12.5px] font-medium text-text">
                Auto-fallback to another active provider if generation fails
              </div>
              <div className="text-[11px] text-text-muted">
                Jika model utama error / kuota habis, otomatis coba provider gambar aktif lainnya.
              </div>
            </div>
          </div>
          <input
            type="checkbox"
            checked={settings.autoFallback}
            onChange={(e) =>
              setSettings((prev) => ({ ...prev, autoFallback: e.target.checked }))
            }
            className="h-4 w-4 accent-[var(--color-accent)]"
          />
        </label>
      </div>

      {/* Save Footer */}
      <div className="flex items-center justify-between gap-3 pt-1">
        <div className="flex items-center gap-1.5 text-[11.5px] text-text-muted">
          <Sparkles size={13} className="text-accent" />
          <span>
            {settings.mode === "custom"
              ? `Active: ${PROVIDER_LABELS[settings.provider]} · ${
                  settings.customModel.trim() || settings.model || "Auto model"
                }`
              : "Active: Auto-route across configured providers"}
          </span>
        </div>

        <button
          type="button"
          disabled={!isDirty || saving}
          onClick={() => void handleSave()}
          className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border-none bg-[#527ff0] px-4 py-2 text-[12.5px] font-semibold text-white transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
        >
          <Save size={14} />
          {saving ? "Saving..." : "Save Image Settings"}
        </button>
      </div>
    </div>
  );
}
