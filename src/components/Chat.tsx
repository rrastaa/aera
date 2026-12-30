import { useState, useRef, useEffect, useCallback } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  Send,
  Sparkles,
  Zap,
  MessageCircle,
  Brain,
  Copy,
  Check,
  RotateCcw,
  Pencil,
  X,
  ArrowDown,
  Square,
  PanelLeft,
  Plus,
  CheckSquare,
  Paperclip,
  UploadCloud,
  FileText,
  FileSpreadsheet,
  Presentation,
  Image as ImageIcon,
  LayoutTemplate,
  FileCode2,
  Loader2,
  Download,
  ExternalLink,
  Eye,
  AlertCircle,
  Lock,
  LockOpen,
  Mic,
  Monitor,
  ScanEye,
  Crop,
  ShieldOff,
  KeyRound,
} from "lucide-react";

import type {
  AIProvider,
} from "../services/secureStorage";
import {
  createProviderVariant,
  detectProviderFromApiKey,
  listProviderVariants,
} from "../services/secureStorage";
import ContextMentionPopup, {
  renderContextKindIcon,
} from "./ContextMentionPopup";
import {
  parseContextMentionTrigger,
  previewContextRef,
  searchContextMentions,
  type ContextMentionKind,
  type ContextMentionSuggestion,
  type ContextRef,
  type MentionTriggerMatch,
} from "../services/contextMentions";

import type {
  AIResponseMode,
  MemoryUpdateSummary,
  RoutingDecisionMetadata,
} from "../services/ai";
import {
  cancelAIStream,
  generateAIResponse,
  generateAIResponseStream,
} from "../services/ai";
import {
  ACCEPTED_FILE_EXTENSIONS,
  REPORT_TEMPLATES_UPDATED_EVENT,
  SELECT_REPORT_TEMPLATE_EVENT,
  exportStoredFile,
  formatFileSize,
  getFilePreview,
  linkFilesToMessage,
  listConversationFiles,
  listReportTemplates,
  openStoredFile,
  uploadBrowserFile,
  uploadFileFromPath,
  type FileRecord,
  type ReportOutputFormat,
  type ReportTemplateRecord,
} from "../services/files";
import FilePreviewModal from "./FilePreviewModal";
import AeraLogo from "./AeraLogo";
import ChatSearchBar, { useChatSearch } from "./ChatSearchBar";
import GeneratedImageCard from "./GeneratedImageCard";

import {
  createMessage,
  editUserMessage,
  listMessages,
  lockConversation,
  prepareRegenerateAssistantMessage,
  relockConversation,
  removeConversationLock,
  unlockConversation,
  updateConversationTitle,
  generateConversationTitle,
  type Conversation,
  type ConversationSearchResult,
} from "../services/conversation";
import ConversationPanel from "./ConversationPanel";
import MarkdownMessage from "./MarkdownMessage";
import ThinkingStatus from "./ThinkingStatus";
import { emitToast } from "./ToastNotice";
import {
  approveChatToolProposal,
  listConversationPendingProposals,
  proposeTasksFromText,
  rejectAIProposal,
  type AIProposal,
  type ToolProposalPreview,
} from "../services/productivity";
import { emitProductivityUpdated } from "../services/productivityEvents";
import { usePersistentState } from "../services/uiPreferences";
import {
  finishVoiceUtterance,
  getVoicePermissions,
  pollVoiceState,
  requestVoicePermissions,
  startVoiceListening,
  stopVoiceSession,
  transcribeVoiceAudio,
} from "../services/floatingBar";
import { loadFloatingVoiceSettings } from "../services/floatingVoiceSettings";
import { handleFormatShortcut } from "../services/textFormatting";
import {
  loadPromptDraft,
  normalizeDraftConversationKey,
  savePromptDraft,
  subscribePromptDrafts,
} from "../services/promptDrafts";
import GrillMeCard, {
  parseGrillMeBlocks,
  stripGrillMeDirective,
} from "./GrillMeCard";
import {
  captureScreenVision,
  openScreenVisionSettings,
} from "../services/screenVision";
import {
  SCREEN_VISION_SETTINGS_EVENT,
  SCREEN_VISION_SETTINGS_KEY,
  formatShortcutDisplay,
  loadScreenVisionSettings,
  type ScreenCaptureMode,
  type ScreenVisionSettings,
} from "../services/screenVisionSettings";

// Pilihan mode respons AI
const responseModes = [
  { id: "quick", label: "Quick", icon: Zap },
  { id: "conversation", label: "Conversation", icon: MessageCircle },
  { id: "deep", label: "Deep", icon: Brain },
] as const;

// Hapus tag internal <aera_tool_call>...</aera_tool_call> & JSON tool-call mentah (termasuk parsial saat streaming)
function isInternalToolJson(candidate: string): boolean {
  const t = candidate.trim();
  if (!t) return false;
  if (/"tool_name"\s*:/.test(t) && /"arguments"\s*:/.test(t)) return true;
  if (
    /"prompt"\s*:/.test(t) &&
    (/"aspect_ratio"\s*:/.test(t) ||
      /"style"\s*:/.test(t) ||
      /"filename"\s*:\s*"[^"]+\.(png|jpe?g|webp)"/i.test(t))
  ) {
    return true;
  }
  return false;
}

