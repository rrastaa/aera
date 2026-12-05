
import { useEffect, useState } from "react";

import { KeyRound } from "lucide-react";

import Sidebar, { type Page } from "./components/Sidebar";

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
      emitToast(`Failed to check Keychain: ${String(error)}`, "error");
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

  // Memuat percakapan ketika aplikasi pertama kali dibuka
  useEffect(() => {
    void loadConversations(true);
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

  // Reusable page heading
  const currentPage = pageInfo[activePage];

  return (
    <main className="app-shell">
      {/* Kolom kiri: zona aman traffic lights macOS + floating sidebar */}
      <div className="sidebar-rail">
        <div className="sidebar-traffic-zone" data-tauri-drag-region />
        <Sidebar
          activePage={activePage}
          onNavigate={setActivePage}
        />
      </div>

      {/* Main content area */}
      <section className="main-area">
        <header className="topbar" data-tauri-drag-region>
          <div className="topbar-breadcrumb" data-tauri-drag-region>
            <span data-tauri-drag-region>AERA</span>
            <span className="breadcrumb-divider" data-tauri-drag-region>/</span>
            <span className="breadcrumb-current" data-tauri-drag-region>{currentPage.title}</span>
          </div>

          <div className="topbar-status" data-tauri-drag-region>
            <span className="status-indicator" />
            <span data-tauri-drag-region>Personal workspace</span>
          </div>
        </header>

        <div className="page-content">
          {/* Page heading */}
          <div className="page-heading">
            <div>
              <h1>{currentPage.title}</h1>
              <p>{currentPage.description}</p>
            </div>
          </div>

          {/* Dashboard */}
          {activePage === "dashboard" && (
            <div className="dashboard-content">
              <section className="welcome-card">
                <div className="welcome-icon">
                  <span>✦</span>
                </div>

                <div className="welcome-copy">
                  <span className="eyebrow">YOUR PERSONAL AI ASSISTANT</span>
                  <h2>Just ask Aera.</h2>
                  <p>
                    Your thoughts, tasks, and ideas — all in one place.
                  </p>
                </div>
              </section>

              <div className="dashboard-section-heading">
                <h2>Workspace</h2>
                <span>Your personal tools</span>
              </div>

              <div className="dashboard-grid">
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
                    className="dashboard-card"
                    key={item.page}
                    onClick={() => setActivePage(item.page)}
                  >
                    <span className="dashboard-card-icon">{item.icon}</span>
                    <span className="dashboard-card-title">{item.title}</span>
                    <span className="dashboard-card-description">
                      {item.description}
                    </span>
                  </button>
                ))}
              </div>

              <section className="dashboard-footer-card">
                <div>
                  <h3>Make Aera yours.</h3>
                  <p>
                    Configure your AI providers and choose how Aera responds.
                  </p>
                </div>

                <button
                  className="secondary-button"
                  onClick={() => setActivePage("settings")}
                >
                  Open Settings
                </button>
              </section>
            </div>
          )}

          {/* Settings */}
          {activePage === "settings" && (
            <div className="settings-content">
              <div className="routing-header settings-top-header">
                <div>
                  <div className="routing-eyebrow">
                    <KeyRound size={14} />
                    CREDENTIALS
                  </div>
                  <h2>AI Providers</h2>
                  <p>
                    Manage the credentials Aera uses to connect to AI services.
                  </p>
                </div>
              </div>

              <div className="provider-grid">
                {providers.map((provider) => (
                  <article className="provider-card" key={provider.id}>
                    <div className="provider-card-header">
                      <div>
                        <h3>{provider.name}</h3>
                        <p>{provider.description}</p>
                      </div>

                      <span
                        className={`connection-status ${statuses[provider.id] ? "connected" : ""
                          }`}
                      >
                        <span className="connection-dot" />
                        {loading
                          ? "Checking"
                          : statuses[provider.id]
                            ? "Connected"
                            : "Not configured"}
                      </span>
                    </div>

                    <input
                      className="settings-input"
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

                    <div className="provider-actions">
                      <button
                        className="primary-button"
                        onClick={() => void handleSave(provider.id)}
                        disabled={busyProvider !== null || loading}
                      >
                        {busyProvider === provider.id ? "Saving..." : "Save Key"}
                      </button>

                      {statuses[provider.id] && (
                        <button
                          className="danger-button"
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

              <section className="settings-card model-catalog">
                <div>
                  <h3>TokenMurah Model Catalog</h3>
                  <p>
                    Retrieve the models available to your TokenMurah API key.
                  </p>
                </div>

                <button
                  className="secondary-button"
                  onClick={() => void handleLoadModels()}
                  disabled={loadingModels || !statuses.tokenmurah}
                >
                  {loadingModels ? "Loading models..." : "Load Available Models"}
                </button>

                {models.length > 0 && (
                  <div className="model-list">
                    {models.map((model) => (
                      <span className="model-chip" key={model}>
                        {model}
                      </span>
                    ))}
                  </div>
                )}
              </section>

              <RoutingSettings />

              <PreferencesSettings />

              <p className="security-note">
                API keys are stored in macOS Keychain, not in Aera's SQLite
                database. Keys are never displayed after saving.
              </p>
            </div>
          )}

          {/* AI Chat */}
          {activePage === "chat" && (
            loadingConversations ? (
              <div className="chat-empty">
                <p>Loading conversations...</p>
              </div>
            ) : (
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
            )
          )}

          {/* Memory */}
          {activePage === "memory" && <MemoryPage />}

          {/* Placeholder for pages that are not implemented yet */}
          {!["dashboard", "settings", "chat", "memory"].includes(activePage) && (
            <section className="coming-soon-card">
              <div className="coming-soon-icon">✦</div>
              <h2>{currentPage.title}</h2>
              <p>
                This part of Aera is still being built. It will be available
                in a future development stage.
              </p>
              <span className="coming-soon-label">UNDER DEVELOPMENT</span>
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
