import { useCallback, useEffect, useState } from "react";
import {
  KeyRound,
  Plus,
  Pencil,
  Trash2,
  Power,
  ShieldCheck,
  X,
  Check,
  AlertCircle,
} from "lucide-react";

import ConfirmDialog from "./ConfirmDialog";
import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import {
  createProviderVariant,
  deleteProviderVariant,
  deleteProviderVariantCredential,
  detectProviderFromApiKey,
  getCredentialStorageSecurityInfo,
  inspectProviderVariantImpact,
  listProviderVariants,
  setProviderVariantEnabled,
  updateProviderVariant,
  type AIProvider,
  type CredentialStorageSecurityInfo,
  type ProviderVariant,
  type VariantRoutingImpact,
} from "../services/secureStorage";

const parentProviders: {
  id: AIProvider;
  name: string;
  description: string;
}[] = [
  {
    id: "tokenmurah",
    name: "TokenMurah",
    description: "Unified multi-model AI gateway",
  },
  {
    id: "openai",
    name: "OpenAI Direct",
    description: "Official OpenAI Chat Completions API",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    description: "Official Google Gemini v1beta API",
  },
  {
    id: "custom",
    name: "Custom (OpenAI-Compatible)",
    description:
      "Any OpenAI-compatible endpoint (aivokey, OpenRouter, Groq, Ollama, etc.)",
  },
];

