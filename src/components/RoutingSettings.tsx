
import { useEffect, useState } from "react";
import {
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

import { listTokenMurahModels } from "../services/ai";
import {
  getRoutingConfig,
  saveRoutingConfig,
  type ResponseMode,
  type RoutingConfig,
} from "../services/routing";
import { hasApiKey } from "../services/secureStorage";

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

export default function RoutingSettings() {
  // State konfigurasi dan daftar model
  const [config, setConfig] = useState<RoutingConfig | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [hasTokenMurahKey, setHasTokenMurahKey] = useState(false);

  // State proses loading dan notifikasi
  const [loading, setLoading] = useState(true);
  const [loadingModels, setLoadingModels] = useState(false);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState("");

  // Mengatur notifikasi agar tampil sebagai pop-up fixed
  function showNotice(
    message: string,
    type: "success" | "error" | "info" = "info",
  ) {
    setNotice(message);
    if (message) {
      emitToast(message, type);
    }
  }

  // Membaca konfigurasi dan status API Key dari penyimpanan
  useEffect(() => {
    async function initialize() {
      try {
        const [savedConfig, keyAvailable] = await Promise.all([
          getRoutingConfig(),
          hasApiKey("tokenmurah"),
        ]);

        setConfig(savedConfig);
        setHasTokenMurahKey(keyAvailable);
      } catch (error) {
        showNotice(`Failed to load settings: ${String(error)}`, "error");
      } finally {
        setLoading(false);
      }
    }

    void initialize();
  }, []);

  // Mengambil katalog model dari TokenMurah
  async function handleLoadModels() {
    setLoadingModels(true);
    showNotice("");

    try {
      const result = await listTokenMurahModels();
      setModels(result);
      showNotice(`${result.length} models loaded successfully.`, "success");
    } catch (error) {
      showNotice(`Failed to load models: ${String(error)}`, "error");
    } finally {
      setLoadingModels(false);
    }
  }

  // Mengubah model utama pada mode tertentu
  function handleModelChange(mode: ResponseMode, model: string) {
    if (!config) return;

    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        model,
      },
    });
  }

  // Mengubah model fallback pada mode tertentu
  function handleFallbackModelChange(mode: ResponseMode, model: string) {
    if (!config) return;

    setConfig({
      ...config,
      [mode]: {
        ...config[mode],
        fallback_provider: model ? "tokenmurah" : null,
        fallback_model: model || null,
      },
    });
  }

  // Memvalidasi dan menyimpan konfigurasi ke SQLite
  async function handleSave() {
    if (!config) return;

    const missingModel = modes.some(
      (mode) => !config[mode.id].model.trim(),
    );

    if (missingModel) {
      showNotice("Please select a primary model for all modes.", "error");
      return;
    }

    // Pastikan konfigurasi fallback lengkap dan berbeda dari model utama
    const invalidFallback = modes.some((mode) => {
      const route = config[mode.id];
      const hasProvider = Boolean(route.fallback_provider);
      const hasModel = Boolean(route.fallback_model);

      return (
        hasProvider !== hasModel ||
        (hasModel && route.model === route.fallback_model)
      );
    });

    if (invalidFallback) {
      showNotice(
        "Fallback must be complete and different from the primary model.",
        "error",
      );
      return;
    }

    setSaving(true);
    showNotice("");

    try {
      await saveRoutingConfig(config);
      showNotice("Your AI routing configuration has been saved.", "success");
    } catch (error) {
      showNotice(`Failed to save configuration: ${String(error)}`, "error");
    } finally {
      setSaving(false);
    }
  }

  // Tampilan saat konfigurasi sedang dimuat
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

  return (
    <section className="mt-10 flex flex-col gap-[18px] border-t border-border pt-7">

      {/* Header dan informasi provider */}
      <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
        <div className="min-w-0 flex-1">
          <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
            <Sparkles size={14} />
            INTELLIGENCE
          </div>
          <h2 className="m-0 text-[22px] tracking-[-0.6px]">Model Routing</h2>
          <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
            Configure how Aera thinks across different response modes.
          </p>
        </div>

        <div className="flex min-w-[190px] items-center gap-[11px] rounded-[13px] border border-[#26334d] bg-[#121a2b] px-[15px] py-3 max-[900px]:w-full">
          <div className="grid h-9 w-9 place-items-center rounded-[10px] bg-[rgba(90,135,255,0.13)] text-[#9bb9ff]">
            <ShieldCheck size={19} />
          </div>
          <div>
            <strong className="block text-[12px]">TokenMurah</strong>
            <span className="mt-1 block text-[10px] text-[#8998b2]">
              {hasTokenMurahKey ? "API key secured" : "API key not configured"}
            </span>
          </div>
          <span
            className={`ml-auto h-[7px] w-[7px] rounded-full ${
              hasTokenMurahKey
                ? "bg-[#62c99a] shadow-[0_0_9px_rgba(98,201,154,0.4)]"
                : "bg-[#e5a45f]"
            }`}
          />
        </div>
      </div>

      {/* Model catalog controls */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-[13px] border border-[#26334d] bg-white/[0.025] px-[18px] py-4">
        <div className="min-w-0">
          <strong className="block text-[13px]">Available models</strong>
          <span className="mt-[5px] block text-[11px] text-[#8998b2]">
            {models.length > 0
              ? `${models.length} models in catalog`
              : "Load the catalog to choose your models"}
          </span>
        </div>

        <button
          className="flex cursor-pointer items-center gap-2 rounded-[9px] border border-[#34425e] bg-white/[0.045] px-3 py-[9px] text-[11px] font-semibold text-[#e8edf8] hover:enabled:border-[rgba(110,151,255,0.4)] hover:enabled:bg-[rgba(110,151,255,0.12)] disabled:cursor-not-allowed disabled:opacity-45"
          onClick={handleLoadModels}
          disabled={!hasTokenMurahKey || loadingModels}
        >
          <RefreshCw
            size={15}
            className={loadingModels ? "animate-routing-spin" : ""}
          />
          {loadingModels ? "Loading..." : "Refresh models"}
        </button>
      </div>

      {/* Kartu konfigurasi untuk setiap mode AI */}
      <div className="grid gap-[14px]">
        {modes.map((mode) => {
          const Icon = mode.icon;
          const route = config[mode.id];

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

              {/* Pemilihan model utama */}
              <div className="grid grid-cols-2 gap-[14px] max-[860px]:grid-cols-1">
                <div className="min-w-0">
                  <label
                    htmlFor={`model-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    Primary model
                  </label>
                  <SolidSelect
                    id={`model-${mode.id}`}
                    value={route.model}
                    options={models.map((m) => ({ value: m, label: m }))}
                    placeholder="Choose a primary model"
                    searchable
                    emptyText="Click Refresh models above to load available models."
                    onChange={(selected) => handleModelChange(mode.id, selected)}
                  />
                </div>

                {/* Pemilihan model cadangan */}
                <div className="min-w-0">
                  <label
                    htmlFor={`fallback-${mode.id}`}
                    className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
                  >
                    Fallback model{" "}
                    <span className="text-[10px] font-normal text-[#7f8da7]">
                      Optional
                    </span>
                  </label>

                  <SolidSelect
                    id={`fallback-${mode.id}`}
                    value={route.fallback_model ?? ""}
                    options={models
                      .filter((model) => model !== route.model)
                      .map((m) => ({ value: m, label: m }))}
                    placeholder="No fallback model"
                    searchable
                    allowClear
                    clearLabel="No fallback model"
                    emptyText="Click Refresh models above to load available models."
                    onChange={(selected) =>
                      handleFallbackModelChange(mode.id, selected)
                    }
                  />
                </div>
              </div>

              {/* Penjelasan fungsi fallback */}
              <div className="mt-[15px] flex items-center gap-[7px] text-[10px] leading-[1.5] text-[#8292ae]">
                <ShieldCheck size={14} className="shrink-0 text-[#91a9e6]" />
                Automatically used when the primary model encounters a retryable technical error.
              </div>
            </article>
          );
        })}
      </div>

      {/* Bagian penyimpanan dan status konfigurasi */}
      <div className="flex flex-wrap items-center justify-between gap-[14px] pt-1 max-[650px]:flex-col max-[650px]:items-stretch">
        <div className="flex items-center gap-2 text-[11px] text-[#8998b2]">
          <ShieldCheck size={16} className="text-[#7ea5ff]" />
          Configuration is stored locally on your device.
        </div>

        <button
          className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[11px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60"
          onClick={handleSave}
          disabled={saving}
        >
          <Save size={16} />
          {saving ? "Saving..." : "Save changes"}
        </button>
      </div>
    </section>
  );
}
