import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Paperclip,
  Zap,
  MessageCircle,
  Brain,
  RefreshCw,
  Save,
  ShieldCheck,
  Sparkles,
  AlertCircle,
  type LucideIcon,
} from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";

import {
  listProviderModels,
  type ModelCatalogEntry,
} from "../services/ai";
import {
  getRoutingConfig,
  saveRoutingConfig,
  type AttachmentRouteMode,
  type ResponseMode,
  type RoutingConfig,
} from "../services/routing";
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

// Identitas dan deskripsi setiap mode AI
const modes: {
  id: ResponseMode;
  name: string;
  description: string;
  icon: LucideIcon;
  badge: string;
}[] = [
  {
    id: "quick",
    name: "Quick",
    description: "Fast responses for simple questions and daily tasks.",
    icon: Zap,
    badge: "Speed optimized",
  },
  {
    id: "conversation",
    name: "Conversation",
    description: "Balanced responses for everyday conversations.",
    icon: MessageCircle,
    badge: "Everyday use",
  },
  {
    id: "deep",
    name: "Deep",
    description: "Advanced reasoning for complex tasks and analysis.",
    icon: Brain,
    badge: "Reasoning optimized",
  },
];

function formatContextWindow(tokens?: number): string {
  if (!tokens) return "";
  if (tokens >= 1_000_000) {
    return ` · ${(tokens / 1_000_000).toFixed(0)}M ctx`;
  }
  if (tokens >= 1_000) {
    return ` · ${Math.round(tokens / 1_000)}K ctx`;
  }
  return ` · ${tokens} ctx`;
}

function formatCapabilityTags(entry: ModelCatalogEntry): string {
  const tags: string[] = [];
  if (entry.capabilities.vision || entry.capabilities.image_input) tags.push("Vision");
  if (entry.capabilities.pdf_input) tags.push("Native PDF");
  else if (entry.capabilities.document_input) tags.push("Docs");
  if (entry.capabilities.long_context) tags.push("Long ctx");
  return tags.length > 0 ? ` · ${tags.join("/")}` : "";
}

function isAttachmentCompatibleModel(entry: ModelCatalogEntry): boolean {
  return Boolean(
    entry.capabilities.text_generation &&
      (entry.capabilities.vision ||
        entry.capabilities.image_input ||
        entry.capabilities.pdf_input ||
        entry.capabilities.document_input),
  );
}

function formatModelOptionLabel(entry: ModelCatalogEntry): string {
  const ctx = formatContextWindow(entry.context_window);
  const unverifiedTag = entry.verified ? "" : " · unverified";
  if (entry.display_name === entry.api_model_id) {
    return `${entry.api_model_id}${ctx}${unverifiedTag}`;
  }
  return `${entry.display_name} (${entry.api_model_id})${ctx}${unverifiedTag}`;
}

function formatAttachmentModelOptionLabel(entry: ModelCatalogEntry): string {
  return `${formatModelOptionLabel(entry)}${formatCapabilityTags(entry)}`;
}