export default function ProviderManagementSettings() {
  const [variants, setVariants] = useState<ProviderVariant[]>([]);
  const [securityInfo, setSecurityInfo] =
    useState<CredentialStorageSecurityInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);

  // Add variant form state
  const [addOpen, setAddOpen] = useState(false);
  const [newProviderId, setNewProviderId] = useState<AIProvider>("tokenmurah");
  const [providerManuallySelected, setProviderManuallySelected] = useState(false);
  const [autoDetectedProvider, setAutoDetectedProvider] = useState<AIProvider | null>(null);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");
  const [newBaseUrl, setNewBaseUrl] = useState("");
  const [newApiKey, setNewApiKey] = useState("");
  const [creating, setCreating] = useState(false);

  // Edit variant inline state
  const [editingVariantId, setEditingVariantId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editDescription, setEditDescription] = useState("");
  const [editBaseUrl, setEditBaseUrl] = useState("");
  const [editApiKey, setEditApiKey] = useState("");
  const [savingEdit, setSavingEdit] = useState(false);

  // Delete confirmation dialog state
  const [deleteTarget, setDeleteTarget] = useState<{
    variant: ProviderVariant;
    impact: VariantRoutingImpact[];
  } | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");

  const loadAll = useCallback(async () => {
    try {
      const [variantList, secInfo] = await Promise.all([
        listProviderVariants(),
        getCredentialStorageSecurityInfo(),
      ]);
      setVariants(variantList);
      setSecurityInfo(secInfo);
    } catch (error) {
      emitToast(
        `Failed to load provider variants: ${String(error)}`,
        "error",
      );
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  function notifyUpdated() {
    window.dispatchEvent(new CustomEvent("aera:credentials-updated"));
  }

  function openAddModal(providerId: AIProvider, manual = true) {
    setNewProviderId(providerId);
    setProviderManuallySelected(manual);
    setAutoDetectedProvider(null);
    setNewName("");
    setNewDescription("");
    setNewBaseUrl("");
    setNewApiKey("");
    setAddOpen(true);
  }

  function handleNewApiKeyChange(value: string) {
    setNewApiKey(value);
    const detected = detectProviderFromApiKey(value);
    setAutoDetectedProvider(detected);
    if (detected && !providerManuallySelected) {
      setNewProviderId(detected);
    }
  }

  async function handleCreateVariant() {
    const trimmedName = newName.trim();
    const trimmedKey = newApiKey.trim();

    if (!trimmedKey) {
      emitToast("Please enter an API key.", "error");
      return;
    }
    const trimmedBaseUrl = newBaseUrl.trim();
    if (newProviderId === "custom" && !trimmedBaseUrl) {
      emitToast(
        "Please enter a Base URL (e.g. https://api.aivokey.com/v1).",
        "error",
      );
      return;
    }

    setCreating(true);
    try {
      const created = await createProviderVariant({
        providerId: newProviderId,
        name: trimmedName,
        description: newDescription.trim() || null,
        baseUrl: trimmedBaseUrl || null,
        apiKey: trimmedKey,
        enabled: true,
      });

      // Bersihkan input API key segera setelah penyimpanan berhasil
      setNewApiKey("");
      setNewName("");
      setNewDescription("");
      setNewBaseUrl("");
      setAddOpen(false);

      await loadAll();
      notifyUpdated();
      emitToast(`Variant "${created.name}" saved securely.`, "success");
    } catch (error) {
      emitToast(`Failed to add variant: ${String(error)}`, "error");
    } finally {
      setCreating(false);
    }
  }

  function startEditing(variant: ProviderVariant) {
    setEditingVariantId(variant.id);
    setEditName(variant.name);
    setEditDescription(variant.description ?? "");
    setEditBaseUrl(variant.base_url ?? "");
    // Jangan pernah mengisi input API key dengan kunci lama
    setEditApiKey("");
  }

  async function handleSaveEdit(variant: ProviderVariant) {
    const trimmedName = editName.trim();
    if (!trimmedName) {
      emitToast("Variant name cannot be empty.", "error");
      return;
    }
    const trimmedBaseUrl = editBaseUrl.trim();
    if (variant.provider_id === "custom" && !trimmedBaseUrl) {
      emitToast("Base URL cannot be empty for Custom provider.", "error");
      return;
    }

    setSavingEdit(true);
    try {
      await updateProviderVariant({
        variantId: variant.id,
        name: trimmedName,
        description: editDescription.trim() || null,
        baseUrl: trimmedBaseUrl || null,
        apiKey: editApiKey.trim() || null,
      });

      setEditApiKey("");
      setEditingVariantId(null);
      await loadAll();
      notifyUpdated();
      emitToast(`Variant "${trimmedName}" updated.`, "success");
    } catch (error) {
      emitToast(`Failed to update variant: ${String(error)}`, "error");
    } finally {
      setSavingEdit(false);
    }
  }

  async function handleRemoveVariantKey(variant: ProviderVariant) {
    setBusyId(variant.id);
    try {
      await deleteProviderVariantCredential(variant.id);
      await loadAll();
      notifyUpdated();
      emitToast(`API key removed from "${variant.name}".`, "info");
    } catch (error) {
      emitToast(`Failed to remove API key: ${String(error)}`, "error");
    } finally {
      setBusyId(null);
    }
  }

  async function handleToggleEnabled(variant: ProviderVariant) {
    setBusyId(variant.id);
    try {
      const updated = await setProviderVariantEnabled(
        variant.id,
        !variant.enabled,
      );
      await loadAll();
      notifyUpdated();
      emitToast(
        `Variant "${updated.name}" ${updated.enabled ? "enabled" : "disabled"}.`,
        "info",
      );
    } catch (error) {
      emitToast(`Failed to update variant state: ${String(error)}`, "error");
    } finally {
      setBusyId(null);
    }
  }

  async function requestDeleteVariant(variant: ProviderVariant) {
    setDeleteError("");
    setBusyId(variant.id);
    try {
      const impact = await inspectProviderVariantImpact(variant.id);
      setDeleteTarget({ variant, impact });
    } catch (error) {
      emitToast(
        `Failed to inspect routing references: ${String(error)}`,
        "error",
      );
    } finally {
      setBusyId(null);
    }
  }

  async function handleConfirmDelete() {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setDeleteError("");

    try {
      await deleteProviderVariant(deleteTarget.variant.id, true);
      const deletedName = deleteTarget.variant.name;
      setDeleteTarget(null);
      if (editingVariantId === deleteTarget.variant.id) {
        setEditingVariantId(null);
      }
      await loadAll();
      notifyUpdated();
      emitToast(`Variant "${deletedName}" and its API key deleted.`, "info");
    } catch (error) {
      setDeleteError(`Failed to delete variant: ${String(error)}`);
    } finally {
      setDeleting(false);
    }
  }

  return (
    <section>
      <div className="mb-[18px] flex flex-wrap items-center justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
            <KeyRound size={14} />
            CREDENTIALS
          </div>
          <h2 className="m-0 text-[22px] tracking-[-0.6px]">AI Providers</h2>
          <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
            Manage multiple independent API key variants per AI provider.
          </p>
        </div>

        <button
          type="button"
          className="flex cursor-pointer items-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-3.5 py-2 text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:-translate-y-[1px] hover:brightness-110"
          onClick={() => openAddModal("tokenmurah", false)}
        >
          <Plus size={15} />
          Add API Key / Variant
        </button>
      </div>

      {/* Add Variant Form Card */}
      {addOpen && (
        <div className="mb-5 rounded-2xl border border-[rgba(120,157,255,0.38)] bg-[rgba(18,29,50,0.92)] p-5 shadow-[0_18px_40px_rgba(2,6,16,0.55)]">
          <div className="mb-4 flex items-center justify-between gap-3">
            <div>
              <h3 className="m-0 text-[15px] font-semibold">
                Add Provider Variant
              </h3>
              <p className="mt-1 mb-0 text-[11px] text-[#8998b2]">
                Each variant stores an independent API key using its parent
                provider&apos;s official protocol adapter.
              </p>
            </div>
            <button
              type="button"
              className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border-none bg-transparent text-text-secondary hover:bg-white/[0.08] hover:text-text"
              onClick={() => {
                setAddOpen(false);
                setNewApiKey("");
              }}
              aria-label="Close add variant form"
            >
              <X size={16} />
            </button>
          </div>

          <div className="grid grid-cols-2 gap-3.5 max-[860px]:grid-cols-1">
            <div>
              <label
                htmlFor="add-variant-key"
                className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
              >
                API Key
              </label>
              <input
                id="add-variant-key"
                type="password"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                value={newApiKey}
                onChange={(e) => handleNewApiKeyChange(e.target.value)}
                placeholder="Paste your API key (provider auto-detected)"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
              />
            </div>

            <div>
              <label
                htmlFor="add-variant-provider"
                className="mb-1.5 flex items-center gap-2 text-[11px] font-semibold text-[#a1aec4]"
              >
                <span>Parent Provider</span>
                {autoDetectedProvider === newProviderId && (
                  <span className="rounded bg-[rgba(101,214,164,0.12)] px-1.5 py-0.5 text-[9.5px] font-medium text-[#7be0b4]">
                    Auto-detected
                  </span>
                )}
              </label>
              <SolidSelect
                id="add-variant-provider"
                value={newProviderId}
                options={parentProviders.map((p) => ({
                  value: p.id,
                  label: p.name,
                }))}
                onChange={(val) => {
                  setNewProviderId(val as AIProvider);
                  setProviderManuallySelected(true);
                }}
              />
            </div>

            <div>
              <label
                htmlFor="add-variant-name"
                className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
              >
                Variant Name{" "}
                <span className="font-normal text-[#7f8da7]">Optional</span>
              </label>
              <input
                id="add-variant-name"
                type="text"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                placeholder="Optional — auto-named if left blank"
                autoComplete="off"
              />
            </div>

            <div>
              <label
                htmlFor="add-variant-desc"
                className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
              >
                Description{" "}
                <span className="font-normal text-[#7f8da7]">Optional</span>
              </label>
              <input
                id="add-variant-desc"
                type="text"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                value={newDescription}
                onChange={(e) => setNewDescription(e.target.value)}
                placeholder="Notes for this billing tier or key"
                autoComplete="off"
              />
            </div>

            <div className="col-span-2 max-[860px]:col-span-1">
              <label
                htmlFor="add-variant-base-url"
                className="mb-1.5 block text-[11px] font-semibold text-[#a1aec4]"
              >
                Base URL{" "}
                <span className="font-normal text-[#7f8da7]">
                  {newProviderId === "custom"
                    ? "Required (OpenAI-compatible /v1)"
                    : "Optional override"}
                </span>
              </label>
              <input
                id="add-variant-base-url"
                type="url"
                className="h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                value={newBaseUrl}
                onChange={(e) => setNewBaseUrl(e.target.value)}
                placeholder={
                  newProviderId === "custom"
                    ? "e.g. https://api.aivokey.com/v1"
                    : "Leave blank to use default endpoint"
                }
                autoComplete="off"
                spellCheck={false}
              />
            </div>
          </div>

          <div className="mt-4 flex justify-end gap-2.5">
            <button
              type="button"
              className="min-h-9 cursor-pointer rounded-lg border border-[#34425e] bg-white/[0.04] px-3.5 text-[11px] font-semibold text-[#c5d1e8] hover:bg-white/[0.08]"
              onClick={() => {
                setAddOpen(false);
                setNewApiKey("");
              }}
              disabled={creating}
            >
              Cancel
            </button>
            <button
              type="button"
              className="flex min-h-9 cursor-pointer items-center gap-1.5 rounded-lg border border-transparent bg-[#3978e8] px-4 text-[11px] font-semibold text-white hover:enabled:bg-[#5089ef] disabled:cursor-not-allowed disabled:opacity-60"
              onClick={() => void handleCreateVariant()}
              disabled={creating}
            >
              <Check size={14} />
              {creating ? "Saving..." : "Save Variant"}
            </button>
          </div>
        </div>
      )}

      {loading ? (
        <div className="py-5 text-[13px] text-text-secondary">
          Loading AI providers and variants...
        </div>
      ) : (
        <div className="grid gap-4">
          {parentProviders.map((provider) => {
            const providerVariants = variants.filter(
              (v) => v.provider_id === provider.id,
            );
            const hasActiveConfigured = providerVariants.some(
              (v) => v.enabled && v.configured,
            );
            const hasPausedOnly =
              !hasActiveConfigured && providerVariants.some((v) => v.configured);

            return (
              <article
                key={provider.id}
                className="rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-5 backdrop-blur-md"
              >
                {/* Parent Provider Header */}
                <div className="mb-3.5 flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] pb-3.5">
                  <div>
                    <div className="flex items-center gap-2.5">
                      <h3 className="m-0 text-[15px] font-semibold">
                        {provider.name}
                      </h3>
                      <span
                        className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[10px] font-medium ${
                          hasActiveConfigured
                            ? "border-[rgba(101,214,164,0.28)] bg-[rgba(101,214,164,0.08)] text-success"
                            : hasPausedOnly
                              ? "border-[rgba(229,164,95,0.3)] bg-[rgba(229,164,95,0.08)] text-[#e5a45f]"
                              : "border-white/10 bg-white/[0.03] text-text-muted"
                        }`}
                      >
                        <span
                          className={`h-[6px] w-[6px] rounded-full ${
                            hasActiveConfigured
                              ? "bg-success shadow-[0_0_8px_rgba(101,214,164,0.4)]"
                              : hasPausedOnly
                                ? "bg-[#e5a45f]"
                                : "bg-[#75839a]"
                          }`}
                        />
                        {hasActiveConfigured
                          ? "Connected"
                          : hasPausedOnly
                            ? "Disabled"
                            : "Not Connected"}
                      </span>
                    </div>
                    <p className="mt-1 mb-0 text-[11px] text-text-muted">
                      {provider.description}
                    </p>
                  </div>

                  <button
                    type="button"
                    className="flex cursor-pointer items-center gap-1.5 rounded-[9px] border border-[#34425e] bg-white/[0.04] px-3 py-1.5 text-[11px] font-semibold text-[#dbe6ff] hover:border-[rgba(110,151,255,0.45)] hover:bg-[rgba(110,151,255,0.12)]"
                    onClick={() => openAddModal(provider.id)}
                  >
                    <Plus size={13} />
                    Add Variant
                  </button>
                </div>

                {/* Variants List */}
                {providerVariants.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-[#273652] bg-[#0e1729]/60 px-4 py-3.5 text-[11.5px] text-[#8495b3]">
                    No variants configured for {provider.name}. Click{" "}
                    <button
                      type="button"
                      className="cursor-pointer border-none bg-transparent p-0 font-semibold text-[#8bb0ff] underline-offset-2 hover:underline"
                      onClick={() => openAddModal(provider.id)}
                    >
                      Add Variant
                    </button>{" "}
                    to add an API key.
                  </div>
                ) : (
                  <div className="flex flex-col gap-2.5">
                    {providerVariants.map((variant) => {
                      const isEditing = editingVariantId === variant.id;
                      const isBusy = busyId === variant.id;

                      return (
                        <div
                          key={variant.id}
                          className="rounded-xl border border-[#25344f] bg-[#0e1728]/80 px-4 py-3 transition-[border-color] duration-150 hover:border-[#354c73]"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-3">
                            <div className="min-w-0 flex-1">
                              <div className="flex flex-wrap items-center gap-2">
                                <span className="truncate text-[13px] font-semibold text-[#edf2fc]">
                                  {variant.name}
                                </span>

                                <span
                                  className={`rounded-md border px-1.5 py-0.5 text-[9.5px] font-semibold ${
                                    variant.configured
                                      ? "border-[rgba(101,214,164,0.25)] bg-[rgba(101,214,164,0.08)] text-[#7be0b4]"
                                      : "border-[rgba(229,164,95,0.28)] bg-[rgba(229,164,95,0.08)] text-[#e8b474]"
                                  }`}
                                >
                                  {variant.configured
                                    ? "Configured"
                                    : "Missing Key"}
                                </span>

                                <span
                                  className={`rounded-md border px-1.5 py-0.5 text-[9.5px] font-semibold ${
                                    variant.enabled
                                      ? "border-[rgba(114,152,255,0.28)] bg-[rgba(114,152,255,0.1)] text-[#9fc0ff]"
                                      : "border-white/10 bg-white/[0.04] text-[#8b98b1]"
                                  }`}
                                >
                                  {variant.enabled ? "Enabled" : "Disabled"}
                                </span>

                                {variant.verified && variant.configured && (
                                  <span className="inline-flex items-center gap-1 rounded-md border border-[rgba(101,214,164,0.25)] bg-[rgba(101,214,164,0.07)] px-1.5 py-0.5 text-[9.5px] font-medium text-[#7be0b4]">
                                    <ShieldCheck size={10} />
                                    Verified
                                  </span>
                                )}
                              </div>

                              {variant.base_url && (
                                <p className="mt-1 mb-0 truncate text-[10.5px] text-[#7ea6e8]">
                                  Endpoint: {variant.base_url}
                                </p>
                              )}

                              {variant.description && (
                                <p className="mt-1 mb-0 truncate text-[11px] text-[#8393ae]">
                                  {variant.description}
                                </p>
                              )}
                            </div>

                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                className={`flex cursor-pointer items-center gap-1 rounded-lg border px-2.5 py-1.5 text-[10.5px] font-semibold transition-colors ${
                                  variant.enabled
                                    ? "border-[#2f4162] bg-white/[0.04] text-[#b8c7e3] hover:bg-white/[0.08]"
                                    : "border-[rgba(101,214,164,0.3)] bg-[rgba(101,214,164,0.08)] text-[#7be0b4] hover:bg-[rgba(101,214,164,0.15)]"
                                }`}
                                onClick={() => void handleToggleEnabled(variant)}
                                disabled={isBusy}
                                title={
                                  variant.enabled
                                    ? "Disable variant (keeps stored API key)"
                                    : "Enable variant"
                                }
                              >
                                <Power size={12} />
                                {variant.enabled ? "Disable" : "Enable"}
                              </button>

                              <button
                                type="button"
                                className="flex cursor-pointer items-center gap-1 rounded-lg border border-[#2f4162] bg-white/[0.04] px-2.5 py-1.5 text-[10.5px] font-semibold text-[#dbe6ff] hover:bg-white/[0.08]"
                                onClick={() =>
                                  isEditing
                                    ? setEditingVariantId(null)
                                    : startEditing(variant)
                                }
                                disabled={isBusy}
                              >
                                <Pencil size={12} />
                                Edit
                              </button>

                              <button
                                type="button"
                                className="flex cursor-pointer items-center gap-1 rounded-lg border border-[rgba(255,125,141,0.22)] bg-[rgba(255,125,141,0.08)] px-2.5 py-1.5 text-[10.5px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.16)]"
                                onClick={() =>
                                  void requestDeleteVariant(variant)
                                }
                                disabled={isBusy}
                              >
                                <Trash2 size={12} />
                                Delete
                              </button>
                            </div>
                          </div>

                          {/* Inline Edit Form */}
                          {isEditing && (
                            <div className="mt-3.5 border-t border-white/[0.06] pt-3.5">
                              <div className="grid grid-cols-3 gap-3 max-[900px]:grid-cols-1">
                                <div>
                                  <label
                                    htmlFor={`edit-name-${variant.id}`}
                                    className="mb-1 block text-[10.5px] font-semibold text-[#9aaac6]"
                                  >
                                    Variant Name
                                  </label>
                                  <input
                                    id={`edit-name-${variant.id}`}
                                    type="text"
                                    className="h-9 w-full rounded-lg border border-[#2b3a57] bg-[#0a111f] px-2.5 text-[11.5px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                                    value={editName}
                                    onChange={(e) =>
                                      setEditName(e.target.value)
                                    }
                                    autoComplete="off"
                                  />
                                </div>

                                <div>
                                  <label
                                    htmlFor={`edit-desc-${variant.id}`}
                                    className="mb-1 block text-[10.5px] font-semibold text-[#9aaac6]"
                                  >
                                    Description
                                  </label>
                                  <input
                                    id={`edit-desc-${variant.id}`}
                                    type="text"
                                    className="h-9 w-full rounded-lg border border-[#2b3a57] bg-[#0a111f] px-2.5 text-[11.5px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                                    value={editDescription}
                                    onChange={(e) =>
                                      setEditDescription(e.target.value)
                                    }
                                    placeholder="Optional description"
                                    autoComplete="off"
                                  />
                                </div>

                                <div>
                                  <label
                                    htmlFor={`edit-key-${variant.id}`}
                                    className="mb-1 block text-[10.5px] font-semibold text-[#9aaac6]"
                                  >
                                    Replace API Key{" "}
                                    <span className="font-normal text-[#7887a3]">
                                      (optional)
                                    </span>
                                  </label>
                                  <input
                                    id={`edit-key-${variant.id}`}
                                    type="password"
                                    className="h-9 w-full rounded-lg border border-[#2b3a57] bg-[#0a111f] px-2.5 text-[11.5px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                                    value={editApiKey}
                                    onChange={(e) =>
                                      setEditApiKey(e.target.value)
                                    }
                                    placeholder={
                                      variant.configured
                                        ? "Leave blank to keep stored key"
                                        : "Enter API key"
                                    }
                                    autoComplete="off"
                                    autoCorrect="off"
                                    autoCapitalize="off"
                                    spellCheck={false}
                                  />
                                </div>
                              </div>

                              <div className="mt-3">
                                <label
                                  htmlFor={`edit-base-url-${variant.id}`}
                                  className="mb-1 block text-[10.5px] font-semibold text-[#9aaac6]"
                                >
                                  Base URL{" "}
                                  <span className="font-normal text-[#7887a3]">
                                    {variant.provider_id === "custom"
                                      ? "(required)"
                                      : "(optional override)"}
                                  </span>
                                </label>
                                <input
                                  id={`edit-base-url-${variant.id}`}
                                  type="url"
                                  className="h-9 w-full rounded-lg border border-[#2b3a57] bg-[#0a111f] px-2.5 text-[11.5px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                                  value={editBaseUrl}
                                  onChange={(e) =>
                                    setEditBaseUrl(e.target.value)
                                  }
                                  placeholder={
                                    variant.provider_id === "custom"
                                      ? "https://api.aivokey.com/v1"
                                      : "Leave blank for default endpoint"
                                  }
                                  autoComplete="off"
                                  spellCheck={false}
                                />
                              </div>

                              <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
                                <div>
                                  {variant.configured && (
                                    <button
                                      type="button"
                                      className="cursor-pointer border-none bg-transparent p-0 text-[10.5px] text-[#e8a478] hover:underline"
                                      onClick={() =>
                                        void handleRemoveVariantKey(variant)
                                      }
                                      disabled={isBusy || savingEdit}
                                    >
                                      Clear stored API key (keep variant)
                                    </button>
                                  )}
                                </div>

                                <div className="flex gap-2">
                                  <button
                                    type="button"
                                    className="min-h-8 cursor-pointer rounded-lg border border-[#34425e] bg-white/[0.04] px-3 text-[11px] font-semibold text-[#c5d1e8] hover:bg-white/[0.08]"
                                    onClick={() => {
                                      setEditingVariantId(null);
                                      setEditApiKey("");
                                    }}
                                    disabled={savingEdit}
                                  >
                                    Cancel
                                  </button>
                                  <button
                                    type="button"
                                    className="flex min-h-8 cursor-pointer items-center gap-1 rounded-lg border border-transparent bg-[#3978e8] px-3.5 text-[11px] font-semibold text-white hover:enabled:bg-[#5089ef] disabled:opacity-60"
                                    onClick={() => void handleSaveEdit(variant)}
                                    disabled={savingEdit}
                                  >
                                    <Check size={13} />
                                    {savingEdit ? "Saving..." : "Save Changes"}
                                  </button>
                                </div>
                              </div>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </article>
            );
          })}
        </div>
      )}

      {securityInfo && (
        <div className="mt-4 flex items-start gap-2.5 rounded-xl border border-[#24324d] bg-white/[0.02] px-4 py-3 text-[11px] leading-[1.6] text-text-muted">
          {securityInfo.native_keychain_active ? (
            <ShieldCheck size={15} className="mt-0.5 shrink-0 text-success" />
          ) : (
            <AlertCircle
              size={15}
              className="mt-0.5 shrink-0 text-[#8baeff]"
            />
          )}
          <div>
            <strong className="font-semibold text-[#b8c7e4]">
              Credential Storage ({securityInfo.encryption}):{" "}
            </strong>
            <span>{securityInfo.security_note}</span>
          </div>
        </div>
      )}

      <ConfirmDialog
        open={deleteTarget !== null}
        title="Delete provider variant?"
        description={
          deleteTarget
            ? deleteTarget.impact.length > 0
              ? `Deleting "${deleteTarget.variant.name}" will permanently remove its encrypted API key and clear active routing references in: ${deleteTarget.impact.map((i) => `${i.mode} (${i.role})`).join(", ")}. Your existing model selections and conversations remain intact.`
              : `Delete "${deleteTarget.variant.name}" and permanently remove its encrypted API key? This action cannot be undone.`
            : ""
        }
        confirmLabel="Delete Variant"
        cancelLabel="Cancel"
        destructive
        loading={deleting}
        error={deleteError}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => {
          if (!deleting) {
            setDeleteTarget(null);
            setDeleteError("");
          }
        }}
      />
    </section>
  );
}
