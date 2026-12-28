import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Boxes,
  Check,
  Copy,
  RefreshCw,
  Search,
  ShieldCheck,
  X,
} from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  listProviderModels,
  listUnifiedModelCatalog,
  type ModelCatalogEntry,
} from "../services/ai";
import {
  listProviderVariants,
  type AIProvider,
  type ProviderVariant,
} from "../services/secureStorage";

const providerLabels: Record<AIProvider, string> = {
  tokenmurah: "TokenMurah",
  openai: "OpenAI Direct",
  gemini: "Google Gemini",
  custom: "Custom (OpenAI-Compatible)",
};

const orderedProviders: AIProvider[] = ["tokenmurah", "openai", "gemini", "custom"];

function formatContextWindow(tokens?: number): string | null {
  if (!tokens) return null;
  if (tokens >= 1_000_000) {
    return `${(tokens / 1_000_000).toFixed(0)}M ctx`;
  }
  if (tokens >= 1_000) {
    return `${Math.round(tokens / 1_000)}K ctx`;
  }
  return `${tokens} ctx`;
}

export default function ModelCatalogSettings() {
  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  const [models, setModels] = useState<ModelCatalogEntry[]>([]);
  const [selectedProvider, setSelectedProvider] = useState<string>("all");
  const [selectedVariantId, setSelectedVariantId] = useState<string>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [verifiedOnly, setVerifiedOnly] = useState(false);

  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const loadCatalog = useCallback(
    async (providerFilter: string, variantFilter: string) => {
      try {
        const variantList = await listProviderVariants();
        setVariants(variantList);

        if (
          variantFilter !== "all" &&
          !variantList.some((v) => v.id === variantFilter)
        ) {
          setSelectedVariantId("all");
        }

        const activeVariant =
          variantFilter !== "all"
            ? variantList.find((v) => v.id === variantFilter)
            : undefined;

        if (activeVariant) {
          const entries = await listProviderModels(
            activeVariant.provider_id,
            false,
            activeVariant.id,
          );
          setModels(entries);
        } else if (providerFilter !== "all") {
          const entries = await listUnifiedModelCatalog();
          setModels(entries.filter((m) => m.provider === providerFilter));
        } else {
          const entries = await listUnifiedModelCatalog();
          setModels(entries);
        }
      } catch (error) {
        emitToast(
          `Failed to load model catalog: ${String(error)}`,
          "error",
        );
      } finally {
        setLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    void loadCatalog(selectedProvider, selectedVariantId);
  }, [loadCatalog, selectedProvider, selectedVariantId]);

  useEffect(() => {
    const syncHandler = () => {
      void loadCatalog(selectedProvider, selectedVariantId);
    };
    window.addEventListener("aera:credentials-updated", syncHandler);
    window.addEventListener("aera:catalog-updated", syncHandler);
    return () => {
      window.removeEventListener("aera:credentials-updated", syncHandler);
      window.removeEventListener("aera:catalog-updated", syncHandler);
    };
  }, [loadCatalog, selectedProvider, selectedVariantId]);

  const variantOptions = useMemo(() => {
    const scoped =
      selectedProvider === "all"
        ? variants
        : variants.filter((v) => v.provider_id === selectedProvider);

    return scoped.map((v) => ({
      value: v.id,
      label: `${v.name} · ${providerLabels[v.provider_id]}${
        !v.enabled ? " (Disabled)" : !v.configured ? " (Missing Key)" : ""
      }`,
    }));
  }, [variants, selectedProvider]);

  const activeRefreshTargets = useMemo(() => {
    if (selectedVariantId !== "all") {
      const target = variants.find((v) => v.id === selectedVariantId);
      return target && target.configured ? [target] : [];
    }
    return variants.filter(
      (v) =>
        v.enabled &&
        v.configured &&
        (selectedProvider === "all" || v.provider_id === selectedProvider),
    );
  }, [variants, selectedProvider, selectedVariantId]);

  async function handleRefresh() {
    if (activeRefreshTargets.length === 0) {
      emitToast(
        "Configure an active provider variant with an API key first to refresh live models.",
        "info",
      );
      return;
    }

    setRefreshing(true);
    try {
      const results = await Promise.allSettled(
        activeRefreshTargets.map((v) =>
          listProviderModels(v.provider_id, true, v.id),
        ),
      );

      await loadCatalog(selectedProvider, selectedVariantId);
      window.dispatchEvent(new CustomEvent("aera:catalog-updated"));

      const succeeded = results.filter((r) => r.status === "fulfilled").length;
      const failed = results.filter(
        (r): r is PromiseRejectedResult => r.status === "rejected",
      );

      if (succeeded > 0 && failed.length === 0) {
        emitToast(
          `Loaded live models from ${succeeded} variant${succeeded > 1 ? "s" : ""}.`,
          "success",
        );
      } else if (succeeded > 0 && failed.length > 0) {
        emitToast(
          `Loaded ${succeeded} variant(s); ${failed.length} failed (${String(failed[0].reason)}).`,
          "info",
        );
      } else if (failed.length > 0) {
        emitToast(
          `Failed to load models: ${String(failed[0].reason)}`,
          "error",
        );
      }
    } finally {
      setRefreshing(false);
    }
  }

  async function handleCopyModelId(apiModelId: string) {
    try {
      await navigator.clipboard.writeText(apiModelId);
      setCopiedId(apiModelId);
      window.setTimeout(() => {
        setCopiedId((cur) => (cur === apiModelId ? null : cur));
      }, 1500);
    } catch {
      // Ignore clipboard permission errors
    }
  }

  const filteredModels = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return models.filter((entry) => {
      if (verifiedOnly && !entry.verified) return false;
      if (!q) return true;
      return (
        entry.display_name.toLowerCase().includes(q) ||
        entry.api_model_id.toLowerCase().includes(q) ||
        providerLabels[entry.provider].toLowerCase().includes(q) ||
        (entry.notes?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [models, searchQuery, verifiedOnly]);

  const verifiedCount = useMemo(
    () => models.filter((m) => m.verified).length,
    [models],
  );

  const selectedVariantObj =
    selectedVariantId !== "all"
      ? variants.find((v) => v.id === selectedVariantId)
      : undefined;

  return (
    <section className="flex flex-col gap-[18px]">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
        <div className="min-w-0 flex-1">
          <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
            <Boxes size={14} />
            MODEL CATALOG
          </div>
          <h2 className="m-0 text-[22px] tracking-[-0.6px]">
            Available Models
          </h2>
          <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
            Inspect models available across your configured providers and
            variants.
          </p>
        </div>

        <button
          type="button"
          className="flex cursor-pointer items-center gap-2 rounded-[9px] border border-[#34425e] bg-white/[0.045] px-3.5 py-2 text-[11px] font-semibold text-[#e8edf8] hover:enabled:border-[rgba(110,151,255,0.4)] hover:enabled:bg-[rgba(110,151,255,0.12)] disabled:cursor-not-allowed disabled:opacity-45"
          onClick={() => void handleRefresh()}
          disabled={activeRefreshTargets.length === 0 || refreshing}
        >
          <RefreshCw
            size={14}
            className={refreshing ? "animate-routing-spin" : ""}
          />
          {refreshing ? "Refreshing..." : "Refresh models"}
        </button>
      </div>

      {/* Filters & Search Bar */}
      <div className="rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-[18px] backdrop-blur-md">
        <div className="grid grid-cols-3 gap-3 max-[900px]:grid-cols-1">
          <div>
            <label
              htmlFor="catalog-provider-filter"
              className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
            >
              Provider
            </label>
            <SolidSelect
              id="catalog-provider-filter"
              value={selectedProvider}
              options={[
                { value: "all", label: "All Providers" },
                ...orderedProviders.map((id) => ({
                  value: id,
                  label: providerLabels[id],
                })),
              ]}
              onChange={(nextProvider) => {
                setSelectedProvider(nextProvider);
                if (
                  nextProvider !== "all" &&
                  selectedVariantObj &&
                  selectedVariantObj.provider_id !== nextProvider
                ) {
                  setSelectedVariantId("all");
                }
              }}
            />
          </div>

          <div>
            <label
              htmlFor="catalog-variant-filter"
              className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
            >
              Provider Variant
            </label>
            <SolidSelect
              id="catalog-variant-filter"
              value={selectedVariantId}
              options={[
                { value: "all", label: "All Variants (Unified View)" },
                ...variantOptions,
              ]}
              onChange={(nextVariant) => {
                setSelectedVariantId(nextVariant);
                if (nextVariant !== "all") {
                  const found = variants.find((v) => v.id === nextVariant);
                  if (found && selectedProvider !== "all") {
                    setSelectedProvider(found.provider_id);
                  }
                }
              }}
            />
          </div>

          <div>
            <label
              htmlFor="catalog-model-search"
              className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
            >
              Search Models
            </label>
            <div className="relative flex items-center">
              <Search
                size={13}
                className="pointer-events-none absolute left-3 text-text-muted"
                aria-hidden="true"
              />
              <input
                id="catalog-model-search"
                type="text"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] pr-8 pl-8 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Filter by model name or API ID..."
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
              />
              {searchQuery && (
                <button
                  type="button"
                  className="absolute right-2.5 grid h-[18px] w-[18px] cursor-pointer place-items-center rounded border-none bg-white/[0.08] text-text-secondary hover:bg-white/[0.14]"
                  onClick={() => setSearchQuery("")}
                  aria-label="Clear model search"
                >
                  <X size={12} />
                </button>
              )}
            </div>
          </div>
        </div>

        {/* Summary & filter pills */}
        <div className="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.06] pt-3">
          <div className="text-[11px] text-[#8998b2]">
            Showing{" "}
            <strong className="text-[#dce6fa]">{filteredModels.length}</strong>{" "}
            of <strong className="text-[#dce6fa]">{models.length}</strong>{" "}
            models ({verifiedCount} verified
            {selectedVariantObj ? ` for ${selectedVariantObj.name}` : ""}).
          </div>

          <button
            type="button"
            className={`flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-1 text-[10.5px] font-medium transition-colors ${
              verifiedOnly
                ? "border-[rgba(101,214,164,0.35)] bg-[rgba(101,214,164,0.12)] text-[#7be0b4]"
                : "border-[#2a3954] bg-white/[0.03] text-[#8c9cb8] hover:bg-white/[0.06]"
            }`}
            onClick={() => setVerifiedOnly((prev) => !prev)}
          >
            <ShieldCheck size={12} />
            Verified only
          </button>
        </div>

        {/* Scrollable catalog grid */}
        {loading ? (
          <div className="py-6 text-center text-[12px] text-text-secondary">
            Loading model catalog...
          </div>
        ) : filteredModels.length === 0 ? (
          <div className="mt-3 rounded-xl border border-dashed border-[#273652] bg-[#0e1729]/60 px-4 py-6 text-center text-[12px] text-[#8495b3]">
            {models.length === 0
              ? "No cached or static models for this selection yet. Click Refresh models above to query the provider."
              : "No models match your current filter."}
          </div>
        ) : (
          <div className="mt-3 grid max-h-[340px] grid-cols-2 gap-2.5 overflow-y-auto pr-1 max-[860px]:grid-cols-1">
            {filteredModels.map((entry) => {
              const ctxLabel = formatContextWindow(entry.context_window);
              const isCopied = copiedId === entry.api_model_id;

              return (
                <div
                  key={entry.id}
                  className="flex flex-col justify-between gap-2 rounded-xl border border-[#24334e] bg-[#0d1627]/85 px-3.5 py-3 transition-[border-color] duration-150 hover:border-[#374f78]"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="truncate text-[12.5px] font-semibold text-[#edf2fc]">
                          {entry.display_name}
                        </span>
                        <span className="rounded border border-[#2d3e5e] bg-[#131f36] px-1.5 py-0.5 text-[9.5px] font-medium text-[#9fb5de]">
                          {providerLabels[entry.provider]}
                        </span>
                      </div>

                      <div className="mt-1 flex items-center gap-1.5">
                        <code className="truncate rounded bg-white/[0.04] px-1.5 py-0.5 font-mono text-[10.5px] text-[#9fb3d6]">
                          {entry.api_model_id}
                        </code>
                        <button
                          type="button"
                          className="grid h-5 w-5 shrink-0 cursor-pointer place-items-center rounded border-none bg-transparent text-[#7f92b5] hover:bg-white/[0.08] hover:text-[#dbe6ff]"
                          onClick={() =>
                            void handleCopyModelId(entry.api_model_id)
                          }
                          title="Copy API model ID"
                          aria-label={`Copy ${entry.api_model_id}`}
                        >
                          {isCopied ? (
                            <Check size={11} className="text-success" />
                          ) : (
                            <Copy size={11} />
                          )}
                        </button>
                      </div>
                    </div>

                    <div className="flex shrink-0 flex-col items-end gap-1">
                      <span
                        className={`rounded-md border px-1.5 py-0.5 text-[9.5px] font-semibold ${
                          entry.verified
                            ? "border-[rgba(101,214,164,0.28)] bg-[rgba(101,214,164,0.08)] text-[#7be0b4]"
                            : "border-[rgba(229,164,95,0.28)] bg-[rgba(229,164,95,0.08)] text-[#e8b474]"
                        }`}
                      >
                        {entry.verified ? "Verified" : "Unverified"}
                      </span>
                      <span
                        className={`text-[9.5px] font-medium ${
                          entry.available ? "text-success" : "text-text-muted"
                        }`}
                      >
                        {entry.available ? "Ready" : "Key required"}
                      </span>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5 border-t border-white/[0.04] pt-2 text-[10px] text-[#7c8dab]">
                    {ctxLabel && (
                      <span className="rounded bg-white/[0.05] px-1.5 py-0.5 text-[#a8bce0]">
                        {ctxLabel}
                      </span>
                    )}
                    {entry.capabilities.streaming && (
                      <span className="rounded bg-white/[0.04] px-1.5 py-0.5">
                        Streaming
                      </span>
                    )}
                    {entry.notes && (
                      <span className="min-w-0 flex-1 truncate" title={entry.notes}>
                        {entry.notes}
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