function stripToolCallTags(text: string): string {
  if (!text) return text;
  let cleaned = text
    .replace(/```[a-zA-Z0-9_-]*\s*<\s*a?era_tool_call>[\s\S]*?<\/\s*a?era_tool_call>\s*```/g, "")
    .replace(/<\s*a?era_tool_call>[\s\S]*?<\/\s*a?era_tool_call>/g, "")
    .replace(/<\s*a?era_tool_call>\s*[\{\[][\s\S]*$/g, "")
    .replace(/<\/?\s*a?era_tool_call\s*>/g, "")
    .replace(/```[a-zA-Z0-9_-]*\s*<aera_python_code>[\s\S]*?<\/aera_python_code>\s*```/g, "")
    .replace(/<aera_python_code>[\s\S]*?<\/aera_python_code>/g, "")
    .replace(/<aera_python_code[\s\S]*$/g, "")
    .replace(/<[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)[\s\S]*?<\/[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)>/g, "")
    .replace(/<[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)[\s\S]*$/g, "")
    .replace(/\{\s*"tool_name"\s*:[\s\S]*$/g, "")
    .replace(/```(?:xml|json|python)?\s*```/gi, "")
    .replace(/```(?:xml|json|python)?\s*$/gi, "");

  // Strip fenced ```json blocks containing internal tool-call payloads (complete or partial while streaming)
  cleaned = cleaned.replace(/```(?:json)?\s*\n([\s\S]*?)```/gi, (match, body: string) =>
    isInternalToolJson(body) ? "" : match,
  );
  cleaned = cleaned.replace(/```(?:json)?\s*\n([\s\S]*)$/i, (match, body: string) =>
    isInternalToolJson(body) ? "" : match,
  );

  // Strip standalone unwrapped JSON tool-call payload if entire response is raw JSON
  const trimmed = cleaned.trim();
  if (
    (trimmed.startsWith("[") || trimmed.startsWith("{")) &&
    isInternalToolJson(trimmed)
  ) {
    return "";
  }

  return cleaned.trim();
}

// Tipe data untuk setiap pesan di UI
interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  created_at: string;
  model?: string | null;
  mode?: string | null;
  routing?: RoutingDecisionMetadata;
  attachments?: FileRecord[];
  contextRefs?: ContextRef[];
  generatedFiles?: FileRecord[];
  memoryUpdates?: MemoryUpdateSummary[];
  isStreaming?: boolean;
  isError?: boolean;
  thinkingPrompt?: string;
  thinkingMode?: AIResponseMode;
  liveStatus?: string | null;
}

interface PendingAttachmentItem {
  localId: string;
  filename: string;
  sizeBytes: number;
  status: "uploading" | "ready" | "error";
  file?: FileRecord;
  error?: string;
  previewUrl?: string;
}

function FileCategoryIcon({ category, size = 14 }: { category: string; size?: number }) {
  switch (category) {
    case "image":
      return <ImageIcon size={size} className="shrink-0 text-[#7ee3b7]" />;
    case "spreadsheet":
      return <FileSpreadsheet size={size} className="shrink-0 text-[#65d6a4]" />;
    case "presentation":
      return <Presentation size={size} className="shrink-0 text-[#f5b461]" />;
    case "code":
      return <FileCode2 size={size} className="shrink-0 text-[#c3b8ff]" />;
    default:
      return <FileText size={size} className="shrink-0 text-[#8fb4ff]" />;
  }
}

interface ChatProps {
  isActive?: boolean;
  conversationId: string | null;
  conversations: Conversation[];
  archivedConversations: Conversation[];
  onNewChat: () => void;
  onSelectConversation: (id: string) => void;
  onDeleteConversation: (target: {
    id: string;
    title: string;
    isArchived: boolean;
  }) => void;
  onRenameConversation: (id: string, title: string) => Promise<void>;
  onArchiveConversation: (id: string) => Promise<void>;
  onRestoreConversation: (id: string) => Promise<void>;
  onSearchConversations: (query: string) => Promise<ConversationSearchResult[]>;
}

// Memformat timestamp SQLite (UTC) ke waktu lokal yang ringkas
function formatMessageTime(rawTimestamp: string): string {
  if (!rawTimestamp) return "";
  const normalized = rawTimestamp.includes("T")
    ? rawTimestamp
    : `${rawTimestamp.replace(" ", "T")}Z`;
  const parsed = new Date(normalized);
  if (Number.isNaN(parsed.getTime())) return "";

  return new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  }).format(parsed);
}

function isValidMode(value: string | null | undefined): value is AIResponseMode {
  return value === "quick" || value === "conversation" || value === "deep";
}

export default function Chat({
  isActive = true,
  conversationId,
  conversations,
  archivedConversations,
  onNewChat,
  onSelectConversation,
  onDeleteConversation,
  onRenameConversation,
  onArchiveConversation,
  onRestoreConversation,
  onSearchConversations,
}: ChatProps) {
  const [showConversations, setShowConversations] = usePersistentState<boolean>(
    "chat:showConversations",
    false,
    (v): v is boolean => typeof v === "boolean",
  );
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [isInitializing, setIsInitializing] = useState(true);
  const [input, setInput] = useState("");
  const [mode, setMode] = usePersistentState<AIResponseMode>(
    "chat:mode",
    "quick",
    (v): v is AIResponseMode => typeof v === "string" && isValidMode(v),
  );
  const [isLoading, setIsLoading] = useState(false);
  const [pendingProposals, setPendingProposals] = useState<AIProposal[]>([]);
  const [isProposingTask, setIsProposingTask] = useState(false);
  const [approvingProposalId, setApprovingProposalId] = useState<string | null>(null);
  const [lastExecutionNotice, setLastExecutionNotice] = useState<string | null>(null);

  // Attachment upload, drag-and-drop & preview state
  const [pendingAttachments, setPendingAttachments] = useState<PendingAttachmentItem[]>([]);
  const [isDragActive, setIsDragActive] = useState(false);
  const [draggedFileNames, setDraggedFileNames] = useState<string[]>([]);
  const [previewFileId, setPreviewFileId] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const dragDepthRef = useRef(0);

  // State untuk salin pesan & edit pesan user
  const [copiedMessageId, setCopiedMessageId] = useState<string | null>(null);
  const [expandedMemoryMsgId, setExpandedMemoryMsgId] = useState<string | null>(null);
  const [editingMessageId, setEditingMessageId] = useState<string | null>(null);
  const [editingContent, setEditingContent] = useState("");
  const [editError, setEditError] = useState("");

  // State & ref untuk smart auto-scroll dan tombol scroll-to-bottom
  const [showScrollToBottom, setShowScrollToBottom] = useState(false);
  const conversationScrollRef = useRef<HTMLDivElement | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const isNearBottomRef = useRef(true);

  // Ref untuk textarea auto-resize, history arrow navigation, dan pembatalan stream
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [historyIndex, setHistoryIndex] = useState<number | null>(null);
  const draftInputRef = useRef("");
  const draftSourceIdRef = useRef(`desktop-${Math.random().toString(36).slice(2)}`);
  const activeStreamIdRef = useRef<string | null>(null);
  const cancelledStreamRef = useRef(false);
  const activeConversationRef = useRef(conversationId);
  activeConversationRef.current = conversationId;

  // Per-conversation password lock & unlock state
  const [isConversationLocked, setIsConversationLocked] = useState(false);

  const chatSearch = useChatSearch({
    messages,
    containerRef: conversationScrollRef,
    enabled: Boolean(isActive && conversationId && !isConversationLocked),
    onJumpToMatch: () => {
      isNearBottomRef.current = false;
      setShowScrollToBottom(true);
    },
  });
  const [unlockPassword, setUnlockPassword] = useState("");
  const [unlockError, setUnlockError] = useState("");
  const [isUnlocking, setIsUnlocking] = useState(false);
  const [lockModalMode, setLockModalMode] = useState<"lock" | "remove" | null>(null);
  const [lockPassword, setLockPassword] = useState("");
  const [lockConfirmPassword, setLockConfirmPassword] = useState("");
  const [lockModalError, setLockModalError] = useState("");
  const [isLockSaving, setIsLockSaving] = useState(false);
  const [reloadNonce, setReloadNonce] = useState(0);

  // Desktop Chat live speech-to-text dictation state
  const [isDictating, setIsDictating] = useState(false);

  // Saved Report Templates picker state
  const [savedTemplates, setSavedTemplates] = useState<ReportTemplateRecord[]>([]);
  const [selectedTemplate, setSelectedTemplate] = useState<ReportTemplateRecord | null>(null);
  const [templateOutputFormat, setTemplateOutputFormat] = useState<"docx" | "pdf" | "both">("docx");
  const [templateGrillMeEnabled, setTemplateGrillMeEnabled] = useState<boolean>(true);
  const [templatePickerOpen, setTemplatePickerOpen] = useState(false);

  // Screen Vision state
  const [svSettings, setSvSettings] = useState<ScreenVisionSettings>(() =>
    loadScreenVisionSettings(),
  );
  const [screenMenuOpen, setScreenMenuOpen] = useState(false);
  const [isCapturingScreen, setIsCapturingScreen] = useState(false);
  const [screenPermissionBanner, setScreenPermissionBanner] = useState<string | null>(null);

  // Context mentions (/t-, /n-, /f-, /s-, /c-, /q-, /m-, /daily)
  const [contextRefs, setContextRefs] = useState<ContextRef[]>([]);
  const [mentionTrigger, setMentionTrigger] = useState<MentionTriggerMatch | null>(null);
  const [mentionKindOverride, setMentionKindOverride] = useState<ContextMentionKind | null>(null);
  const [mentionSuggestions, setMentionSuggestions] = useState<ContextMentionSuggestion[]>([]);
  const [mentionActiveIdx, setMentionActiveIdx] = useState(0);
  const [mentionLoading, setMentionLoading] = useState(false);
  const [previewingContext, setPreviewingContext] = useState<{
    ref: ContextRef;
    text: string;
  } | null>(null);

  const effectiveMentionKind =
    mentionTrigger?.kindFilter ?? mentionKindOverride;

  useEffect(() => {
    if (!mentionTrigger) {
      setMentionSuggestions([]);
      setMentionActiveIdx(0);
      return;
    }
    let cancelled = false;
    setMentionLoading(true);
    const timer = window.setTimeout(() => {
      void searchContextMentions(mentionTrigger.query, effectiveMentionKind)
        .then((items) => {
          if (!cancelled) {
            setMentionSuggestions(items);
            setMentionActiveIdx(0);
          }
        })
        .catch(() => {
          if (!cancelled) setMentionSuggestions([]);
        })
        .finally(() => {
          if (!cancelled) setMentionLoading(false);
        });
    }, 80);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [mentionTrigger, effectiveMentionKind]);

  const handleSelectMentionSuggestion = useCallback(
    (item: ContextMentionSuggestion) => {
      if (mentionTrigger) {
        const before = input.slice(0, mentionTrigger.startIdx);
        const after = input.slice(mentionTrigger.endIdx);
        const nextText = `${before}${after.startsWith(" ") ? after.slice(1) : after}`;
        setInput(nextText);
        requestAnimationFrame(() => {
          textareaRef.current?.focus();
          textareaRef.current?.setSelectionRange(before.length, before.length);
        });
      }
      setContextRefs((prev) => {
        const exists = prev.some(
          (r) =>
            r.kind === item.kind &&
            r.id === item.id &&
            (r.filter ?? null) === (item.filter ?? null),
        );
        if (exists) return prev;
        return [
          ...prev,
          {
            kind: item.kind,
            id: item.id,
            filter: item.filter ?? null,
            label: item.label,
            subtitle: item.subtitle,
          },
        ];
      });
      setMentionTrigger(null);
      setMentionKindOverride(null);
    },
    [input, mentionTrigger],
  );

  const handlePreviewContextChip = useCallback(async (refItem: ContextRef) => {
    try {
      const text = await previewContextRef(refItem);
      setPreviewingContext({ ref: refItem, text });
    } catch (err) {
      emitToast(`Failed to preview context: ${String(err)}`, "error");
    }
  }, []);

  // Quick API Key inline setup state (when no provider key is configured yet)
  const [hasConfiguredProvider, setHasConfiguredProvider] = useState<boolean | null>(null);
  const [quickApiKey, setQuickApiKey] = useState("");
  const [quickProvider, setQuickProvider] = useState<AIProvider>("gemini");
  const [quickBaseUrl, setQuickBaseUrl] = useState("");
  const [quickProviderManual, setQuickProviderManual] = useState(false);
  const [quickSaving, setQuickSaving] = useState(false);
  const [quickError, setQuickError] = useState("");

  const refreshConfiguredProviders = useCallback(async () => {
    try {
      const variants = await listProviderVariants();
      setHasConfiguredProvider(variants.some((v) => v.enabled && v.configured));
    } catch {
      setHasConfiguredProvider(null);
    }
  }, []);

  useEffect(() => {
    void refreshConfiguredProviders();
    const onCredsUpdated = () => {
      void refreshConfiguredProviders();
    };
    window.addEventListener("aera:credentials-updated", onCredsUpdated);
    return () => {
      window.removeEventListener("aera:credentials-updated", onCredsUpdated);
    };
  }, [refreshConfiguredProviders]);

  const handleQuickApiKeyChange = (value: string) => {
    setQuickApiKey(value);
    if (quickError) setQuickError("");
    const detected = detectProviderFromApiKey(value);
    if (detected && !quickProviderManual) {
      setQuickProvider(detected);
    }
  };

  const handleQuickSaveApiKey = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = quickApiKey.trim();
    if (!trimmed) {
      setQuickError("Masukkan API key terlebih dahulu.");
      return;
    }
    const trimmedBaseUrl = quickBaseUrl.trim();
    if (quickProvider === "custom" && !trimmedBaseUrl) {
      setQuickError("Masukkan Base URL endpoint (contoh: https://api.aivokey.com/v1).");
      return;
    }
    setQuickSaving(true);
    setQuickError("");
    try {
      await createProviderVariant({
        providerId: quickProvider,
        name: "",
        baseUrl: trimmedBaseUrl || null,
        apiKey: trimmed,
        enabled: true,
      });
      setQuickApiKey("");
      setQuickBaseUrl("");
      setQuickProviderManual(false);
      setHasConfiguredProvider(true);
      window.dispatchEvent(new CustomEvent("aera:credentials-updated"));
      emitToast("API key tersimpan. Aera siap digunakan!", "success");
    } catch (err) {
      setQuickError(String(err));
    } finally {
      setQuickSaving(false);
    }
  };

  useEffect(() => {
    const activeKey = normalizeDraftConversationKey(conversationId);
    return subscribePromptDrafts((payload) => {
      if (payload.sourceId === draftSourceIdRef.current) return;
      if (payload.conversationId === activeKey) {
        setInput(payload.text);
        draftInputRef.current = payload.text;
      }
    });
  }, [conversationId]);

  useEffect(() => {
    const syncSv = () => setSvSettings(loadScreenVisionSettings());
    const onStorage = (e: StorageEvent) => {
      if (e.key === SCREEN_VISION_SETTINGS_KEY) syncSv();
    };
    window.addEventListener(SCREEN_VISION_SETTINGS_EVENT, syncSv);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(SCREEN_VISION_SETTINGS_EVENT, syncSv);
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  const hasScreenCaptureAttachment = pendingAttachments.some(
    (item) =>
      item.status === "ready" &&
      (item.filename.startsWith("screen-snip-") || item.filename.startsWith("screen-full-")),
  );

  async function handleCaptureScreen(captureMode: ScreenCaptureMode) {
    if (!conversationId || isCapturingScreen || isLoading) return;
    setScreenMenuOpen(false);
    setScreenPermissionBanner(null);
    setIsCapturingScreen(true);
    try {
      const res = await captureScreenVision({
        mode: captureMode,
        conversationId,
        hideFloatingBar: false,
      });
      if (res.permission_denied) {
        setScreenPermissionBanner(
          res.error || "Izin macOS Screen Recording belum aktif.",
        );
        return;
      }
      if (res.cancelled || !res.captured || !res.file) {
        return;
      }
      let previewUrl: string | undefined;
      try {
        const preview = await getFilePreview(res.file.id);
        if (preview.data_url) previewUrl = preview.data_url;
      } catch {
        // Ignore preview error
      }
      setPendingAttachments((prev) => [
        ...prev,
        {
          localId: crypto.randomUUID(),
          filename: res.file!.display_name,
          sizeBytes: res.file!.size_bytes,
          status: "ready",
          file: res.file!,
          previewUrl,
        },
      ]);
      window.setTimeout(() => textareaRef.current?.focus(), 60);
    } catch (err) {
      emitToast(`Screen Vision gagal: ${String(err)}`, "error");
    } finally {
      setIsCapturingScreen(false);
    }
  }

  const slashQuery = input.startsWith("/") && !input.includes(" ") ? input.toLowerCase() : null;
  const showSlashMenu =
    slashQuery !== null && "/grill-me".startsWith(slashQuery) && slashQuery !== "/grill-me";

  useEffect(() => {
    const loadTpls = () => {
      void listReportTemplates().then(setSavedTemplates).catch(() => {});
    };
    loadTpls();
    const onSelectTemplate = (e: Event) => {
      const tpl = (e as CustomEvent<ReportTemplateRecord>).detail;
      if (!tpl) return;
      setSelectedTemplate(tpl);
      const resolvedFmt: "docx" | "pdf" | "both" =
        tpl.default_output_format === "same"
          ? tpl.template_format
          : tpl.default_output_format;
      setTemplateOutputFormat(resolvedFmt);
      setTemplatePickerOpen(false);
      window.setTimeout(() => textareaRef.current?.focus(), 80);
    };
    const onFocusChatInput = () => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      const len = el.value.length;
      try {
        el.setSelectionRange(len, len);
      } catch {
        // ignore selection errors
      }
    };
    window.addEventListener(REPORT_TEMPLATES_UPDATED_EVENT, loadTpls);
    window.addEventListener(SELECT_REPORT_TEMPLATE_EVENT, onSelectTemplate);
    window.addEventListener("aera:focus-chat-input", onFocusChatInput);
    return () => {
      window.removeEventListener(REPORT_TEMPLATES_UPDATED_EVENT, loadTpls);
      window.removeEventListener(SELECT_REPORT_TEMPLATE_EVENT, onSelectTemplate);
      window.removeEventListener("aera:focus-chat-input", onFocusChatInput);
    };
  }, []);
  const [isDictationTranscribing, setIsDictationTranscribing] = useState(false);
  const dictationBaseInputRef = useRef("");
  const dictationLocaleRef = useRef<"id-ID" | "en-US">("id-ID");
  const dictationBusyRef = useRef(false);

  const toggleDesktopDictation = useCallback(async () => {
    if (dictationBusyRef.current) return;
    if (isDictating) {
      dictationBusyRef.current = true;
      setIsDictating(false);
      try {
        await finishVoiceUtterance().catch(() => {});
        // Wait briefly for native final_transcript or WAV buffer
        let finalText = "";
        let wavB64: string | null = null;
        for (let i = 0; i < 12; i++) {
          const st = await pollVoiceState().catch(() => null);
          if (st?.final_transcript?.trim()) {
            finalText = st.final_transcript.trim();
            break;
          }
          if (st?.audio_wav_base64) {
            wavB64 = st.audio_wav_base64;
            break;
          }
          if (st?.partial_transcript?.trim()) {
            finalText = st.partial_transcript.trim();
          }
          await new Promise((r) => window.setTimeout(r, 80));
        }
        await stopVoiceSession().catch(() => {});

        if (!finalText && wavB64) {
          setIsDictationTranscribing(true);
          try {
            const cfg = await loadFloatingVoiceSettings();
            const opts =
              cfg.transcriptionMode === "custom"
                ? {
                    provider: cfg.transcriptionProvider,
                    variantId: cfg.transcriptionVariantId,
                    model: cfg.transcriptionModel,
                  }
                : undefined;
            finalText = (
              await transcribeVoiceAudio(wavB64, dictationLocaleRef.current, opts)
            ).trim();
          } finally {
            setIsDictationTranscribing(false);
          }
        }

        if (finalText) {
          const base = dictationBaseInputRef.current.trim();
          const merged = base ? `${base} ${finalText}` : finalText;
          setInput(merged);
          window.requestAnimationFrame(() => textareaRef.current?.focus());
        }
      } catch (err) {
        emitToast(`Dictation failed: ${String(err)}`, "error");
      } finally {
        dictationBusyRef.current = false;
      }
      return;
    }

    // Start dictation
    dictationBusyRef.current = true;
    try {
      const cfg = await loadFloatingVoiceSettings();
      dictationLocaleRef.current = cfg.defaultLocale;
      let perms = await getVoicePermissions().catch(() => null);
      if (perms && !perms.ready) {
        perms = await requestVoicePermissions().catch(() => perms);
      }
      if (perms && perms.microphone !== "authorized") {
        emitToast(
          "Akses mikrofon belum diizinkan. Aktifkan di System Settings → Privacy & Security → Microphone.",
          "error",
        );
        return;
      }
      dictationBaseInputRef.current = input;
      await startVoiceListening(cfg.defaultLocale, false, cfg.vadSilenceSeconds);
      setIsDictating(true);
    } catch (err) {
      emitToast(`Gagal memulai mikrofon: ${String(err)}`, "error");
    } finally {
      dictationBusyRef.current = false;
    }
  }, [isDictating, input]);

  useEffect(() => {
    if (!isDictating) return;
    const timer = window.setInterval(() => {
      void pollVoiceState()
        .then((st) => {
          if (st.partial_transcript?.trim()) {
            const base = dictationBaseInputRef.current.trim();
            const live = st.partial_transcript.trim();
            setInput(base ? `${base} ${live}` : live);
          }
        })
        .catch(() => {});
    }, 110);
    return () => {
      window.clearInterval(timer);
    };
  }, [isDictating]);

  useEffect(() => {
    return () => {
      if (isDictating) {
        void stopVoiceSession().catch(() => {});
      }
    };
  }, [isDictating]);

  // Memuat riwayat pesan setiap kali percakapan aktif berubah
  useEffect(() => {
    let cancelled = false;

    setEditingMessageId(null);
    setEditingContent("");
    setEditError("");
    setHistoryIndex(null);
    const savedDraft = loadPromptDraft(conversationId);
    setInput(savedDraft);
    draftInputRef.current = savedDraft;
    isNearBottomRef.current = true;
    setShowScrollToBottom(false);
    setIsConversationLocked(false);
    setUnlockPassword("");
    setUnlockError("");

    async function loadMessages() {
      if (!conversationId) {
        setMessages([]);
        setIsInitializing(false);
        return;
      }

      setIsInitializing(true);
      setMessages([]);

      try {
        const [savedMessages, convFiles] = await Promise.all([
          listMessages(conversationId),
          listConversationFiles(conversationId).catch(() => []),
        ]);

        const attachmentsByMsg = new Map<string, FileRecord[]>();
        const generatedByMsg = new Map<string, FileRecord[]>();
        for (const entry of convFiles) {
          if (!entry.message_id) continue;
          if (entry.link_role === "generated") {
            const list = generatedByMsg.get(entry.message_id) ?? [];
            if (!list.some((f) => f.id === entry.file.id)) list.push(entry.file);
            generatedByMsg.set(entry.message_id, list);
          } else {
            const list = attachmentsByMsg.get(entry.message_id) ?? [];
            if (!list.some((f) => f.id === entry.file.id)) list.push(entry.file);
            attachmentsByMsg.set(entry.message_id, list);
          }
        }

        if (!cancelled) {
          setIsConversationLocked(false);
          setMessages(
            savedMessages.map((message) => {
              let parsedRefs: ContextRef[] | undefined;
              if (message.context_refs_json) {
                try {
                  const arr = JSON.parse(message.context_refs_json);
                  if (Array.isArray(arr) && arr.length > 0) {
                    parsedRefs = arr as ContextRef[];
                  }
                } catch {
                  // ignore malformed JSON
                }
              }
              return {
                id: message.id,
                role: message.role as "user" | "assistant",
                content: message.content,
                created_at: message.created_at,
                model: message.model,
                mode: message.mode,
                attachments: attachmentsByMsg.get(message.id),
                contextRefs: parsedRefs,
                generatedFiles: generatedByMsg.get(message.id),
              };
            }),
          );
        }
      } catch (error) {
        if (!cancelled && String(error).includes("CONVERSATION_LOCKED")) {
          setIsConversationLocked(true);
          setMessages([]);
        } else {
          console.error("Failed to load messages:", error);
        }
      } finally {
        if (!cancelled) {
          setIsInitializing(false);
        }
      }
    }

    void loadMessages();

    return () => {
      cancelled = true;
      if (activeStreamIdRef.current) {
        cancelledStreamRef.current = true;
        void cancelAIStream(activeStreamIdRef.current);
        activeStreamIdRef.current = null;
      }
    };
  }, [conversationId, reloadNonce]);

  // Menyesuaikan tinggi textarea secara otomatis sesuai isi
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 160)}px`;
  }, [input]);

  // Scroll otomatis hanya jika pengguna memang berada dekat bagian bawah
  useEffect(() => {
    if (isNearBottomRef.current && conversationScrollRef.current) {
      conversationScrollRef.current.scrollTop =
        conversationScrollRef.current.scrollHeight;
    }
  }, [messages, isLoading]);

  const refreshConversationProposals = useCallback(async (convId: string | null) => {
    if (!convId) {
      setPendingProposals([]);
      return;
    }
    try {
      const props = await listConversationPendingProposals(convId);
      setPendingProposals(props);
    } catch {
      // ignore outside Tauri runtime
    }
  }, []);

  useEffect(() => {
    void refreshConversationProposals(conversationId);
    setLastExecutionNotice(null);
  }, [conversationId, refreshConversationProposals]);

  const handleSelectOptions = useCallback((selectedText: string) => {
    setInput(selectedText);
    textareaRef.current?.focus();
  }, []);

  function handleConversationWheel(event: React.WheelEvent<HTMLDivElement>) {
    if (event.deltaY < -2) {
      isNearBottomRef.current = false;
      setShowScrollToBottom(true);
    }
  }

  function handleConversationScroll() {
    const container = conversationScrollRef.current;
    if (!container) return;

    const distanceFromBottom =
      container.scrollHeight - container.scrollTop - container.clientHeight;
    const nearBottom = distanceFromBottom < 80;
    isNearBottomRef.current = nearBottom;
    setShowScrollToBottom(!nearBottom);
  }

  function scrollToBottom() {
    isNearBottomRef.current = true;
    setShowScrollToBottom(false);
    bottomRef.current?.scrollIntoView({
      behavior: "smooth",
      block: "end",
    });
  }

  async function handleCopyMessage(id: string, content: string) {
    try {
      await navigator.clipboard.writeText(content);
      setCopiedMessageId(id);
      window.setTimeout(() => {
        setCopiedMessageId((current) => (current === id ? null : current));
      }, 1800);
    } catch (error) {
      console.error("Failed to copy message:", error);
    }
  }

  // Memajukan indeks string dengan aman tanpa memotong pasangan surrogate emoji
  function advanceSafeCodePointBoundary(
    text: string,
    targetIndex: number,
  ): number {
    if (targetIndex >= text.length) return text.length;
    if (targetIndex <= 0) return 0;
    const code = text.charCodeAt(targetIndex - 1);
    // Jika berakhir tepat pada high surrogate (0xD800..0xDBFF), majukan 1 unit agar low surrogate ikut terbawa
    if (code >= 0xd800 && code <= 0xdbff && targetIndex < text.length) {
      return targetIndex + 1;
    }
    return targetIndex;
  }

  async function handleFilesSelected(fileList: FileList | File[]) {
    const incoming = Array.from(fileList);
    if (incoming.length === 0) return;

    for (const file of incoming) {
      const localId = crypto.randomUUID();
      const isImg = file.type.startsWith("image/");
      const previewUrl = isImg ? URL.createObjectURL(file) : undefined;

      setPendingAttachments((prev) => [
        ...prev,
        {
          localId,
          filename: file.name,
          sizeBytes: file.size,
          status: "uploading",
          previewUrl,
        },
      ]);

      try {
        const res = await uploadBrowserFile(file, conversationId, null);
        setPendingAttachments((prev) =>
          prev.map((item) =>
            item.localId === localId
              ? {
                  ...item,
                  status: "ready",
                  file: res.file,
                  sizeBytes: res.file.size_bytes,
                }
              : item,
          ),
        );
        window.dispatchEvent(new CustomEvent("files-updated"));
      } catch (err) {
        const errMsg = String(err);
        setPendingAttachments((prev) =>
          prev.map((item) =>
            item.localId === localId
              ? { ...item, status: "error", error: errMsg }
              : item,
          ),
        );
        emitToast(`Could not attach "${file.name}": ${errMsg}`, "error");
      }
    }
  }

  const handleDroppedPaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      const targetConvId = activeConversationRef.current;

      for (const rawPath of paths) {
        const localId = crypto.randomUUID();
        const filename = rawPath.split(/[/\\]/).pop() || rawPath;

        setPendingAttachments((prev) => [
          ...prev,
          {
            localId,
            filename,
            sizeBytes: 0,
            status: "uploading",
          },
        ]);

        try {
          const res = await uploadFileFromPath(rawPath, targetConvId, null);
          let previewUrl: string | undefined;
          if (res.file.category === "image") {
            try {
              const prev = await getFilePreview(res.file.id);
              if (prev.data_url) previewUrl = prev.data_url;
            } catch {
              // ignore thumbnail preview error
            }
          }

          setPendingAttachments((prev) =>
            prev.map((item) =>
              item.localId === localId
                ? {
                    ...item,
                    status: "ready",
                    filename: res.file.display_name,
                    file: res.file,
                    sizeBytes: res.file.size_bytes,
                    previewUrl,
                  }
                : item,
            ),
          );
          window.dispatchEvent(new CustomEvent("files-updated"));
        } catch (err) {
          const errMsg = String(err);
          setPendingAttachments((prev) =>
            prev.map((item) =>
              item.localId === localId
                ? { ...item, status: "error", error: errMsg }
                : item,
            ),
          );
          emitToast(`Could not attach "${filename}": ${errMsg}`, "error");
        }
      }
    },
    [],
  );

  // Native Tauri 2 OS file drag-and-drop listener (handles Finder drags on macOS)
  useEffect(() => {
    if (!isActive) {
      setIsDragActive(false);
      setDraggedFileNames([]);
      return;
    }

    let unlisten: (() => void) | undefined;
    let cancelled = false;

    async function bindNativeDragDrop() {
      try {
        const stop = await getCurrentWebview().onDragDropEvent((event) => {
          if (cancelled) return;
          const payload = event.payload;
          if (payload.type === "enter") {
            const names = payload.paths.map((p) => p.split(/[/\\]/).pop() || p);
            setDraggedFileNames(names);
            setIsDragActive(true);
          } else if (payload.type === "over") {
            setIsDragActive(true);
          } else if (payload.type === "leave") {
            setIsDragActive(false);
            setDraggedFileNames([]);
          } else if (payload.type === "drop") {
            setIsDragActive(false);
            setDraggedFileNames([]);
            if (payload.paths.length > 0) {
              void handleDroppedPaths(payload.paths);
            }
          }
        });
        if (cancelled) {
          stop();
        } else {
          unlisten = stop;
        }
      } catch {
        // Outside Tauri runtime: HTML5 drag-and-drop handlers remain active
      }
    }

    void bindNativeDragDrop();

    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [isActive, handleDroppedPaths]);

  function removePendingAttachment(localId: string) {
    setPendingAttachments((prev) => {
      const target = prev.find((p) => p.localId === localId);
      if (target?.previewUrl?.startsWith("blob:")) {
        URL.revokeObjectURL(target.previewUrl);
      }
      return prev.filter((p) => p.localId !== localId);
    });
  }

  // Menjalankan streaming AI (dengan fallback non-streaming) dan animasi reveal adaptif berbasis rAF
  async function streamAndPersistAssistantResponse(
    targetMode: AIResponseMode,
    promptText: string,
    attachmentFileIds?: string[],
    activeContextRefs?: ContextRef[],
  ) {
    if (!conversationId) return;
    const targetConversationId = conversationId;
    const streamId = crypto.randomUUID();
    activeStreamIdRef.current = streamId;
    cancelledStreamRef.current = false;

    let accumulatedContent = "";
    let revealedLength = 0;
    let streamFinished = false;
    let rafId: number | null = null;
    let lastTickTime = 0;
    let resolveDrain: (() => void) | null = null;
    const placeholderId = `stream-${streamId}`;

    const stopRevealLoop = () => {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
        rafId = null;
      }
    };

    const pushDisplayedContent = (visibleText: string) => {
      if (activeConversationRef.current !== targetConversationId) return;
      const cleanVisible = stripToolCallTags(visibleText);
      setMessages((previous) =>
        previous.map((msg) =>
          msg.id === placeholderId ? { ...msg, content: cleanVisible } : msg,
        ),
      );
    };

    const tickReveal = (now: number) => {
      rafId = null;

      if (
        cancelledStreamRef.current ||
        activeConversationRef.current !== targetConversationId
      ) {
        if (resolveDrain) {
          resolveDrain();
          resolveDrain = null;
        }
        return;
      }

      const dt = lastTickTime > 0 ? Math.min(48, Math.max(8, now - lastTickTime)) : 16;
      lastTickTime = now;

      const backlog = accumulatedContent.length - revealedLength;
      if (backlog > 0) {
        // Jika tab/jendela sedang tersembunyi, selesaikan segera
        if (document.hidden) {
          revealedLength = accumulatedContent.length;
        } else {
          // Kecepatan dasar natural (~95 kar/detik) yang meningkat adaptif saat antrean panjang
          const charsPerMs = 0.095 + backlog / 190;
          const step = Math.max(1, Math.round(charsPerMs * dt));
          const nextIdx = advanceSafeCodePointBoundary(
            accumulatedContent,
            Math.min(accumulatedContent.length, revealedLength + step),
          );
          revealedLength = nextIdx;
          // Jika sedang melewati blok XML <aera_grill_...> yang sudah lengkap, lompat langsung ke akhir tag agar kartu segera tampil & bisa diklik
          const grillStart = accumulatedContent.indexOf("<aera_grill_");
          if (grillStart !== -1 && revealedLength >= grillStart) {
            const qEnd = accumulatedContent.indexOf("</aera_grill_question>", grillStart);
            const rEnd = accumulatedContent.indexOf("</aera_grill_ready>", grillStart);
            if (qEnd !== -1) {
              revealedLength = Math.max(revealedLength, qEnd + "</aera_grill_question>".length);
            } else if (rEnd !== -1) {
              revealedLength = Math.max(revealedLength, rEnd + "</aera_grill_ready>".length);
            }
          }
        }

        pushDisplayedContent(accumulatedContent.slice(0, revealedLength));
      }

      if (revealedLength < accumulatedContent.length) {
        rafId = window.requestAnimationFrame(tickReveal);
      } else if (streamFinished && resolveDrain) {
        resolveDrain();
        resolveDrain = null;
      }
    };

    const ensureRevealLoop = () => {
      if (rafId === null) {
        lastTickTime = performance.now();
        rafId = window.requestAnimationFrame(tickReveal);
      }
    };

    const waitUntilRevealDrained = () => {
      streamFinished = true;
      if (
        revealedLength >= accumulatedContent.length ||
        document.hidden ||
        accumulatedContent.includes("<aera_grill_")
      ) {
        stopRevealLoop();
        revealedLength = accumulatedContent.length;
        pushDisplayedContent(accumulatedContent);
        return Promise.resolve();
      }
      return new Promise<void>((resolve) => {
        resolveDrain = resolve;
        ensureRevealLoop();
        // Safety guard jika rAF di-throttle OS saat berpindah window/space
        window.setTimeout(() => {
          if (resolveDrain) {
            stopRevealLoop();
            revealedLength = accumulatedContent.length;
            pushDisplayedContent(accumulatedContent);
            resolveDrain();
            resolveDrain = null;
          }
        }, 2200);
      });
    };

    setMessages((previous) => [
      ...previous,
      {
        id: placeholderId,
        role: "assistant",
        content: "",
        created_at: new Date().toISOString(),
        isStreaming: true,
        thinkingPrompt: promptText,
        thinkingMode: targetMode,
      },
    ]);

    try {
      let response;
      try {
        response = await generateAIResponseStream(
          streamId,
          targetConversationId,
          targetMode,
          (delta) => {
            if (activeConversationRef.current !== targetConversationId) return;
            accumulatedContent += delta;
            ensureRevealLoop();
          },
          attachmentFileIds,
          (status) => {
            if (activeConversationRef.current !== targetConversationId) return;
            setMessages((previous) =>
              previous.map((msg) =>
                msg.id === placeholderId ? { ...msg, liveStatus: status } : msg,
              ),
            );
          },
          activeContextRefs,
        );
      } catch (streamError) {
        const errText = String(streamError);
        if (errText.toLowerCase().includes("cancelled")) {
          cancelledStreamRef.current = true;
          throw streamError;
        }
        // Hanya fallback ke endpoint non-streaming apabila provider tidak mendukung kapabilitas streaming.
        // Jangan ulangi request pada error autentikasi, validasi model, pembatalan, atau setelah fallback lintas-provider selesai di Rust.
        if (
          cancelledStreamRef.current ||
          accumulatedContent.length > 0 ||
          !errText.includes("Unsupported capability: streaming")
        ) {
          throw streamError;
        }
        response = await generateAIResponse(
          targetConversationId,
          targetMode,
          attachmentFileIds,
          activeContextRefs,
        );
        // Alirkan hasil non-streaming melalui buffer rAF agar tidak langsung muncul sekaligus
        accumulatedContent = response.content;
        ensureRevealLoop();
      }

      if (activeConversationRef.current !== targetConversationId) return;

      const rawCleanFinal = stripToolCallTags(response.content);
      const cleanAccumulated = stripToolCallTags(accumulatedContent);
      const cleanFinalContent =
        rawCleanFinal ||
        cleanAccumulated ||
        "Maaf, model tidak mengembalikan teks jawaban untuk pesan ini. Coba ulangi atau ganti ke mode Conversation/Deep.";
      // Jika AI menjalankan tool (mis. web_search / generate_image), hasil akhir menggantikan teks sementara
      // tanpa mengosongkan bubble yang sudah sempat tampil (hindari reset revealedLength ke 0).
      if (cleanFinalContent && cleanFinalContent !== cleanAccumulated) {
        accumulatedContent = cleanFinalContent;
        if (!cleanFinalContent.startsWith(cleanAccumulated.slice(0, revealedLength))) {
          stopRevealLoop();
          revealedLength = cleanFinalContent.length;
          pushDisplayedContent(cleanFinalContent);
        } else {
          revealedLength = Math.min(revealedLength, cleanFinalContent.length);
          ensureRevealLoop();
        }
      }

      await waitUntilRevealDrained();
      if (activeConversationRef.current !== targetConversationId) return;

      const savedAssistantMessage = await createMessage(
        targetConversationId,
        "assistant",
        cleanFinalContent,
        response.model,
        targetMode,
      );

      if (response.generated_files && response.generated_files.length > 0) {
        await linkFilesToMessage(
          response.generated_files.map((f) => f.id),
          targetConversationId,
          savedAssistantMessage.id,
          "generated",
        ).catch(() => {});
        window.dispatchEvent(new CustomEvent("files-updated"));
      }

      if (response.memory_updates && response.memory_updates.length > 0) {
        window.dispatchEvent(new CustomEvent("memories-updated"));
      }
      if (response.notes_updated) {
        emitProductivityUpdated(["notes"]);
      }

      window.dispatchEvent(new CustomEvent("conversation-updated"));

      setMessages((previous) =>
        previous.map((msg) =>
          msg.id === placeholderId
            ? {
                id: savedAssistantMessage.id,
                role: "assistant",
                content: savedAssistantMessage.content,
                created_at: savedAssistantMessage.created_at,
                model: savedAssistantMessage.model,
                mode: targetMode,
                routing: response.routing,
                generatedFiles: response.generated_files,
                memoryUpdates: response.memory_updates,
                isStreaming: false,
              }
            : msg,
        ),
      );
    } catch (error) {
      stopRevealLoop();
      if (resolveDrain) {
        (resolveDrain as () => void)();
        resolveDrain = null;
      }
      if (activeConversationRef.current !== targetConversationId) return;

      // Jika stream dibatalkan setelah menerima sebagian teks, simpan teks parsial sekali saja
      const cleanPartial = stripToolCallTags(accumulatedContent);
      if (cancelledStreamRef.current && cleanPartial.trim().length > 0) {
        try {
          const savedPartial = await createMessage(
            targetConversationId,
            "assistant",
            cleanPartial,
            null,
            targetMode,
          );
          setMessages((previous) =>
            previous.map((msg) =>
              msg.id === placeholderId
                ? {
                    id: savedPartial.id,
                    role: "assistant",
                    content: savedPartial.content,
                    created_at: savedPartial.created_at,
                    isStreaming: false,
                  }
                : msg,
            ),
          );
        } catch {
          setMessages((previous) =>
            previous.filter((msg) => msg.id !== placeholderId),
          );
        }
        return;
      }

      if (cancelledStreamRef.current) {
        setMessages((previous) =>
          previous.filter((msg) => msg.id !== placeholderId),
        );
        return;
      }

      // Ganti placeholder kosong dengan pesan error yang jelas
      setMessages((previous) =>
        previous.map((msg) =>
          msg.id === placeholderId
            ? {
                id: crypto.randomUUID(),
                role: "assistant",
                content: `Unable to generate response: ${String(error)}`,
                created_at: new Date().toISOString(),
                isStreaming: false,
                isError: true,
              }
            : msg,
        ),
      );
    } finally {
      stopRevealLoop();
      if (activeStreamIdRef.current === streamId) {
        activeStreamIdRef.current = null;
      }
      cancelledStreamRef.current = false;
      void refreshConversationProposals(targetConversationId);
    }
  }

  // Mengirim pesan baru dan menyimpannya ke SQLite
  async function handleSend(overrideText?: string, includePendingAttachments = false) {
    const isDirectAnswer = typeof overrideText === "string" && overrideText.trim().length > 0;
    const usePendingFiles = !isDirectAnswer || includePendingAttachments;
    const readyAttachments = usePendingFiles
      ? pendingAttachments
          .filter((item) => item.status === "ready" && item.file)
          .map((item) => item.file!)
      : [];
    const hasUploading =
      usePendingFiles && pendingAttachments.some((item) => item.status === "uploading");
    if (hasUploading) {
      emitToast("Please wait for file upload to finish.", "info");
      return;
    }

    const activeContextRefs = isDirectAnswer ? [] : contextRefs;
    const rawInput = isDirectAnswer ? overrideText.trim() : input.trim();
    const baseContent =
      rawInput ||
      (readyAttachments.length > 0
        ? `Please analyze the attached file${readyAttachments.length > 1 ? "s" : ""}.`
        : activeContextRefs.length > 0
          ? "Please read and analyze the attached workspace context."
          : "");
    if (!conversationId || !baseContent || isLoading) return;

    const activeTpl = isDirectAnswer ? null : selectedTemplate;
    const outputDirective =
      templateOutputFormat === "both"
        ? "BOTH Word (.docx) and PDF (.pdf) (use run_docx_python with also_export_pdf=true)"
        : templateOutputFormat === "pdf"
          ? "PDF (.pdf) (if template is .docx use run_docx_python with also_export_pdf=true; if .pdf use run_pdf_python)"
          : "Word (.docx) (use run_docx_python cloning template_file_id)";

    const grillPrefix =
      activeTpl && templateGrillMeEnabled && !/^\/grill-me(?:\s|$)/i.test(baseContent)
        ? "[GRILL_ME_MODE] "
        : "";

    const content = activeTpl
      ? `${grillPrefix}[Use Report Template: "${activeTpl.name}" | template_file_id="${activeTpl.file_id}" | format=.${activeTpl.template_format} | Requested Output: ${outputDirective}]\n\n${baseContent}`
      : baseContent;

    const isFirstMessage = messages.length === 0;
    const attachmentIds = readyAttachments.map((f) => f.id);
    if (activeTpl && !attachmentIds.includes(activeTpl.file_id)) {
      attachmentIds.push(activeTpl.file_id);
    }
    if (usePendingFiles) {
      pendingAttachments.forEach((item) => {
        if (item.previewUrl?.startsWith("blob:")) URL.revokeObjectURL(item.previewUrl);
      });
      setPendingAttachments([]);
    }
    if (!isDirectAnswer) {
      setSelectedTemplate(null);
      setTemplatePickerOpen(false);
      setContextRefs([]);
      setMentionTrigger(null);
      setMentionKindOverride(null);
      setPreviewingContext(null);
      setInput("");
      setHistoryIndex(null);
      draftInputRef.current = "";
      savePromptDraft(conversationId, "", draftSourceIdRef.current);
    }
    setIsLoading(true);
    isNearBottomRef.current = true;

    try {
      const contextRefsJson =
        activeContextRefs.length > 0 ? JSON.stringify(activeContextRefs) : null;
      const savedUserMessage = await createMessage(
        conversationId,
        "user",
        content,
        null,
        mode,
        contextRefsJson,
      );

      if (attachmentIds.length > 0) {
        await linkFilesToMessage(
          attachmentIds,
          conversationId,
          savedUserMessage.id,
          "attachment",
        ).catch(() => {});
      }

      if (isFirstMessage) {
        const title =
          content.length > 60 ? `${content.slice(0, 57)}...` : content;
        await updateConversationTitle(conversationId, title);
      }

      window.dispatchEvent(new CustomEvent("conversation-updated"));

      setMessages((previous) => [
        ...previous,
        {
          id: savedUserMessage.id,
          role: "user",
          content: savedUserMessage.content,
          created_at: savedUserMessage.created_at,
          attachments: readyAttachments.length > 0 ? readyAttachments : undefined,
          contextRefs: activeContextRefs.length > 0 ? activeContextRefs : undefined,
        },
      ]);

      await streamAndPersistAssistantResponse(
        mode,
        content,
        attachmentIds,
        activeContextRefs,
      );

      if (isFirstMessage) {
        void generateConversationTitle(conversationId)
          .then(() => {
            window.dispatchEvent(new CustomEvent("conversation-updated"));
          })
          .catch(() => {});
      }
    } catch (error) {
      setMessages((previous) => [
        ...previous,
        {
          id: crypto.randomUUID(),
          role: "assistant",
          content: `Sorry, something went wrong: ${String(error)}`,
          created_at: new Date().toISOString(),
          isError: true,
        },
      ]);
    } finally {
      setIsLoading(false);
    }
  }
  console.log("[AERA DEBUG]", {
    conversationId,
    input,
    isLoading,
  });

  // Membatalkan stream yang sedang berjalan
  function handleStopStream() {
    if (!activeStreamIdRef.current) return;
    cancelledStreamRef.current = true;
    void cancelAIStream(activeStreamIdRef.current);
  }

  // Memulai edit pesan user
  function startEditingMessage(message: ChatMessage) {
    if (isLoading) return;
    setEditingMessageId(message.id);
    setEditingContent(message.content);
    setEditError("");
  }

  function cancelEditingMessage() {
    setEditingMessageId(null);
    setEditingContent("");
    setEditError("");
  }

  // Menyimpan edit pesan user, menghapus respons setelahnya, lalu meregenerasi jawaban
  async function handleSaveEditedMessage(messageId: string) {
    if (isLoading || !conversationId) return;
    const trimmed = editingContent.trim();
    if (!trimmed) {
      setEditError("Message cannot be empty.");
      return;
    }

    setIsLoading(true);
    setEditError("");

    try {
      const updated = await editUserMessage(conversationId, messageId, trimmed);
      setEditingMessageId(null);
      setEditingContent("");

      // Potong semua pesan setelah pesan yang diedit agar tidak ada jawaban usang
      setMessages((previous) => {
        const idx = previous.findIndex((msg) => msg.id === messageId);
        if (idx === -1) return previous;
        return [
          ...previous.slice(0, idx),
          {
            id: updated.id,
            role: "user",
            content: updated.content,
            created_at: updated.created_at,
          },
        ];
      });

      const targetMode = isValidMode(updated.mode) ? updated.mode : mode;
      await streamAndPersistAssistantResponse(targetMode, trimmed);
    } catch (error) {
      setEditError(String(error));
    } finally {
      setIsLoading(false);
    }
  }

  // Meregenerasi respons asisten dari prompt user sebelumnya
  async function handleRegenerateMessage(assistantMessageId: string) {
    if (isLoading || !conversationId) return;
    setIsLoading(true);

    try {
      const target = await prepareRegenerateAssistantMessage(
        conversationId,
        assistantMessageId,
      );

      setMessages((previous) => {
        const idx = previous.findIndex((msg) => msg.id === assistantMessageId);
        if (idx === -1) return previous;
        return previous.slice(0, idx);
      });

      const targetMode = isValidMode(target.mode) ? target.mode : mode;
      await streamAndPersistAssistantResponse(targetMode, target.prompt);
    } catch (error) {
      setMessages((previous) => [
        ...previous,
        {
          id: crypto.randomUUID(),
          role: "assistant",
          content: `Failed to regenerate response: ${String(error)}`,
          created_at: new Date().toISOString(),
          isError: true,
        },
      ]);
    } finally {
      setIsLoading(false);
    }
  }

  // Mengecek apakah kursor berada tepat di baris visual paling atas atau paling bawah
  // (mendukung baris baru eksplisit `\n` maupun teks panjang yang otomatis ter-wrap)
  function isCursorOnVisualEdgeLine(
    textarea: HTMLTextAreaElement,
    edge: "top" | "bottom",
  ): boolean {
    const value = textarea.value;
    const selStart = textarea.selectionStart ?? 0;
    const selEnd = textarea.selectionEnd ?? 0;
    if (selStart !== selEnd) return false;
    if (value.length === 0) return true;

    if (edge === "top" && value.slice(0, selStart).includes("\n")) {
      return false;
    }
    if (edge === "bottom" && value.slice(selStart).includes("\n")) {
      return false;
    }

    const style = window.getComputedStyle(textarea);
    const mirror = document.createElement("div");
    const copyProps = [
      "paddingTop",
      "paddingRight",
      "paddingBottom",
      "paddingLeft",
      "borderTopWidth",
      "borderRightWidth",
      "borderBottomWidth",
      "borderLeftWidth",
      "fontFamily",
      "fontSize",
      "fontWeight",
      "fontStyle",
      "letterSpacing",
      "lineHeight",
      "wordSpacing",
      "textIndent",
      "tabSize",
    ] as const;

    mirror.style.position = "fixed";
    mirror.style.top = "-9999px";
    mirror.style.left = "-9999px";
    mirror.style.visibility = "hidden";
    mirror.style.pointerEvents = "none";
    mirror.style.whiteSpace = "pre-wrap";
    mirror.style.wordWrap = "break-word";
    mirror.style.overflowWrap = "break-word";
    mirror.style.boxSizing = "border-box";
    mirror.style.width = `${textarea.clientWidth}px`;
    for (const prop of copyProps) {
      mirror.style[prop] = style[prop];
    }

    const startMarker = document.createElement("span");
    startMarker.textContent = "\u200b";
    const caretMarker = document.createElement("span");
    caretMarker.textContent = "\u200b";
    const endMarker = document.createElement("span");
    endMarker.textContent = "\u200b";

    mirror.appendChild(startMarker);
    mirror.appendChild(document.createTextNode(value.slice(0, selStart)));
    mirror.appendChild(caretMarker);
    mirror.appendChild(document.createTextNode(value.slice(selStart)));
    mirror.appendChild(endMarker);

    document.body.appendChild(mirror);
    try {
      const startTop = startMarker.getBoundingClientRect().top;
      const caretTop = caretMarker.getBoundingClientRect().top;
      const endTop = endMarker.getBoundingClientRect().top;
      if (edge === "top") {
        return Math.abs(caretTop - startTop) <= 2;
      }
      return Math.abs(endTop - caretTop) <= 2;
    } finally {
      document.body.removeChild(mirror);
    }
  }

  // Mendukung paste gambar/screenshot langsung dari clipboard (Cmd+V) sebagai lampiran chat
  function handlePaste(event: React.ClipboardEvent<HTMLTextAreaElement>) {
    if (!conversationId || isLoading) return;
    const clipboard = event.clipboardData;
    if (!clipboard) return;

    const rawImages: File[] = [];
    const seen = new Set<string>();
    const pushIfImage = (file: File | null) => {
      if (!file || !file.type.startsWith("image/")) return;
      const key = `${file.name}:${file.size}:${file.type}`;
      if (seen.has(key)) return;
      seen.add(key);
      rawImages.push(file);
    };

    if (clipboard.items && clipboard.items.length > 0) {
      for (const item of Array.from(clipboard.items)) {
        if (item.kind === "file" && item.type.startsWith("image/")) {
          pushIfImage(item.getAsFile());
        }
      }
    }
    if (clipboard.files && clipboard.files.length > 0) {
      for (const file of Array.from(clipboard.files)) {
        pushIfImage(file);
      }
    }

    if (rawImages.length === 0) return;

    const stamp = new Date()
      .toISOString()
      .replace(/[-:T]/g, "")
      .slice(0, 14);
    const normalizedImages = rawImages.map((file, idx) => {
      const ext = file.type.includes("jpeg") || file.type.includes("jpg")
        ? "jpg"
        : file.type.includes("webp")
          ? "webp"
          : "png";
      const hasCustomName =
        file.name &&
        file.name.trim().length > 0 &&
        file.name.toLowerCase() !== "image.png" &&
        file.name.toLowerCase() !== "blob";
      if (hasCustomName) return file;
      const suffix = rawImages.length > 1 ? `-${idx + 1}` : "";
      return new File([file], `pasted-image-${stamp}${suffix}.${ext}`, {
        type: file.type || "image/png",
      });
    });

    const plainText = clipboard.getData("text/plain")?.trim() ?? "";
    // Cegah browser menempelkan nama file/placeholder aneh jika clipboard hanya berisi gambar
    if (!plainText || normalizedImages.some((f) => f.name === plainText)) {
      event.preventDefault();
    }
    void handleFilesSelected(normalizedImages);
  }

  // Mengirim pesan saat pengguna menekan Enter, shortcut format teks (⌘B/⌘I/⌘U/⌘⇧S/⌘E), serta navigasi history
  function handleKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (showSlashMenu && (event.key === "Tab" || (event.key === "Enter" && !event.shiftKey))) {
      event.preventDefault();
      setInput("/grill-me ");
      setMentionTrigger(null);
      requestAnimationFrame(() => textareaRef.current?.focus());
      return;
    }
    if (mentionTrigger && mentionSuggestions.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setMentionActiveIdx((prev) => (prev + 1) % mentionSuggestions.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setMentionActiveIdx((prev) =>
          prev === 0 ? mentionSuggestions.length - 1 : prev - 1,
        );
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        const chosen = mentionSuggestions[mentionActiveIdx];
        if (chosen) handleSelectMentionSuggestion(chosen);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMentionTrigger(null);
        setMentionKindOverride(null);
        return;
      }
    }
    if (handleFormatShortcut(event, textareaRef.current, input, setInput)) {
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void handleSend();
      return;
    }

    const userHistory = messages
      .filter((msg) => msg.role === "user")
      .map((msg) => msg.content);
    if (userHistory.length === 0) return;

    const target = event.currentTarget;

    if (event.key === "ArrowUp") {
      if (!isCursorOnVisualEdgeLine(target, "top")) return;

      event.preventDefault();
      let nextValue: string | null = null;
      if (historyIndex === null) {
        draftInputRef.current = input;
        const nextIdx = userHistory.length - 1;
        setHistoryIndex(nextIdx);
        nextValue = userHistory[nextIdx];
        setInput(nextValue);
      } else if (historyIndex > 0) {
        const nextIdx = historyIndex - 1;
        setHistoryIndex(nextIdx);
        nextValue = userHistory[nextIdx];
        setInput(nextValue);
      }
      if (nextValue !== null) {
        requestAnimationFrame(() => {
          textareaRef.current?.setSelectionRange(0, 0);
        });
      }
      return;
    }

    if (event.key === "ArrowDown" && historyIndex !== null) {
      if (!isCursorOnVisualEdgeLine(target, "bottom")) return;

      event.preventDefault();
      let nextValue: string;
      if (historyIndex < userHistory.length - 1) {
        const nextIdx = historyIndex + 1;
        setHistoryIndex(nextIdx);
        nextValue = userHistory[nextIdx];
        setInput(nextValue);
      } else {
        setHistoryIndex(null);
        nextValue = draftInputRef.current;
        setInput(nextValue);
      }
      requestAnimationFrame(() => {
        const len = nextValue.length;
        textareaRef.current?.setSelectionRange(len, len);
      });
    }
  }

  const activeConversation =
    conversations.find((c) => c.id === conversationId) ??
    archivedConversations.find((c) => c.id === conversationId) ??
    null;

  const effectivelyLocked =
    isConversationLocked ||
    Boolean(activeConversation?.is_locked && !activeConversation?.is_unlocked);

  async function handleUnlockSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!conversationId || isUnlocking) return;
    if (!unlockPassword) {
      setUnlockError("Masukkan password percakapan.");
      return;
    }
    setIsUnlocking(true);
    setUnlockError("");
    try {
      await unlockConversation(conversationId, unlockPassword);
      setUnlockPassword("");
      setIsConversationLocked(false);
      window.dispatchEvent(new Event("conversation-updated"));
      setReloadNonce((n) => n + 1);
      emitToast("Percakapan terbuka untuk sesi ini.", "success");
    } catch (err) {
      setUnlockError(String(err));
    } finally {
      setIsUnlocking(false);
    }
  }

  async function handleRelockNow() {
    if (!conversationId) return;
    try {
      await relockConversation(conversationId);
      setMessages([]);
      setIsConversationLocked(true);
      window.dispatchEvent(new Event("conversation-updated"));
      emitToast("Percakapan dikunci kembali.", "info");
    } catch (err) {
      emitToast(String(err), "error");
    }
  }

  async function handleLockModalSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!conversationId || !lockModalMode || isLockSaving) return;
    if (lockPassword.length < 4) {
      setLockModalError("Password minimal 4 karakter.");
      return;
    }
    if (lockModalMode === "lock" && lockPassword !== lockConfirmPassword) {
      setLockModalError("Konfirmasi password tidak cocok.");
      return;
    }
    setIsLockSaving(true);
    setLockModalError("");
    try {
      if (lockModalMode === "lock") {
        await lockConversation(conversationId, lockPassword);
        setMessages([]);
        setIsConversationLocked(true);
        emitToast("Percakapan berhasil dienkripsi & dikunci dengan password.", "success");
      } else {
        await removeConversationLock(conversationId, lockPassword);
        setIsConversationLocked(false);
        emitToast("Kunci password dihapus (tetap terenkripsi di database).", "success");
      }
      setLockModalMode(null);
      setLockPassword("");
      setLockConfirmPassword("");
      window.dispatchEvent(new Event("conversation-updated"));
      setReloadNonce((n) => n + 1);
    } catch (err) {
      setLockModalError(String(err));
    } finally {
      setIsLockSaving(false);
    }
  }

  const toolbarBtnClasses =
    "inline-flex shrink-0 items-center gap-[7px] rounded-[9px] border border-[rgba(155,190,255,0.14)] bg-[rgba(20,31,52,0.65)] px-[11px] py-1.5 text-[12px] font-medium text-text-secondary hover:border-[rgba(120,157,255,0.4)] hover:bg-[rgba(30,46,76,0.75)] hover:text-text";
  const actionBtnClasses =
    "inline-flex cursor-pointer items-center gap-1 rounded-[6px] border border-transparent bg-transparent px-[7px] py-[3px] font-inherit text-[11px] text-[#9db0d1] transition-all duration-150 hover:enabled:border-white/[0.08] hover:enabled:bg-white/[0.07] hover:enabled:text-[#e8edf8] disabled:cursor-not-allowed disabled:opacity-45";

  return (
    <div className="flex min-h-0 flex-1 gap-4 overflow-hidden">
      {showConversations && (
        <ConversationPanel
          conversations={conversations}
          archivedConversations={archivedConversations}
          activeConversationId={conversationId}
          onNewChat={onNewChat}
          onSelectConversation={onSelectConversation}
          onDeleteConversation={onDeleteConversation}
          onRenameConversation={onRenameConversation}
          onArchiveConversation={onArchiveConversation}
          onRestoreConversation={onRestoreConversation}
          onSearchConversations={onSearchConversations}
          onClose={() => setShowConversations(false)}
        />
      )}

      <div
        className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
        onDragEnter={(e) => {
          e.preventDefault();
          dragDepthRef.current += 1;
          setIsDragActive(true);
        }}
        onDragOver={(e) => {
          e.preventDefault();
        }}
        onDragLeave={(e) => {
          e.preventDefault();
          dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
          if (dragDepthRef.current === 0) {
            setIsDragActive(false);
          }
        }}
        onDrop={(e) => {
          e.preventDefault();
          dragDepthRef.current = 0;
          setIsDragActive(false);
          if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
            void handleFilesSelected(e.dataTransfer.files);
          }
        }}
      >
        {/* Drag-and-drop overlay */}
        {isDragActive && (
          <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center rounded-2xl border-2 border-dashed border-[#6b9cff]/85 bg-[radial-gradient(circle_at_50%_42%,rgba(71,127,245,0.22),rgba(9,15,29,0.92)_72%)] p-6 backdrop-blur-md transition-opacity duration-150">
            <div className="animate-page-enter flex w-full max-w-[440px] flex-col items-center gap-3.5 rounded-2xl border border-[#4f7ce8]/40 bg-[#0d172b]/95 px-7 py-7 text-center shadow-[0_24px_70px_rgba(0,0,0,0.6)]">
              <div className="grid h-14 w-14 place-items-center rounded-2xl border border-[#729dff]/40 bg-gradient-to-br from-[#477ff5]/30 to-[#5d8df2]/15 text-[#a9c8ff] shadow-[0_0_28px_rgba(82,135,245,0.28)]">
                <UploadCloud size={26} />
              </div>

              <div>
                <div className="text-[15.5px] font-semibold tracking-[-0.01em] text-white">
                  {draggedFileNames.length > 1
                    ? `Drop ${draggedFileNames.length} files to attach to AERA`
                    : draggedFileNames.length === 1
                      ? "Drop file to attach to AERA"
                      : "Drop files to attach to AERA"}
                </div>
                <p className="mt-1 mb-0 text-[12px] text-[#96a7c4]">
                  AERA will automatically choose the best multimodal model for your files.
                </p>
              </div>

              {draggedFileNames.length > 0 && (
                <div className="flex max-w-full flex-wrap justify-center gap-1.5">
                  {draggedFileNames.slice(0, 4).map((name, idx) => (
                    <span
                      key={`${name}-${idx}`}
                      className="inline-flex max-w-[200px] items-center gap-1.5 rounded-lg border border-[#324a78] bg-[#13223d] px-2.5 py-1 text-[11px] font-medium text-[#dce8ff]"
                    >
                      <Paperclip size={11} className="shrink-0 text-[#7ea6ff]" />
                      <span className="truncate">{name}</span>
                    </span>
                  ))}
                  {draggedFileNames.length > 4 && (
                    <span className="rounded-lg border border-[#324a78] bg-[#13223d] px-2.5 py-1 text-[11px] font-medium text-[#9ec0ff]">
                      +{draggedFileNames.length - 4} more
                    </span>
                  )}
                </div>
              )}

              <div className="flex flex-wrap justify-center gap-1.5 pt-1 text-[10px] font-semibold tracking-[0.04em] text-[#8396b8] uppercase">
                {["PDF", "DOCX", "XLSX", "CSV", "PPTX", "Images", "Code"].map((fmt) => (
                  <span
                    key={fmt}
                    className="rounded-full border border-border bg-white/[0.04] px-2 py-0.5"
                  >
                    {fmt}
                  </span>
                ))}
              </div>
            </div>
          </div>
        )}
        {/* Bilah kontrol percakapan di dalam AI Chat */}
        <div className="flex shrink-0 items-center justify-between gap-3 border-b border-[rgba(180,198,225,0.08)] pb-2.5">
          <button
            type="button"
            className={`inline-flex shrink-0 items-center gap-[7px] rounded-[9px] border px-[11px] py-1.5 text-[12px] font-medium transition-colors ${
              showConversations
                ? "border-[rgba(110,160,255,0.5)] bg-[rgba(71,127,245,0.18)] text-[#dbe8ff]"
                : "border-[rgba(155,190,255,0.14)] bg-[rgba(20,31,52,0.65)] text-text-secondary hover:border-[rgba(120,157,255,0.4)] hover:bg-[rgba(30,46,76,0.75)] hover:text-text"
            }`}
            onClick={() => setShowConversations((prev) => !prev)}
            aria-expanded={showConversations}
            title="Toggle conversations"
          >
            <PanelLeft size={15} />
            <span>Conversations</span>
            <span className="rounded-full bg-white/[0.08] px-1.5 py-[1px] text-[10px]">
              {conversations.length}
            </span>
          </button>

          {activeConversation && (
            <span
              className="min-w-0 flex-1 truncate text-center text-[12px] text-text-muted"
              title={activeConversation.title}
            >
              {activeConversation.title}
            </span>
          )}

          <div className="flex shrink-0 items-center gap-1.5">
            {activeConversation && !activeConversation.is_locked && (
              <button
                type="button"
                className={toolbarBtnClasses}
                onClick={() => {
                  setLockModalMode("lock");
                  setLockPassword("");
                  setLockConfirmPassword("");
                  setLockModalError("");
                }}
                title="Lock conversation with password"
              >
                <Lock size={13} />
                <span>Lock</span>
              </button>
            )}

            {activeConversation && activeConversation.is_locked && !effectivelyLocked && (
              <>
                <button
                  type="button"
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-[9px] border border-[rgba(245,194,107,0.35)] bg-[rgba(245,194,107,0.12)] px-2.5 py-1.5 text-[12px] font-medium text-[#f8d084] transition-colors hover:bg-[rgba(245,194,107,0.2)]"
                  onClick={() => void handleRelockNow()}
                  title="Re-lock this conversation now"
                >
                  <Lock size={13} />
                  <span>Lock now</span>
                </button>
                <button
                  type="button"
                  className={toolbarBtnClasses}
                  onClick={() => {
                    setLockModalMode("remove");
                    setLockPassword("");
                    setLockConfirmPassword("");
                    setLockModalError("");
                  }}
                  title="Remove password lock permanently"
                >
                  <ShieldOff size={13} />
                  <span>Remove lock</span>
                </button>
              </>
            )}

            {activeConversation && effectivelyLocked && (
              <span className="inline-flex items-center gap-1.5 rounded-[9px] border border-[rgba(245,194,107,0.35)] bg-[rgba(245,194,107,0.12)] px-2.5 py-1.5 text-[11.5px] font-medium text-[#f8d084]">
                <Lock size={12} />
                Locked
              </span>
            )}

            <button
              type="button"
              className={toolbarBtnClasses}
              onClick={onNewChat}
              title="New Chat"
            >
              <Plus size={14} />
              <span>New chat</span>
            </button>
          </div>
        </div>

        {/* Area percakapan */}
        <div
          ref={conversationScrollRef}
          className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain"
          onScroll={handleConversationScroll}
          onWheel={handleConversationWheel}
        >
          {chatSearch.isOpen && (
            <div className="sticky top-2.5 z-30 flex justify-end px-4 pointer-events-none">
              <div className="pointer-events-auto">
                <ChatSearchBar
                  isOpen={chatSearch.isOpen}
                  query={chatSearch.query}
                  onQueryChange={chatSearch.setQuery}
                  inputRef={chatSearch.inputRef}
                  matchCount={chatSearch.matchedIds.length}
                  activeMatchIndex={chatSearch.activeMatchIndex}
                  onNext={chatSearch.nextMatch}
                  onPrev={chatSearch.prevMatch}
                  onClose={chatSearch.closeSearch}
                />
              </div>
            </div>
          )}
          {!conversationId ? (
            <div className="flex h-full flex-col items-center justify-center p-6 text-center">
              <div className="grid h-[58px] w-[58px] place-items-center rounded-[18px] border border-[rgba(120,157,255,0.2)] bg-[rgba(100,143,255,0.12)] text-[#a9c0ff]">
                <Sparkles size={27} />
              </div>
              <h2 className="mt-[22px] mb-2 text-[24px] tracking-[-0.7px]">
                No conversation selected
              </h2>
              <p className="text-[13px] text-[#8998b2]">
                Start a new chat or open your saved conversations.
              </p>
              <div className="mt-6 flex flex-wrap justify-center gap-[9px]">
                <button
                  type="button"
                  className="cursor-pointer rounded-[20px] border border-[#26334d] bg-white/[0.035] px-[13px] py-2.5 text-[11px] text-[#b9c7df] hover:border-[#7298ff] hover:bg-[rgba(100,143,255,0.1)]"
                  onClick={onNewChat}
                >
                  Start a new chat
                </button>
                <button
                  type="button"
                  className="cursor-pointer rounded-[20px] border border-[#26334d] bg-white/[0.035] px-[13px] py-2.5 text-[11px] text-[#b9c7df] hover:border-[#7298ff] hover:bg-[rgba(100,143,255,0.1)]"
                  onClick={() => setShowConversations(true)}
                >
                  Open conversations
                </button>
              </div>
            </div>
          ) : isInitializing ? (
          <div className="flex h-full flex-col items-center justify-center p-6 text-center">
            <div className="grid h-[58px] w-[58px] place-items-center rounded-[18px] border border-[rgba(120,157,255,0.2)] bg-[rgba(100,143,255,0.12)] text-[#a9c0ff]">
              <AeraLogo size={28} />
            </div>
            <p className="mt-4 text-[13px] text-[#8998b2]">
              Loading your conversation...
            </p>
          </div>
        ) : effectivelyLocked ? (
          <div className="flex h-full flex-col items-center justify-center p-6 text-center">
            <div className="w-full max-w-[380px] rounded-2xl border border-[rgba(245,194,107,0.28)] bg-[rgba(16,25,45,0.9)] p-6 shadow-[0_20px_50px_rgba(0,0,0,0.45)]">
              <div className="mx-auto grid h-14 w-14 place-items-center rounded-2xl border border-[rgba(245,194,107,0.35)] bg-[rgba(245,194,107,0.12)] text-[#f5c26b]">
                <Lock size={25} />
              </div>
              <h2 className="mt-4 mb-1 text-[18px] font-semibold text-white">
                Percakapan Terkunci
              </h2>
              <p className="m-0 text-[12px] text-[#96a7c4]">
                Isi percakapan ini dienkripsi dengan password khusus (ChaCha20-Poly1305).
                Masukkan password untuk membuka di sesi ini.
              </p>

              <form onSubmit={(e) => void handleUnlockSubmit(e)} className="mt-4 flex flex-col gap-2.5">
                <input
                  type="password"
                  value={unlockPassword}
                  onChange={(e) => {
                    setUnlockPassword(e.target.value);
                    if (unlockError) setUnlockError("");
                  }}
                  placeholder="Masukkan password percakapan..."
                  autoFocus
                  className="w-full rounded-xl border border-white/12 bg-black/30 px-3.5 py-2.5 text-[13px] text-white outline-none placeholder:text-white/35 focus:border-[#f5c26b]/70"
                />
                {unlockError && (
                  <p className="m-0 text-left text-[11.5px] text-[#ff8a96]">
                    {unlockError}
                  </p>
                )}
                <button
                  type="submit"
                  disabled={isUnlocking || !unlockPassword}
                  className="inline-flex cursor-pointer items-center justify-center gap-2 rounded-xl border-none bg-[#527ff0] px-4 py-2.5 text-[13px] font-semibold text-white transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <LockOpen size={15} />
                  {isUnlocking ? "Membuka..." : "Buka Percakapan"}
                </button>
              </form>
            </div>
          </div>
        ) : messages.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center p-6 text-center">
            <div className="grid h-[58px] w-[58px] place-items-center rounded-[18px] border border-[rgba(120,157,255,0.2)] bg-[rgba(100,143,255,0.12)] text-[#a9c0ff]">
              <AeraLogo size={28} />
            </div>

            <h2 className="mt-[22px] mb-2 text-[24px] tracking-[-0.7px]">
              What’s on your mind?
            </h2>

            <p className="text-[13px] text-[#8998b2]">
              Ask Aera anything — brainstorm ideas, write code, or organize your day.
            </p>

            {hasConfiguredProvider === false && (
              <form
                onSubmit={(e) => void handleQuickSaveApiKey(e)}
                className="mt-5 w-full max-w-[460px] rounded-2xl border border-[rgba(120,157,255,0.28)] bg-[rgba(18,29,50,0.85)] p-4 text-left shadow-[0_14px_34px_rgba(2,6,16,0.45)]"
              >
                <div className="mb-2.5 flex items-center gap-2 text-[12.5px] font-semibold text-[#e6eeff]">
                  <KeyRound size={15} className="text-[#8cb2ff]" />
                  <span>Quick Setup: Masukkan API Key</span>
                </div>
                <p className="mb-3 text-[11px] leading-[1.5] text-[#8ea0bf]">
                  Cukup tempel API key Anda (Gemini, OpenAI, atau TokenMurah) — Aera akan otomatis memilih model &amp; routing terbaik.
                </p>

                <div className="flex flex-col gap-2.5">
                  <input
                    type="password"
                    value={quickApiKey}
                    onChange={(e) => handleQuickApiKeyChange(e.target.value)}
                    placeholder="Paste API key (AIza..., sk-..., dll.)"
                    className="h-9 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="off"
                    spellCheck={false}
                  />

                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {(
                        [
                          { id: "gemini", label: "Gemini" },
                          { id: "openai", label: "OpenAI" },
                          { id: "tokenmurah", label: "TokenMurah" },
                          { id: "custom", label: "Custom" },
                        ] as const
                      ).map((p) => (
                        <button
                          key={p.id}
                          type="button"
                          onClick={() => {
                            setQuickProvider(p.id);
                            setQuickProviderManual(true);
                          }}
                          className={`cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                            quickProvider === p.id
                              ? "border-[#6e97ff] bg-[rgba(110,151,255,0.18)] text-[#dbe6ff]"
                              : "border-[#2a3854] bg-white/[0.03] text-[#8fa1c0] hover:border-[#3c5076]"
                          }`}
                        >
                          {p.label}
                        </button>
                      ))}
                    </div>

                    <button
                      type="submit"
                      disabled={
                        quickSaving ||
                        !quickApiKey.trim() ||
                        (quickProvider === "custom" && !quickBaseUrl.trim())
                      }
                      className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border-none bg-[#477ff5] px-3.5 text-[11.5px] font-semibold text-white transition-all hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-50"
                    >
                      <Check size={13} />
                      {quickSaving ? "Menyimpan..." : "Simpan & Mulai"}
                    </button>
                  </div>

                  {quickProvider === "custom" && (
                    <input
                      type="url"
                      value={quickBaseUrl}
                      onChange={(e) => {
                        setQuickBaseUrl(e.target.value);
                        if (quickError) setQuickError("");
                      }}
                      placeholder="Base URL (contoh: https://api.aivokey.com/v1)"
                      className="h-9 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  )}

                  {quickError && (
                    <div className="text-[11px] text-[#f48b8b]">{quickError}</div>
                  )}
                </div>
              </form>
            )}

            <div className="mt-6 flex flex-wrap justify-center gap-[9px]">
              {[
                "Help me organize my day",
                "Explain SQLite FTS5 indexing with an example",
                "Draft a clean TypeScript utility function",
              ].map((suggestion) => (
                <button
                  key={suggestion}
                  className="cursor-pointer rounded-[20px] border border-[#26334d] bg-white/[0.035] px-[13px] py-2.5 text-[11px] text-[#b9c7df] hover:border-[#7298ff] hover:bg-[rgba(100,143,255,0.1)]"
                  onClick={() => {
                    setInput(suggestion);
                    textareaRef.current?.focus();
                  }}
                >
                  {suggestion}
                </button>
              ))}
            </div>
          </div>
        ) : (
          <div className="mx-auto flex max-w-[850px] flex-col gap-[22px] px-2.5 py-6">
            {messages.map((message) => {
              const isEditing = editingMessageId === message.id;
              const isCopied = copiedMessageId === message.id;
              const timeLabel = formatMessageTime(message.created_at);
              const isUser = message.role === "user";

              const isThinkingPlaceholder =
                message.role === "assistant" &&
                Boolean(message.isStreaming) &&
                !message.content;
              const isActivelyWorking =
                message.role === "assistant" &&
                Boolean(message.isStreaming) &&
                Boolean(message.liveStatus);

              const isSearchMatch = chatSearch.isOpen && chatSearch.matchedIdSet.has(message.id);
              const isActiveSearchMatch =
                chatSearch.isOpen && chatSearch.activeMatchId === message.id;

              return (
                <div
                  key={message.id}
                  data-message-id={message.id}
                  className={`group flex max-w-[85%] min-w-0 items-start gap-[11px] rounded-2xl transition-shadow ${
                    isUser ? "self-end" : "self-start"
                  } ${
                    isActiveSearchMatch
                      ? "ring-2 ring-accent ring-offset-2 ring-offset-transparent"
                      : isSearchMatch
                        ? "ring-1 ring-accent/45"
                        : ""
                  }`}
                >
                  {!isUser && (
                    <div
                      className={`grid h-[30px] w-[30px] shrink-0 place-items-center rounded-[10px] bg-[rgba(100,143,255,0.13)] text-[#a9c0ff] ${
                        isThinkingPlaceholder || isActivelyWorking
                          ? "aera-sparkle-pulse"
                          : ""
                      }`}
                      aria-hidden="true"
                    >
                      <Sparkles size={15} />
                    </div>
                  )}

                  <div
                    className={`flex min-w-0 flex-col gap-[5px] ${
                      isUser
                        ? "max-w-full items-end"
                        : "max-w-[calc(100%-41px)] flex-1"
                    }`}
                  >
                    {isEditing ? (
                      <div className="flex w-[min(460px,100%)] max-w-full min-w-0 flex-col gap-2 rounded-xl border border-[rgba(114,152,255,0.45)] bg-[rgba(16,23,41,0.9)] px-3 py-2.5">
                        <textarea
                          className="w-full resize-y rounded-lg border border-white/10 bg-[rgba(8,12,24,0.7)] px-2.5 py-2 font-inherit text-[13px] leading-[1.5] text-[#e8edf8] outline-none focus:border-[rgba(114,152,255,0.7)]"
                          value={editingContent}
                          onChange={(event) => {
                            setEditingContent(event.target.value);
                            if (editError) setEditError("");
                          }}
                          onKeyDown={(event) => {
                            if (event.key === "Escape") {
                              event.preventDefault();
                              cancelEditingMessage();
                            } else if (event.key === "Enter" && !event.shiftKey) {
                              event.preventDefault();
                              void handleSaveEditedMessage(message.id);
                            }
                          }}
                          rows={3}
                          disabled={isLoading}
                          autoComplete="off"
                          autoCorrect="off"
                          autoCapitalize="off"
                          spellCheck={false}
                          aria-label="Edit message"
                        />

                        {editError && (
                          <span className="text-[11px] text-[#ff8a8a]" role="alert">
                            {editError}
                          </span>
                        )}

                        <div className="flex flex-wrap items-center justify-between gap-2.5">
                          <span className="text-[11px] text-[#9db0d1]">
                            Saving replaces subsequent replies and regenerates.
                          </span>
                          <div className="flex items-center gap-1.5">
                            <button
                              type="button"
                              className="inline-flex cursor-pointer items-center gap-[5px] rounded-[7px] border border-transparent bg-white/[0.06] px-2.5 py-[5px] font-inherit text-[12px] text-[#b5c2dc]"
                              onClick={cancelEditingMessage}
                              disabled={isLoading}
                            >
                              <X size={13} />
                              Cancel
                            </button>
                            <button
                              type="button"
                              className="inline-flex cursor-pointer items-center gap-[5px] rounded-[7px] border border-[rgba(110,160,255,0.45)] bg-[rgba(110,160,255,0.24)] px-2.5 py-[5px] font-inherit text-[12px] text-[#e8edf8]"
                              onClick={() => void handleSaveEditedMessage(message.id)}
                              disabled={isLoading}
                            >
                              <Check size={13} />
                              Save & Regenerate
                            </button>
                          </div>
                        </div>
                      </div>
                    ) : isThinkingPlaceholder ? (
                      <ThinkingStatus
                        promptText={message.thinkingPrompt ?? ""}
                        mode={message.thinkingMode ?? mode}
                        liveStatus={message.liveStatus}
                      />
                    ) : (
                      <>
                        {(() => {
                          const isLatestMessage =
                            messages.length > 0 && messages[messages.length - 1]?.id === message.id;
                          if (message.role === "assistant") {
                            const parsedGrill = parseGrillMeBlocks(
                              stripToolCallTags(message.content),
                            );
                            return (
                              <>
                                {(parsedGrill.visibleText ||
                                  (!parsedGrill.questionCard && !parsedGrill.readyCard)) && (
                                  <div
                                    className={`max-w-full min-w-0 rounded-[14px] border px-[15px] py-3 text-[13px] leading-[1.7] [overflow-wrap:anywhere] ${
                                      message.isError
                                        ? "border-[rgba(255,90,90,0.35)] bg-[rgba(255,90,90,0.1)] text-[#ffb4b4]"
                                        : "border-[#26334d] bg-[#121a2b] text-[#e8edf8]"
                                    }`}
                                  >
                                    <MarkdownMessage
                                      content={parsedGrill.visibleText}
                                      onSelectOptions={handleSelectOptions}
                                    />
                                  </div>
                                )}
                                {(parsedGrill.questionCard || parsedGrill.readyCard) && (
                                  <GrillMeCard
                                    questionCard={parsedGrill.questionCard}
                                    readyCard={parsedGrill.readyCard}
                                    isInteractive={isLatestMessage && !message.isStreaming}
                                    isBusy={isLoading}
                                    onSelectAnswer={(ans) => void handleSend(ans)}
                                  />
                                )}
                              </>
                            );
                          }

                          const userGrill = stripGrillMeDirective(message.content);
                          return (
                            <div className="max-w-full min-w-0 rounded-[14px] border border-[rgba(114,152,255,0.2)] bg-[rgba(83,124,220,0.16)] px-[15px] py-3 text-[13px] leading-[1.7] whitespace-pre-wrap text-[#e8edf8] [overflow-wrap:anywhere]">
                              {userGrill.isGrillMe && (
                                <div className="mb-1.5 inline-flex items-center gap-1 rounded-full bg-indigo-500/25 px-2 py-0.5 text-[10.5px] font-semibold text-indigo-200">
                                  <Sparkles size={10} />
                                  <span>/grill-me</span>
                                </div>
                              )}
                              <MarkdownMessage content={userGrill.displayContent} />
                            </div>
                          );
                        })()}
                        {isActivelyWorking && (
                          <ThinkingStatus
                            promptText={message.thinkingPrompt ?? ""}
                            mode={message.thinkingMode ?? mode}
                            liveStatus={message.liveStatus}
                            compact
                          />
                        )}
                      </>
                    )}

                    {/* Attached context reference chips (user messages) */}
                    {message.contextRefs && message.contextRefs.length > 0 && (
                      <div className="mt-1 flex flex-wrap justify-end gap-1.5">
                        {message.contextRefs.map((refItem, idx) => (
                          <button
                            key={`${refItem.kind}:${refItem.id}:${idx}`}
                            type="button"
                            onClick={() => void handlePreviewContextChip(refItem)}
                            className="inline-flex max-w-[240px] cursor-pointer items-center gap-1.5 rounded-full border border-[#30466e] bg-[#101c33] px-2.5 py-1 text-[11px] text-[#dce7fa] hover:border-[#6b9cff]/70 hover:bg-[#162645]"
                            title={refItem.subtitle ?? refItem.label}
                          >
                            {renderContextKindIcon(refItem.kind, 12)}
                            <span className="truncate font-medium">{refItem.label}</span>
                          </button>
                        ))}
                      </div>
                    )}

                    {/* Attached file cards (user messages) */}
                    {message.attachments && message.attachments.length > 0 && (
                      <div className="mt-1 flex flex-wrap justify-end gap-1.5">
                        {message.attachments.map((file) => (
                          <button
                            key={file.id}
                            type="button"
                            onClick={() => setPreviewFileId(file.id)}
                            className="inline-flex max-w-[260px] cursor-pointer items-center gap-2 rounded-xl border border-[#2b3f66] bg-[#101c33] px-2.5 py-1.5 text-left text-[11.5px] text-[#dce7fa] hover:border-[#6b9cff]/60 hover:bg-[#162645]"
                            title={`Preview ${file.display_name}`}
                          >
                            <FileCategoryIcon category={file.category} size={14} />
                            <span className="truncate font-medium">{file.display_name}</span>
                            <span className="shrink-0 text-[10px] text-text-muted uppercase">
                              {file.extension} · {formatFileSize(file.size_bytes)}
                            </span>
                          </button>
                        ))}
                      </div>
                    )}

                    {/* Generated file cards (assistant messages) */}
                    {message.generatedFiles && message.generatedFiles.length > 0 && (
                      <div className="mt-1.5 flex w-full flex-col gap-2">
                        {message.generatedFiles.map((file) =>
                          file.category === "image" ? (
                            <GeneratedImageCard
                              key={file.id}
                              file={file}
                              onPreview={(id) => setPreviewFileId(id)}
                            />
                          ) : (
                            <div
                              key={file.id}
                              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#2b426b] bg-[#0e192e] px-3.5 py-2.5"
                            >
                              <div className="flex min-w-0 items-center gap-2.5">
                                <div className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-border bg-elevated">
                                  <FileCategoryIcon category={file.category} size={15} />
                                </div>
                                <div className="min-w-0">
                                  <div className="truncate text-[12.5px] font-semibold text-text">
                                    {file.display_name}
                                  </div>
                                  <div className="flex flex-wrap items-center gap-1.5 text-[10.5px] text-text-muted">
                                    <span className="rounded bg-[#1a2945] px-1.5 py-0.5 font-semibold text-[#9ec0ff] uppercase">
                                      {file.extension}
                                    </span>
                                    <span>{formatFileSize(file.size_bytes)}</span>
                                    <span className="text-success">· Ready</span>
                                  </div>
                                </div>
                              </div>

                              <div className="flex items-center gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => setPreviewFileId(file.id)}
                                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-surface px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-surface-hover hover:text-text"
                                >
                                  <Eye size={12} />
                                  Preview
                                </button>
                                <button
                                  type="button"
                                  onClick={() =>
                                    void openStoredFile(file.id).catch((e) =>
                                      emitToast(`Open failed: ${String(e)}`, "error"),
                                    )
                                  }
                                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-border bg-surface px-2.5 py-1 text-[11px] font-medium text-text-secondary hover:bg-surface-hover hover:text-text"
                                >
                                  <ExternalLink size={12} />
                                  Open
                                </button>
                                <button
                                  type="button"
                                  onClick={() =>
                                    void exportStoredFile(file.id)
                                      .then((savedPath) =>
                                        emitToast(`Saved to ${savedPath}`, "success"),
                                      )
                                      .catch((e) =>
                                        emitToast(`Save failed: ${String(e)}`, "error"),
                                      )
                                  }
                                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-[rgba(130,163,255,0.35)] bg-[#477ff5]/20 px-2.5 py-1 text-[11px] font-semibold text-[#cfe0ff] hover:bg-[#477ff5]/30"
                                >
                                  <Download size={12} />
                                  Save
                                </button>
                              </div>
                            </div>
                          ),
                        )}
                      </div>
                    )}

                    {/* Subtle expandable Memory updated badge below assistant bubble */}
                    {message.role === "assistant" &&
                      !message.isStreaming &&
                      !message.isError &&
                      message.memoryUpdates &&
                      message.memoryUpdates.length > 0 && (
                        <div className="mt-1 flex flex-col items-start gap-1.5 px-1">
                          <button
                            type="button"
                            onClick={() =>
                              setExpandedMemoryMsgId((curr) =>
                                curr === message.id ? null : message.id,
                              )
                            }
                            className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-[rgba(var(--aera-accent-rgb),0.26)] bg-[rgba(var(--aera-accent-rgb),0.09)] px-2.5 py-0.5 text-[10.5px] font-medium text-[#b9d0ff] transition-colors hover:border-[rgba(var(--aera-accent-rgb),0.5)] hover:bg-[rgba(var(--aera-accent-rgb),0.16)]"
                            title="Click to inspect what AERA saved to Memory"
                          >
                            <Brain size={11} className="text-accent" />
                            <span>
                              {message.memoryUpdates.length === 1
                                ? "Memory updated"
                                : `${message.memoryUpdates.length} memories updated`}
                            </span>
                          </button>

                          {expandedMemoryMsgId === message.id && (
                            <div className="w-full max-w-[440px] rounded-xl border border-white/[0.09] bg-[#0e1729]/95 px-3 py-2 text-[11px] text-[#c7d6f2] shadow-lg">
                              <div className="mb-1 text-[10px] font-semibold tracking-wider text-text-muted uppercase">
                                Saved to Personal Memory
                              </div>
                              <ul className="m-0 flex list-none flex-col gap-1 p-0">
                                {message.memoryUpdates.map((upd) => (
                                  <li
                                    key={`${upd.action}-${upd.id}`}
                                    className="flex items-start gap-2 leading-snug"
                                  >
                                    <span className="mt-0.5 shrink-0 rounded bg-white/[0.07] px-1.5 py-0.5 text-[9.5px] font-semibold text-accent uppercase">
                                      {upd.action === "deleted"
                                        ? "removed"
                                        : upd.category}
                                    </span>
                                    <span
                                      className={
                                        upd.action === "deleted"
                                          ? "text-text-muted line-through"
                                          : "text-[#e3ecff]"
                                      }
                                    >
                                      {upd.content}
                                    </span>
                                  </li>
                                ))}
                              </ul>
                            </div>
                          )}
                        </div>
                      )}

                    {/* Subtle actual-model routing transparency indicator */}
                    {message.role === "assistant" &&
                      !message.isStreaming &&
                      !message.isError &&
                      (message.routing || message.model) && (
                        <div
                          className="mt-0.5 flex items-center gap-1.5 px-1 text-[10.5px] text-[#7f93b5]"
                          title={
                            message.routing?.routing_reason ??
                            `Processed by ${message.model ?? ""}`
                          }
                        >
                          <span className="h-1.5 w-1.5 rounded-full bg-[#6b9cff]/80" />
                          <span>
                            {message.routing
                              ? `${message.routing.actual_model_display_name} · ${message.routing.routing_label}`
                              : `${message.model}${message.mode ? ` · ${message.mode[0].toUpperCase()}${message.mode.slice(1)}` : ""}`}
                          </span>
                        </div>
                      )}

                    {/* Bilah aksi pesan (tampil saat hover/focus) */}
                    {!isEditing && !message.isStreaming && (
                      <div className="flex items-center gap-1.5 px-1 opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100">
                        {timeLabel && (
                          <span className="mr-1 text-[11px] text-[#8fa0bf] opacity-75">
                            {timeLabel}
                          </span>
                        )}

                        <button
                          type="button"
                          className={actionBtnClasses}
                          onClick={() =>
                            void handleCopyMessage(message.id, message.content)
                          }
                          title="Copy message"
                          aria-label="Copy message"
                        >
                          {isCopied ? <Check size={12} /> : <Copy size={12} />}
                          <span>{isCopied ? "Copied" : "Copy"}</span>
                        </button>

                        {message.role === "assistant" && !message.isError && (
                          <button
                            type="button"
                            className={actionBtnClasses}
                            onClick={() => void handleRegenerateMessage(message.id)}
                            disabled={isLoading}
                            title="Regenerate response"
                            aria-label="Regenerate response"
                          >
                            <RotateCcw size={12} />
                            <span>Regenerate</span>
                          </button>
                        )}

                        {message.role === "user" && (
                          <button
                            type="button"
                            className={actionBtnClasses}
                            onClick={() => startEditingMessage(message)}
                            disabled={isLoading}
                            title="Edit message"
                            aria-label="Edit message"
                          >
                            <Pencil size={12} />
                            <span>Edit</span>
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
            <div ref={bottomRef} />
          </div>
        )}

        {showScrollToBottom && messages.length > 0 && (
          <button
            type="button"
            className="sticky bottom-[14px] mx-auto flex h-[34px] w-[34px] cursor-pointer items-center justify-center rounded-full border border-[rgba(114,152,255,0.35)] bg-[rgba(16,23,41,0.92)] text-[#dbe8ff] shadow-[0_8px_20px_rgba(0,0,0,0.35)] backdrop-blur-[10px] transition-all duration-200 hover:border-[rgba(110,160,255,0.65)] hover:bg-[rgba(110,160,255,0.25)]"
            onClick={scrollToBottom}
            aria-label="Scroll to bottom"
            title="Scroll to bottom"
          >
            <ArrowDown size={15} />
          </button>
        )}
      </div>

      {/* Area input dan kontrol mode AI */}
      <div className="mx-auto mt-3 w-full max-w-[850px] shrink-0">
        {lastExecutionNotice && (
          <div className="mb-2 flex items-center justify-between gap-2 rounded-xl border border-[rgba(101,214,164,0.35)] bg-[rgba(101,214,164,0.1)] px-3.5 py-2 text-[12px] text-[#aef0d0]">
            <span>{lastExecutionNotice}</span>
            <button
              type="button"
              onClick={() => setLastExecutionNotice(null)}
              className="rounded p-0.5 text-[#aef0d0]/80 hover:text-white"
            >
              <X size={13} />
            </button>
          </div>
        )}

        {pendingProposals.length > 0 && (
          <div className="mb-2.5 flex max-h-[240px] flex-col gap-2 overflow-y-auto">
            {pendingProposals.map((prop) => {
              let preview: Partial<ToolProposalPreview> | null = null;
              try {
                preview = JSON.parse(prop.payload_json) as Partial<ToolProposalPreview>;
              } catch {
                preview = null;
              }
              const isDestructive = preview?.risk_level === "high_risk_destructive";
              const isCalendar = preview?.risk_level === "calendar_mutation";
              const busy = approvingProposalId === prop.id;

              return (
                <div
                  key={prop.id}
                  className={`flex flex-col gap-2 rounded-xl border px-3.5 py-3 text-[12px] ${
                    isDestructive
                      ? "border-[rgba(255,125,141,0.45)] bg-[rgba(255,125,141,0.1)]"
                      : isCalendar
                        ? "border-[rgba(107,156,255,0.4)] bg-[rgba(107,156,255,0.1)]"
                        : "border-[rgba(107,156,255,0.3)] bg-[rgba(22,34,53,0.92)]"
                  }`}
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 font-semibold text-[#e8edf8]">
                        <span>{prop.title}</span>
                        <span
                          className={`rounded-full px-2 py-0.5 text-[9.5px] font-bold uppercase ${
                            isDestructive
                              ? "bg-danger/20 text-[#ffb0ba]"
                              : isCalendar
                                ? "bg-accent/20 text-[#cfe2ff]"
                                : "bg-white/10 text-text-secondary"
                          }`}
                        >
                          {isDestructive
                            ? "Confirmation Required"
                            : isCalendar
                              ? "Calendar Proposal"
                              : "Task Proposal"}
                        </span>
                      </div>
                      <div className="mt-0.5 text-[11px] text-text-secondary">{prop.summary}</div>
                    </div>

                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => {
                          void rejectAIProposal(prop.id).then(() => {
                            setPendingProposals((prev) => prev.filter((p) => p.id !== prop.id));
                            emitToast("Proposal rejected.", "info");
                          });
                        }}
                        className="rounded-lg border border-border bg-white/[0.04] px-2.5 py-1 text-[11px] text-text-secondary hover:text-text"
                      >
                        Reject
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => {
                          setApprovingProposalId(prop.id);
                          void approveChatToolProposal(prop.id)
                            .then((outcome) => {
                              setPendingProposals((prev) => prev.filter((p) => p.id !== prop.id));
                              emitProductivityUpdated(outcome.affected_domains);
                              setLastExecutionNotice(`Verified: ${outcome.summary}`);
                              emitToast(outcome.summary, "success");
                            })
                            .catch((e) => emitToast(String(e), "error"))
                            .finally(() => setApprovingProposalId(null));
                        }}
                        className={`rounded-lg px-2.5 py-1 text-[11px] font-semibold ${
                          isDestructive
                            ? "bg-danger/25 text-[#ffb0ba] hover:bg-danger/35"
                            : "bg-success/20 text-success hover:bg-success/30"
                        }`}
                      >
                        {busy
                          ? "Applying..."
                          : isDestructive
                            ? "Confirm & Execute"
                            : "Approve"}
                      </button>
                    </div>
                  </div>

                  {preview && (preview.task_title || preview.start_at || preview.deadline || preview.calendar_name) && (
                    <div className="flex flex-wrap gap-x-4 gap-y-1 rounded-lg bg-bg/50 px-2.5 py-1.5 text-[11px] text-text-secondary">
                      {preview.task_title && (
                        <span>
                          <strong className="text-text">Task:</strong> {preview.task_title}
                        </span>
                      )}
                      {preview.project_name && (
                        <span>
                          <strong className="text-text">Project:</strong> {preview.project_name}
                        </span>
                      )}
                      {preview.priority && (
                        <span>
                          <strong className="text-text">Priority:</strong> {preview.priority}
                        </span>
                      )}
                      {preview.deadline && (
                        <span>
                          <strong className="text-text">Deadline:</strong>{" "}
                          {new Date(preview.deadline).toLocaleString([], {
                            month: "short",
                            day: "numeric",
                            hour: "2-digit",
                            minute: "2-digit",
                          })}
                        </span>
                      )}
                      {preview.calendar_name && (
                        <span>
                          <strong className="text-text">Calendar:</strong> {preview.calendar_name}
                        </span>
                      )}
                      {preview.start_at && preview.end_at && (
                        <span>
                          <strong className="text-text">Time:</strong>{" "}
                          {new Date(preview.start_at).toLocaleString([], {
                            month: "short",
                            day: "numeric",
                            hour: "2-digit",
                            minute: "2-digit",
                          })}{" "}
                          –{" "}
                          {new Date(preview.end_at).toLocaleTimeString([], {
                            hour: "2-digit",
                            minute: "2-digit",
                          })}
                        </span>
                      )}
                      {preview.estimated_minutes != null && (
                        <span>
                          <strong className="text-text">Duration:</strong> {preview.estimated_minutes}m
                        </span>
                      )}
                      {preview.task_session_relationship && (
                        <span className="w-full text-[10.5px] text-accent">
                          {preview.task_session_relationship}
                        </span>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
        {/* Active Report Template Bar above Chat Composer */}
        {selectedTemplate && (
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-accent/40 bg-accent/12 px-3 py-2 text-[11.5px]">
            <div className="flex min-w-0 items-center gap-2">
              <LayoutTemplate size={14} className="shrink-0 text-accent" />
              <span className="truncate font-semibold text-text">
                Template: {selectedTemplate.name}
              </span>
              <span className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] font-semibold text-accent uppercase">
                .{selectedTemplate.template_format}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <span className="text-[10.5px] text-text-muted">Output:</span>
              <div className="inline-flex rounded-lg border border-white/10 bg-black/25 p-0.5 text-[10.5px]">
                {(
                  [
                    { id: "docx" as const, label: "Word" },
                    { id: "pdf" as const, label: "PDF" },
                    { id: "both" as const, label: "Both" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => setTemplateOutputFormat(opt.id)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-semibold transition-colors ${
                      templateOutputFormat === opt.id
                        ? "bg-accent text-white"
                        : "text-text-secondary hover:text-text"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
              <button
                type="button"
                onClick={() => setTemplateGrillMeEnabled((v) => !v)}
                className={`inline-flex cursor-pointer items-center gap-1 rounded-lg border px-2 py-0.5 text-[10.5px] font-semibold transition-colors ${
                  templateGrillMeEnabled
                    ? "border-indigo-400/50 bg-indigo-500/25 text-indigo-200"
                    : "border-white/10 bg-white/[0.04] text-text-muted hover:text-text"
                }`}
                title="Jika aktif, AERA akan menanyakan detail penting (cover, struktur, gaya) satu per satu sebelum membuat laporan"
              >
                <Sparkles size={10} />
                <span>Grill Me: {templateGrillMeEnabled ? "ON" : "OFF"}</span>
              </button>
              <button
                type="button"
                onClick={() => setSelectedTemplate(null)}
                className="grid h-6 w-6 cursor-pointer place-items-center rounded-md text-text-muted hover:bg-white/10 hover:text-text"
                title="Remove selected template"
              >
                <X size={12} />
              </button>
            </div>
          </div>
        )}

        {/* Saved Report Templates Popover */}
        {templatePickerOpen && (
          <div className="mb-2 flex flex-col gap-1.5 rounded-xl border border-border-strong bg-[#0e172a] p-2.5 shadow-xl">
            <div className="flex items-center justify-between px-1 text-[11px] font-semibold text-text-secondary">
              <span>Choose Report Template</span>
              <button
                type="button"
                onClick={() => setTemplatePickerOpen(false)}
                className="cursor-pointer text-text-muted hover:text-text"
              >
                <X size={12} />
              </button>
            </div>
            {savedTemplates.length === 0 ? (
              <div className="px-2 py-2 text-[11.5px] text-text-muted">
                Belum ada template tersimpan. Buka <strong>Files → Report Templates</strong> untuk menambahkan template <code>.docx</code> atau <code>.pdf</code>.
              </div>
            ) : (
              <div className="flex max-h-[160px] flex-col gap-1 overflow-y-auto">
                {savedTemplates.map((tpl) => {
                  const isActive = selectedTemplate?.id === tpl.id;
                  return (
                    <button
                      key={tpl.id}
                      type="button"
                      onClick={() => {
                        setSelectedTemplate(tpl);
                        const resolved: "docx" | "pdf" | "both" =
                          tpl.default_output_format === "same"
                            ? tpl.template_format
                            : (tpl.default_output_format as Exclude<ReportOutputFormat, "same">);
                        setTemplateOutputFormat(resolved);
                        setTemplatePickerOpen(false);
                        textareaRef.current?.focus();
                      }}
                      className={`flex cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] transition-colors ${
                        isActive
                          ? "bg-accent/20 font-semibold text-white"
                          : "text-text-secondary hover:bg-white/[0.06] hover:text-text"
                      }`}
                    >
                      <span className="truncate">{tpl.name}</span>
                      <span className="shrink-0 rounded bg-white/10 px-1.5 py-0.5 text-[10px] uppercase">
                        .{tpl.template_format}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {/* Slash Command Autocomplete Popover */}
        {showSlashMenu && (
          <div className="mb-2 flex flex-col gap-1 rounded-xl border border-indigo-400/35 bg-[#0e172a] p-1.5 shadow-xl">
            <button
              type="button"
              onClick={() => {
                setInput("/grill-me ");
                textareaRef.current?.focus();
              }}
              className="flex cursor-pointer items-center justify-between gap-3 rounded-lg bg-indigo-500/15 px-3 py-2 text-left transition hover:bg-indigo-500/25"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-indigo-200">
                  <Sparkles size={13} className="text-indigo-400" />
                  <span>/grill-me</span>
                </div>
                <div className="text-[11px] text-text-muted">
                  Wawancara interaktif 1-per-1 sebelum eksekusi (cocok untuk laporan & tugas kompleks)
                </div>
              </div>
              <span className="shrink-0 rounded bg-white/10 px-1.5 py-0.5 text-[10px] text-text-secondary">
                Tab / Enter
              </span>
            </button>
          </div>
        )}

        {/* Screen Vision Permission Banner */}
        {screenPermissionBanner && (
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-500/40 bg-amber-500/12 px-3 py-2 text-[11.5px] text-amber-200">
            <span>{screenPermissionBanner}</span>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => void openScreenVisionSettings()}
                className="cursor-pointer rounded-lg bg-amber-500/25 px-2.5 py-1 text-[11px] font-semibold text-amber-100 hover:bg-amber-500/35"
              >
                Buka Screen Recording Settings
              </button>
              <button
                type="button"
                onClick={() => setScreenPermissionBanner(null)}
                className="cursor-pointer p-1 text-amber-200/70 hover:text-amber-100"
              >
                <X size={12} />
              </button>
            </div>
          </div>
        )}

        {/* Screen Vision Mode Popover */}
        {screenMenuOpen && svSettings.enabled && (
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border-strong bg-[#0e172a] p-2 shadow-xl">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => void handleCaptureScreen("area")}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-accent/20 px-3 py-1.5 text-[12px] font-semibold text-white transition hover:bg-accent/30"
              >
                <Crop size={13} />
                <span>Pilih Area (Snip)</span>
                {svSettings.shortcut && svSettings.defaultMode === "area" && (
                  <span className="rounded bg-white/15 px-1.5 py-0.5 text-[10px] font-normal text-indigo-100">
                    {formatShortcutDisplay(svSettings.shortcut)}
                  </span>
                )}
              </button>
              <button
                type="button"
                onClick={() => void handleCaptureScreen("fullscreen")}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/10 bg-white/[0.05] px-3 py-1.5 text-[12px] font-medium text-text hover:bg-white/[0.1]"
              >
                <Monitor size={13} />
                <span>Layar Penuh</span>
              </button>
            </div>
            <button
              type="button"
              onClick={() => setScreenMenuOpen(false)}
              className="cursor-pointer rounded-md p-1 text-text-muted hover:text-text"
            >
              <X size={12} />
            </button>
          </div>
        )}

        {/* Screen Vision Quick Action Chips */}
        {hasScreenCaptureAttachment &&
          svSettings.showQuickActions &&
          svSettings.quickActions.some((a) => a.enabled) && (
            <div className="mb-2 flex flex-wrap items-center gap-1.5">
              <span className="inline-flex items-center gap-1 text-[10.5px] font-semibold text-accent">
                <ScanEye size={12} />
                <span>Quick Action:</span>
              </span>
              {svSettings.quickActions
                .filter((a) => a.enabled)
                .map((action) => (
                  <button
                    key={action.id}
                    type="button"
                    disabled={isLoading}
                    onClick={() => void handleSend(action.prompt, true)}
                    className="cursor-pointer rounded-full border border-accent/35 bg-accent/12 px-2.5 py-1 text-[11.5px] font-medium text-[#d6e4ff] transition hover:border-accent/65 hover:bg-accent/25 disabled:opacity-40"
                    title={action.prompt}
                  >
                    {action.label}
                  </button>
                ))}
            </div>
          )}

        {/* Context mention autocomplete popup */}
        <ContextMentionPopup
          open={mentionTrigger !== null && !showSlashMenu}
          suggestions={mentionSuggestions}
          activeIndex={mentionActiveIdx}
          selectedKindFilter={effectiveMentionKind}
          loading={mentionLoading}
          onSelectKindFilter={(kind) => {
            setMentionKindOverride(kind);
            if (mentionTrigger?.kindFilter) {
              setMentionTrigger({ ...mentionTrigger, kindFilter: kind });
            }
          }}
          onSelectSuggestion={handleSelectMentionSuggestion}
          onHoverIndex={setMentionActiveIdx}
        />

        {/* Context reference preview popover */}
        {previewingContext && (
          <div className="mb-2 rounded-xl border border-[#2d4066] bg-[#0e1729]/95 p-3 text-[11.5px] text-[#d9e4f5] shadow-lg">
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 font-semibold text-[#edf3ff]">
                {renderContextKindIcon(previewingContext.ref.kind, 13)}
                <span>{previewingContext.ref.label}</span>
              </div>
              <button
                type="button"
                onClick={() => setPreviewingContext(null)}
                className="cursor-pointer border-none bg-transparent p-0.5 text-[#8fa2c4] hover:text-white"
                aria-label="Close context preview"
              >
                <X size={13} />
              </button>
            </div>
            <pre className="m-0 max-h-[140px] overflow-y-auto whitespace-pre-wrap break-words font-mono text-[11px] leading-[1.5] text-[#b8c7e0]">
              {previewingContext.text}
            </pre>
          </div>
        )}

        {/* Selected context reference chips bar (Antigravity-style) */}
        {contextRefs.length > 0 && (
          <div className="mb-2 flex flex-wrap items-center gap-1.5">
            {contextRefs.map((refItem, idx) => (
              <div
                key={`${refItem.kind}:${refItem.id}:${refItem.filter ?? ""}`}
                className="inline-flex max-w-[260px] items-center gap-1.5 rounded-full border border-[#344b75] bg-[#101c33] px-2.5 py-1 text-[11.5px] text-[#e3ecff] shadow-sm"
              >
                <button
                  type="button"
                  onClick={() => void handlePreviewContextChip(refItem)}
                  className="inline-flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 border-none bg-transparent p-0 text-left text-inherit hover:text-white"
                  title="Click to preview context"
                >
                  {renderContextKindIcon(refItem.kind, 12)}
                  <span className="truncate font-medium">{refItem.label}</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setContextRefs((prev) => prev.filter((_, i) => i !== idx))
                  }
                  className="grid h-4 w-4 shrink-0 cursor-pointer place-items-center rounded-full border-none bg-transparent p-0 text-[#889bbf] hover:bg-white/10 hover:text-white"
                  aria-label={`Remove ${refItem.label}`}
                >
                  <X size={11} />
                </button>
              </div>
            ))}
          </div>
        )}

        {/* Pending file attachments bar */}
        {pendingAttachments.length > 0 && (
          <div className="mb-2 flex flex-wrap gap-2">
            {pendingAttachments.map((item) => (
              <div
                key={item.localId}
                className={`flex max-w-[270px] items-center gap-2 rounded-xl border px-2.5 py-1.5 text-[11.5px] ${
                  item.status === "error"
                    ? "border-danger/35 bg-danger/10 text-[#ffb0ba]"
                    : "border-[#2b3c5e] bg-[#0e182b] text-[#e8edf8]"
                }`}
              >
                {item.previewUrl ? (
                  <img
                    src={item.previewUrl}
                    alt={item.filename}
                    className="h-7 w-7 shrink-0 rounded-md object-cover"
                  />
                ) : item.status === "uploading" ? (
                  <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
                ) : item.status === "error" ? (
                  <AlertCircle size={14} className="shrink-0 text-danger" />
                ) : (
                  <FileCategoryIcon category={item.file?.category ?? "document"} size={14} />
                )}

                <button
                  type="button"
                  disabled={!item.file}
                  onClick={() => {
                    if (item.file) setPreviewFileId(item.file.id);
                  }}
                  className="min-w-0 flex-1 cursor-pointer bg-transparent text-left disabled:cursor-default"
                  title={item.error ?? item.filename}
                >
                  <div className="truncate font-medium">{item.filename}</div>
                  <div className="text-[10px] text-text-muted">
                    {item.status === "uploading"
                      ? "Uploading..."
                      : item.status === "error"
                        ? "Failed"
                        : `${(item.file?.extension ?? "").toUpperCase()} · ${formatFileSize(item.sizeBytes)}`}
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() => removePendingAttachment(item.localId)}
                  className="cursor-pointer rounded-md p-1 text-text-muted hover:bg-white/10 hover:text-text"
                  aria-label={`Remove ${item.filename}`}
                  title="Remove attachment"
                >
                  <X size={12} />
                </button>
              </div>
            ))}
          </div>
        )}

        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept={ACCEPTED_FILE_EXTENSIONS}
          className="hidden"
          onChange={(e) => {
            if (e.target.files && e.target.files.length > 0) {
              void handleFilesSelected(e.target.files);
            }
            e.target.value = "";
          }}
        />

        <div
          className={`flex min-h-16 w-full items-center gap-2.5 rounded-[20px] border border-white/10 bg-white/[0.045] py-2.5 pr-3 pl-3 focus-within:border-[#7298ff] ${
            effectivelyLocked ? "pointer-events-none opacity-40" : ""
          }`}
        >
          <button
            type="button"
            disabled={!conversationId || isLoading}
            onClick={() => fileInputRef.current?.click()}
            className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border border-white/10 bg-white/[0.05] p-0 text-[#b9ceff] hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
            title="Attach files (PDF, DOCX, XLSX, CSV, PPTX, Images, Code)"
            aria-label="Attach files"
          >
            <Paperclip size={15} />
          </button>

          {svSettings.enabled && (
            <button
              type="button"
              disabled={!conversationId || isLoading || isCapturingScreen}
              onClick={() => setScreenMenuOpen((v) => !v)}
              className={`grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border p-0 transition disabled:cursor-not-allowed disabled:opacity-40 ${
                screenMenuOpen || isCapturingScreen
                  ? "border-accent/60 bg-accent/25 text-white"
                  : "border-white/10 bg-white/[0.05] text-[#b9ceff] hover:bg-white/[0.1]"
              }`}
              title={`Screen Vision (${formatShortcutDisplay(svSettings.shortcut)})`}
              aria-label="Screen Vision"
            >
              {isCapturingScreen ? (
                <Loader2 size={15} className="animate-spin" />
              ) : (
                <ScanEye size={15} />
              )}
            </button>
          )}

          <textarea
            ref={textareaRef}
            className="m-0 max-h-[140px] min-h-10 w-full min-w-0 flex-1 resize-none overflow-y-auto border-none bg-transparent py-2.5 text-left font-inherit text-[14px] leading-5 text-white shadow-none outline-none placeholder:text-white/40 placeholder:opacity-100"
            value={input}
            onChange={(event) => {
              const nextVal = event.target.value;
              setInput(nextVal);
              savePromptDraft(conversationId, nextVal, draftSourceIdRef.current);
              const cursorPos = event.target.selectionStart ?? nextVal.length;
              const trigger = parseContextMentionTrigger(nextVal, cursorPos);
              setMentionTrigger(trigger);
              if (!trigger) {
                setMentionKindOverride(null);
              }
              if (historyIndex !== null) {
                setHistoryIndex(null);
              }
            }}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            placeholder="Message Aera... (type /t- tasks, /n- notes, /f- files, /daily)"
            rows={1}
            disabled={isLoading}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
          />

          {isLoading ? (
            <button
              type="button"
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border-none bg-[rgba(229,72,77,0.85)] p-0 text-white hover:bg-[rgba(229,72,77,1)]"
              onClick={handleStopStream}
              aria-label="Stop generating"
              title="Stop generating"
            >
              <Square size={13} fill="currentColor" />
            </button>
          ) : (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border border-white/10 bg-white/[0.05] p-0 text-[#b9ceff] hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
                disabled={!input.trim() || isProposingTask}
                title="Turn message into a reviewable Task Proposal"
                aria-label="Propose task from message"
                onClick={() => {
                  const text = input.trim();
                  if (!text) return;
                  setIsProposingTask(true);
                  void proposeTasksFromText(text, conversationId ?? undefined)
                    .then((prop) => {
                      setPendingProposals((prev) => [prop, ...prev.filter((p) => p.id !== prop.id)]);
                      emitToast("Task proposal generated for your review.", "info");
                    })
                    .catch((e) => emitToast(String(e), "error"))
                    .finally(() => setIsProposingTask(false));
                }}
              >
                <CheckSquare size={15} />
              </button>
              {isDictating || isDictationTranscribing ? (
                <button
                  type="button"
                  className={`grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border p-0 transition-all disabled:cursor-not-allowed disabled:opacity-40 ${
                    isDictating
                      ? "animate-pulse border-[rgba(255,105,120,0.65)] bg-[rgba(229,72,77,0.28)] text-[#ffb0ba]"
                      : "border-accent/50 bg-accent/20 text-accent"
                  }`}
                  disabled={!conversationId || isLoading || isDictationTranscribing}
                  title={
                    isDictating
                      ? "Stop recording & keep text in input"
                      : "Transcribing speech..."
                  }
                  aria-label={isDictating ? "Stop recording" : "Transcribing speech"}
                  onClick={() => void toggleDesktopDictation()}
                >
                  {isDictationTranscribing ? (
                    <Loader2 size={15} className="animate-spin" />
                  ) : (
                    <Square size={12} fill="currentColor" />
                  )}
                </button>
              ) : !input.trim() &&
                !pendingAttachments.some((a) => a.status === "ready") &&
                contextRefs.length === 0 ? (
                <button
                  type="button"
                  className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border border-white/10 bg-white/[0.05] p-0 text-[#b9ceff] transition-all hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
                  disabled={!conversationId || isLoading}
                  title="Record voice message"
                  aria-label="Record voice message"
                  onClick={() => void toggleDesktopDictation()}
                >
                  <Mic size={15} />
                </button>
              ) : (
                <button
                  type="button"
                  className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border-none bg-[#527ff0] p-0 text-white transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-40"
                  onClick={() => void handleSend()}
                  aria-label="Send message"
                  title="Send message"
                >
                  <Send size={15} strokeWidth={2} />
                </button>
              )}
            </div>
          )}
        </div>

        <div className="mt-3 flex items-center justify-between gap-3 max-[650px]:flex-col max-[650px]:items-start">
          <div className="flex flex-wrap items-center gap-[5px]">
            {responseModes.map((item) => {
              const Icon = item.icon;

              return (
                <button
                  key={item.id}
                  className={`flex cursor-pointer items-center gap-1.5 rounded-lg border px-[9px] py-[7px] text-[10px] ${
                    mode === item.id
                      ? "border-[rgba(120,157,255,0.2)] bg-[rgba(100,143,255,0.1)] text-[#b9ceff]"
                      : "border-transparent bg-transparent text-[#8492aa]"
                  }`}
                  onClick={() => setMode(item.id)}
                  disabled={isLoading}
                >
                  <Icon size={13} />
                  {item.label}
                </button>
              );
            })}

            <span className="mx-1 h-4 w-[1px] bg-white/10" />

            <button
              type="button"
              disabled={isLoading}
              onClick={() => {
                void listReportTemplates().then(setSavedTemplates).catch(() => {});
                setTemplatePickerOpen((v) => !v);
              }}
              className={`flex cursor-pointer items-center gap-1.5 rounded-lg border px-2 py-[6px] text-[10.5px] font-medium transition-colors disabled:opacity-40 ${
                selectedTemplate || templatePickerOpen
                  ? "border-accent/45 bg-accent/15 text-accent"
                  : "border-transparent bg-transparent text-[#8ea0bd] hover:border-white/10 hover:bg-white/[0.06] hover:text-white"
              }`}
              title="Use a saved Report Template (.docx / .pdf)"
            >
              <LayoutTemplate size={12} />
              <span>Template</span>
            </button>
          </div>

          <span className="text-right text-[10px] text-[#71809b] max-[650px]:text-left">
            Enter to send · Shift + Enter for new line
          </span>
        </div>
      </div>
    </div>
      <FilePreviewModal
        fileId={previewFileId}
        onClose={() => setPreviewFileId(null)}
      />

      {lockModalMode && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => {
            if (!isLockSaving) setLockModalMode(null);
          }}
        >
          <div
            className="w-full max-w-[400px] rounded-2xl border border-white/12 bg-[#10192d] p-5 shadow-[0_24px_64px_rgba(0,0,0,0.6)]"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <div className="grid h-9 w-9 place-items-center rounded-xl border border-[rgba(245,194,107,0.35)] bg-[rgba(245,194,107,0.12)] text-[#f5c26b]">
                  {lockModalMode === "lock" ? <Lock size={16} /> : <ShieldOff size={16} />}
                </div>
                <div>
                  <h3 className="m-0 text-[14.5px] font-semibold text-white">
                    {lockModalMode === "lock"
                      ? "Kunci Percakapan dengan Password"
                      : "Hapus Kunci Password"}
                  </h3>
                  <p className="m-0 text-[11px] text-[#8fa2c4]">
                    {lockModalMode === "lock"
                      ? "Pesan akan dienkripsi ulang dengan password khusus percakapan ini."
                      : "Masukkan password saat ini untuk melepas kunci permanen."}
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={() => !isLockSaving && setLockModalMode(null)}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border-none bg-transparent text-[#8fa2c4] hover:bg-white/10 hover:text-white"
              >
                <X size={15} />
              </button>
            </div>

            <form onSubmit={(e) => void handleLockModalSubmit(e)} className="mt-4 flex flex-col gap-3">
              <div className="flex flex-col gap-1">
                <label className="text-[11.5px] font-medium text-[#b8c7e0]">
                  {lockModalMode === "lock" ? "Password Baru (min. 4 karakter)" : "Password Saat Ini"}
                </label>
                <input
                  type="password"
                  value={lockPassword}
                  onChange={(e) => {
                    setLockPassword(e.target.value);
                    if (lockModalError) setLockModalError("");
                  }}
                  autoFocus
                  placeholder="••••••••"
                  className="w-full rounded-xl border border-white/12 bg-black/30 px-3 py-2 text-[13px] text-white outline-none focus:border-accent"
                />
              </div>

              {lockModalMode === "lock" && (
                <div className="flex flex-col gap-1">
                  <label className="text-[11.5px] font-medium text-[#b8c7e0]">
                    Konfirmasi Password
                  </label>
                  <input
                    type="password"
                    value={lockConfirmPassword}
                    onChange={(e) => {
                      setLockConfirmPassword(e.target.value);
                      if (lockModalError) setLockModalError("");
                    }}
                    placeholder="Ulangi password..."
                    className="w-full rounded-xl border border-white/12 bg-black/30 px-3 py-2 text-[13px] text-white outline-none focus:border-accent"
                  />
                </div>
              )}

              {lockModalError && (
                <p className="m-0 text-[11.5px] text-[#ff8a96]">{lockModalError}</p>
              )}

              <div className="mt-1 flex justify-end gap-2">
                <button
                  type="button"
                  disabled={isLockSaving}
                  onClick={() => setLockModalMode(null)}
                  className="cursor-pointer rounded-xl border border-white/12 bg-white/[0.04] px-3.5 py-2 text-[12px] font-medium text-[#b8c7e0] hover:bg-white/[0.08]"
                >
                  Batal
                </button>
                <button
                  type="submit"
                  disabled={isLockSaving}
                  className="cursor-pointer rounded-xl border-none bg-[#527ff0] px-4 py-2 text-[12px] font-semibold text-white hover:brightness-110 disabled:opacity-45"
                >
                  {isLockSaving
                    ? "Memproses..."
                    : lockModalMode === "lock"
                      ? "Kunci Sekarang"
                      : "Hapus Kunci"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
