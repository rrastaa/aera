
import { useEffect, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { CalendarSync, Cpu, Gamepad2, Image as ImageIcon, Layers, Mic, Route, ScanEye, SlidersHorizontal } from "lucide-react";

import type { Page } from "./components/Sidebar";
import AeraLogo from "./components/AeraLogo";

import Chat from "./components/Chat";

import ProviderManagementSettings from "./components/ProviderManagementSettings";

import ModelCatalogSettings from "./components/ModelCatalogSettings";

import RoutingSettings from "./components/RoutingSettings";

import PreferencesSettings from "./components/PreferencesSettings";

import ProductivitySyncSettings from "./components/ProductivitySyncSettings";

import FloatingVoiceSettings from "./components/FloatingVoiceSettings";

import ImageGenerationSettings from "./components/ImageGenerationSettings";

import ScreenVisionSettings from "./components/ScreenVisionSettings";
import QuizArenaSettings from "./components/QuizArenaSettings";
import FlowsPage from "./components/FlowsPage";
import { loadScreenVisionSettings } from "./services/screenVisionSettings";
import { updateScreenVisionShortcut } from "./services/screenVision";

import SettingsSectionCard from "./components/SettingsSectionCard";

import MemoryPage from "./components/MemoryPage";
import TasksPage from "./components/TasksPage";
import SchedulingPage from "./components/SchedulingPage";
import FilesPage from "./components/FilesPage";
import InsightsPage from "./components/InsightsPage";

import ConfirmDialog from "./components/ConfirmDialog";

import ToastNotice, { emitToast } from "./components/ToastNotice";
import TimerAlarmOverlay from "./components/TimerAlarmOverlay";
import { SELECT_REPORT_TEMPLATE_EVENT } from "./services/files";
import {
  applyAppearanceToDocument,
  clampZoom,
  loadAppearancePreferences,
  saveAndApplyAppearance,
  ZOOM_STEP,
} from "./services/appearance";
import {
  getProductivityInsights,
  syncAllConnectedProviders,
  type AutoSyncSummary,
  type ProductivityInsights,
} from "./services/productivity";
import {
  emitProductivityUpdated,
  subscribeProductivityUpdated,
} from "./services/productivityEvents";
import { usePersistentState } from "./services/uiPreferences";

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
    title: "Tasks and Notes",
    description: "Keep track of what needs to get done.",
  },
  scheduling: {
    title: "Scheduling",
    description: "Manage your time and upcoming events.",
  },
  files: {
    title: "Files",
    description: "Manage uploaded attachments and AI-generated documents.",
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

const VALID_PAGES: ReadonlySet<string> = new Set(Object.keys(pageInfo));

function isValidPage(value: unknown): value is Page {
  return typeof value === "string" && VALID_PAGES.has(value);
}

function App() {
  // Current selected page (persisted across restarts)
  const [activePage, setActivePage] = usePersistentState<Page>(
    "app:activePage",
    "dashboard",
    isValidPage,
  );

  // Daftar seluruh percakapan aktif & terarsip
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [archivedConversations, setArchivedConversations] = useState<Conversation[]>([]);

  // ID percakapan yang sedang dibuka
  const [activeConversationId, setActiveConversationId] = useState<string | null>(null);

  // Status pemuatan daftar percakapan
  const [loadingConversations, setLoadingConversations] = useState(true);
  const [dashboardStats, setDashboardStats] = useState<ProductivityInsights | null>(null);

  // State dialog konfirmasi hapus percakapan
  const [deleteTarget, setDeleteTarget] = useState<{
    id: string;
    title: string;
    isArchived: boolean;
  } | null>(null);
  const [isDeletingConversation, setIsDeletingConversation] = useState(false);
  const [deleteError, setDeleteError] = useState("");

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
    void getProductivityInsights().then(setDashboardStats).catch(() => {});
    const unsubscribe = subscribeProductivityUpdated(["tasks", "calendar", "insights", "all"], () => {
      void getProductivityInsights().then(setDashboardStats).catch(() => {});
    });
    void summarizeExistingConversationTitles()
      .then((updatedCount) => {
        if (updatedCount > 0) {
          void loadConversations(false);
        }
      })
      .catch(() => {});
    return unsubscribe;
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

  let unlistenOpenConv: (() => void) | null = null;
  void listen<string>("aera:open-conversation", (event) => {
    const convId = event.payload;
    setActivePage("chat");
    if (convId) {
      setActiveConversationId(convId);
      void loadConversations(false);
    }
    const triggerFocus = () => {
      window.dispatchEvent(new CustomEvent("aera:focus-chat-input"));
    };
    window.requestAnimationFrame(triggerFocus);
    window.setTimeout(triggerFocus, 120);
    window.setTimeout(triggerFocus, 280);
  }).then((fn) => {
    unlistenOpenConv = fn;
  });

    // Sync saved Screen Vision global shortcut on app startup
    const svCfg = loadScreenVisionSettings();
    void updateScreenVisionShortcut(svCfg.enabled ? svCfg.shortcut || null : null).catch(() => {});

  // Hapus listener ketika komponen dilepas
  return () => {
      window.removeEventListener(
          "conversation-updated",
          handleConversationUpdate
      );
      unlistenOpenConv?.();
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

  const [isFullscreen, setIsFullscreen] = useState(false);

  const activePageRef = useRef<Page>(activePage);
  activePageRef.current = activePage;
  const contentScrollRef = useRef<HTMLDivElement | null>(null);

  // Sinkronkan navigasi halaman dengan Floating Sidebar window & reset scroll posisi atas
  useEffect(() => {
    void emit("aera:active-page", activePage);
    if (contentScrollRef.current) {
      contentScrollRef.current.scrollTop = 0;
    }
  }, [activePage]);

  useEffect(() => {
    let unlistenNavigate: (() => void) | undefined;
    let unlistenRequest: (() => void) | undefined;
    let unlistenFullscreen: (() => void) | undefined;
    let unlistenProductivitySynced: (() => void) | undefined;

    const handleWindowFocus = () => {
      void syncAllConnectedProviders("focus", false).catch(() => {});
    };

    const handleWindowOnline = () => {
      void syncAllConnectedProviders("online", false).catch(() => {});
    };

    const handleSelectReportTemplate = () => {
      setActivePage("chat");
      if (!activeConversationId) {
        void handleNewChat();
      }
    };

    window.addEventListener("focus", handleWindowFocus);
    window.addEventListener("online", handleWindowOnline);
    window.addEventListener(SELECT_REPORT_TEMPLATE_EVENT, handleSelectReportTemplate);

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

      unlistenProductivitySynced = await listen<AutoSyncSummary>(
        "aera:productivity-synced",
        (event) => {
          const domains =
            event.payload?.domains && event.payload.domains.length > 0
              ? event.payload.domains
              : ["tasks", "calendar", "insights"];
          emitProductivityUpdated(domains);
        },
      );
    }

    void setupSync();

    return () => {
      window.removeEventListener("focus", handleWindowFocus);
      window.removeEventListener("online", handleWindowOnline);
      if (unlistenNavigate) unlistenNavigate();
      if (unlistenRequest) unlistenRequest();
      if (unlistenFullscreen) unlistenFullscreen();
      if (unlistenProductivitySynced) unlistenProductivitySynced();
    };
  }, []);

  // Terapkan tampilan tersimpan saat aplikasi dibuka + pasang shortcut zoom window (Cmd+/Cmd-/Cmd0)
  useEffect(() => {
    const initialAppearance = loadAppearancePreferences();
    applyAppearanceToDocument(initialAppearance, {
      applyNativeZoom: true,
      broadcast: true,
    });

    const applyZoomAction = (action: "in" | "out" | "reset") => {
      const current = loadAppearancePreferences();
      const targetZoom =
        action === "reset"
          ? 1.0
          : clampZoom(
              current.zoom + (action === "in" ? ZOOM_STEP : -ZOOM_STEP),
            );
      if (targetZoom === current.zoom && action !== "reset") {
        emitToast(`Zoom: ${Math.round(targetZoom * 100)}%`, "info");
        return;
      }
      const next = saveAndApplyAppearance({ ...current, zoom: targetZoom }, true);
      emitToast(`Zoom: ${Math.round(next.zoom * 100)}%`, "info");
    };

    const handleKeyDown = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return;

      if (
        event.key === "=" ||
        event.key === "+" ||
        event.code === "Equal" ||
        event.code === "NumpadAdd"
      ) {
        event.preventDefault();
        applyZoomAction("in");
      } else if (
        event.key === "-" ||
        event.key === "_" ||
        event.code === "Minus" ||
        event.code === "NumpadSubtract"
      ) {
        event.preventDefault();
        applyZoomAction("out");
      } else if (
        event.key === "0" ||
        event.code === "Digit0" ||
        event.code === "Numpad0"
      ) {
        event.preventDefault();
        applyZoomAction("reset");
      }
    };

    window.addEventListener("keydown", handleKeyDown);

    let unlistenZoomAction: (() => void) | undefined;
    void listen<"in" | "out" | "reset">("aera:zoom-action", (event) => {
      if (event.payload) {
        applyZoomAction(event.payload);
      }
    }).then((unlisten) => {
      unlistenZoomAction = unlisten;
    });

    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      if (unlistenZoomAction) unlistenZoomAction();
    };
  }, []);

  // Reusable page heading
  const currentPage = pageInfo[activePage];

  // Drag window hanya dari header atas (titlebar AERA / ...) saat mode windowed
  function handleHeaderDragMouseDown(e: React.MouseEvent<HTMLElement>) {
    if (isFullscreen || e.button !== 0 || e.detail > 1) return;
    const target = e.target as HTMLElement | null;
    if (!target) return;
    if (target.closest('button, a, input, textarea, select, [role="button"], [data-no-window-drag]')) {
      return;
    }

    const startX = e.clientX;
    const startY = e.clientY;
    let dragStarted = false;

    const cleanup = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", cleanup);
      window.removeEventListener("blur", cleanup);
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      if (dragStarted) return;
      if ((moveEvent.buttons & 1) === 0) {
        cleanup();
        return;
      }
      if (Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY) >= 4) {
        dragStarted = true;
        cleanup();
        void getCurrentWindow().startDragging().catch(() => {});
      }
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", cleanup);
    window.addEventListener("blur", cleanup);
  }

  return (
    <main
      data-fullscreen={isFullscreen ? "true" : "false"}
      style={
        {
          "--sidebar-offset": isFullscreen ? "260px" : "230px",
          paddingLeft: "calc(var(--sidebar-offset) / var(--aera-zoom, 1))",
          backgroundImage:
            "radial-gradient(circle at 78% 12%, rgba(var(--aera-accent-rgb), 0.16), transparent 52%), radial-gradient(circle at 22% 88%, rgba(var(--aera-accent-rgb), 0.12), transparent 48%), linear-gradient(160deg, #0a101d 0%, #0f182b 55%, #0c1424 100%)",
        } as React.CSSProperties
      }
      className="aera-app-shell flex h-screen w-full overflow-hidden"
    >
      {/* Main content area (floating sidebar berada di window terpisah yang menonjol 18px di kiri) */}
      <section className="flex h-screen min-w-0 flex-1 flex-col overflow-hidden">
        <header
          onMouseDown={handleHeaderDragMouseDown}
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
          ref={contentScrollRef}
          className={
            activePage === "chat"
              ? "flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden px-9 pt-2.5 pb-5"
              : `min-w-0 flex-1 overflow-x-hidden overflow-y-auto px-10 pt-4 pb-[52px] max-[1050px]:px-6 max-[1050px]:py-[30px] ${
                  activePage === "dashboard" ? "scrollbar-hidden" : ""
                }`
          }
        >
          {/* Page heading (animasi halus saat berpindah tab) */}
          <div
            key={`heading-${activePage}`}
            className={`animate-page-enter ${activePage === "chat" ? "mb-3 shrink-0" : "mb-[34px]"}`}
          >
            <div>
              <h1 className="mb-[7px]">{currentPage.title}</h1>
              <p className="mb-0 text-[13px]">{currentPage.description}</p>
            </div>
          </div>

          {/* Dashboard */}
          {activePage === "dashboard" && (
            <div className="animate-page-enter max-w-[1050px] [[data-fullscreen=true]_&]:max-w-none">
              <section
                className="aera-dashboard-hero relative mb-[42px] flex min-h-[210px] items-center gap-6 overflow-hidden rounded-[18px] border p-[34px]"
                style={{
                  borderColor: "rgba(var(--aera-accent-rgb), 0.22)",
                  backgroundImage:
                    "radial-gradient(circle at 85% 20%, rgba(var(--aera-accent-rgb), 0.2), transparent 44%), linear-gradient(135deg, #172943, #131f32)",
                }}
              >
                <div
                  className="grid h-[58px] w-[58px] shrink-0 place-items-center rounded-[17px] border bg-accent-soft text-[30px] text-accent"
                  style={{ borderColor: "rgba(var(--aera-accent-rgb), 0.3)" }}
                >
                  <AeraLogo size={30} />
                </div>

                <div>
                  <span className="text-[10px] font-bold tracking-[0.14em] text-accent">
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
                    description: dashboardStats
                      ? `${dashboardStats.active_tasks} active · ${dashboardStats.completed_tasks} completed`
                      : "Organize your daily activities.",
                    icon: "✓",
                    page: "tasks" as Page,
                  },
                  {
                    title: "Scheduling",
                    description: dashboardStats
                      ? `${dashboardStats.scheduled_sessions_count} focus sessions scheduled`
                      : "Keep your schedule organized.",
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

          {/* Settings — Expandable solid cards (all collapsed by default, multi-open, persisted) */}
          {activePage === "settings" && (
            <div className="animate-page-enter max-w-[920px] [[data-fullscreen=true]_&]:max-w-none">
              <SettingsSectionCard
                storageKey="productivity-sync"
                title="Tasks, Schedule & Sync"
                description="Configure Apple Calendar, Google Calendar, Apple Reminders two-way sync, notifications, and working hours."
                icon={CalendarSync}
              >
                <ProductivitySyncSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="ai-providers"
                title="AI Providers & API Keys"
                description="Manage TokenMurah, OpenAI, and Gemini provider variants and encrypted vault credentials."
                icon={Cpu}
              >
                <ProviderManagementSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="model-catalog"
                title="Model Catalog"
                description="Browse available models discovered across your configured providers."
                icon={Layers}
              >
                <ModelCatalogSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="model-routing"
                title="Model Routing & Fallback"
                description="Configure primary and fallback models for Quick, Conversation, and Deep modes."
                icon={Route}
              >
                <RoutingSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="image-generation"
                title="Image Generation"
                description="Choose provider, variant, catalog or custom image model, default aspect ratio, and auto-fallback for AI image generation."
                icon={ImageIcon}
              >
                <ImageGenerationSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="floating-voice"
                title="Floating Bar & Voice"
                description="Configure voice transcription models, Manual/Auto/Meeting modes, TTS speed, and Floating Bar behavior."
                icon={Mic}
              >
                <FloatingVoiceSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="screen-vision"
                title="Screen Vision"
                description="Configure macOS Screen Recording permission, custom Global Shortcut, default capture mode, image quality, and Quick Action Chips."
                icon={ScanEye}
              >
                <ScreenVisionSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="quiz-arena"
                title="Quiz Arena (Flows)"
                description="Configure default Strict vs Enriched material scoping, question count, difficulty, timer, speed scoring, sound effects, and instant explanations."
                icon={Gamepad2}
              >
                <QuizArenaSettings />
              </SettingsSectionCard>

              <SettingsSectionCard
                storageKey="personalization"
                title="Personalization & Preferences"
                description="Customize AERA's response style, on-demand web access, text size, window zoom, interface density, and identity accent color."
                icon={SlidersHorizontal}
              >
                <PreferencesSettings />
              </SettingsSectionCard>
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
              className={`flex min-h-0 flex-1 flex-col overflow-hidden ${
                activePage === "chat" ? "animate-page-enter" : ""
              }`}
              style={{ display: activePage === "chat" ? "flex" : "none" }}
            >
              <Chat
                isActive={activePage === "chat"}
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
          {activePage === "memory" && (
            <div className="animate-page-enter">
              <MemoryPage />
            </div>
          )}

          {/* Tasks */}
          {activePage === "tasks" && (
            <div className="animate-page-enter">
              <TasksPage />
            </div>
          )}

          {/* Scheduling & Unified Calendar */}
          {activePage === "scheduling" && (
            <div className="animate-page-enter">
              <SchedulingPage />
            </div>
          )}

          {/* File Library */}
          {activePage === "files" && (
            <div className="animate-page-enter">
              <FilesPage />
            </div>
          )}

          {/* Productivity Insights */}
          {activePage === "insights" && (
            <div className="animate-page-enter">
              <InsightsPage />
            </div>
          )}

          {/* Flows Hub (Quiz Arena & Automations) */}
          {activePage === "flows" && (
            <div className="animate-page-enter">
              <FlowsPage />
            </div>
          )}

          {/* Placeholder for pages that are not implemented yet */}
          {!["dashboard", "settings", "chat", "memory", "tasks", "scheduling", "files", "insights", "flows"].includes(activePage) && (
            <section
              key={`placeholder-${activePage}`}
              className="animate-page-enter mx-auto my-[50px] flex max-w-[580px] flex-col items-center rounded-[18px] border border-border bg-surface px-[35px] py-[65px] text-center"
            >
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
      <TimerAlarmOverlay
        isPrimaryWindow
        onOpenTimers={() => setActivePage("scheduling")}
      />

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
