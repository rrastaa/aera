
import { useEffect, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { KeyRound } from "lucide-react";

import type { Page } from "./components/Sidebar";

import Chat from "./components/Chat";

import RoutingSettings from "./components/RoutingSettings";

import PreferencesSettings from "./components/PreferencesSettings";

import MemoryPage from "./components/MemoryPage";

import ConfirmDialog from "./components/ConfirmDialog";

import ToastNotice, { emitToast } from "./components/ToastNotice";


import {
  saveApiKey,
  hasApiKey,
  deleteApiKey,
  type AIProvider,
} from "./services/secureStorage";

import { listTokenMurahModels } from "./services/ai";

// Service untuk mengelola percakapan
import {
  createConversation,
  listConversations,
  listArchivedConversations,
  deleteConversation,
  updateConversationTitle,
  archiveConversation,
  restoreConversation,
  searchConversations,
  summarizeExistingConversationTitles,
  type Conversation,
} from "./services/conversation";

// Available AI providers
const providers: {
  id: AIProvider;
  name: string;
  description: string;
}[] = [
    {
      id: "tokenmurah",
      name: "TokenMurah",
      description: "Primary AI provider",
    },
    {
      id: "openai",
      name: "OpenAI",
      description: "Direct OpenAI API",
    },
    {
      id: "gemini",
      name: "Google Gemini",
      description: "Direct Gemini API",
    },
  ];

// Page titles and descriptions
const pageInfo: Record<Page, { title: string; description: string }> = {
  dashboard: {
    title: "Dashboard",
    description: "Your personal workspace, all in one place.",
  },
  chat: {
    title: "AI Chat",
    description: "A space to think, explore, and get things done.",
  },
  tasks: {
    title: "Tasks",
    description: "Keep track of what needs to get done.",
  },
  scheduling: {
    title: "Scheduling",
    description: "Manage your time and upcoming events.",
  },
  flows: {
    title: "Flows",
    description: "Every services in here.",
  },
  memory: {
    title: "Memory",
    description: "Your personal context and saved memories.",
  },
  knowledge: {
    title: "Knowledge",
    description: "Your personal library of knowledge.",
  },
  history: {
    title: "History",
    description: "Revisit your previous conversations.",
  },
  insights: {
    title: "Insights",
    description: "Understand your activity and patterns.",
  },
  settings: {
    title: "Settings",
    description: "Configure AERA and manage your preferences.",
  },
};

function App() {
  // Current selected page
  const [activePage, setActivePage] = useState<Page>("dashboard");

  // Daftar seluruh percakapan aktif & terarsip
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [archivedConversations, setArchivedConversations] = useState<Conversation[]>([]);

  // ID percakapan yang sedang dibuka
  const [activeConversationId, setActiveConversationId] = useState<string | null>(null);

  // Status pemuatan daftar percakapan
  const [loadingConversations, setLoadingConversations] = useState(true);

  // State dialog konfirmasi hapus percakapan
  const [deleteTarget, setDeleteTarget] = useState<{
    id: string;
    title: string;
    isArchived: boolean;
  } | null>(null);
  const [isDeletingConversation, setIsDeletingConversation] = useState(false);
  const [deleteError, setDeleteError] = useState("");

  // API provider connection status
  const [statuses, setStatuses] = useState<Record<AIProvider, boolean>>({
    tokenmurah: false,
    openai: false,
    gemini: false,
  });

  // Temporary API key input values
  const [apiKeys, setApiKeys] = useState<Record<AIProvider, string>>({
    tokenmurah: "",
    openai: "",
    gemini: "",
  });

  // Loading and operation states
  const [loading, setLoading] = useState(true);
  const [busyProvider, setBusyProvider] = useState<AIProvider | null>(null);
  const [loadingModels, setLoadingModels] = useState(false);

  // Model catalog
  const [models, setModels] = useState<string[]>([]);

  // Check which API keys are already stored in Keychain
  async function refreshStatuses() {
    try {
      const results = await Promise.all(
        providers.map(async (provider) => ({
          id: provider.id,
          saved: await hasApiKey(provider.id),
        })),
      );

      setStatuses((previous) => {
        const updated = { ...previous };

        for (const result of results) {
          updated[result.id] = result.saved;
        }

        return updated;
      });
    } catch (error) {
      emitToast(`Failed to check stored credentials: ${String(error)}`, "error");
    } finally {
      setLoading(false);
    }
  }

  // Run the Keychain check when the app starts
  useEffect(() => {
    void refreshStatuses();
  }, []);

  // Memuat daftar percakapan aktif dan terarsip dari SQLite
  async function loadConversations(showLoading = false) {
    if (showLoading) {
      setLoadingConversations(true);
    }

    try {
      const [activeResult, archivedResult] = await Promise.all([
        listConversations(),
        listArchivedConversations(),
      ]);

      setConversations(activeResult);
      setArchivedConversations(archivedResult);

      // Pertahankan percakapan yang sedang dibuka (baik aktif maupun arsip), atau pilih yang pertama
      setActiveConversationId((currentId) => {
        if (
          currentId &&
          (activeResult.some((item) => item.id === currentId) ||
            archivedResult.some((item) => item.id === currentId))
        ) {
          return currentId;
        }

        return activeResult.length > 0 ? activeResult[0].id : null;
      });
    } catch (error) {
      console.error("Failed to load conversations:", error);
    } finally {
      if (showLoading) {
        setLoadingConversations(false);
      }
    }
  }

  // Memuat percakapan ketika aplikasi pertama kali dibuka, lalu rapikan judul lama di background
  useEffect(() => {
    void loadConversations(true);
    void summarizeExistingConversationTitles()
      .then((updatedCount) => {
        if (updatedCount > 0) {
          void loadConversations(false);
        }
      })
      .catch(() => {});
  }, []);

  // Memperbarui daftar percakapan tanpa me-unmount komponen Chat
useEffect(() => {
  // Dengarkan event perubahan percakapan dari Chat
  const handleConversationUpdate = () => {
      void loadConversations(false);
  };

  window.addEventListener(
      "conversation-updated",
      handleConversationUpdate
  );

  // Hapus listener ketika komponen dilepas
  return () => {
      window.removeEventListener(
          "conversation-updated",
          handleConversationUpdate
      );
  };
}, []);

  // Membuat percakapan baru
  async function handleNewChat() {
    try {
      const conversation = await createConversation("New conversation");

      // Masukkan percakapan baru ke daftar
      setConversations((previous) => [
        conversation,
        ...previous,
      ]);

      // Jadikan percakapan baru sebagai percakapan aktif
      setActiveConversationId(conversation.id);

      // Buka halaman AI Chat
      setActivePage("chat");
    } catch (error) {
      console.error("Failed to create conversation:", error);
    }
  }

  // Membuka dialog konfirmasi hapus percakapan
  function requestDeleteConversation(target: {
    id: string;
    title: string;
    isArchived: boolean;
  }) {
    setDeleteError("");
    setDeleteTarget(target);
  }

  // Menghapus percakapan secara permanen setelah konfirmasi pengguna
  async function handleConfirmDeleteConversation() {
    if (!deleteTarget || isDeletingConversation) return;

    const { id } = deleteTarget;
    setIsDeletingConversation(true);
    setDeleteError("");

    try {
      // Hapus percakapan dari SQLite
      await deleteConversation(id);

      // Ambil ulang daftar percakapan aktif dan terarsip
      const [remainingActive, remainingArchived] = await Promise.all([
        listConversations(),
        listArchivedConversations(),
      ]);
      setConversations(remainingActive);
      setArchivedConversations(remainingArchived);

      // Jika percakapan aktif dihapus, pilih percakapan aktif lain
      if (activeConversationId === id) {
        if (remainingActive.length > 0) {
          setActiveConversationId(remainingActive[0].id);
          setActivePage("chat");
        } else {
          setActiveConversationId(null);
          setActivePage("dashboard");
        }
      }

      setDeleteTarget(null);
    } catch (error) {
      console.error("Failed to delete conversation:", error);
      setDeleteError(`Failed to delete conversation: ${String(error)}`);
    } finally {
      setIsDeletingConversation(false);
    }
  }

  // Mengarsipkan percakapan dan memindahkan seleksi jika sedang aktif
  async function handleArchiveConversation(id: string) {
    try {
      await archiveConversation(id);

      const [remainingActive, remainingArchived] = await Promise.all([
        listConversations(),
        listArchivedConversations(),
      ]);
      setConversations(remainingActive);
      setArchivedConversations(remainingArchived);

      if (activeConversationId === id) {
        if (remainingActive.length > 0) {
          setActiveConversationId(remainingActive[0].id);
          setActivePage("chat");
        } else {
          setActiveConversationId(null);
          setActivePage("dashboard");
        }
      }
    } catch (error) {
      console.error("Failed to archive conversation:", error);
      emitToast(`Failed to archive conversation: ${String(error)}`, "error");
    }
  }

  // Memulihkan percakapan yang diarsipkan ke daftar aktif
  async function handleRestoreConversation(id: string) {
    try {
      await restoreConversation(id);
      window.dispatchEvent(new Event("conversation-updated"));
    } catch (error) {
      console.error("Failed to restore conversation:", error);
      emitToast(`Failed to restore conversation: ${String(error)}`, "error");
    }
  }

  // Mengubah judul percakapan secara manual dan menyinkronkan sidebar
  async function handleRenameConversation(id: string, title: string) {
    await updateConversationTitle(id, title);
    window.dispatchEvent(new Event("conversation-updated"));
  }

  // Save an API key securely
  async function handleSave(provider: AIProvider) {
    const apiKey = apiKeys[provider].trim();

    if (!apiKey) {
      emitToast("Please enter an API key first.", "error");
      return;
    }

    setBusyProvider(provider);

    try {
      await saveApiKey(provider, apiKey);

      setApiKeys((previous) => ({
        ...previous,
        [provider]: "",
      }));

      setStatuses((previous) => ({
        ...previous,
        [provider]: true,
      }));

      emitToast(`${provider} API key saved securely.`, "success");
    } catch (error) {
      emitToast(`Failed to save API key: ${String(error)}`, "error");
    } finally {
      setBusyProvider(null);
    }
  }

  // Delete an API key from Keychain
  async function handleDelete(provider: AIProvider) {
    setBusyProvider(provider);

    try {
      await deleteApiKey(provider);

      setStatuses((previous) => ({
        ...previous,
        [provider]: false,
      }));

      emitToast(`${provider} API key deleted.`, "info");
    } catch (error) {
      emitToast(`Failed to delete API key: ${String(error)}`, "error");
    } finally {
      setBusyProvider(null);
    }
  }

  // Retrieve available models from TokenMurah
  async function handleLoadModels() {
    setLoadingModels(true);

    try {
      const result = await listTokenMurahModels();
      setModels(result);
      emitToast(`Successfully loaded ${result.length} models.`, "success");
    } catch (error) {
      emitToast(`Failed to load models: ${String(error)}`, "error");
    } finally {
      setLoadingModels(false);
    }
  }

  const [isFullscreen, setIsFullscreen] = useState(false);

  const activePageRef = useRef<Page>(activePage);
  activePageRef.current = activePage;

  // Sinkronkan navigasi halaman dengan Floating Sidebar window
  useEffect(() => {
    void emit("aera:active-page", activePage);
  }, [activePage]);

  useEffect(() => {
    let unlistenNavigate: (() => void) | undefined;
    let unlistenRequest: (() => void) | undefined;
    let unlistenFullscreen: (() => void) | undefined;

    async function setupSync() {
      try {
        setIsFullscreen(await getCurrentWindow().isFullscreen());
      } catch {
        // Ignore outside Tauri runtime
      }

      unlistenNavigate = await listen<Page>("aera:navigate", (event) => {
        if (event.payload) {
          setActivePage(event.payload);
        }
      });

      unlistenRequest = await listen("aera:request-active-page", () => {
        void emit("aera:active-page", activePageRef.current);
      });

      unlistenFullscreen = await listen<boolean>(
        "aera:fullscreen-changed",
        (event) => {
          setIsFullscreen(Boolean(event.payload));
        },
      );
    }

    void setupSync();

    return () => {
      if (unlistenNavigate) unlistenNavigate();
      if (unlistenRequest) unlistenRequest();
      if (unlistenFullscreen) unlistenFullscreen();
    };
  }, []);

  // Reusable page heading
  const currentPage = pageInfo[activePage];

  return (
    <main
      className={`flex h-screen w-full overflow-hidden bg-[radial-gradient(circle_at_78%_12%,rgba(72,125,245,0.16),transparent_52%),radial-gradient(circle_at_22%_88%,rgba(57,100,210,0.12),transparent_48%),linear-gradient(160deg,#0a101d_0%,#0f182b_55%,#0c1424_100%)] ${
        isFullscreen ? "pl-[260px]" : "pl-[230px]"
      }`}
    >
      {/* Main content area (floating sidebar berada di window terpisah yang menonjol 18px di kiri) */}
      <section className="flex h-screen min-w-0 flex-1 flex-col overflow-hidden">
        <header
          className="flex h-[56px] min-h-[56px] select-none items-center justify-between bg-transparent px-9"
          data-tauri-drag-region
        >
          <div
            className="flex items-center gap-3 text-[12px] font-semibold tracking-[0.04em]"
            data-tauri-drag-region
          >
            <span className="text-text-muted" data-tauri-drag-region>
              AERA
            </span>
            <span className="text-[#40516b]" data-tauri-drag-region>
              /
            </span>
            <span className="text-text" data-tauri-drag-region>
              {currentPage.title}
            </span>
          </div>

          <div
            className="flex items-center gap-2 rounded-full border border-[rgba(155,190,255,0.12)] bg-white/[0.035] px-[11px] py-[5px] text-[11px] text-text-secondary"
            data-tauri-drag-region
          >
            <span className="h-[7px] w-[7px] rounded-full bg-success shadow-[0_0_8px_rgba(101,214,164,0.35)]" />
            <span data-tauri-drag-region>Personal workspace</span>
          </div>
        </header>

        <div
          className={
            activePage === "chat"
              ? "flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden px-9 pt-2.5 pb-5"
              : `min-w-0 flex-1 overflow-x-hidden overflow-y-auto px-10 pt-4 pb-[52px] max-[1050px]:px-6 max-[1050px]:py-[30px] ${
                  activePage === "dashboard" ? "scrollbar-hidden" : ""
                }`
          }
        >
          {/* Page heading */}
          <div className={activePage === "chat" ? "mb-3 shrink-0" : "mb-[34px]"}>
            <div>
              <h1 className="mb-[7px]">{currentPage.title}</h1>
              <p className="mb-0 text-[13px]">{currentPage.description}</p>
            </div>
          </div>

          {/* Dashboard */}
          {activePage === "dashboard" && (
            <div className="max-w-[1050px]">
              <section className="relative mb-[42px] flex min-h-[210px] items-center gap-6 overflow-hidden rounded-[18px] border border-[rgba(107,156,255,0.17)] bg-[radial-gradient(circle_at_85%_20%,rgba(80,130,220,0.18),transparent_42%),linear-gradient(135deg,#172943,#131f32)] p-[34px]">
                <div className="grid h-[58px] w-[58px] shrink-0 place-items-center rounded-[17px] border border-[rgba(145,185,255,0.25)] bg-accent-soft text-[30px] text-[#a7c6ff]">
                  <span>✦</span>
                </div>

                <div>
                  <span className="text-[10px] font-bold tracking-[0.14em] text-[#83aaff]">
                    YOUR PERSONAL AI ASSISTANT
                  </span>
                  <h2 className="mt-2.5 mb-1.5 text-[30px]">Just ask Aera.</h2>
                  <p className="m-0 text-[13px]">
                    Your thoughts, tasks, and ideas — all in one place.
                  </p>
                </div>
              </section>

              <div className="mb-[17px] flex items-baseline gap-3">
                <h2 className="m-0 text-[17px]">Workspace</h2>
                <span className="text-[11px] text-text-muted">
                  Your personal tools
                </span>
              </div>

              <div className="grid grid-cols-2 gap-[14px]">
                {[
                  {
                    title: "AI Chat",
                    description: "Start a conversation with Aera.",
                    icon: "✦",
                    page: "chat" as Page,
                  },
                  {
                    title: "Tasks",
                    description: "Organize your daily activities.",
                    icon: "✓",
                    page: "tasks" as Page,
                  },
                  {
                    title: "Scheduling",
                    description: "Keep your schedule organized.",
                    icon: "◷",
                    page: "scheduling" as Page,
                  },
                  {
                    title: "Knowledge",
                    description: "Explore your personal library.",
                    icon: "⌘",
                    page: "knowledge" as Page,
                  },
                ].map((item) => (
                  <button
                    className="flex min-h-[145px] flex-col items-start gap-[9px] rounded-[14px] border border-border bg-surface p-5 text-left transition-all duration-150 hover:-translate-y-0.5 hover:border-border-strong hover:bg-surface-hover"
                    key={item.page}
                    onClick={() => setActivePage(item.page)}
                  >
                    <span className="text-[21px] text-accent">{item.icon}</span>
                    <span className="text-[14px] font-semibold text-text">
                      {item.title}
                    </span>
                    <span className="text-[11px] text-text-muted">
                      {item.description}
                    </span>
                  </button>
                ))}
              </div>

              <section className="mt-[26px] flex items-center justify-between gap-5 rounded-[14px] border border-border bg-[rgba(22,34,53,0.6)] p-[22px]">
                <div>
                  <h3 className="mb-[5px] text-[14px]">Make Aera yours.</h3>
                  <p className="m-0 text-[11px]">
                    Configure your AI providers and choose how Aera responds.
                  </p>
                </div>

                <button
                  className="min-h-9 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11px] font-semibold text-text hover:bg-[#293b55]"
                  onClick={() => setActivePage("settings")}
                >
                  Open Settings
                </button>
              </section>
            </div>
          )}

          {/* Settings */}
          {activePage === "settings" && (
            <div className="max-w-[920px]">
              <div className="mb-[18px] flex flex-wrap items-center justify-between gap-4">
                <div className="min-w-0 flex-1">
                  <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
                    <KeyRound size={14} />
                    CREDENTIALS
                  </div>
                  <h2 className="m-0 text-[22px] tracking-[-0.6px]">
                    AI Providers
                  </h2>
                  <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
                    Manage the credentials Aera uses to connect to AI services.
                  </p>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-[14px] max-[1050px]:grid-cols-1">
                {providers.map((provider) => (
                  <article
                    className="min-w-0 rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-5 backdrop-blur-md"
                    key={provider.id}
                  >
                    <div className="mb-[18px] flex items-start justify-between gap-2.5">
                      <div>
                        <h3 className="mb-1 text-[14px]">{provider.name}</h3>
                        <p className="m-0 text-[11px] text-text-muted">
                          {provider.description}
                        </p>
                      </div>

                      <span
                        className={`inline-flex shrink-0 items-center gap-1.5 text-[10px] ${
                          statuses[provider.id]
                            ? "text-success"
                            : "text-text-muted"
                        }`}
                      >
                        <span
                          className={`h-[7px] w-[7px] rounded-full ${
                            statuses[provider.id]
                              ? "bg-success shadow-[0_0_8px_rgba(101,214,164,0.35)]"
                              : "bg-[#75839a] shadow-none"
                          }`}
                        />
                        {loading
                          ? "Checking"
                          : statuses[provider.id]
                            ? "Connected"
                            : "Not configured"}
                      </span>
                    </div>

                    <input
                      className="mb-[11px] h-10 w-full rounded-lg border border-border-strong bg-[rgba(8,15,26,0.65)] px-3 text-[12px] focus:border-accent"
                      type="password"
                      value={apiKeys[provider.id]}
                      onChange={(event) =>
                        setApiKeys((previous) => ({
                          ...previous,
                          [provider.id]: event.target.value,
                        }))
                      }
                      placeholder="Enter API key"
                      autoComplete="off"
                      autoCorrect="off"
                      autoCapitalize="off"
                      spellCheck={false}
                    />

                    <div className="flex gap-[9px]">
                      <button
                        className="min-h-9 flex-1 rounded-lg border border-transparent bg-[#3978e8] px-[14px] text-[11px] font-semibold text-white hover:bg-[#5089ef]"
                        onClick={() => void handleSave(provider.id)}
                        disabled={busyProvider !== null || loading}
                      >
                        {busyProvider === provider.id ? "Saving..." : "Save Key"}
                      </button>

                      {statuses[provider.id] && (
                        <button
                          className="min-h-9 rounded-lg border border-[rgba(255,125,141,0.2)] bg-[rgba(255,125,141,0.08)] px-[14px] text-[11px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.15)]"
                          onClick={() => void handleDelete(provider.id)}
                          disabled={busyProvider !== null}
                        >
                          Delete
                        </button>
                      )}
                    </div>
                  </article>
                ))}
              </div>

              <section className="mt-4 flex min-w-0 flex-wrap items-center justify-between gap-4 rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-5 backdrop-blur-md">
                <div>
                  <h3 className="mb-1 text-[14px]">TokenMurah Model Catalog</h3>
                  <p className="m-0 text-[11px] text-text-muted">
                    Retrieve the models available to your TokenMurah API key.
                  </p>
                </div>

                <button
                  className="min-h-9 rounded-lg border border-border-strong bg-elevated px-[14px] text-[11px] font-semibold text-text hover:bg-[#293b55]"
                  onClick={() => void handleLoadModels()}
                  disabled={loadingModels || !statuses.tokenmurah}
                >
                  {loadingModels ? "Loading models..." : "Load Available Models"}
                </button>

                {models.length > 0 && (
                  <div className="flex max-h-[180px] w-full flex-wrap gap-2 overflow-y-auto border-t border-border pt-2.5 pr-1">
                    {models.map((model) => (
                      <span
                        className="rounded-[7px] border border-border bg-elevated px-2.5 py-1.5 text-[10px] text-text-secondary"
                        key={model}
                      >
                        {model}
                      </span>
                    ))}
                  </div>
                )}
              </section>

              <RoutingSettings />

              <PreferencesSettings />

              <p className="mt-6 text-[11px] leading-[1.7] text-text-muted">
                API keys are stored locally in Aera&apos;s restricted credential
                file (0600), not in Aera&apos;s SQLite database. Keys are never
                displayed after saving.
              </p>
            </div>
          )}

          {/* AI Chat (tetap mounted agar streaming berjalan di background saat pindah tab) */}
          {loadingConversations ? (
            activePage === "chat" && (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 text-center text-[13px] text-text-muted">
                <p>Loading conversations...</p>
              </div>
            )
          ) : (
            <div
              className="flex min-h-0 flex-1 flex-col overflow-hidden"
              style={{ display: activePage === "chat" ? "flex" : "none" }}
            >
              <Chat
                conversationId={activeConversationId}
                conversations={conversations}
                archivedConversations={archivedConversations}
                onNewChat={handleNewChat}
                onSelectConversation={(id) => setActiveConversationId(id)}
                onDeleteConversation={requestDeleteConversation}
                onRenameConversation={handleRenameConversation}
                onArchiveConversation={handleArchiveConversation}
                onRestoreConversation={handleRestoreConversation}
                onSearchConversations={(query) => searchConversations(query)}
              />
            </div>
          )}

          {/* Memory */}
          {activePage === "memory" && <MemoryPage />}

          {/* Placeholder for pages that are not implemented yet */}
          {!["dashboard", "settings", "chat", "memory"].includes(activePage) && (
            <section className="mx-auto my-[50px] flex max-w-[580px] flex-col items-center rounded-[18px] border border-border bg-surface px-[35px] py-[65px] text-center">
              <div className="mb-5 grid h-[52px] w-[52px] place-items-center rounded-[15px] bg-accent-soft text-[25px] text-accent">
                ✦
              </div>
              <h2 className="mb-2">{currentPage.title}</h2>
              <p className="max-w-[350px] text-[12px] leading-[1.7]">
                This part of Aera is still being built. It will be available
                in a future development stage.
              </p>
              <span className="mt-3 rounded-[20px] border border-border px-2.5 py-1.5 text-[9px] font-bold tracking-[0.1em] text-text-muted">
                UNDER DEVELOPMENT
              </span>
            </section>
          )}
        </div>
      </section>

      {/* Notifikasi pop-up fixed */}
      <ToastNotice />

      {/* Dialog konfirmasi penghapusan percakapan */}
      <ConfirmDialog
        open={deleteTarget !== null}
        title="Delete conversation?"
        description={
          deleteTarget?.isArchived
            ? `Permanently delete "${deleteTarget.title}" and all of its messages? This archived conversation cannot be recovered.`
            : `Delete "${deleteTarget?.title ?? ""}" and all of its messages? This action is permanent and cannot be undone.`
        }
        confirmLabel="Delete"
        cancelLabel="Cancel"
        destructive
        loading={isDeletingConversation}
        error={deleteError}
        onConfirm={handleConfirmDeleteConversation}
        onCancel={() => {
          if (!isDeletingConversation) {
            setDeleteTarget(null);
            setDeleteError("");
          }
        }}
      />
    </main>
  );
}

export default App;
