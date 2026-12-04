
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
  CheckCircle2,
  type LucideIcon,
} from "lucide-react";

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
  const [noticeType, setNoticeType] = useState<"success" | "error" | "info">("info");

  // Mengatur notifikasi agar konsisten
  function showNotice(
    message: string,
    type: "success" | "error" | "info" = "info",
  ) {
    setNotice(message);
    setNoticeType(type);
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
    return <div className="routing-loading">Loading AI configuration...</div>;
  }

  if (!config) {
    return (
      <div className="routing-notice error">
        <AlertCircle size={17} />
        {notice || "AI configuration is unavailable."}
      </div>
    );
  }

  return (
    <section className="routing-settings">

      {/* Header dan informasi provider */}
      <div className="routing-header">
        <div>
          <div className="routing-eyebrow">
            <Sparkles size={14} />
            INTELLIGENCE
          </div>
          <h2>Model Routing</h2>
          <p>Configure how Aera thinks across different response modes.</p>
        </div>

        <div className="routing-provider">
          <div className="routing-provider-icon">
            <ShieldCheck size={19} />
          </div>
          <div>
            <strong>TokenMurah</strong>
            <span>{hasTokenMurahKey ? "API key secured" : "API key not configured"}</span>
          </div>
          <span className={`routing-status-dot ${hasTokenMurahKey ? "active" : ""}`} />
        </div>
      </div>

      {/* Model catalog controls */}
      <div className="routing-catalog">
        <div>
          <strong>Available models</strong>
          <span>
            {models.length > 0
              ? `${models.length} models in catalog`
              : "Load the catalog to choose your models"}
          </span>
        </div>

        <button
          className="routing-refresh"
          onClick={handleLoadModels}
          disabled={!hasTokenMurahKey || loadingModels}
        >
          <RefreshCw size={15} className={loadingModels ? "spin" : ""} />
          {loadingModels ? "Loading..." : "Refresh models"}
        </button>
      </div>

      {/* Kartu konfigurasi untuk setiap mode AI */}
      <div className="routing-mode-list">
        {modes.map((mode) => {
          const Icon = mode.icon;
          const route = config[mode.id];

          return (
            <article className="routing-mode-card" key={mode.id}>
              <div className="routing-mode-heading">
                <div className="routing-mode-icon">
                  <Icon size={19} />
                </div>

                <div className="routing-mode-title">
                  <h3>{mode.name}</h3>
                  <p>{mode.description}</p>
                </div>

                <span className="routing-mode-badge">{mode.badge}</span>
              </div>

              {/* Pemilihan model utama */}
              <div className="routing-fields">
                <div className="routing-field">
                  <label htmlFor={`model-${mode.id}`}>Primary model</label>
                  <select
                    id={`model-${mode.id}`}
                    value={route.model}
                    onChange={(event) =>
                      handleModelChange(mode.id, event.target.value)
                    }
                  >
                    <option value="">Choose a primary model</option>

                    {route.model && !models.includes(route.model) && (
                      <option value={route.model}>{route.model}</option>
                    )}

                    {models.map((model) => (
                      <option key={model} value={model}>
                        {model}
                      </option>
                    ))}
                  </select>
                </div>

                {/* Pemilihan model cadangan */}
                <div className="routing-field">
                  <label htmlFor={`fallback-${mode.id}`}>
                    Fallback model <span>Optional</span>
                  </label>

                  <select
                    id={`fallback-${mode.id}`}
                    value={route.fallback_model ?? ""}
                    onChange={(event) =>
                      handleFallbackModelChange(mode.id, event.target.value)
                    }
                  >
                    <option value="">No fallback model</option>

                    {route.fallback_model &&
                      !models.includes(route.fallback_model) && (
                        <option value={route.fallback_model}>
                          {route.fallback_model}
                        </option>
                      )}

                    {models
                      .filter((model) => model !== route.model)
                      .map((model) => (
                        <option key={model} value={model}>
                          {model}
                        </option>
                      ))}
                  </select>
                </div>
              </div>

              {/* Penjelasan fungsi fallback */}
              <div className="routing-fallback-hint">
                <ShieldCheck size={14} />
                Automatically used when the primary model encounters a retryable technical error.
              </div>
            </article>
          );
        })}
      </div>

      {/* Bagian penyimpanan dan status konfigurasi */}
      <div className="routing-footer">
        <div className="routing-save-info">
          <ShieldCheck size={16} />
          Configuration is stored locally on your device.
        </div>

        <button
          className="routing-save"
          onClick={handleSave}
          disabled={saving}
        >
          <Save size={16} />
          {saving ? "Saving..." : "Save changes"}
        </button>
      </div>

      {/* Notifikasi hasil operasi */}
      {notice && (
        <div className={`routing-notice ${noticeType}`} role="status">
          {noticeType === "success" ? (
            <CheckCircle2 size={17} />
          ) : (
            <AlertCircle size={17} />
          )}
          <span>{notice}</span>
        </div>
      )}
    </section>
  );
}
