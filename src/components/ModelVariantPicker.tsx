import { useCallback, useEffect, useMemo, useState } from "react";
import { Cpu, RefreshCw } from "lucide-react";
import { listProviderModels, type ModelCatalogEntry } from "../services/ai";
import {
  listProviderVariants,
  type AIProvider,
  type ProviderVariant,
} from "../services/secureStorage";

export interface ModelOverrideSelection {
  provider: string; // "" = Follow Default Chat Routing
  variantId: string | null;
  model: string;
}

export const DEFAULT_MODEL_OVERRIDE: ModelOverrideSelection = {
  provider: "",
  variantId: null,
  model: "",
};

const PROVIDER_DISPLAY: Record<string, string> = {
  openai: "OpenAI",
  gemini: "Google Gemini",
  tokenmurah: "TokenMurah",
  anthropic: "Anthropic",
  ollama: "Ollama (Local)",
  openrouter: "OpenRouter",
};

interface ModelVariantPickerProps {
  label?: string;
  helperText?: string;
  value: ModelOverrideSelection;
  onChange: (next: ModelOverrideSelection) => void;
  disabled?: boolean;
}

export default function ModelVariantPicker({
  label = "Model AI Khusus",
  helperText = "Pilih provider, variant, dan model sendiri — atau biarkan kosong untuk mengikuti routing Chat default.",
  value,
  onChange,
  disabled = false,
}: ModelVariantPickerProps) {
  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  const [models, setModels] = useState<ModelCatalogEntry[]>([]);
  const [loadingModels, setLoadingModels] = useState(false);

  useEffect(() => {
    let active = true;
    void listProviderVariants()
      .then((res) => {
        if (active) setVariants(res.filter((v) => v.enabled));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const fetchModels = useCallback(
    async (provider: string, variantId: string | null, forceRefresh = false) => {
      if (!provider) {
        setModels([]);
        return;
      }
      setLoadingModels(true);
      try {
        const res = await listProviderModels(
          provider as AIProvider,
          forceRefresh,
          variantId,
        );
        setModels(res);
      } catch {
        setModels([]);
      } finally {
        setLoadingModels(false);
      }
    },
    [],
  );

  useEffect(() => {
    void fetchModels(value.provider, value.variantId, false);
  }, [value.provider, value.variantId, fetchModels]);

  // Unique available providers from configured variants
  const availableProviders = useMemo(() => {
    const set = new Set<string>();
    for (const v of variants) set.add(v.provider_id);
    if (value.provider) set.add(value.provider);
    return Array.from(set);
  }, [variants, value.provider]);

  const matchingVariants = useMemo(
    () => variants.filter((v) => v.provider_id === value.provider),
    [variants, value.provider],
  );

  const isCustomModel =
    Boolean(value.model) &&
    !models.some((m) => (m.api_model_id || m.id) === value.model);

  return (
    <div className="rounded-xl border border-border bg-elevated/55 p-3.5">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[12px] font-semibold text-text">
          <Cpu size={14} className="text-accent" />
          <span>{label}</span>
        </div>
        {value.provider && (
          <button
            type="button"
            disabled={disabled || loadingModels}
            onClick={() => void fetchModels(value.provider, value.variantId, true)}
            className="inline-flex cursor-pointer items-center gap-1 rounded-md border border-border bg-white/[0.04] px-2 py-0.5 text-[10.5px] text-text-secondary hover:text-text disabled:opacity-40"
            title="Refresh daftar model dari provider"
          >
            <RefreshCw size={10} className={loadingModels ? "animate-spin" : ""} />
            <span>Refresh Model</span>
          </button>
        )}
      </div>

      <p className="mt-0 mb-2.5 text-[11px] text-text-muted">{helperText}</p>

      <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
        {/* Provider */}
        <div className="flex flex-col gap-1">
          <span className="text-[10.5px] font-semibold text-text-secondary">Provider</span>
          <select
            disabled={disabled}
            value={value.provider}
            onChange={(e) => {
              const nextProv = e.target.value;
              const firstVar = variants.find((v) => v.provider_id === nextProv);
              onChange({
                provider: nextProv,
                variantId: firstVar ? firstVar.id : null,
                model: "",
              });
            }}
            className="rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[12px] text-text outline-none focus:border-accent disabled:opacity-50"
          >
            <option value="">Ikuti Routing Chat Default</option>
            {availableProviders.map((pid) => (
              <option key={pid} value={pid}>
                {PROVIDER_DISPLAY[pid] || pid}
              </option>
            ))}
          </select>
        </div>

        {/* Variant */}
        <div className="flex flex-col gap-1">
          <span className="text-[10.5px] font-semibold text-text-secondary">Variant / Akun</span>
          <select
            disabled={disabled || !value.provider || matchingVariants.length === 0}
            value={value.variantId ?? ""}
            onChange={(e) =>
              onChange({
                ...value,
                variantId: e.target.value || null,
              })
            }
            className="rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[12px] text-text outline-none focus:border-accent disabled:opacity-50"
          >
            {matchingVariants.length === 0 ? (
              <option value="">Default</option>
            ) : (
              matchingVariants.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name || v.provider_id}
                </option>
              ))
            )}
          </select>
        </div>

        {/* Model */}
        <div className="flex flex-col gap-1">
          <span className="text-[10.5px] font-semibold text-text-secondary">Model</span>
          <select
            disabled={disabled || !value.provider}
            value={isCustomModel ? "__custom__" : value.model}
            onChange={(e) => {
              const v = e.target.value;
              if (v === "__custom__") return;
              onChange({ ...value, model: v });
            }}
            className="rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[12px] text-text outline-none focus:border-accent disabled:opacity-50"
          >
            <option value="">
              {loadingModels ? "Memuat model..." : "Default model provider"}
            </option>
            {models.map((m) => {
              const id = m.api_model_id || m.id;
              return (
                <option key={id} value={id}>
                  {m.display_name && m.display_name !== id ? `${m.display_name} (${id})` : id}
                </option>
              );
            })}
            {isCustomModel && <option value="__custom__">Custom: {value.model}</option>}
          </select>
        </div>
      </div>

      {/* Optional direct custom model ID input when provider is selected */}
      {value.provider && (
        <div className="mt-2">
          <input
            type="text"
            disabled={disabled}
            value={value.model}
            onChange={(e) => onChange({ ...value, model: e.target.value })}
            placeholder="Atau ketik langsung model ID custom (mis. c/gemini-3.5-flash, gpt-4o)..."
            className="w-full rounded-lg border border-border bg-elevated px-2.5 py-1.5 text-[11.5px] text-text placeholder:text-text-muted outline-none focus:border-accent disabled:opacity-50"
          />
        </div>
      )}
    </div>
  );
}