export default function RoutingSettings() {
  const [config, setConfig] = useState<RoutingConfig | null>(null);
  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  // Katalog model di-cache terpisah per variant_id (atau `provider:<id>` saat belum ada varian)
  const [modelsByKey, setModelsByKey] = useState<
    Record<string, ModelCatalogEntry[]>
  >({});

  const [loading, setLoading] = useState(true);
  const [loadingModels, setLoadingModels] = useState(false);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState("");
  const [validationError, setValidationError] = useState("");

  function showNotice(
    message: string,
    type: "success" | "error" | "info" = "info",
  ) {
    setNotice(message);
    if (message) {
      emitToast(message, type);
    }
  }

  const catalogCacheKey = useCallback(
    (provider: AIProvider, variantId?: string | null) =>
      variantId ? `variant:${variantId}` : `provider:${provider}`,
    [],
  );

  const loadModelsForTarget = useCallback(
    async (
      provider: AIProvider,
      variantId?: string | null,
      refresh = false,
    ): Promise<ModelCatalogEntry[]> => {
      const entries = await listProviderModels(provider, refresh, variantId);
      const key = catalogCacheKey(provider, variantId);
      setModelsByKey((prev) => ({ ...prev, [key]: entries }));
      return entries;
    },
    [catalogCacheKey],
  );

  const refreshState = useCallback(async () => {
    const [savedConfig, variantList] = await Promise.all([
      getRoutingConfig(),
      listProviderVariants(),
    ]);
    setVariants(variantList);
    setConfig((prev) => prev ?? savedConfig);

    // Muat katalog model lokal (tanpa network call) untuk semua varian & parent provider yang direferensikan
    const targets: { provider: AIProvider; variantId?: string | null }[] = [];
    for (const v of variantList) {
      targets.push({ provider: v.provider_id, variantId: v.id });
    }
    for (const p of orderedProviders) {
      targets.push({ provider: p, variantId: null });
    }

    await Promise.allSettled(
      targets.map((t) => loadModelsForTarget(t.provider, t.variantId, false)),
    );
    return { savedConfig, variantList };
  }, [loadModelsForTarget]);

  useEffect(() => {
    async function initialize() {
      try {
        await refreshState();
      } catch (error) {
        showNotice(`Failed to load settings: ${String(error)}`, "error");
      } finally {
        setLoading(false);
      }
    }

    void initialize();
  }, [refreshState]);

  // Sinkronkan ketika varian/kredensial diubah di bagian AI Providers
  useEffect(() => {
    const handleCredentialsUpdated = () => {
      void Promise.all([getRoutingConfig(), listProviderVariants()])
        .then(async ([latestConfig, latestVariants]) => {
          setVariants(latestVariants);
          // Perbarui referensi varian yang dihapus jika backend baru membersihkannya
          setConfig((prev) => {
            if (!prev) return latestConfig;
            const validIds = new Set(latestVariants.map((v) => v.id));
            const next = { ...prev };
            for (const m of ["quick", "conversation", "deep"] as const) {
              const r = next[m];
              next[m] = {
                ...r,
                variant_id:
                  r.variant_id && validIds.has(r.variant_id)
                    ? r.variant_id
                    : latestConfig[m].variant_id ?? null,
                fallback_provider:
                  r.fallback_variant_id && !validIds.has(r.fallback_variant_id)
                    ? null
                    : r.fallback_provider,
                fallback_variant_id:
                  r.fallback_variant_id && !validIds.has(r.fallback_variant_id)
                    ? null
                    : (r.fallback_variant_id ?? null),
                fallback_model:
                  r.fallback_variant_id && !validIds.has(r.fallback_variant_id)
                    ? null
                    : r.fallback_model,
              };
            }
            return next;
          });

          await Promise.allSettled(
            latestVariants.map((v) =>
              loadModelsForTarget(v.provider_id, v.id, false),
            ),
          );
        })
        .catch(() => {});
    };

    window.addEventListener(
      "aera:credentials-updated",
      handleCredentialsUpdated,
    );
    window.addEventListener(
      "aera:catalog-updated",
      handleCredentialsUpdated,
    );
    return () => {
      window.removeEventListener(
        "aera:credentials-updated",
        handleCredentialsUpdated,
      );
      window.removeEventListener(
        "aera:catalog-updated",
        handleCredentialsUpdated,
      );
    };
  }, [loadModelsForTarget]);

  const activeConfiguredVariants = useMemo(
    () => variants.filter((v) => v.enabled && v.configured),
    [variants],
  );

  function variantsForProvider(provider: AIProvider): ProviderVariant[] {
    return variants.filter((v) => v.provider_id === provider);
  }

  function findVariant(variantId?: string | null): ProviderVariant | undefined {
    if (!variantId) return undefined;
    return variants.find((v) => v.id === variantId);
  }

  function getModels(
    provider: AIProvider,
    variantId?: string | null,
  ): ModelCatalogEntry[] {
    return (
      modelsByKey[catalogCacheKey(provider, variantId)] ??
      modelsByKey[catalogCacheKey(provider, null)] ??
      []
    );
  }

  // Menyegarkan daftar model dinamis secara terpisah untuk setiap varian yang aktif & memiliki API key
  async function handleRefreshAllModels() {
    if (activeConfiguredVariants.length === 0) {
      showNotice(
        "Add and enable at least one configured provider variant first.",
        "error",
      );
      return;
    }

    setLoadingModels(true);
    setValidationError("");

    try {
      const results = await Promise.allSettled(
        activeConfiguredVariants.map((v) =>
          loadModelsForTarget(v.provider_id, v.id, true),
        ),
      );

      const latestVariants = await listProviderVariants();
      setVariants(latestVariants);
      window.dispatchEvent(new CustomEvent("aera:catalog-updated"));

      const succeeded = results.filter((r) => r.status === "fulfilled").length;
      const failed = results.filter(
        (r): r is PromiseRejectedResult => r.status === "rejected",
      );

      if (succeeded > 0 && failed.length === 0) {
        showNotice(
          `Refreshed models across ${succeeded} active variant${succeeded > 1 ? "s" : ""}.`,
          "success",
        );
      } else if (succeeded > 0 && failed.length > 0) {
        showNotice(
          `Refreshed ${succeeded} variant(s); ${failed.length} failed (${String(failed[0].reason)}).`,
          "info",
        );
      } else if (failed.length > 0) {
        showNotice(
          `Failed to refresh models: ${String(failed[0].reason)}`,
          "error",
        );
      }
    } catch (error) {
      showNotice(`Failed to refresh models: ${String(error)}`, "error");
    } finally {
      setLoadingModels(false);
    }
  }

  // Dependent change: Provider -> Variant -> Model
  async function handlePrimaryProviderChange(
    mode: ResponseMode,
    providerValue: string,
  ) {
    if (!config) return;
    const provider = providerValue as AIProvider;
    const eligible = variantsForProvider(provider).filter(
      (v) => v.enabled && v.configured,
    );
    const nextVariant = eligible[0] ?? null;

    let providerModels = getModels(provider, nextVariant?.id);
    if (providerModels.length === 0) {
      try {
        providerModels = await loadModelsForTarget(
          provider,
          nextVariant?.id,
          false,
        );
      } catch {
        providerModels = [];
      }
    }

    const defaultModel = providerModels[0]?.api_model_id ?? "";
    const currentRoute = config[mode];
    const clearDuplicateFb =
      currentRoute.fallback_provider === provider &&
      currentRoute.fallback_variant_id === (nextVariant?.id ?? null) &&
      currentRoute.fallback_model === defaultModel;

    setValidationError("");
    setConfig({
      ...config,
      [mode]: {
        ...currentRoute,
        provider,
        variant_id: nextVariant?.id ?? null,
        model: defaultModel,
        fallback_provider: clearDuplicateFb
          ? null
          : (currentRoute.fallback_provider ?? null),
        fallback_variant_id: clearDuplicateFb
          ? null
          : (currentRoute.fallback_variant_id ?? null),
        fallback_model: clearDuplicateFb
          ? null
          : (currentRoute.fallback_model ?? null),
      },
    });
  }

  async function handlePrimaryVariantChange(
    mode: ResponseMode,
    variantId: string,
  ) {
    if (!config) return;
    const route = config[mode];
    setValidationError("");

    let models = getModels(route.provider, variantId);
    try {
      models = await loadModelsForTarget(route.provider, variantId, false);
    } catch {
      // Keep cached fallback if unavailable
    }

    const modelStillInList = models.some(
      (m) => m.api_model_id === route.model,
    );
    const nextModel =
      route.model && modelStillInList
        ? route.model
        : route.model || models[0]?.api_model_id || "";

    setConfig({
      ...config,
      [mode]: {
        ...route,
        variant_id: variantId || null,
        model: nextModel,
      },
    });
  }

  function handleModelChange(mode: ResponseMode, model: string) {
    if (!config) return;
    setValidationError("");
    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        model,
      },
    });
  }

  async function handleFallbackProviderChange(
    mode: ResponseMode,
    providerValue: string,
  ) {
    if (!config) return;
    setValidationError("");

    if (!providerValue) {
      setConfig({
        ...config,
        [mode]: {
          ...config[mode],
          fallback_provider: null,
          fallback_variant_id: null,
          fallback_model: null,
        },
      });
      return;
    }

    const fbProvider = providerValue as AIProvider;
    const currentRoute = config[mode];
    const eligible = variantsForProvider(fbProvider).filter(
      (v) => v.enabled && v.configured,
    );
    const nextFbVariant = eligible[0] ?? null;

    let fbModels = getModels(fbProvider, nextFbVariant?.id);
    if (fbModels.length === 0) {
      try {
        fbModels = await loadModelsForTarget(
          fbProvider,
          nextFbVariant?.id,
          false,
        );
      } catch {
        fbModels = [];
      }
    }

    const filteredModels = fbModels.filter(
      (entry) =>
        !(
          fbProvider === currentRoute.provider &&
          (nextFbVariant?.id ?? null) === (currentRoute.variant_id ?? null) &&
          entry.api_model_id === currentRoute.model
        ),
    );

    setConfig({
      ...config,
      [mode]: {
        ...currentRoute,
        fallback_provider: fbProvider,
        fallback_variant_id: nextFbVariant?.id ?? null,
        fallback_model: filteredModels[0]?.api_model_id ?? "",
      },
    });
  }

  async function handleFallbackVariantChange(
    mode: ResponseMode,
    variantId: string,
  ) {
    if (!config) return;
    const route = config[mode];
    const fbProvider = route.fallback_provider;
    if (!fbProvider) return;
    setValidationError("");

    let models = getModels(fbProvider, variantId);
    try {
      models = await loadModelsForTarget(fbProvider, variantId, false);
    } catch {
      // Keep cached fallback
    }

    const candidates = models.filter(
      (entry) =>
        !(
          fbProvider === route.provider &&
          variantId === (route.variant_id ?? null) &&
          entry.api_model_id === route.model
        ),
    );

    const keepExistingModel =
      route.fallback_model &&
      !(
        fbProvider === route.provider &&
        variantId === (route.variant_id ?? null) &&
        route.fallback_model === route.model
      );

    setConfig({
      ...config,
      [mode]: {
        ...route,
        fallback_variant_id: variantId || null,
        fallback_model: keepExistingModel
          ? route.fallback_model
          : (candidates[0]?.api_model_id ?? ""),
      },
    });
  }

  function handleAttachmentModeChange(
    mode: ResponseMode,
    nextMode: AttachmentRouteMode,
  ) {
    if (!config) return;
    setValidationError("");
    const route = config[mode];
    if (nextMode === "auto") {
      setConfig({
        ...config,
        [mode]: {
          ...route,
          attachment_mode: "auto",
          attachment_provider: null,
          attachment_variant_id: null,
          attachment_model: null,
        },
      });
      return;
    }

    const defaultProvider = route.attachment_provider ?? route.provider;
    const providerVariants = variantsForProvider(defaultProvider).filter(
      (v) => v.enabled && v.configured,
    );
    const defaultVariantId =
      route.attachment_variant_id ??
      (route.variant_id &&
      providerVariants.some((v) => v.id === route.variant_id)
        ? route.variant_id
        : (providerVariants[0]?.id ?? null));
    const compatibleModels = getModels(defaultProvider, defaultVariantId).filter(
      isAttachmentCompatibleModel,
    );
    const preferredMultimodal =
      compatibleModels.find((m) => m.capabilities.vision && m.capabilities.pdf_input) ??
      compatibleModels.find((m) => m.capabilities.vision) ??
      compatibleModels[0];

    setConfig({
      ...config,
      [mode]: {
        ...route,
        attachment_mode: "custom",
        attachment_provider: defaultProvider,
        attachment_variant_id: defaultVariantId,
        attachment_model:
          route.attachment_model ?? preferredMultimodal?.api_model_id ?? route.model,
      },
    });
  }

  async function handleAttachmentProviderChange(
    mode: ResponseMode,
    selected: string,
  ) {
    if (!config || !selected) return;
    setValidationError("");
    const nextProvider = selected as AIProvider;
    const active = variantsForProvider(nextProvider).filter(
      (v) => v.enabled && v.configured,
    );
    const nextVariantId = active[0]?.id ?? null;
    const entries = await loadModelsForTarget(nextProvider, nextVariantId, false);
    const compatible = entries.filter(isAttachmentCompatibleModel);
    const pick =
      compatible.find((m) => m.capabilities.vision && m.capabilities.pdf_input) ??
      compatible.find((m) => m.capabilities.vision) ??
      compatible[0];

    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        attachment_mode: "custom",
        attachment_provider: nextProvider,
        attachment_variant_id: nextVariantId,
        attachment_model: pick?.api_model_id ?? "",
      },
    });
  }

  async function handleAttachmentVariantChange(
    mode: ResponseMode,
    variantId: string,
  ) {
    if (!config) return;
    setValidationError("");
    const route = config[mode];
    const provider = route.attachment_provider ?? route.provider;
    const entries = await loadModelsForTarget(provider, variantId || null, false);
    const compatible = entries.filter(isAttachmentCompatibleModel);
    const keepCurrent =
      route.attachment_model &&
      compatible.some((m) => m.api_model_id === route.attachment_model);
    const pick =
      compatible.find((m) => m.capabilities.vision && m.capabilities.pdf_input) ??
      compatible.find((m) => m.capabilities.vision) ??
      compatible[0];

    setConfig({
      ...config,
      [mode]: {
        ...route,
        attachment_mode: "custom",
        attachment_variant_id: variantId || null,
        attachment_model: keepCurrent
          ? route.attachment_model
          : (pick?.api_model_id ?? ""),
      },
    });
  }

  function handleAttachmentModelChange(mode: ResponseMode, model: string) {
    if (!config) return;
    setValidationError("");
    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        attachment_mode: "custom",
        attachment_model: model || null,
      },
    });
  }

  function handleFallbackModelChange(mode: ResponseMode, model: string) {
    if (!config) return;
    setValidationError("");

    if (!model) {
      setConfig({
        ...config,
        [mode]: {
          ...config[mode],
          fallback_model: null,
        },
      });
      return;
    }

    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        fallback_provider:
          config[mode].fallback_provider ?? config[mode].provider,
        fallback_model: model,
      },
    });
  }

  async function handleSave() {
    if (!config) return;
    setValidationError("");

    for (const mode of modes) {
      const route = config[mode.id];
      const primaryVariant = findVariant(route.variant_id);

      if (!route.variant_id || !primaryVariant) {
        const msg = `Select an active variant for ${mode.name} mode (${providerLabels[route.provider]}).`;
        setValidationError(msg);
        showNotice(msg, "error");
        return;
      }

      if (!primaryVariant.enabled) {
        const msg = `Primary variant "${primaryVariant.name}" in ${mode.name} mode is disabled.`;
        setValidationError(msg);
        showNotice(msg, "error");
        return;
      }

      if (!primaryVariant.configured) {
        const msg = `Primary variant "${primaryVariant.name}" in ${mode.name} mode has no API key configured.`;
        setValidationError(msg);
        showNotice(msg, "error");
        return;
      }

      if (!route.model.trim()) {
        const msg = `Please select a primary model for ${mode.name} mode.`;
        setValidationError(msg);
        showNotice(msg, "error");
        return;
      }

      const hasAnyFallback =
        Boolean(route.fallback_provider) ||
        Boolean(route.fallback_variant_id) ||
        Boolean(route.fallback_model?.trim());

      if (hasAnyFallback) {
        const fbVariant = findVariant(route.fallback_variant_id);
        if (
          !route.fallback_provider ||
          !route.fallback_variant_id ||
          !fbVariant ||
          !route.fallback_model?.trim()
        ) {
          const msg = `Complete fallback provider, variant, and model for ${mode.name} mode, or clear fallback.`;
          setValidationError(msg);
          showNotice(msg, "error");
          return;
        }

        if (!fbVariant.enabled || !fbVariant.configured) {
          const msg = `Fallback variant "${fbVariant.name}" in ${mode.name} mode must be enabled and configured.`;
          setValidationError(msg);
          showNotice(msg, "error");
          return;
        }

        if (
          route.fallback_provider === route.provider &&
          route.fallback_variant_id === route.variant_id &&
          route.fallback_model.trim() === route.model.trim()
        ) {
          const msg = `Fallback in ${mode.name} mode must differ from the primary provider, variant, and model.`;
          setValidationError(msg);
          showNotice(msg, "error");
          return;
        }
      }
      if (route.attachment_mode === "custom") {
        const attVariant = findVariant(route.attachment_variant_id);
        if (
          !route.attachment_provider ||
          !route.attachment_variant_id ||
          !attVariant ||
          !route.attachment_model?.trim()
        ) {
          const msg = `Complete attachment provider, variant, and model for ${mode.name} mode, or switch to Auto Select.`;
          setValidationError(msg);
          showNotice(msg, "error");
          return;
        }
        if (!attVariant.enabled || !attVariant.configured) {
          const msg = `Attachment variant "${attVariant.name}" in ${mode.name} mode must be enabled and configured.`;
          setValidationError(msg);
          showNotice(msg, "error");
          return;
        }
      }
    }

    setSaving(true);
    showNotice("");

    try {
      const normalized = await saveRoutingConfig(config);
      setConfig(normalized);
      showNotice("Your AI routing configuration has been saved.", "success");
    } catch (error) {
      const msg = String(error);
      setValidationError(msg);
      showNotice(`Failed to save configuration: ${msg}`, "error");
    } finally {
      setSaving(false);
    }
  }

  if (loading) {
    return (
      <div className="py-5 text-[13px] text-text-secondary">
        Loading AI configuration...
      </div>
    );
  }

  if (!config) {
    return (
      <div className="flex items-start gap-[9px] rounded-[10px] border border-[rgba(255,100,120,0.2)] bg-[rgba(255,100,120,0.07)] px-[14px] py-3 text-[11px] leading-[1.5] text-[#ff9ba8] [overflow-wrap:anywhere]">
        <AlertCircle size={17} className="mt-[1px] shrink-0" />
        {notice || "AI configuration is unavailable."}
      </div>
    );
  }

  const providerSelectOptions = orderedProviders.map((id) => {
    const activeCount = variantsForProvider(id).filter(
      (v) => v.enabled && v.configured,
    ).length;
    return {
      value: id,
      label:
        activeCount > 0
          ? `${providerLabels[id]} (${activeCount} active)`
          : `${providerLabels[id]} (No active variants)`,
    };
  });

  return (
    <section className="flex flex-col gap-[18px]">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
        <div className="min-w-0 flex-1">
          <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
            <Sparkles size={14} />
            INTELLIGENCE
          </div>
          <h2 className="m-0 text-[22px] tracking-[-0.6px]">Model Routing</h2>
          <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
            Route Quick, Conversation, and Deep modes across your Provider →
            Variant → Model choices.
          </p>
        </div>
      </div>

      {/* Model catalog refresh bar */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-[13px] border border-[#26334d] bg-white/[0.025] px-[18px] py-4">
        <div className="min-w-0">
          <strong className="block text-[13px]">
            Variant-Scoped Model Catalog
          </strong>
          <span className="mt-[5px] block text-[11px] text-[#8998b2]">
            {activeConfiguredVariants.length > 0
              ? `Models are cached separately per variant (${activeConfiguredVariants.length} active). Unverified IDs are clearly marked.`
              : "Add and configure a provider variant above to refresh live model availability."}
          </span>
        </div>

        <button
          type="button"
          className="flex cursor-pointer items-center gap-2 rounded-[9px] border border-[#34425e] bg-white/[0.045] px-3 py-[9px] text-[11px] font-semibold text-[#e8edf8] hover:enabled:border-[rgba(110,151,255,0.4)] hover:enabled:bg-[rgba(110,151,255,0.12)] disabled:cursor-not-allowed disabled:opacity-45"
          onClick={() => void handleRefreshAllModels()}
          disabled={activeConfiguredVariants.length === 0 || loadingModels}
        >
          <RefreshCw
            size={15}
            className={loadingModels ? "animate-routing-spin" : ""}
          />
          {loadingModels ? "Refreshing..." : "Refresh models"}
        </button>
      </div>

      {validationError && (
        <div className="flex items-start gap-[9px] rounded-[11px] border border-[rgba(255,100,120,0.25)] bg-[rgba(255,100,120,0.08)] px-[14px] py-3 text-[11px] leading-[1.5] text-[#ff9ba8] [overflow-wrap:anywhere]">
          <AlertCircle size={16} className="mt-[1px] shrink-0" />
          <span>{validationError}</span>
        </div>
      )}

      {/* Kartu konfigurasi untuk setiap mode AI */}
      <div className="grid gap-[14px]">
        {modes.map((mode) => {
          const Icon = mode.icon;
          const route = config[mode.id];

          const primarySelectableVariants = variantsForProvider(
            route.provider,
          ).filter((v) => v.enabled && v.configured);
          const selectedPrimaryVariant = findVariant(route.variant_id);

          const primaryVariantOptions = primarySelectableVariants.map((v) => ({
            value: v.id,
            label: v.verified ? `${v.name} · verified` : v.name,
          }));
          if (
            selectedPrimaryVariant &&
            selectedPrimaryVariant.provider_id === route.provider &&
            !primaryVariantOptions.some(
              (o) => o.value === selectedPrimaryVariant.id,
            )
          ) {
            primaryVariantOptions.unshift({
              value: selectedPrimaryVariant.id,
              label: `${selectedPrimaryVariant.name} (${!selectedPrimaryVariant.enabled ? "Disabled" : "Missing Key"})`,
            });
          }

          const primaryModels = getModels(route.provider, route.variant_id);
          const primaryModelOptions = primaryModels.map((entry) => ({
            value: entry.api_model_id,
            label: formatModelOptionLabel(entry),
          }));
          if (
            route.model &&
            !primaryModelOptions.some((opt) => opt.value === route.model)
          ) {
            primaryModelOptions.unshift({
              value: route.model,
              label: `${route.model} · custom unverified ID`,
            });
          }

          const fbProvider = route.fallback_provider ?? null;
          const fbSelectableVariants = fbProvider
            ? variantsForProvider(fbProvider).filter(
                (v) => v.enabled && v.configured,
              )
            : [];
          const selectedFbVariant = findVariant(route.fallback_variant_id);

          const fbVariantOptions = fbSelectableVariants.map((v) => ({
            value: v.id,
            label: v.verified ? `${v.name} · verified` : v.name,
          }));
          if (
            fbProvider &&
            selectedFbVariant &&
            selectedFbVariant.provider_id === fbProvider &&
            !fbVariantOptions.some((o) => o.value === selectedFbVariant.id)
          ) {
            fbVariantOptions.unshift({
              value: selectedFbVariant.id,
              label: `${selectedFbVariant.name} (${!selectedFbVariant.enabled ? "Disabled" : "Missing Key"})`,
            });
          }

          const fbModels = fbProvider
            ? getModels(fbProvider, route.fallback_variant_id).filter(
                (entry) =>
                  !(
                    fbProvider === route.provider &&
                    (route.fallback_variant_id ?? null) ===
                      (route.variant_id ?? null) &&
                    entry.api_model_id === route.model
                  ),
              )
            : [];
          const fbModelOptions = fbModels.map((entry) => ({
            value: entry.api_model_id,
            label: formatModelOptionLabel(entry),
          }));
          if (
            fbProvider &&
            route.fallback_model &&
            !fbModelOptions.some((opt) => opt.value === route.fallback_model)
          ) {
            fbModelOptions.unshift({
              value: route.fallback_model,
              label: `${route.fallback_model} · custom unverified ID`,
            });
          }

          const attMode: AttachmentRouteMode = route.attachment_mode ?? "auto";
          const attProvider = route.attachment_provider ?? null;
          const attSelectableVariants = attProvider
            ? variantsForProvider(attProvider).filter(
                (v) => v.enabled && v.configured,
              )
            : [];
          const selectedAttVariant = findVariant(route.attachment_variant_id);
          const attVariantOptions = attSelectableVariants.map((v) => ({
            value: v.id,
            label: v.verified ? `${v.name} · verified` : v.name,
          }));
          if (
            attProvider &&
            selectedAttVariant &&
            selectedAttVariant.provider_id === attProvider &&
            !attVariantOptions.some((o) => o.value === selectedAttVariant.id)
          ) {
            attVariantOptions.unshift({
              value: selectedAttVariant.id,
              label: `${selectedAttVariant.name} (${!selectedAttVariant.enabled ? "Disabled" : "Missing Key"})`,
            });
          }
          const attCompatibleModels = attProvider
            ? getModels(attProvider, route.attachment_variant_id).filter(
                isAttachmentCompatibleModel,
              )
            : [];
          const attModelOptions = attCompatibleModels.map((entry) => ({
            value: entry.api_model_id,
            label: formatAttachmentModelOptionLabel(entry),
          }));
          if (
            attProvider &&
            route.attachment_model &&
            !attModelOptions.some((opt) => opt.value === route.attachment_model)
          ) {
            attModelOptions.unshift({
              value: route.attachment_model,
              label: `${route.attachment_model} · custom ID`,
            });
          }
          const selectedAttModelEntry = attCompatibleModels.find(
            (m) => m.api_model_id === route.attachment_model,
          );

          const primaryIssue = !route.variant_id
            ? `No variant assigned for ${providerLabels[route.provider]}. Add or select an enabled variant.`
            : !selectedPrimaryVariant
              ? "Assigned primary variant no longer exists. Please select another variant."
              : !selectedPrimaryVariant.enabled
                ? `Primary variant "${selectedPrimaryVariant.name}" is disabled.`
                : !selectedPrimaryVariant.configured
                  ? `Primary variant "${selectedPrimaryVariant.name}" lacks an API key.`
                  : null;

          const fallbackIssue =
            fbProvider &&
            (!route.fallback_variant_id
              ? `Select a fallback variant for ${providerLabels[fbProvider]} or clear fallback.`
              : !selectedFbVariant
                ? "Assigned fallback variant no longer exists."
                : !selectedFbVariant.enabled
                  ? `Fallback variant "${selectedFbVariant.name}" is disabled.`
                  : !selectedFbVariant.configured
                    ? `Fallback variant "${selectedFbVariant.name}" lacks an API key.`
                    : null);

          return (
            <article
              className="relative rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-[19px] backdrop-blur-md transition-[border-color,background-color] duration-150 focus-within:z-20 hover:border-[rgba(120,157,255,0.35)] hover:bg-[rgba(24,37,61,0.95)]"
              key={mode.id}
            >
              <div className="mb-[18px] flex flex-wrap items-center gap-3">
                <div className="grid h-[39px] w-[39px] shrink-0 place-items-center rounded-[11px] bg-[rgba(100,143,255,0.13)] text-[#a5beff]">
                  <Icon size={19} />
                </div>

                <div className="min-w-0">
                  <h3 className="m-0 text-[14px] font-[650]">{mode.name}</h3>
                  <p className="mt-[5px] mb-0 text-[11px] text-[#8998b2]">
                    {mode.description}
                  </p>
                </div>

                <span className="ml-auto rounded-[20px] border border-[rgba(120,157,255,0.18)] bg-[rgba(100,143,255,0.08)] px-[9px] py-1.5 text-[10px] whitespace-nowrap text-[#a9c0ff] max-[900px]:hidden">
                  {mode.badge}
                </span>
              </div>

              {/* Primary: Provider -> Variant -> Model */}
              <div className="mb-1.5 text-[10.5px] font-bold tracking-[0.06em] text-[#8baeff]">
                DEFAULT MODEL (TEXT CONVERSATIONS)
              </div>
              <div className="grid grid-cols-3 gap-3 max-[960px]:grid-cols-1">
                <div className="min-w-0">
                  <label
                    htmlFor={`provider-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    1. Provider
                  </label>
                  <SolidSelect
                    id={`provider-${mode.id}`}
                    value={route.provider}
                    options={providerSelectOptions}
                    placeholder="Choose provider"
                    onChange={(selected) =>
                      void handlePrimaryProviderChange(mode.id, selected)
                    }
                  />
                </div>

                <div className="min-w-0">
                  <label
                    htmlFor={`variant-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    2. Variant
                  </label>
                  <SolidSelect
                    id={`variant-${mode.id}`}
                    value={route.variant_id ?? ""}
                    options={primaryVariantOptions}
                    placeholder="Choose active variant"
                    emptyText={`No active configured variants for ${providerLabels[route.provider]}.`}
                    onChange={(selected) =>
                      void handlePrimaryVariantChange(mode.id, selected)
                    }
                  />
                </div>

                <div className="min-w-0">
                  <label
                    htmlFor={`model-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    3. Model
                  </label>
                  <SolidSelect
                    id={`model-${mode.id}`}
                    value={route.model}
                    options={primaryModelOptions}
                    placeholder="Choose or enter model ID"
                    searchable
                    allowCustomValue
                    emptyText="Refresh models above or type an API model ID."
                    onChange={(selected) =>
                      handleModelChange(mode.id, selected)
                    }
                  />
                </div>
              </div>

              {/* Attachment Model Configuration: Auto Select vs Preferred Compatible Model */}
              <div className="mt-4 rounded-xl border border-[#243452] bg-[#0c1424]/70 p-3.5">
                <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 text-[10.5px] font-bold tracking-[0.06em] text-[#9ebdff]">
                    <Paperclip size={13} />
                    ATTACHMENT MODEL
                  </div>
                  <div className="inline-flex rounded-lg border border-[#2b3a57] bg-[#0a111f] p-0.5 text-[11px]">
                    <button
                      type="button"
                      onClick={() => handleAttachmentModeChange(mode.id, "auto")}
                      className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
                        attMode === "auto"
                          ? "bg-[#477ff5]/25 text-[#cfe0ff]"
                          : "text-text-muted hover:text-text"
                      }`}
                    >
                      Auto Select
                    </button>
                    <button
                      type="button"
                      onClick={() => handleAttachmentModeChange(mode.id, "custom")}
                      className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
                        attMode === "custom"
                          ? "bg-[#477ff5]/25 text-[#cfe0ff]"
                          : "text-text-muted hover:text-text"
                      }`}
                    >
                      Preferred Model
                    </button>
                  </div>
                </div>

                {attMode === "auto" ? (
                  <p className="m-0 text-[11px] leading-[1.5] text-[#8998b2]">
                    AERA automatically selects the most suitable compatible model across your active variants based on attached file types (Vision, PDF, Office, Spreadsheets) and{" "}
                    <span className="font-medium text-text-secondary">{mode.name}</span> reasoning depth.
                  </p>
                ) : (
                  <>
                    <div className="grid grid-cols-3 gap-3 max-[960px]:grid-cols-1">
                      <div className="min-w-0">
                        <label
                          htmlFor={`att-provider-${mode.id}`}
                          className="mb-1.5 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                        >
                          1. Provider
                        </label>
                        <SolidSelect
                          id={`att-provider-${mode.id}`}
                          value={attProvider ?? ""}
                          options={providerSelectOptions}
                          placeholder="Choose provider"
                          onChange={(selected) =>
                            void handleAttachmentProviderChange(mode.id, selected)
                          }
                        />
                      </div>

                      <div className="min-w-0">
                        <label
                          htmlFor={`att-variant-${mode.id}`}
                          className="mb-1.5 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                        >
                          2. Variant
                        </label>
                        <SolidSelect
                          id={`att-variant-${mode.id}`}
                          value={route.attachment_variant_id ?? ""}
                          options={attVariantOptions}
                          placeholder="Choose active variant"
                          emptyText={
                            attProvider
                              ? `No active variants for ${providerLabels[attProvider]}.`
                              : "Select a provider first."
                          }
                          onChange={(selected) =>
                            void handleAttachmentVariantChange(mode.id, selected)
                          }
                        />
                      </div>

                      <div className="min-w-0">
                        <label
                          htmlFor={`att-model-${mode.id}`}
                          className="mb-1.5 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                        >
                          3. Compatible Model
                        </label>
                        <SolidSelect
                          id={`att-model-${mode.id}`}
                          value={route.attachment_model ?? ""}
                          options={attModelOptions}
                          placeholder="Choose compatible model"
                          searchable
                          allowCustomValue
                          emptyText="Refresh models above to discover compatible models."
                          onChange={(selected) =>
                            handleAttachmentModelChange(mode.id, selected)
                          }
                        />
                      </div>
                    </div>

                    {selectedAttModelEntry && (
                      <div className="mt-2.5 flex flex-wrap items-center gap-1.5 text-[10px]">
                        <span className="text-[#8292ae]">Capabilities:</span>
                        {selectedAttModelEntry.capabilities.vision && (
                          <span className="rounded-full border border-[rgba(101,214,164,0.3)] bg-[rgba(101,214,164,0.1)] px-2 py-0.5 text-[#7ee3b7]">
                            Vision
                          </span>
                        )}
                        {selectedAttModelEntry.capabilities.pdf_input && (
                          <span className="rounded-full border border-[rgba(107,156,255,0.35)] bg-[rgba(107,156,255,0.12)] px-2 py-0.5 text-[#a9c5ff]">
                            Native PDF
                          </span>
                        )}
                        {selectedAttModelEntry.capabilities.document_input && (
                          <span className="rounded-full border border-[#2b3a57] bg-[#111c32] px-2 py-0.5 text-text-secondary">
                            Document Input
                          </span>
                        )}
                        {selectedAttModelEntry.capabilities.long_context && (
                          <span className="rounded-full border border-[#2b3a57] bg-[#111c32] px-2 py-0.5 text-text-secondary">
                            Long Context
                          </span>
                        )}
                      </div>
                    )}
                    <p className="mt-2 mb-0 text-[10.5px] text-[#7c8ca8]">
                      Preferred when files are attached. If a file requires capabilities this model lacks (e.g., Vision), AERA automatically falls back to a compatible model.
                    </p>
                  </>
                )}
              </div>

              {/* Fallback: Provider -> Variant -> Model */}
              <div className="mt-4 mb-1.5 text-[10.5px] font-bold tracking-[0.06em] text-[#8394b4]">
                FALLBACK ROUTE{" "}
                <span className="font-normal text-[#6f7e9c]">(OPTIONAL)</span>
              </div>
              <div className="grid grid-cols-3 gap-3 max-[960px]:grid-cols-1">
                <div className="min-w-0">
                  <label
                    htmlFor={`fallback-provider-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    1. Fallback provider
                  </label>
                  <SolidSelect
                    id={`fallback-provider-${mode.id}`}
                    value={fbProvider ?? ""}
                    options={providerSelectOptions}
                    placeholder="No fallback provider"
                    allowClear
                    clearLabel="No fallback"
                    onChange={(selected) =>
                      void handleFallbackProviderChange(mode.id, selected)
                    }
                  />
                </div>

                <div className="min-w-0">
                  <label
                    htmlFor={`fallback-variant-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    2. Fallback variant
                  </label>
                  <SolidSelect
                    id={`fallback-variant-${mode.id}`}
                    value={route.fallback_variant_id ?? ""}
                    options={fbVariantOptions}
                    placeholder={
                      fbProvider
                        ? "Choose fallback variant"
                        : "Select provider first"
                    }
                    emptyText={
                      fbProvider
                        ? `No active variants for ${providerLabels[fbProvider]}.`
                        : "Select a fallback provider first."
                    }
                    onChange={(selected) =>
                      void handleFallbackVariantChange(mode.id, selected)
                    }
                  />
                </div>

                <div className="min-w-0">
                  <label
                    htmlFor={`fallback-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    3. Fallback model
                  </label>
                  <SolidSelect
                    id={`fallback-${mode.id}`}
                    value={route.fallback_model ?? ""}
                    options={fbModelOptions}
                    placeholder={
                      fbProvider
                        ? "Choose fallback model"
                        : "Select provider first"
                    }
                    searchable={Boolean(fbProvider)}
                    allowCustomValue={Boolean(fbProvider)}
                    allowClear={Boolean(fbProvider)}
                    clearLabel="Clear model"
                    emptyText={
                      fbProvider
                        ? "Refresh models above or enter an API model ID."
                        : "Select a fallback provider first."
                    }
                    onChange={(selected) =>
                      handleFallbackModelChange(mode.id, selected)
                    }
                  />
                </div>
              </div>

              {(primaryIssue || fallbackIssue) && (
                <div className="mt-3 flex items-start gap-2 rounded-[9px] border border-[rgba(229,164,95,0.28)] bg-[rgba(229,164,95,0.08)] px-3 py-2 text-[10.5px] leading-[1.45] text-[#f0c288]">
                  <AlertCircle size={14} className="mt-[1px] shrink-0" />
                  <span>{primaryIssue ?? fallbackIssue}</span>
                </div>
              )}

              <div className="mt-[15px] flex items-center gap-[7px] text-[10px] leading-[1.5] text-[#8292ae]">
                <ShieldCheck size={14} className="shrink-0 text-[#91a9e6]" />
                Retries at most once on the configured fallback variant when the
                primary variant hits a retryable error before streaming begins.
              </div>
            </article>
          );
        })}
      </div>

      {/* Save footer */}
      <div className="flex flex-wrap items-center justify-between gap-[14px] pt-1 max-[650px]:flex-col max-[650px]:items-stretch">
        <div className="flex items-center gap-2 text-[11px] text-[#8998b2]">
          <ShieldCheck size={16} className="text-[#7ea5ff]" />
          Variant routing validation and credential isolation are enforced
          locally by Aera&apos;s Rust engine.
        </div>

        <button
          type="button"
          className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[11px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60"
          onClick={() => void handleSave()}
          disabled={saving}
        >
          <Save size={16} />
          {saving ? "Saving..." : "Save changes"}
        </button>
      </div>
    </section>
  );
}
