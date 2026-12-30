import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowDown,
  ArrowLeft,
  ArrowUpRight,
  Brain,
  Check,
  ChevronDown,
  Copy,
  Crop,
  Download,
  ExternalLink,
  Eye,
  FileText,
  GripVertical,
  Loader2,
  Lock,
  LockOpen,
  Maximize2,
  MessageCircle,
  MessageSquare,
  Mic,
  MicOff,
  Minimize2,
  Monitor,
  Paperclip,
  Pause,
  Pin,
  Play,
  Plus,
  ScanEye,
  Send,
  Sparkles,
  Square,
  UploadCloud,
  Volume2,
  VolumeX,
  X,
  Zap,
} from "lucide-react";

import MarkdownMessage from "./MarkdownMessage";
import AeraLogo from "./AeraLogo";
import ChatSearchBar, { useChatSearch } from "./ChatSearchBar";
import FilePreviewModal from "./FilePreviewModal";
import GeneratedImageCard from "./GeneratedImageCard";
import ThinkingStatus from "./ThinkingStatus";
import TimerAlarmOverlay from "./TimerAlarmOverlay";
import VoiceOrbWaveform, {
  AeraMiniOrb,
  type VoiceVisualState,
} from "./VoiceOrbWaveform";
import {
  cancelAIStream,
  generateAIResponseStream,
  type AIResponseMode,
} from "../services/ai";
import {
  createConversation,
  createMessage,
  listConversations,
  listMessages,
  unlockConversation,
  updateConversationTitle,
  type Conversation,
} from "../services/conversation";
import {
  approveChatToolProposal,
  createNote,
  listConversationPendingProposals,
  listNotes,
  rejectAIProposal,
  updateNote,
  type AIProposal,
  type TaskNote,
  type ToolProposalPreview,
} from "../services/productivity";
import { emitProductivityUpdated } from "../services/productivityEvents";
import {
  exportStoredFile,
  formatFileSize,
  getFilePreview,
  linkFilesToMessage,
  listConversationFiles,
  openStoredFile,
  uploadBrowserFile,
  uploadFileFromPath,
  type FileRecord,
} from "../services/files";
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
import {
  finishVoiceUtterance,
  flushVoiceChunk,
  getClipboardFilePaths,
  getVoicePermissions,
  hideFloatingBar,
  openConversationInMain,
  pauseVoiceListening,
  pollVoiceState,
  requestVoicePermissions,
  setFloatingBarLayout,
  speakElevenLabs,
  speakVoiceText,
  startFloatingBarDrag,
  startVoiceListening,
  stopVoiceSession,
  stopVoiceSpeaking,
  transcribeVoiceAudio,
  type FloatingBarMode,
  type NativeVoicePermissions,
} from "../services/floatingBar";

interface FloatingMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  created_at?: string | null;
  model?: string | null;
  mode?: string | null;
  isStreaming?: boolean;
  isError?: boolean;
  liveStatus?: string | null;
  thinkingPrompt?: string;
  attachments?: { id: string; name: string; category: string }[];
  generatedFiles?: FileRecord[];
}

const FLOATING_RESPONSE_MODE_KEY = "aera:floatingBar:responseMode";

function formatFloatingMessageTime(raw?: string | null): string {
  if (!raw) return "";
  const normalized = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/.test(raw)
    ? `${raw.replace(" ", "T")}Z`
    : raw;
  const d = new Date(normalized);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

interface PendingFloatingAttachment {
  localId: string;
  filename: string;
  sizeBytes: number;
  status: "uploading" | "ready" | "error";
  file?: FileRecord;
  previewUrl?: string;
  error?: string;
}

const FLOATING_CONV_STORAGE_KEY = "aera:floatingBar:conversationId";
const AUTO_MINIMIZE_STORAGE_KEY = "aera:floatingBar:autoMinimizeOnSend";
const VOICE_TTS_MUTED_STORAGE_KEY = "aera:floatingBar:voiceTtsMuted";
const VOICE_CAPTURE_MODE_STORAGE_KEY = "aera:floatingBar:voiceCaptureMode";
const MINI_NOTES_SIZE_STORAGE_KEY = "aera:floatingBar:miniNotesSize";
const MINI_CHAT_SIZE_STORAGE_KEY = "aera:floatingBar:miniChatSize";

const DEFAULT_MINI_NOTES_SIZE = { width: 480, height: 460 };
const MINI_NOTES_MIN_WIDTH = 360;
const MINI_NOTES_MAX_WIDTH = 820;
const MINI_NOTES_MIN_HEIGHT = 300;
const MINI_NOTES_MAX_HEIGHT = 720;

const MINI_CHAT_MIN_WIDTH = 320;
const MINI_CHAT_MAX_WIDTH = 820;
const MINI_CHAT_MIN_HEIGHT = 128;
const MINI_CHAT_MAX_HEIGHT = 720;

const MINI_NOTES_PRESETS = [
  { id: "S", width: 400, height: 360 },
  { id: "M", width: 480, height: 460 },
  { id: "L", width: 600, height: 560 },
] as const;

import {
  DEFAULT_FLOATING_VOICE_SETTINGS,
  FLOATING_VOICE_SETTINGS_EVENT,
  loadFloatingVoiceSettings,
  normalizeFloatingVoiceSettings,
  saveFloatingVoiceSettings,
  type FloatingVoiceSettings,
  type MeetingProcessTiming,
} from "../services/floatingVoiceSettings";
import {
  applyAppearanceToDocument,
  loadAppearancePreferences,
  type AppearancePreferences,
  type DesignStyleId,
} from "../services/appearance";
import { handleFormatShortcut } from "../services/textFormatting";
import {
  loadPromptDraft,
  normalizeDraftConversationKey,
  savePromptDraft,
  subscribePromptDrafts,
} from "../services/promptDrafts";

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
    .replace(/<[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)[\s\S]*?<\/[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)>/g, "")
    .replace(/<[｜|]{1,2}DSML[｜|]{1,2}\s*(?:function_calls|calls|invoke)[\s\S]*$/g, "");

  cleaned = cleaned.replace(/```(?:json)?\s*\n([\s\S]*?)```/gi, (match, body: string) =>
    isInternalToolJson(body) ? "" : match,
  );
  cleaned = cleaned.replace(/```(?:json)?\s*\n([\s\S]*)$/i, (match, body: string) =>
    isInternalToolJson(body) ? "" : match,
  );

  const trimmed = cleaned.trim();
  if (
    (trimmed.startsWith("[") || trimmed.startsWith("{")) &&
    isInternalToolJson(trimmed)
  ) {
    return "";
  }

  return cleaned.trim();
}

export default function FloatingBarApp() {
  const [isVisible, setIsVisible] = useState(false);
  const [mode, setMode] = useState<FloatingBarMode>("text");
  const [miniView, setMiniView] = useState<"chat" | "notes">("chat");
  const [appearKey, setAppearKey] = useState(0);
  const [responseMode, setResponseMode] = useState<AIResponseMode>(() => {
    try {
      const saved = window.localStorage.getItem(FLOATING_RESPONSE_MODE_KEY);
      if (saved === "quick" || saved === "conversation" || saved === "deep") {
        return saved;
      }
    } catch {
      // ignore
    }
    return "quick";
  });
  const [copiedMessageId, setCopiedMessageId] = useState<string | null>(null);
  const [previewFileId, setPreviewFileId] = useState<string | null>(null);
  const [savedFileNoticeId, setSavedFileNoticeId] = useState<string | null>(null);
  const [designStyle, setDesignStyle] = useState<DesignStyleId>(
    () => loadAppearancePreferences().designStyle,
  );
  const [lastExpandedMode, setLastExpandedMode] = useState<"text" | "voice" | "notes">("text");
  const [conversationId, setConversationId] = useState<string | null>(() => {
    try {
      return window.localStorage.getItem(FLOATING_CONV_STORAGE_KEY);
    } catch {
      return null;
    }
  });
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [convPickerOpen, setConvPickerOpen] = useState(false);

  // Quick Notes state inside Floating Bar
  const [notesList, setNotesList] = useState<TaskNote[]>([]);
  const [activeNoteId, setActiveNoteId] = useState<"list" | "new" | string>("list");
  const [noteTitle, setNoteTitle] = useState("");
  const [noteContent, setNoteContent] = useState("");
  const [notePinned, setNotePinned] = useState(false);
  const [noteSaveState, setNoteSaveState] = useState<"idle" | "saving" | "saved">("idle");
  const [miniNotesSize, setMiniNotesSize] = useState<{ width: number; height: number }>(() => {
    try {
      const raw = window.localStorage.getItem(MINI_NOTES_SIZE_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as { width?: number; height?: number };
        if (typeof parsed.width === "number" && typeof parsed.height === "number") {
          return {
            width: Math.max(MINI_NOTES_MIN_WIDTH, Math.min(MINI_NOTES_MAX_WIDTH, Math.round(parsed.width))),
            height: Math.max(MINI_NOTES_MIN_HEIGHT, Math.min(MINI_NOTES_MAX_HEIGHT, Math.round(parsed.height))),
          };
        }
      }
    } catch {
      // ignore
    }
    return DEFAULT_MINI_NOTES_SIZE;
  });
  const [isResizingMiniNotes, setIsResizingMiniNotes] = useState(false);
  const [miniChatSize, setMiniChatSize] = useState<{ width: number; height: number } | null>(() => {
    try {
      const raw = window.localStorage.getItem(MINI_CHAT_SIZE_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as { width?: number; height?: number };
        if (typeof parsed.width === "number" && typeof parsed.height === "number") {
          return {
            width: Math.max(MINI_CHAT_MIN_WIDTH, Math.min(MINI_CHAT_MAX_WIDTH, Math.round(parsed.width))),
            height: Math.max(MINI_CHAT_MIN_HEIGHT, Math.min(MINI_CHAT_MAX_HEIGHT, Math.round(parsed.height))),
          };
        }
      }
    } catch {
      // ignore
    }
    return null;
  });
  const miniNotesSizeRef = useRef(miniNotesSize);
  miniNotesSizeRef.current = miniNotesSize;
  const miniChatSizeRef = useRef(miniChatSize);
  miniChatSizeRef.current = miniChatSize;
  const miniChatComputedSizeRef = useRef({ width: 368, height: 128 });
  const noteSavingRef = useRef(false);
  const lastSavedNoteRef = useRef({ title: "", content: "", pinned: false });
  const noteTitleRef = useRef<HTMLInputElement | null>(null);
  const noteBodyRef = useRef<HTMLTextAreaElement | null>(null);
  const suppressNextMinimizedFocusRef = useRef(false);
  const [messages, setMessages] = useState<FloatingMessage[]>([]);
  const draftSourceIdRef = useRef(`floating-${Math.random().toString(36).slice(2)}`);
  const [input, setInput] = useState(() => loadPromptDraft(conversationId));
  const [miniInput, setMiniInput] = useState(() => loadPromptDraft(conversationId));

  const updateFloatingDraft = useCallback(
    (nextVal: string) => {
      setInput(nextVal);
      setMiniInput(nextVal);
      savePromptDraft(conversationId, nextVal, draftSourceIdRef.current);
    },
    [conversationId],
  );
  const [pendingAttachments, setPendingAttachments] = useState<PendingFloatingAttachment[]>([]);
  const pendingAttachmentsRef = useRef<PendingFloatingAttachment[]>([]);
  pendingAttachmentsRef.current = pendingAttachments;

  // Screen Vision state (synced with Settings via localStorage & CustomEvent)
  const [svSettings, setSvSettings] = useState<ScreenVisionSettings>(() =>
    loadScreenVisionSettings(),
  );
  const svSettingsRef = useRef<ScreenVisionSettings>(svSettings);
  svSettingsRef.current = svSettings;
  const [screenMenuOpen, setScreenMenuOpen] = useState(false);
  const [isCapturingScreen, setIsCapturingScreen] = useState(false);
  const isCapturingScreenRef = useRef(false);
  const [screenPermissionBanner, setScreenPermissionBanner] = useState<string | null>(null);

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
  const inFlightUploadsRef = useRef<Set<Promise<void>>>(new Set());
  const [isDragActive, setIsDragActive] = useState(false);
  const [draggedFileNames, setDraggedFileNames] = useState<string[]>([]);
  const dragDepthRef = useRef(0);
  const [isLoading, setIsLoading] = useState(false);
  const [activeLiveStatus, setActiveLiveStatus] = useState<string | null>(null);
  const [pendingProposals, setPendingProposals] = useState<AIProposal[]>([]);
  const [approvingProposalId, setApprovingProposalId] = useState<string | null>(null);
  const [proposalNotice, setProposalNotice] = useState<string | null>(null);
  const [autoMinimizeOnSend, setAutoMinimizeOnSend] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(AUTO_MINIMIZE_STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });

  // Voice Mode independent lifecycle state (persists across Minimize/Expand!)
  const [voiceSessionActive, setVoiceSessionActive] = useState(false);
  const [voicePaused, setVoicePaused] = useState(false);
  const [voicePermissions, setVoicePermissions] =
    useState<NativeVoicePermissions | null>(null);
  const [voiceVisualState, setVoiceVisualState] =
    useState<VoiceVisualState>("idle");
  const [audioLevel, setAudioLevel] = useState(0);
  const [waveform, setWaveform] = useState<number[]>(() => Array(16).fill(0.1));
  const [partialTranscript, setPartialTranscript] = useState("");
  const [lastVoiceTurn, setLastVoiceTurn] = useState<{
    userText: string;
    assistantText: string;
  } | null>(null);
  const [voiceError, setVoiceError] = useState<string | null>(null);
  const [fvSettings, setFvSettings] = useState<FloatingVoiceSettings>(
    DEFAULT_FLOATING_VOICE_SETTINGS,
  );
  const fvSettingsRef = useRef<FloatingVoiceSettings>(DEFAULT_FLOATING_VOICE_SETTINGS);

  const [voiceLocale, setVoiceLocale] = useState<"id-ID" | "en-US">("id-ID");
  const [voiceCaptureMode, setVoiceCaptureMode] = useState<"auto" | "manual" | "meeting">(() => {
    try {
      const saved = window.localStorage.getItem(VOICE_CAPTURE_MODE_STORAGE_KEY);
      if (saved === "manual" || saved === "meeting" || saved === "auto") return saved;
    } catch {
      // ignore
    }
    return "manual";
  });
  const [meetingSegments, setMeetingSegments] = useState<string[]>([]);
  const [meetingElapsedSec, setMeetingElapsedSec] = useState(0);
  const [meetingChunkBusy, setMeetingChunkBusy] = useState(false);
  const [meetingSummarySaved, setMeetingSummarySaved] = useState(false);
  const [meetingProcessTiming, setMeetingProcessTiming] =
    useState<MeetingProcessTiming>(DEFAULT_FLOATING_VOICE_SETTINGS.meetingProcessTiming);
  const [pendingMeetingAudioCount, setPendingMeetingAudioCount] = useState(0);
  const pendingMeetingAudioChunksRef = useRef<string[]>([]);
  const meetingProcessTimingRef = useRef<MeetingProcessTiming>(meetingProcessTiming);
  meetingProcessTimingRef.current = meetingProcessTiming;
  const [voiceHasSpeech, setVoiceHasSpeech] = useState(false);
  const [voiceTtsMuted, setVoiceTtsMuted] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(VOICE_TTS_MUTED_STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });

  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const miniInputRef = useRef<HTMLTextAreaElement | null>(null);
  const chatScrollRef = useRef<HTMLDivElement | null>(null);
  const miniChatScrollRef = useRef<HTMLDivElement | null>(null);
  const isFloatingNearBottomRef = useRef(true);
  const isMiniNearBottomRef = useRef(true);
  const [showFloatingScrollBtn, setShowFloatingScrollBtn] = useState(false);
  const [showMiniScrollBtn, setShowMiniScrollBtn] = useState(false);
  const activeStreamIdRef = useRef<string | null>(null);
  const skipHistoryLoadForIdRef = useRef<string | null>(null);
  const ignoreBlurUntilRef = useRef<number>(0);
  const isVisibleRef = useRef<boolean>(isVisible);
  const modeRef = useRef<FloatingBarMode>(mode);
  const miniViewRef = useRef<"chat" | "notes">(miniView);
  const voiceSessionRef = useRef<boolean>(voiceSessionActive);
  const voicePausedRef = useRef<boolean>(voicePaused);
  const voiceCaptureModeRef = useRef<"auto" | "manual" | "meeting">(voiceCaptureMode);
  const meetingSegmentsRef = useRef<string[]>(meetingSegments);
  const voiceTtsMutedRef = useRef<boolean>(voiceTtsMuted);
  const voiceVisualStateRef = useRef<VoiceVisualState>(voiceVisualState);
  const echoResumeTimerRef = useRef<number | null>(null);
  const isLoadingRef = useRef<boolean>(isLoading);
  const isVoiceReplyStreamingRef = useRef<boolean>(false);

  useEffect(() => {
    isVisibleRef.current = isVisible;
  }, [isVisible]);
  useEffect(() => {
    modeRef.current = mode;
  }, [mode]);
  useEffect(() => {
    miniViewRef.current = miniView;
  }, [miniView]);
  useEffect(() => {
    voiceSessionRef.current = voiceSessionActive;
  }, [voiceSessionActive]);
  useEffect(() => {
    voicePausedRef.current = voicePaused;
  }, [voicePaused]);
  useEffect(() => {
    voiceCaptureModeRef.current = voiceCaptureMode;
    try {
      window.localStorage.setItem(VOICE_CAPTURE_MODE_STORAGE_KEY, voiceCaptureMode);
    } catch {
      // ignore
    }
  }, [voiceCaptureMode]);
  useEffect(() => {
    meetingSegmentsRef.current = meetingSegments;
  }, [meetingSegments]);
  useEffect(() => {
    voiceTtsMutedRef.current = voiceTtsMuted;
    try {
      window.localStorage.setItem(VOICE_TTS_MUTED_STORAGE_KEY, String(voiceTtsMuted));
    } catch {
      // ignore
    }
  }, [voiceTtsMuted]);
  useEffect(() => {
    voiceVisualStateRef.current = voiceVisualState;
  }, [voiceVisualState]);
  useEffect(() => {
    isLoadingRef.current = isLoading;
  }, [isLoading]);

  useEffect(() => {
    fvSettingsRef.current = fvSettings;
  }, [fvSettings]);

  // Load Floating & Voice Settings from SQLite on mount + sync live updates from Settings page!
  useEffect(() => {
    let unlistenSettings: (() => void) | null = null;

    const applySettings = (next: FloatingVoiceSettings) => {
      setFvSettings(next);
      fvSettingsRef.current = next;
      setVoiceCaptureMode(next.defaultCaptureMode);
      setVoiceLocale(next.defaultLocale);
      setVoiceTtsMuted(next.ttsMuted);
      setAutoMinimizeOnSend(next.autoDockOnSend);
      setMeetingProcessTiming(next.meetingProcessTiming);
    };

    void loadFloatingVoiceSettings().then(applySettings);

    void listen<Partial<FloatingVoiceSettings>>(
      FLOATING_VOICE_SETTINGS_EVENT,
      (event) => {
        applySettings(normalizeFloatingVoiceSettings(event.payload));
      },
    ).then((fn) => {
      unlistenSettings = fn;
    });

    return () => {
      unlistenSettings?.();
    };
  }, []);

  // Sync AERA Desktop Appearance Preferences (Accent Color & Gradient, Text Size, Density) live — excluding Window Zoom
  useEffect(() => {
    let unlistenAppearance: (() => void) | null = null;

    const initialAppearance = loadAppearancePreferences();
    setDesignStyle(initialAppearance.designStyle);
    applyAppearanceToDocument(initialAppearance, {
      applyNativeZoom: false,
      broadcast: false,
    });

    void listen<AppearancePreferences>("aera:appearance-changed", (event) => {
      if (event.payload) {
        setDesignStyle(event.payload.designStyle ?? "glass");
        applyAppearanceToDocument(event.payload, {
          applyNativeZoom: false,
          broadcast: false,
        });
      }
    }).then((fn) => {
      unlistenAppearance = fn;
    });

    const onStorage = (e: StorageEvent) => {
      if (e.key && e.key.includes("appearance")) {
        const nextPrefs = loadAppearancePreferences();
        setDesignStyle(nextPrefs.designStyle);
        applyAppearanceToDocument(nextPrefs, {
          applyNativeZoom: false,
          broadcast: false,
        });
      }
    };
    window.addEventListener("storage", onStorage);

    return () => {
      unlistenAppearance?.();
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  useEffect(() => {
    const activeKey = normalizeDraftConversationKey(conversationId);
    return subscribePromptDrafts((payload) => {
      if (payload.sourceId === draftSourceIdRef.current) return;
      if (payload.conversationId === activeKey) {
        setInput(payload.text);
        setMiniInput(payload.text);
      }
    });
  }, [conversationId]);

  const scheduleListeningResume = useCallback(
    (delayMs = 400) => {
      // In Manual & Meeting modes, never auto-reopen microphone without explicit user action
      if (voiceCaptureModeRef.current !== "auto") {
        setVoicePaused(true);
        setVoiceVisualState("paused");
        setActiveLiveStatus(null);
        return;
      }
      if (echoResumeTimerRef.current !== null) {
        window.clearTimeout(echoResumeTimerRef.current);
      }
      echoResumeTimerRef.current = window.setTimeout(() => {
        echoResumeTimerRef.current = null;
        if (
          voiceSessionRef.current &&
          !voicePausedRef.current &&
          !isLoadingRef.current &&
          voiceCaptureModeRef.current === "auto"
        ) {
          setActiveLiveStatus(null);
          setPartialTranscript("");
          setVoiceHasSpeech(false);
          setVoiceVisualState("calibrating");
          void startVoiceListening(
            voiceLocale,
            true,
            fvSettingsRef.current.vadSilenceSeconds,
          ).catch((e) => setVoiceError(String(e)));
        }
      }, delayMs);
    },
    [voiceLocale],
  );

  // Make document transparent so macOS floating panel has zero rectangular backdrop or dark shadow
  useEffect(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    document.body.style.overflow = "hidden";
    const root = document.getElementById("root");
    if (root) {
      root.style.background = "transparent";
    }
  }, []);

  const refreshProposals = useCallback(async (convId: string | null) => {
    if (!convId) {
      setPendingProposals([]);
      return;
    }
    try {
      const items = await listConversationPendingProposals(convId);
      setPendingProposals(items);
    } catch {
      // ignore
    }
  }, []);

  const refreshConversationsList = useCallback(async () => {
    try {
      const list = await listConversations();
      setConversations(list);
    } catch {
      // ignore
    }
  }, []);

  const refreshNotesList = useCallback(async () => {
    try {
      const items = await listNotes({ include_archived: false });
      setNotesList(items);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void refreshConversationsList();
    void refreshNotesList();
  }, [refreshConversationsList, refreshNotesList]);

  const persistFloatingNote = useCallback(async () => {
    if (activeNoteId === "list" || noteSavingRef.current) return;
    const last = lastSavedNoteRef.current;
    if (
      noteTitle === last.title &&
      noteContent === last.content &&
      notePinned === last.pinned
    ) {
      return;
    }
    if (!noteTitle.trim() && !noteContent.trim()) return;

    noteSavingRef.current = true;
    setNoteSaveState("saving");
    try {
      if (activeNoteId === "new") {
        const created = await createNote({
          title: noteTitle.trim(),
          content: noteContent,
          is_pinned: notePinned,
        });
        lastSavedNoteRef.current = {
          title: noteTitle || created.title,
          content: noteContent,
          pinned: notePinned,
        };
        setActiveNoteId(created.id);
      } else {
        await updateNote(activeNoteId, {
          title: noteTitle.trim(),
          content: noteContent,
          is_pinned: notePinned,
        });
        lastSavedNoteRef.current = {
          title: noteTitle,
          content: noteContent,
          pinned: notePinned,
        };
      }
      setNoteSaveState("saved");
      await refreshNotesList();
      emitProductivityUpdated(["notes"]);
    } catch {
      setNoteSaveState("idle");
    } finally {
      noteSavingRef.current = false;
    }
  }, [activeNoteId, noteTitle, noteContent, notePinned, refreshNotesList]);

  // Debounced auto-save for Floating Notes (600ms) — works in both Expanded Notes & Minimized Notes!
  useEffect(() => {
    const editingNotes = mode === "notes" || (mode === "minimized" && miniView === "notes");
    if (!editingNotes || activeNoteId === "list") return;
    const last = lastSavedNoteRef.current;
    if (
      noteTitle === last.title &&
      noteContent === last.content &&
      notePinned === last.pinned
    ) {
      return;
    }
    if (!noteTitle.trim() && !noteContent.trim()) return;

    const timer = window.setTimeout(() => {
      void persistFloatingNote();
    }, 600);
    return () => window.clearTimeout(timer);
  }, [mode, miniView, activeNoteId, noteTitle, noteContent, notePinned, persistFloatingNote]);

  const closeFloatingBar = useCallback(() => {
    setConvPickerOpen(false);
    setIsVisible(false);
    const editingNotes =
      modeRef.current === "notes" ||
      (modeRef.current === "minimized" && miniViewRef.current === "notes");
    if (editingNotes) {
      void persistFloatingNote().finally(() => void hideFloatingBar());
    } else {
      void hideFloatingBar();
    }
  }, [persistFloatingNote]);

  function startNewFloatingNoteDraft() {
    lastSavedNoteRef.current = { title: "", content: "", pinned: false };
    setActiveNoteId("new");
    setNoteTitle("");
    setNoteContent("");
    setNotePinned(false);
    setNoteSaveState("idle");
    window.setTimeout(() => noteTitleRef.current?.focus(), 60);
  }

  function openFloatingNotes(createNew = false) {
    setConvPickerOpen(false);
    setMode("notes");
    setLastExpandedMode("notes");
    void refreshNotesList();
    if (createNew) {
      startNewFloatingNoteDraft();
    } else {
      setActiveNoteId("list");
    }
  }

  function toggleMinimizedNotes() {
    setConvPickerOpen(false);
    if (miniView === "notes") {
      void persistFloatingNote().finally(() => setMiniView("chat"));
      return;
    }
    void refreshNotesList();
    setMiniView("notes");
    if (activeNoteId === "list") {
      startNewFloatingNoteDraft();
    } else {
      focusFloatingNoteInput("body");
    }
  }

  function openExistingFloatingNote(note: TaskNote) {
    lastSavedNoteRef.current = {
      title: note.title,
      content: note.content,
      pinned: note.is_pinned,
    };
    setActiveNoteId(note.id);
    setNoteTitle(note.title);
    setNoteContent(note.content);
    setNotePinned(note.is_pinned);
    setNoteSaveState("saved");
    window.setTimeout(() => noteBodyRef.current?.focus(), 50);
  }

  function handleSelectConversation(targetId: string) {
    setConvPickerOpen(false);
    setConversationId(targetId);
    try {
      window.localStorage.setItem(FLOATING_CONV_STORAGE_KEY, targetId);
    } catch {
      // ignore
    }
    if (mode === "notes") {
      setMode("text");
      setLastExpandedMode("text");
    }
  }

  const [isConvLocked, setIsConvLocked] = useState(false);

  const activeFloatingScrollRef =
    mode === "minimized" ? miniChatScrollRef : chatScrollRef;

  const chatSearch = useChatSearch({
    messages,
    containerRef: activeFloatingScrollRef,
    enabled: Boolean(
      isVisible &&
        !isConvLocked &&
        (mode === "text" || (mode === "minimized" && miniView === "chat")),
    ),
    onJumpToMatch: () => {
      if (modeRef.current === "minimized") {
        isMiniNearBottomRef.current = false;
        setShowMiniScrollBtn(true);
      } else {
        isFloatingNearBottomRef.current = false;
        setShowFloatingScrollBtn(true);
      }
    },
  });
  const [fbUnlockPassword, setFbUnlockPassword] = useState("");
  const [fbUnlockError, setFbUnlockError] = useState("");
  const [fbUnlocking, setFbUnlocking] = useState(false);
  const [convReloadNonce, setConvReloadNonce] = useState(0);

  // Load persisted floating bar conversation from SQLite on mount (never overwrite an active streaming send!)
  useEffect(() => {
    const savedDraft = loadPromptDraft(conversationId);
    setInput(savedDraft);
    setMiniInput(savedDraft);
    setIsConvLocked(false);
    setFbUnlockPassword("");
    setFbUnlockError("");
    if (!conversationId) {
      setPendingProposals([]);
      return;
    }
    void refreshProposals(conversationId);
    if (skipHistoryLoadForIdRef.current === conversationId) {
      skipHistoryLoadForIdRef.current = null;
      return;
    }
    void Promise.all([
      listMessages(conversationId),
      listConversationFiles(conversationId).catch(() => []),
    ])
      .then(([rows, convFiles]) => {
        if (isLoadingRef.current) return;
        const generatedByMsg = new Map<string, FileRecord[]>();
        const attachmentsByMsg = new Map<string, { id: string; name: string; category: string }[]>();
        for (const entry of convFiles) {
          if (!entry.message_id) continue;
          if (entry.link_role === "generated") {
            const list = generatedByMsg.get(entry.message_id) ?? [];
            if (!list.some((f) => f.id === entry.file.id)) list.push(entry.file);
            generatedByMsg.set(entry.message_id, list);
          } else {
            const list = attachmentsByMsg.get(entry.message_id) ?? [];
            if (!list.some((a) => a.id === entry.file.id)) {
              list.push({
                id: entry.file.id,
                name: entry.file.display_name,
                category: entry.file.category,
              });
            }
            attachmentsByMsg.set(entry.message_id, list);
          }
        }
        setIsConvLocked(false);
        setMessages(
          rows.map((m) => ({
            id: m.id,
            role: m.role === "user" ? "user" : "assistant",
            content: m.content,
            created_at: m.created_at,
            model: m.model,
            mode: m.mode,
            attachments: attachmentsByMsg.get(m.id),
            generatedFiles: generatedByMsg.get(m.id),
          })),
        );
      })
      .catch((err) => {
        if (String(err).includes("CONVERSATION_LOCKED")) {
          setIsConvLocked(true);
          setMessages([]);
          return;
        }
        setConversationId(null);
        try {
          window.localStorage.removeItem(FLOATING_CONV_STORAGE_KEY);
        } catch {
          // ignore
        }
      });
  }, [conversationId, convReloadNonce, refreshProposals]);

  async function handleFloatingUnlock(e: React.FormEvent) {
    e.preventDefault();
    if (!conversationId || fbUnlocking || !fbUnlockPassword) return;
    setFbUnlocking(true);
    setFbUnlockError("");
    try {
      await unlockConversation(conversationId, fbUnlockPassword);
      setFbUnlockPassword("");
      setIsConvLocked(false);
      setConvReloadNonce((n) => n + 1);
      void refreshConversationsList();
      window.dispatchEvent(new Event("conversation-updated"));
    } catch (err) {
      setFbUnlockError(String(err));
    } finally {
      setFbUnlocking(false);
    }
  }

  // Persist auto-minimize preference
  useEffect(() => {
    try {
      window.localStorage.setItem(
        AUTO_MINIMIZE_STORAGE_KEY,
        String(autoMinimizeOnSend),
      );
    } catch {
      // ignore
    }
  }, [autoMinimizeOnSend]);

  // Persist minimized notes & chat custom sizes separately
  useEffect(() => {
    try {
      window.localStorage.setItem(
        MINI_NOTES_SIZE_STORAGE_KEY,
        JSON.stringify(miniNotesSize),
      );
    } catch {
      // ignore
    }
  }, [miniNotesSize]);

  useEffect(() => {
    try {
      if (miniChatSize) {
        window.localStorage.setItem(
          MINI_CHAT_SIZE_STORAGE_KEY,
          JSON.stringify(miniChatSize),
        );
      } else {
        window.localStorage.removeItem(MINI_CHAT_SIZE_STORAGE_KEY);
      }
    } catch {
      // ignore
    }
  }, [miniChatSize]);

  // Adaptive window height & Bottom-Center / Bottom-Right docking
  // Stays closed at app startup until activated via Option+A / Option+Cmd+A!
  useEffect(() => {
    if (!isVisible) return;

    let width = 640;
    let height = 132;
    const proposalBonus = pendingProposals.length > 0 ? Math.min(148, pendingProposals.length * 98) : 0;
    const pickerBonus = convPickerOpen ? 168 : 0;
    const attachmentBonus = pendingAttachments.length > 0 ? 46 : 0;
    const lockBonus = isConvLocked ? 116 : 0;

    if (mode === "minimized") {
      if (miniView === "notes") {
        width = miniNotesSize.width;
        height = miniNotesSize.height + pickerBonus;
      } else if (miniChatSize) {
        width = miniChatSize.width;
        height = miniChatSize.height;
        miniChatComputedSizeRef.current = { width, height };
      } else {
        width = 368;
        if (
          messages.length === 0 &&
          pendingProposals.length === 0 &&
          !convPickerOpen &&
          pendingAttachments.length === 0 &&
          !isConvLocked
        ) {
          height = 128;
        } else {
          const recent = messages.slice(-3);
          const estLines = recent.reduce((sum, m) => {
            const chars = m.content.length;
            return sum + Math.max(2, Math.ceil(chars / 42) + 1);
          }, 0);
          const chatPx = messages.length > 0 ? Math.min(200, Math.max(82, estLines * 19 + 20)) : 0;
          height = Math.min(490, 128 + chatPx + proposalBonus + pickerBonus + attachmentBonus + lockBonus);
        }
        miniChatComputedSizeRef.current = { width, height };
      }
    } else if (mode === "notes") {
      width = 580;
      height = activeNoteId === "list" ? 390 : 450;
    } else if (mode === "voice") {
      width = 436;
      const meetingBonus = voiceCaptureMode === "meeting" ? 108 : 0;
      const liveBonus = partialTranscript.trim().length > 0 ? 64 : 0;
      height = Math.min(610, (lastVoiceTurn ? 464 : 348) + meetingBonus + liveBonus + proposalBonus);
    } else {
      // Adaptive Text Mode: grows upward above input bar based on message count & content length
      width = 640;
      if (
        messages.length === 0 &&
        pendingProposals.length === 0 &&
        !convPickerOpen &&
        pendingAttachments.length === 0 &&
        !isConvLocked
      ) {
        height = 132;
      } else {
        const estimatedLines = messages.reduce((sum, m) => {
          const chars = m.content.length;
          return sum + Math.max(2, Math.ceil(chars / 68) + 2);
        }, 0);
        const contentPx = messages.length > 0 ? Math.min(360, Math.max(120, estimatedLines * 22 + 32)) : 0;
        height = Math.min(590, 128 + contentPx + proposalBonus + pickerBonus + attachmentBonus + lockBonus);
      }
    }

    ignoreBlurUntilRef.current = Date.now() + 260;
    const shouldFocus =
      mode !== "minimized" ? true : !suppressNextMinimizedFocusRef.current;
    suppressNextMinimizedFocusRef.current = false;
    void setFloatingBarLayout(mode, width, height, shouldFocus);
  }, [
    isVisible,
    mode,
    miniView,
    messages,
    lastVoiceTurn,
    pendingProposals.length,
    convPickerOpen,
    activeNoteId,
    pendingAttachments.length,
    voiceCaptureMode,
    partialTranscript,
    isConvLocked,
    miniNotesSize.width,
    miniNotesSize.height,
    miniChatSize?.width,
    miniChatSize?.height,
  ]);

  const scrollToLatestUserBubble = useCallback(() => {
    const container =
      modeRef.current === "minimized"
        ? miniChatScrollRef.current
        : chatScrollRef.current;
    if (!container) return;
    const userBubbles = container.querySelectorAll<HTMLElement>('[data-user-bubble="true"]');
    const lastUser = userBubbles.length > 0 ? userBubbles[userBubbles.length - 1] : null;
    if (lastUser) {
      container.scrollTop = Math.max(0, lastUser.offsetTop - 8);
    } else {
      container.scrollTop = container.scrollHeight;
    }
  }, []);

  // When reopening Floating Bar or Minimized Bar, scroll straight to the latest user bubble
  useEffect(() => {
    if (!isVisible) return;
    if (mode !== "text" && !(mode === "minimized" && miniView === "chat")) return;
    const raf = window.requestAnimationFrame(() => scrollToLatestUserBubble());
    const timer = window.setTimeout(() => scrollToLatestUserBubble(), 80);
    return () => {
      window.cancelAnimationFrame(raf);
      window.clearTimeout(timer);
    };
  }, [isVisible, mode, miniView, scrollToLatestUserBubble]);

  const handleFloatingScroll = useCallback(() => {
    const el = chatScrollRef.current;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
    isFloatingNearBottomRef.current = nearBottom;
    setShowFloatingScrollBtn(!nearBottom);
  }, []);

  const handleMiniScroll = useCallback(() => {
    const el = miniChatScrollRef.current;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
    isMiniNearBottomRef.current = nearBottom;
    setShowMiniScrollBtn(!nearBottom);
  }, []);

  const handleFloatingWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (e.deltaY < -2) {
      isFloatingNearBottomRef.current = false;
      setShowFloatingScrollBtn(true);
    }
  }, []);

  const handleMiniWheel = useCallback((e: React.WheelEvent<HTMLDivElement>) => {
    if (e.deltaY < -2) {
      isMiniNearBottomRef.current = false;
      setShowMiniScrollBtn(true);
    }
  }, []);

  const scrollFloatingToBottom = useCallback(() => {
    isFloatingNearBottomRef.current = true;
    setShowFloatingScrollBtn(false);
    if (chatScrollRef.current) {
      chatScrollRef.current.scrollTop = chatScrollRef.current.scrollHeight;
    }
  }, []);

  const scrollMiniToBottom = useCallback(() => {
    isMiniNearBottomRef.current = true;
    setShowMiniScrollBtn(false);
    if (miniChatScrollRef.current) {
      miniChatScrollRef.current.scrollTop = miniChatScrollRef.current.scrollHeight;
    }
  }, []);

  // Auto-scroll chat area (Expanded & Minimized) ONLY when user is near the bottom
  useEffect(() => {
    if (mode === "text" && chatScrollRef.current && isFloatingNearBottomRef.current) {
      chatScrollRef.current.scrollTop = chatScrollRef.current.scrollHeight;
    } else if (
      mode === "minimized" &&
      miniChatScrollRef.current &&
      isMiniNearBottomRef.current
    ) {
      miniChatScrollRef.current.scrollTop = miniChatScrollRef.current.scrollHeight;
    }
  }, [messages, mode, pendingProposals.length]);

  const ensureConversation = useCallback(
    async (firstPrompt: string): Promise<string> => {
      if (conversationId) return conversationId;
      const title =
        firstPrompt.trim().length > 48
          ? `${firstPrompt.trim().slice(0, 45)}...`
          : firstPrompt.trim() || "Quick Floating Chat";
      const created = await createConversation(title);
      skipHistoryLoadForIdRef.current = created.id;
      setConversationId(created.id);
      void refreshConversationsList();
      try {
        window.localStorage.setItem(FLOATING_CONV_STORAGE_KEY, created.id);
      } catch {
        // ignore
      }
      return created.id;
    },
    [conversationId],
  );

  const attachBrowserFiles = useCallback(
    async (incoming: File[]) => {
      if (incoming.length === 0) return;
      for (const rawFile of incoming) {
        const ext =
          rawFile.type === "image/png"
            ? "png"
            : rawFile.type === "image/jpeg"
              ? "jpg"
              : rawFile.type === "image/webp"
                ? "webp"
                : "bin";
        const file =
          rawFile.name && rawFile.name.trim().length > 0
            ? rawFile
            : new File([rawFile], `pasted-${Date.now()}.${ext}`, {
                type: rawFile.type || "application/octet-stream",
              });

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

        const task = (async () => {
          try {
            const res = await uploadBrowserFile(file, conversationId, null);
            setPendingAttachments((prev) => {
              const next = prev.map((item) =>
                item.localId === localId
                  ? {
                      ...item,
                      status: "ready" as const,
                      filename: res.file.display_name,
                      file: res.file,
                      sizeBytes: res.file.size_bytes,
                    }
                  : item,
              );
              pendingAttachmentsRef.current = next;
              return next;
            });
            window.dispatchEvent(new CustomEvent("files-updated"));
          } catch (err) {
            setPendingAttachments((prev) => {
              const next = prev.map((item) =>
                item.localId === localId
                  ? { ...item, status: "error" as const, error: String(err) }
                  : item,
              );
              pendingAttachmentsRef.current = next;
              return next;
            });
          }
        })();
        inFlightUploadsRef.current.add(task);
        void task.finally(() => inFlightUploadsRef.current.delete(task));
        await task;
      }
    },
    [conversationId],
  );

  const attachFilePaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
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

        const task = (async () => {
          try {
            const res = await uploadFileFromPath(rawPath, conversationId, null);
            let previewUrl: string | undefined;
            if (res.file.category === "image") {
              try {
                const prev = await getFilePreview(res.file.id);
                if (prev.data_url) previewUrl = prev.data_url;
              } catch {
                // ignore preview error
              }
            }
            setPendingAttachments((prev) => {
              const next = prev.map((item) =>
                item.localId === localId
                  ? {
                      ...item,
                      status: "ready" as const,
                      filename: res.file.display_name,
                      file: res.file,
                      sizeBytes: res.file.size_bytes,
                      previewUrl,
                    }
                  : item,
              );
              pendingAttachmentsRef.current = next;
              return next;
            });
            window.dispatchEvent(new CustomEvent("files-updated"));
          } catch (err) {
            setPendingAttachments((prev) => {
              const next = prev.map((item) =>
                item.localId === localId
                  ? { ...item, status: "error" as const, error: String(err) }
                  : item,
              );
              pendingAttachmentsRef.current = next;
              return next;
            });
          }
        })();
        inFlightUploadsRef.current.add(task);
        void task.finally(() => inFlightUploadsRef.current.delete(task));
        await task;
      }
    },
    [conversationId],
  );

  function removePendingAttachment(localId: string) {
    setPendingAttachments((prev) => {
      const target = prev.find((p) => p.localId === localId);
      if (target?.previewUrl?.startsWith("blob:")) {
        URL.revokeObjectURL(target.previewUrl);
      }
      return prev.filter((p) => p.localId !== localId);
    });
  }

  const handlePasteEvent = useCallback(
    (
      e: ClipboardEvent | React.ClipboardEvent,
      targetField?: "expanded" | "minimized",
    ) => {
      const dt = e.clipboardData;
      const files: File[] = [];
      if (dt?.files && dt.files.length > 0) {
        for (const f of Array.from(dt.files)) {
          files.push(f);
        }
      } else if (dt?.items && dt.items.length > 0) {
        for (const item of Array.from(dt.items)) {
          if (item.kind === "file") {
            const f = item.getAsFile();
            if (f) files.push(f);
          }
        }
      }

      if (files.length > 0) {
        e.preventDefault();
        void attachBrowserFiles(files);
        return;
      }

      // macOS Finder Cmd+C puts file URLs on NSPasteboard.general while WKWebView may only paste filename text
      const pastedText = dt?.getData("text/plain") ?? "";
      void getClipboardFilePaths()
        .then((paths) => {
          if (paths.length === 0) return;
          const basenames = paths.map((p) => p.split(/[/\\]/).pop() || p);
          const trimmedText = pastedText.trim();
          const looksLikeFinderFilename =
            trimmedText.length > 0 &&
            (basenames.includes(trimmedText) ||
              trimmedText === basenames.join("\n") ||
              trimmedText === basenames.join("\r\n"));

          if (looksLikeFinderFilename && targetField) {
            const stripFn = (prev: string) =>
              prev.endsWith(pastedText)
                ? prev.slice(0, prev.length - pastedText.length)
                : prev.replace(pastedText, "");
            if (targetField === "expanded") {
              setInput(stripFn);
            } else {
              setMiniInput(stripFn);
            }
          }
          void attachFilePaths(paths);
        })
        .catch(() => {});
    },
    [attachBrowserFiles, attachFilePaths],
  );

  // Global Cmd+V file paste when Floating Bar or Minimized Bar is focused (even outside textarea)
  useEffect(() => {
    const onWindowPaste = (e: ClipboardEvent) => {
      if (!isVisibleRef.current) return;
      const inNotes =
        modeRef.current === "notes" ||
        (modeRef.current === "minimized" && miniViewRef.current === "notes");
      if (inNotes) return;
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT")) {
        return; // Handled directly by textarea onPaste
      }
      handlePasteEvent(e);
    };
    window.addEventListener("paste", onWindowPaste);
    return () => window.removeEventListener("paste", onWindowPaste);
  }, [handlePasteEvent]);

  // Native macOS Finder Drag & Drop directly into Floating Bar & Minimized Bar!
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;

    async function bindNativeDrop() {
      try {
        unlisten = await getCurrentWebview().onDragDropEvent((event) => {
          if (!active) return;
          const payload = event.payload;
          if (payload.type === "enter") {
            setIsDragActive(true);
            setDraggedFileNames(
              (payload.paths ?? []).map((p) => p.split(/[/\\]/).pop() || p),
            );
          } else if (payload.type === "over") {
            setIsDragActive(true);
          } else if (payload.type === "leave") {
            setIsDragActive(false);
            setDraggedFileNames([]);
          } else if (payload.type === "drop") {
            setIsDragActive(false);
            setDraggedFileNames([]);
            const paths = payload.paths ?? [];
            if (paths.length > 0) {
              if (modeRef.current === "minimized" && miniViewRef.current === "notes") {
                setMiniView("chat");
              } else if (modeRef.current === "notes") {
                setMode("text");
              }
              void attachFilePaths(paths);
            }
          }
        });
      } catch {
        // Ignore outside Tauri runtime
      }
    }

    void bindNativeDrop();
    return () => {
      active = false;
      unlisten?.();
    };
  }, [attachFilePaths]);

  const handleHtmlDragEnter = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    dragDepthRef.current += 1;
    setIsDragActive(true);
  }, []);

  const handleHtmlDragOver = useCallback((e: React.DragEvent) => {
    e.preventDefault();
  }, []);

  const handleHtmlDragLeave = useCallback((e: React.DragEvent) => {
    e.preventDefault();
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) {
      setIsDragActive(false);
      setDraggedFileNames([]);
    }
  }, []);

  const handleHtmlDrop = useCallback(
    (e: React.DragEvent) => {
      e.preventDefault();
      dragDepthRef.current = 0;
      setIsDragActive(false);
      setDraggedFileNames([]);
      if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
        if (modeRef.current === "minimized" && miniViewRef.current === "notes") {
          setMiniView("chat");
        } else if (modeRef.current === "notes") {
          setMode("text");
        }
        void attachBrowserFiles(Array.from(e.dataTransfer.files));
      }
    },
    [attachBrowserFiles],
  );

  function renderDragOverlay(compact = false) {
    if (!isDragActive) return null;
    return (
      <div className="pointer-events-none absolute inset-0 z-40 flex flex-col items-center justify-center gap-1.5 rounded-[inherit] border-2 border-dashed border-accent/85 bg-[rgba(9,15,29,0.92)] p-3 text-center backdrop-blur-md">
        <div
          className={`grid place-items-center rounded-xl border border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.18)] text-accent ${
            compact ? "h-9 w-9" : "h-11 w-11"
          }`}
        >
          <UploadCloud size={compact ? 18 : 22} />
        </div>
        <div className={`${compact ? "text-[12px]" : "text-[13.5px]"} font-semibold text-white`}>
          {draggedFileNames.length > 1
            ? `Drop ${draggedFileNames.length} files to attach`
            : "Drop file to attach to AERA"}
        </div>
        {draggedFileNames.length > 0 && (
          <div className="max-w-full truncate px-2 text-[10.5px] text-[#9eb6df]">
            {draggedFileNames.slice(0, 2).join(", ")}
            {draggedFileNames.length > 2 ? ` +${draggedFileNames.length - 2}` : ""}
          </div>
        )}
      </div>
    );
  }

  // Core AI streaming send pipeline (shared across Text Mode, Voice Mode, and Mini Widget!)
  const sendMessageToAera = useCallback(
    async (
      rawText: string,
      options?: {
        speakReply?: boolean;
        responseMode?: AIResponseMode;
        attachments?: FileRecord[];
      },
    ) => {
      const attachedFiles = options?.attachments ?? [];
      const prompt =
        rawText.trim() ||
        (attachedFiles.length > 0 ? "Please inspect the attached file(s)." : "");
      if (!prompt || isLoadingRef.current) return;

      const attachmentFileIds = attachedFiles.map((f) => f.id);

      setIsLoading(true);
      isLoadingRef.current = true;
      isFloatingNearBottomRef.current = true;
      isMiniNearBottomRef.current = true;
      setShowFloatingScrollBtn(false);
      setShowMiniScrollBtn(false);
      setActiveLiveStatus("Thinking");
      if (options?.speakReply) {
        isVoiceReplyStreamingRef.current = true;
        setVoiceVisualState("processing");
      }

      const placeholderId = `fb-stream-${Date.now()}`;
      const streamId = crypto.randomUUID();
      activeStreamIdRef.current = streamId;

      try {
        const isFirst = messages.length === 0;
        const convId = await ensureConversation(prompt);

        const savedUser = await createMessage(
          convId,
          "user",
          prompt,
          null,
          options?.responseMode ?? "quick",
        );

        if (attachmentFileIds.length > 0) {
          await linkFilesToMessage(
            attachmentFileIds,
            convId,
            savedUser.id,
            "attachment",
          ).catch(() => {});
        }

        if (isFirst) {
          const title =
            prompt.length > 52 ? `${prompt.slice(0, 49)}...` : prompt;
          void updateConversationTitle(convId, title).catch(() => {});
        }

        setMessages((prev) => [
          ...prev,
          {
            id: savedUser.id,
            role: "user",
            content: prompt,
            created_at: savedUser.created_at,
            mode: options?.responseMode ?? responseMode,
            attachments: attachedFiles.map((f) => ({
              id: f.id,
              name: f.display_name,
              category: f.category,
            })),
          },
          {
            id: placeholderId,
            role: "assistant",
            content: "",
            isStreaming: true,
            thinkingPrompt: prompt,
            liveStatus: null,
          },
        ]);

        let accumulated = "";
        let spokenCursor = 0;
        let hasStartedStreamingTts = false;
        let ttsChain: Promise<void> = Promise.resolve();
        const canStreamTts =
          Boolean(options?.speakReply) &&
          !voiceTtsMutedRef.current &&
          voiceSessionRef.current &&
          !voicePausedRef.current;

        const queueSpeakChunk = (text: string, enqueue: boolean) => {
          const run = async () => {
            if (voiceTtsMutedRef.current || voicePausedRef.current || !voiceSessionRef.current) {
              return;
            }
            const cfg = fvSettingsRef.current;
            if (cfg.ttsEngine === "elevenlabs") {
              await speakElevenLabs({
                text,
                voiceId: cfg.elevenLabsVoiceId,
                modelId: cfg.elevenLabsModelId,
                stability: cfg.elevenLabsStability,
                similarityBoost: cfg.elevenLabsSimilarityBoost,
                enqueue,
                fallbackToMacos: cfg.elevenLabsFallbackToMacOS,
                locale: voiceLocale,
                rate: cfg.ttsRate,
              });
            } else {
              await speakVoiceText(text, voiceLocale, cfg.ttsRate, enqueue);
            }
          };
          ttsChain = ttsChain.then(run).catch(() => {});
          return ttsChain;
        };

        const flushCompletedSentencesToTts = (visibleText: string) => {
          if (!canStreamTts || voiceTtsMutedRef.current || voicePausedRef.current) return;
          // Don't read partial code blocks mid-stream
          const fenceCount = (visibleText.match(/```/g) || []).length;
          if (fenceCount % 2 === 1) return;

          const minChunkChars = fvSettingsRef.current.ttsEngine === "elevenlabs" ? 60 : 18;
          const remaining = visibleText.slice(spokenCursor);
          const boundaryRegex = /([.!?](?:\s+|\n)|(?:\n\n))/g;
          let match: RegExpExecArray | null;
          let lastCut = 0;
          while ((match = boundaryRegex.exec(remaining)) !== null) {
            const cutEnd = match.index + match[0].length;
            const candidate = remaining.slice(lastCut, cutEnd).trim();
            if (candidate.length >= minChunkChars) {
              const enqueue = hasStartedStreamingTts;
              hasStartedStreamingTts = true;
              setVoiceVisualState("speaking");
              setActiveLiveStatus("Aera Speaking");
              void queueSpeakChunk(candidate, enqueue);
              lastCut = cutEnd;
            }
          }
          if (lastCut > 0) {
            spokenCursor += lastCut;
          }
        };

        const upsertAssistant = (updater: (existing?: FloatingMessage) => FloatingMessage) => {
          setMessages((prev) => {
            const exists = prev.some((m) => m.id === placeholderId);
            if (exists) {
              return prev.map((m) => (m.id === placeholderId ? updater(m) : m));
            }
            return [...prev, updater(undefined)];
          });
        };

        const response = await generateAIResponseStream(
          streamId,
          convId,
          options?.responseMode ?? "quick",
          (delta) => {
            accumulated += delta;
            const visible = stripToolCallTags(accumulated);
            upsertAssistant((m) => ({
              id: placeholderId,
              role: "assistant",
              content: visible,
              isStreaming: true,
              thinkingPrompt: m?.thinkingPrompt ?? prompt,
              liveStatus: m?.liveStatus ?? null,
            }));
            if (options?.speakReply && visible) {
              setLastVoiceTurn({ userText: prompt, assistantText: visible });
              flushCompletedSentencesToTts(visible);
            }
          },
          attachmentFileIds.length > 0 ? attachmentFileIds : undefined,
          (status) => {
            setActiveLiveStatus(status);
            upsertAssistant((m) => ({
              id: placeholderId,
              role: "assistant",
              content: m?.content ?? "",
              isStreaming: true,
              thinkingPrompt: m?.thinkingPrompt ?? prompt,
              liveStatus: status,
            }));
          },
        );

        const finalClean =
          stripToolCallTags(response.content) || stripToolCallTags(accumulated);

        const resolvedModelLabel =
          response.routing?.actual_model_display_name ??
          response.model ??
          null;

        const savedAssistant = await createMessage(
          convId,
          "assistant",
          finalClean,
          resolvedModelLabel,
          options?.responseMode ?? "quick",
        );

        if (response.generated_files && response.generated_files.length > 0) {
          void linkFilesToMessage(
            response.generated_files.map((f) => f.id),
            convId,
            savedAssistant.id,
            "generated",
          ).catch(() => {});
        }

        upsertAssistant(() => ({
          id: savedAssistant.id,
          role: "assistant",
          content: finalClean,
          created_at: savedAssistant.created_at,
          model: resolvedModelLabel,
          mode: options?.responseMode ?? "quick",
          generatedFiles:
            response.generated_files && response.generated_files.length > 0
              ? response.generated_files
              : undefined,
          isStreaming: false,
          liveStatus: null,
        }));

        if (options?.speakReply) {
          setLastVoiceTurn({ userText: prompt, assistantText: finalClean });
          if (voiceSessionRef.current && !voicePausedRef.current) {
            if (voiceTtsMutedRef.current) {
              // Muted TTS: show answer text & resume listening smoothly
              scheduleListeningResume(350);
            } else {
              const tail = hasStartedStreamingTts
                ? finalClean.slice(spokenCursor).trim()
                : finalClean.trim();
              if (tail) {
                setVoiceVisualState("speaking");
                setActiveLiveStatus("Aera Speaking");
                await queueSpeakChunk(tail, hasStartedStreamingTts).catch(() => {
                  // If TTS fails, fall back cleanly to listening after echo guard
                  scheduleListeningResume(400);
                });
              } else if (!hasStartedStreamingTts) {
                scheduleListeningResume(350);
              } else {
                await ttsChain.catch(() => {});
                // If earlier sentences already finished speaking while the stream was wrapping up, resume cleanly
                void pollVoiceState()
                  .then((st) => {
                    if (!st.is_speaking && voiceSessionRef.current && !voicePausedRef.current) {
                      scheduleListeningResume(400);
                    }
                  })
                  .catch(() => {});
              }
            }
          } else {
            setVoiceVisualState(voicePausedRef.current ? "paused" : "idle");
          }
        }
      } catch (err) {
        const msg = String(err);
        setMessages((prev) =>
          prev.map((m) =>
            m.id === placeholderId
              ? {
                  ...m,
                  content: msg.toLowerCase().includes("cancelled")
                    ? m.content || "Stopped."
                    : `Unable to respond: ${msg}`,
                  isStreaming: false,
                  isError: !msg.toLowerCase().includes("cancelled"),
                  liveStatus: null,
                }
              : m,
          ),
        );
        if (options?.speakReply && voiceSessionRef.current && !voicePausedRef.current) {
          scheduleListeningResume(400);
        }
      } finally {
        if (activeStreamIdRef.current === streamId) {
          activeStreamIdRef.current = null;
        }
        isVoiceReplyStreamingRef.current = false;
        isLoadingRef.current = false;
        setIsLoading(false);
        setActiveLiveStatus(null);
        void refreshProposals(conversationId ?? window.localStorage.getItem(FLOATING_CONV_STORAGE_KEY));
      }
    },
    [
      conversationId,
      ensureConversation,
      messages.length,
      refreshProposals,
      scheduleListeningResume,
      voiceLocale,
    ],
  );

  // Voice Mode lifecycle helpers
  const beginVoiceSession = useCallback(async () => {
    setVoiceError(null);
    setVoiceHasSpeech(false);
    try {
      let perms = await getVoicePermissions();
      if (!perms.ready) {
        perms = await requestVoicePermissions();
      }
      setVoicePermissions(perms);
      if (!perms.ready) {
        setVoiceError(
          "Izinkan Microphone di macOS System Settings → Privacy & Security.",
        );
        setVoiceSessionActive(false);
        setVoiceVisualState("idle");
        return;
      }

      await startVoiceListening(
        voiceLocale,
        voiceCaptureModeRef.current === "auto",
        fvSettingsRef.current.vadSilenceSeconds,
      );
      setVoiceSessionActive(true);
      setVoicePaused(false);
      setPartialTranscript("");
      setMeetingSummarySaved(false);
      if (voiceCaptureModeRef.current === "meeting") {
        setMeetingSegments([]);
        setMeetingElapsedSec(0);
        pendingMeetingAudioChunksRef.current = [];
        setPendingMeetingAudioCount(0);
      }
      setVoiceVisualState(voiceCaptureModeRef.current === "auto" ? "calibrating" : "listening");
    } catch (err) {
      setVoiceError(String(err));
      setVoiceSessionActive(false);
      setVoiceVisualState("idle");
    }
  }, [voiceLocale]);

  const handlePauseResumeVoice = useCallback(async () => {
    if (echoResumeTimerRef.current !== null) {
      window.clearTimeout(echoResumeTimerRef.current);
      echoResumeTimerRef.current = null;
    }
    if (!voiceSessionActive) {
      await beginVoiceSession();
      return;
    }
    if (voicePaused) {
      setVoiceError(null);
      setVoiceHasSpeech(false);
      setVoicePaused(false);
      await startVoiceListening(
        voiceLocale,
        voiceCaptureModeRef.current === "auto",
        fvSettingsRef.current.vadSilenceSeconds,
      ).catch((e) => setVoiceError(String(e)));
      setVoiceVisualState(voiceCaptureModeRef.current === "auto" ? "calibrating" : "listening");
    } else {
      setVoicePaused(true);
      setVoiceHasSpeech(false);
      await stopVoiceSpeaking().catch(() => {});
      await pauseVoiceListening().catch(() => {});
      setVoiceVisualState("paused");
      setAudioLevel(0);
    }
  }, [voiceSessionActive, voicePaused, voiceLocale, beginVoiceSession]);

  const flushAndTranscribeMeetingChunk = useCallback(async (): Promise<string> => {
    const chunk = await flushVoiceChunk().catch(() => null);
    if (!chunk || !chunk.has_chunk) return "";
    if (chunk.transcript?.trim()) {
      const clean = chunk.transcript.trim();
      setMeetingSegments((prev) => [...prev, clean]);
      return clean;
    }
    if (chunk.audio_wav_base64) {
      setMeetingChunkBusy(true);
      try {
        const cfg = fvSettingsRef.current;
        const transcribeOpts =
          cfg.transcriptionMode === "custom"
            ? {
                provider: cfg.transcriptionProvider,
                variantId: cfg.transcriptionVariantId,
                model: cfg.transcriptionModel,
              }
            : undefined;
        const text = (
          await transcribeVoiceAudio(chunk.audio_wav_base64, voiceLocale, transcribeOpts)
        ).trim();
        if (text) {
          setMeetingSegments((prev) => [...prev, text]);
        }
        return text;
      } catch (err) {
        setVoiceError(String(err));
        return "";
      } finally {
        setMeetingChunkBusy(false);
      }
    }
    return "";
  }, [voiceLocale]);

  const handleStopAndSummarizeMeeting = useCallback(async () => {
    if (isLoadingRef.current) return;
    setVoiceError(null);
    setMeetingSummarySaved(false);
    setVoiceVisualState("processing");
    setActiveLiveStatus("Finalizing meeting transcript");

    const allParts = [...meetingSegmentsRef.current];

    if (meetingProcessTimingRef.current === "after_stop") {
      // Grab the complete accumulated transcript or final WAV buffer ONCE on Stop
      const finalChunk = await flushVoiceChunk().catch(() => null);
      await stopVoiceSession().catch(() => {});
      setVoiceSessionActive(false);
      setVoicePaused(false);
      setVoiceHasSpeech(false);

      if (finalChunk?.has_chunk && finalChunk.transcript?.trim()) {
        const clean = finalChunk.transcript.trim();
        if (allParts[allParts.length - 1] !== clean) {
          allParts.push(clean);
        }
      }

      const queuedAudio = [...pendingMeetingAudioChunksRef.current];
      if (finalChunk?.has_chunk && finalChunk.audio_wav_base64) {
        queuedAudio.push(finalChunk.audio_wav_base64);
      }
      pendingMeetingAudioChunksRef.current = [];
      setPendingMeetingAudioCount(0);

      // Transcribe any queued raw audio chunks sequentially BEFORE generating the AI summary
      if (queuedAudio.length > 0) {
        setMeetingChunkBusy(true);
        const cfg = fvSettingsRef.current;
        const transcribeOpts =
          cfg.transcriptionMode === "custom"
            ? {
                provider: cfg.transcriptionProvider,
                variantId: cfg.transcriptionVariantId,
                model: cfg.transcriptionModel,
              }
            : undefined;
        try {
          for (let i = 0; i < queuedAudio.length; i++) {
            setActiveLiveStatus(
              queuedAudio.length > 1
                ? `Transcribing audio (${i + 1}/${queuedAudio.length})`
                : "Transcribing full meeting audio",
            );
            const text = (
              await transcribeVoiceAudio(queuedAudio[i], voiceLocale, transcribeOpts)
            ).trim();
            if (text) {
              allParts.push(text);
              setMeetingSegments([...allParts]);
            }
          }
        } catch (err) {
          setVoiceError(String(err));
        } finally {
          setMeetingChunkBusy(false);
        }
      }
    } else {
      // Live-chunk mode: flush the final tail audio before stopping the mic
      const lastPiece = await flushAndTranscribeMeetingChunk();
      await stopVoiceSession().catch(() => {});
      setVoiceSessionActive(false);
      setVoicePaused(false);
      setVoiceHasSpeech(false);

      if (lastPiece && allParts[allParts.length - 1] !== lastPiece) {
        allParts.push(lastPiece);
      }
    }

    const fullTranscript = allParts.join("\n").trim();
    if (!fullTranscript) {
      setActiveLiveStatus(null);
      setVoiceVisualState("idle");
      setVoiceError("Tidak ada suara percakapan yang tertangkap untuk diringkas.");
      return;
    }

    setMeetingSegments(allParts);
    setActiveLiveStatus("Generating meeting summary");

    const summaryPrompt =
      voiceLocale === "id-ID"
        ? `Berikut adalah transkrip rekaman meeting. Tolong buat **Meeting Summary** yang rapi, ringkas, dan jelas dengan struktur:\n1. **Ringkasan Utama**\n2. **Poin Diskusi Penting**\n3. **Keputusan**\n4. **Action Items / Next Steps**\n\nTranskrip:\n${fullTranscript}`
        : `Here is a recorded meeting transcript. Please create a clear, structured **Meeting Summary** with:\n1. **Executive Summary**\n2. **Key Discussion Points**\n3. **Decisions**\n4. **Action Items / Next Steps**\n\nTranscript:\n${fullTranscript}`;

    await sendMessageToAera(summaryPrompt, {
      speakReply: false,
      responseMode: fvSettingsRef.current.meetingSummaryMode,
    });
    setLastVoiceTurn({
      userText: `Meeting Recording (${Math.floor(meetingElapsedSec / 60)}m ${meetingElapsedSec % 60}s)`,
      assistantText: "",
    });
  }, [flushAndTranscribeMeetingChunk, meetingElapsedSec, sendMessageToAera, voiceLocale]);

  // Keep lastVoiceTurn synced with the latest assistant message after Meeting Summary finishes
  // + optionally auto-save to Notes when configured in Settings!
  useEffect(() => {
    if (voiceCaptureMode !== "meeting" || !lastVoiceTurn || lastVoiceTurn.assistantText) return;
    const lastAssistant = [...messages].reverse().find((m) => m.role === "assistant" && !m.isStreaming && m.content);
    if (lastAssistant) {
      setLastVoiceTurn((prev) => (prev ? { ...prev, assistantText: lastAssistant.content } : prev));
      if (fvSettingsRef.current.meetingAutoSaveNotes) {
        const now = new Date();
        const dateLabel = now.toLocaleDateString("id-ID", {
          day: "2-digit",
          month: "short",
          year: "numeric",
        });
        const timeLabel = now.toLocaleTimeString("id-ID", {
          hour: "2-digit",
          minute: "2-digit",
        });
        void createNote({
          title: `Meeting Summary — ${dateLabel} ${timeLabel}`,
          content: lastAssistant.content,
          is_pinned: false,
        })
          .then(() => {
            setMeetingSummarySaved(true);
            void refreshNotesList();
            emitProductivityUpdated(["notes"]);
          })
          .catch(() => {});
      }
    }
  }, [messages, voiceCaptureMode, lastVoiceTurn, refreshNotesList]);

  // Meeting Mode: 1s elapsed timer + either Batch (transcribe all first, zero mid-recording interruption)
  // OR Live Chunks (periodic background chunk transcription using configured interval).
  useEffect(() => {
    if (!voiceSessionActive || voicePaused || voiceCaptureMode !== "meeting") return;
    const secTimer = window.setInterval(() => {
      setMeetingElapsedSec((s) => s + 1);
    }, 1000);

    let chunkTimer: number | null = null;
    if (meetingProcessTiming === "live_chunk") {
      const chunkMs = Math.max(10, fvSettings.meetingChunkSeconds) * 1000;
      chunkTimer = window.setInterval(() => {
        void flushAndTranscribeMeetingChunk();
      }, chunkMs);
    } else if (voicePermissions?.speech !== "authorized") {
      // Non-Apple Speech WAV fallback in Batch mode: silently stash raw 50s audio buffers
      // without calling AI transcription until the user clicks Stop.
      chunkTimer = window.setInterval(() => {
        void flushVoiceChunk()
          .then((chunk) => {
            if (chunk?.has_chunk && chunk.audio_wav_base64) {
              pendingMeetingAudioChunksRef.current.push(chunk.audio_wav_base64);
              setPendingMeetingAudioCount(pendingMeetingAudioChunksRef.current.length);
            }
          })
          .catch(() => {});
      }, 50000);
    }

    return () => {
      window.clearInterval(secTimer);
      if (chunkTimer !== null) {
        window.clearInterval(chunkTimer);
      }
    };
  }, [
    voiceSessionActive,
    voicePaused,
    voiceCaptureMode,
    meetingProcessTiming,
    voicePermissions?.speech,
    fvSettings.meetingChunkSeconds,
    flushAndTranscribeMeetingChunk,
  ]);

  const handleSaveMeetingSummaryToNotes = useCallback(async () => {
    if (!lastVoiceTurn?.assistantText) return;
    const now = new Date();
    const dateLabel = now.toLocaleDateString("id-ID", {
      day: "2-digit",
      month: "short",
      year: "numeric",
    });
    const timeLabel = now.toLocaleTimeString("id-ID", {
      hour: "2-digit",
      minute: "2-digit",
    });
    try {
      await createNote({
        title: `Meeting Summary — ${dateLabel} ${timeLabel}`,
        content: lastVoiceTurn.assistantText,
        is_pinned: false,
      });
      setMeetingSummarySaved(true);
      await refreshNotesList();
      emitProductivityUpdated(["notes"]);
    } catch (err) {
      setVoiceError(String(err));
    }
  }, [lastVoiceTurn, refreshNotesList]);

  const handleSendVoiceNow = useCallback(async () => {
    if (!voiceSessionRef.current || isLoadingRef.current) return;
    if (voiceCaptureModeRef.current === "meeting") {
      await handleStopAndSummarizeMeeting();
      return;
    }
    if (voicePausedRef.current) {
      await handlePauseResumeVoice();
      return;
    }
    if (voiceVisualStateRef.current === "speaking") {
      // Interrupt AERA while speaking and start listening again after short echo guard
      await stopVoiceSpeaking().catch(() => {});
      setActiveLiveStatus(null);
      scheduleListeningResume(350);
      return;
    }
    await finishVoiceUtterance().catch(() => {});
  }, [handlePauseResumeVoice, handleStopAndSummarizeMeeting, scheduleListeningResume]);

  const handleEndVoiceSession = useCallback(async () => {
    if (echoResumeTimerRef.current !== null) {
      window.clearTimeout(echoResumeTimerRef.current);
      echoResumeTimerRef.current = null;
    }
    setVoiceSessionActive(false);
    setVoicePaused(false);
    setVoiceHasSpeech(false);
    setVoiceVisualState("idle");
    setAudioLevel(0);
    setWaveform(Array(16).fill(0.1));
    setPartialTranscript("");
    setActiveLiveStatus(null);
    pendingMeetingAudioChunksRef.current = [];
    setPendingMeetingAudioCount(0);
    await stopVoiceSession().catch(() => {});
  }, []);

  // Poll native macOS Voice Engine at 75ms whenever a Voice Session is active (even while minimized!)
  useEffect(() => {
    if (!voiceSessionActive) return;

    const timer = window.setInterval(() => {
      void pollVoiceState()
        .then((st) => {
          if (st.error) {
            setVoiceError(st.error);
          }

          if (!isLoadingRef.current) {
            setAudioLevel(st.audio_level);
            setVoiceHasSpeech(Boolean(st.has_speech));
            if (st.waveform && st.waveform.length > 0) {
              setWaveform(st.waveform);
            }
            if (st.partial_transcript) {
              setPartialTranscript(st.partial_transcript);
            }
          }

          // User finished speaking an utterance -> send automatically to AERA AI!
          if (st.utterance_ready && !isLoadingRef.current) {
            setVoiceHasSpeech(false);
            if (st.final_transcript.trim()) {
              setVoiceError(null);
              setPartialTranscript(st.final_transcript.trim());
              void sendMessageToAera(st.final_transcript.trim(), {
                speakReply: true,
                responseMode: fvSettingsRef.current.voiceReplyMode,
              });
              return;
            }
            if (st.audio_wav_base64) {
              isLoadingRef.current = true;
              setIsLoading(true);
              setVoiceError(null);
              setVoiceVisualState("processing");
              setActiveLiveStatus("Transcribing");
              const cfg = fvSettingsRef.current;
              const transcribeOpts =
                cfg.transcriptionMode === "custom"
                  ? {
                      provider: cfg.transcriptionProvider,
                      variantId: cfg.transcriptionVariantId,
                      model: cfg.transcriptionModel,
                    }
                  : undefined;
              void transcribeVoiceAudio(st.audio_wav_base64, voiceLocale, transcribeOpts)
                .then((transcript) => {
                  const clean = transcript.trim();
                  isLoadingRef.current = false;
                  setIsLoading(false);
                  if (clean) {
                    setPartialTranscript(clean);
                    void sendMessageToAera(clean, {
                      speakReply: true,
                      responseMode: fvSettingsRef.current.voiceReplyMode,
                    });
                  } else if (voiceSessionRef.current && !voicePausedRef.current) {
                    scheduleListeningResume(250);
                  }
                })
                .catch((err) => {
                  isLoadingRef.current = false;
                  setIsLoading(false);
                  setActiveLiveStatus(null);
                  setVoiceError(String(err));
                  // Pause cleanly on transcription error so user can read it without infinite retry loop
                  setVoicePaused(true);
                  setVoiceVisualState("paused");
                });
              return;
            }
          }

          // AERA finished speaking -> automatically resume Listening after 400ms anti-echo guard
          // (NEVER cut off mid-stream while AI is still generating or queuing sentences!)
          if (
            st.speech_finished &&
            voiceSessionRef.current &&
            !voicePausedRef.current &&
            !isLoadingRef.current &&
            !isVoiceReplyStreamingRef.current
          ) {
            setActiveLiveStatus(null);
            scheduleListeningResume(400);
            return;
          }

          if (!isLoadingRef.current && !voicePausedRef.current) {
            if (st.state === "calibrating") setVoiceVisualState("calibrating");
            else if (st.state === "listening") setVoiceVisualState("listening");
            else if (st.state === "user_speaking") setVoiceVisualState("user_speaking");
            else if (st.state === "speaking") setVoiceVisualState("speaking");
          }
        })
        .catch(() => {});
    }, 75);

    return () => window.clearInterval(timer);
  }, [voiceSessionActive, voiceLocale, sendMessageToAera, scheduleListeningResume]);

  const focusFloatingInput = useCallback((target: "text" | "minimized" = "text") => {
    const attempt = () => {
      const el = target === "minimized" ? miniInputRef.current : inputRef.current;
      if (!el) return;
      el.focus();
      const len = el.value.length;
      try {
        el.setSelectionRange(len, len);
      } catch {
        // ignore selection errors
      }
    };
    window.requestAnimationFrame(attempt);
    window.setTimeout(attempt, 70);
    window.setTimeout(attempt, 180);
  }, []);

  const focusFloatingNoteInput = useCallback((prefer: "title" | "body" = "body") => {
    const attempt = () => {
      const primary = prefer === "title" ? noteTitleRef.current : noteBodyRef.current;
      const fallback = prefer === "title" ? noteBodyRef.current : noteTitleRef.current;
      const el = primary ?? fallback;
      if (!el) return;
      el.focus();
      const len = el.value.length;
      try {
        el.setSelectionRange(len, len);
      } catch {
        // ignore selection errors
      }
    };
    window.requestAnimationFrame(attempt);
    window.setTimeout(attempt, 70);
    window.setTimeout(attempt, 180);
  }, []);

  const handleMinimizeRef = useRef<() => void>(() => {});
  const handleExpandRef = useRef<() => void>(() => {});

  // Auto-focus active input whenever Floating Bar becomes visible or changes mode
  useEffect(() => {
    if (!isVisible) return;
    if (mode === "text") {
      focusFloatingInput("text");
    } else if (mode === "notes") {
      focusFloatingNoteInput("body");
    } else if (mode === "minimized") {
      if (suppressNextMinimizedFocusRef.current) return;
      if (miniView === "notes") {
        focusFloatingNoteInput("body");
      } else {
        focusFloatingInput("minimized");
      }
    }
  }, [isVisible, mode, miniView, appearKey, focusFloatingInput, focusFloatingNoteInput]);

  useEffect(() => {
    const onWindowFocus = () => {
      if (!isVisibleRef.current) return;
      const active = document.activeElement as HTMLElement | null;
      if (active && (active.tagName === "INPUT" || active.tagName === "TEXTAREA")) {
        return;
      }
      if (modeRef.current === "text") {
        focusFloatingInput("text");
      } else if (modeRef.current === "notes") {
        focusFloatingNoteInput("body");
      } else if (modeRef.current === "minimized") {
        if (miniViewRef.current === "notes") {
          focusFloatingNoteInput("body");
        } else {
          focusFloatingInput("minimized");
        }
      }
    };
    window.addEventListener("focus", onWindowFocus);
    return () => window.removeEventListener("focus", onWindowFocus);
  }, [focusFloatingInput, focusFloatingNoteInput]);

  // Press Escape anywhere in Floating Bar to hide cleanly, Cmd+M to toggle Mini Widget, or Space in Voice Mode to Send Now / Interrupt
  useEffect(() => {
    const onGlobalKeyDown = (event: KeyboardEvent) => {
      const editingNotes =
        modeRef.current === "notes" ||
        (modeRef.current === "minimized" && miniViewRef.current === "notes");
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s" && editingNotes) {
        event.preventDefault();
        void persistFloatingNote();
        return;
      }
      if (
        (event.metaKey || event.ctrlKey) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === "m"
      ) {
        event.preventDefault();
        event.stopPropagation();
        if (modeRef.current === "minimized") {
          handleExpandRef.current();
        } else {
          handleMinimizeRef.current();
        }
        return;
      }
      if (event.key === " " && modeRef.current === "voice") {
        const target = event.target as HTMLElement | null;
        if (!target || (target.tagName !== "INPUT" && target.tagName !== "TEXTAREA")) {
          event.preventDefault();
          if (!voiceSessionRef.current) {
            void beginVoiceSession();
          } else {
            void handleSendVoiceNow();
          }
          return;
        }
      }
      if (event.key === "Escape") {
        event.preventDefault();
        if (convPickerOpen) {
          setConvPickerOpen(false);
          return;
        }
        closeFloatingBar();
      }
    };
    window.addEventListener("keydown", onGlobalKeyDown, true);
    return () => window.removeEventListener("keydown", onGlobalKeyDown, true);
  }, [convPickerOpen, persistFloatingNote, closeFloatingBar, handleSendVoiceNow, beginVoiceSession]);

  // Listen to global shortcuts Option+A (text) & Option+Cmd+A (voice) + blur auto-minimize + native Escape
  useEffect(() => {
    let disposed = false;
    let unlistenActivate: (() => void) | null = null;
    let unlistenBlur: (() => void) | null = null;
    let unlistenEscape: (() => void) | null = null;
    let unlistenScreenVision: (() => void) | null = null;

    void listen("aera:screen-vision-trigger", () => {
      if (!svSettingsRef.current.enabled) return;
      void handleFloatingScreenCaptureRef.current(svSettingsRef.current.defaultMode, true);
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlistenScreenVision = fn;
      }
    });

    void listen<{ mode: "text" | "voice" | "notes" | "minimized"; miniView?: "chat" | "notes" }>(
      "aera:floating-bar-activate",
      (event) => {
        const rawMode = event.payload?.mode;
        const next: FloatingBarMode =
          rawMode === "voice"
            ? "voice"
            : rawMode === "notes"
              ? "notes"
              : rawMode === "minimized"
                ? "minimized"
                : "text";
        const nextMiniView: "chat" | "notes" =
          event.payload?.miniView === "notes" ? "notes" : "chat";
        ignoreBlurUntilRef.current = Date.now() + 350;
        suppressNextMinimizedFocusRef.current = false;
        setConvPickerOpen(false);
        setIsVisible(true);
        setMiniView(nextMiniView);
        setMode(next);
        if (next !== "minimized") {
          setLastExpandedMode(next);
        }
        setAppearKey((k) => k + 1);

        if (next === "text") {
          focusFloatingInput("text");
        } else if (next === "notes") {
          void refreshNotesList();
          setActiveNoteId((prev) => {
            if (prev === "list") {
              lastSavedNoteRef.current = { title: "", content: "", pinned: false };
              setNoteTitle("");
              setNoteContent("");
              setNotePinned(false);
              setNoteSaveState("idle");
              focusFloatingNoteInput("title");
              return "new";
            }
            focusFloatingNoteInput("body");
            return prev;
          });
        } else if (next === "minimized") {
          if (nextMiniView === "notes") {
            void refreshNotesList();
            setActiveNoteId((prev) => {
              if (prev === "list") {
                lastSavedNoteRef.current = { title: "", content: "", pinned: false };
                setNoteTitle("");
                setNoteContent("");
                setNotePinned(false);
                setNoteSaveState("idle");
                focusFloatingNoteInput("title");
                return "new";
              }
              focusFloatingNoteInput("body");
              return prev;
            });
          } else {
            focusFloatingInput("minimized");
          }
        } else if (next === "voice" && !voiceSessionRef.current && voiceCaptureModeRef.current === "auto") {
          void beginVoiceSession();
        }
      },
    ).then((fn) => {
      unlistenActivate = fn;
    });

    void listen("aera:floating-bar-blur", () => {
      if (
        !isVisibleRef.current ||
        !fvSettingsRef.current.autoMinimizeOnBlur ||
        Date.now() < ignoreBlurUntilRef.current
      ) {
        return;
      }
      // Auto-minimize to bottom-right Mini Widget when user clicks back to another app!
      if (modeRef.current === "text" || modeRef.current === "voice" || modeRef.current === "notes") {
        if (modeRef.current === "notes") {
          void persistFloatingNote();
          setMiniView("notes");
        } else {
          setMiniView("chat");
        }
        setConvPickerOpen(false);
        setLastExpandedMode(modeRef.current);
        suppressNextMinimizedFocusRef.current = true;
        setMode("minimized");
      }
    }).then((fn) => {
      unlistenBlur = fn;
    });

    void listen("aera:floating-bar-escape", () => {
      if (!isVisibleRef.current) return;
      const editingNotes =
        modeRef.current === "notes" ||
        (modeRef.current === "minimized" && miniViewRef.current === "notes");
      if (editingNotes) {
        void persistFloatingNote();
      }
      setConvPickerOpen(false);
      setIsVisible(false);
    }).then((fn) => {
      unlistenEscape = fn;
    });

    return () => {
      disposed = true;
      unlistenActivate?.();
      unlistenBlur?.();
      unlistenEscape?.();
      unlistenScreenVision?.();
    };
  }, [beginVoiceSession, persistFloatingNote]);

  function handleMinimize() {
    if (mode === "notes") {
      void persistFloatingNote();
      setMiniView("notes");
    } else {
      setMiniView("chat");
    }
    setConvPickerOpen(false);
    if (mode === "text" || mode === "voice" || mode === "notes") {
      setLastExpandedMode(mode);
    }
    setMode("minimized");
  }

  function handleExpand() {
    setConvPickerOpen(false);
    const target =
      mode === "minimized" && miniView === "notes"
        ? "notes"
        : voiceSessionActive
          ? "voice"
          : lastExpandedMode;
    ignoreBlurUntilRef.current = Date.now() + 300;
    setMode(target);
    if (target === "text") {
      focusFloatingInput("text");
    } else if (target === "notes" && activeNoteId !== "list") {
      window.setTimeout(() => noteBodyRef.current?.focus(), 60);
    }
  }
  handleMinimizeRef.current = handleMinimize;
  handleExpandRef.current = handleExpand;

  function handleNewFloatingChat() {
    setConvPickerOpen(false);
    setConversationId(null);
    setMessages([]);
    setPendingProposals([]);
    setPendingAttachments((prev) => {
      prev.forEach((p) => {
        if (p.previewUrl?.startsWith("blob:")) URL.revokeObjectURL(p.previewUrl);
      });
      return [];
    });
    setLastVoiceTurn(null);
    try {
      window.localStorage.removeItem(FLOATING_CONV_STORAGE_KEY);
    } catch {
      // ignore
    }
    window.setTimeout(() => inputRef.current?.focus(), 40);
  }

  async function consumeReadyAttachmentsAsync(): Promise<FileRecord[]> {
    // Wait for any in-flight image/file uploads (e.g. just pasted/dropped in Minimized Bar) before sending!
    if (inFlightUploadsRef.current.size > 0) {
      await Promise.allSettled(Array.from(inFlightUploadsRef.current));
    }
    const ready = pendingAttachmentsRef.current
      .filter((a) => a.status === "ready" && a.file)
      .map((a) => a.file as FileRecord);
    if (ready.length > 0) {
      setPendingAttachments((prev) => {
        prev.forEach((p) => {
          if (p.status === "ready" && p.previewUrl?.startsWith("blob:")) {
            URL.revokeObjectURL(p.previewUrl);
          }
        });
        const remaining = prev.filter((p) => p.status !== "ready");
        pendingAttachmentsRef.current = remaining;
        return remaining;
      });
    }
    return ready;
  }

  async function handleTextSubmit() {
    if (isLoadingRef.current) return;
    const trimmed = input.trim();
    const readyFiles = await consumeReadyAttachmentsAsync();
    if ((!trimmed && readyFiles.length === 0) || isLoadingRef.current) return;
    updateFloatingDraft("");
    if (autoMinimizeOnSend) {
      setLastExpandedMode("text");
      setMiniView("chat");
      suppressNextMinimizedFocusRef.current = true;
      setMode("minimized");
    }
    void sendMessageToAera(trimmed, {
      speakReply: false,
      responseMode,
      attachments: readyFiles,
    });
  }

  function handleDragMouseDown(e: React.MouseEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, input, textarea, select, a, [data-no-drag]")) {
      return;
    }
    e.preventDefault();
    void startFloatingBarDrag();
  }

  function startMinimizedResize(
    direction: "left" | "right" | "top" | "bottom" | "top-left" | "top-right" | "bottom-left" | "bottom-right",
    e: React.MouseEvent,
  ) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();

    const targetView = miniViewRef.current;
    const isNotes = targetView === "notes";
    const startX = e.screenX;
    const startY = e.screenY;
    const baseSize = isNotes
      ? miniNotesSizeRef.current
      : (miniChatSizeRef.current ?? miniChatComputedSizeRef.current);
    const startW = baseSize.width;
    const startH = baseSize.height;
    const minW = isNotes ? MINI_NOTES_MIN_WIDTH : MINI_CHAT_MIN_WIDTH;
    const maxW = isNotes ? MINI_NOTES_MAX_WIDTH : MINI_CHAT_MAX_WIDTH;
    const minH = isNotes ? MINI_NOTES_MIN_HEIGHT : MINI_CHAT_MIN_HEIGHT;
    const maxH = isNotes ? MINI_NOTES_MAX_HEIGHT : MINI_CHAT_MAX_HEIGHT;

    let rafId: number | null = null;
    let latestW = startW;
    let latestH = startH;

    setIsResizingMiniNotes(true);

    const applySize = (w: number, h: number) => {
      if (isNotes) {
        setMiniNotesSize((prev) =>
          prev.width === w && prev.height === h ? prev : { width: w, height: h },
        );
      } else {
        setMiniChatSize((prev) =>
          prev && prev.width === w && prev.height === h ? prev : { width: w, height: h },
        );
      }
    };

    const onMouseMove = (moveEvt: MouseEvent) => {
      const dx = moveEvt.screenX - startX;
      const dy = moveEvt.screenY - startY;

      let nextW = startW;
      let nextH = startH;

      if (direction.includes("right")) nextW = startW + dx;
      if (direction.includes("left")) nextW = startW - dx;
      if (direction.includes("bottom")) nextH = startH + dy;
      if (direction.includes("top")) nextH = startH - dy;

      latestW = Math.max(minW, Math.min(maxW, Math.round(nextW)));
      latestH = Math.max(minH, Math.min(maxH, Math.round(nextH)));

      if (rafId === null) {
        rafId = window.requestAnimationFrame(() => {
          rafId = null;
          applySize(latestW, latestH);
        });
      }
    };

    const onMouseUp = () => {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
        rafId = null;
      }
      applySize(latestW, latestH);
      setIsResizingMiniNotes(false);
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  }

  function resetCurrentMinimizedSize() {
    if (miniViewRef.current === "notes") {
      setMiniNotesSize(DEFAULT_MINI_NOTES_SIZE);
    } else {
      setMiniChatSize(null);
    }
  }

  async function submitMiniInput() {
    if (isLoadingRef.current) return;
    const trimmed = miniInput.trim();
    const readyFiles = await consumeReadyAttachmentsAsync();
    if ((!trimmed && readyFiles.length === 0) || isLoadingRef.current) return;
    updateFloatingDraft("");
    if (miniInputRef.current) {
      miniInputRef.current.style.height = "auto";
    }
    void sendMessageToAera(trimmed, {
      speakReply: false,
      responseMode,
      attachments: readyFiles,
    });
  }

  const updateResponseMode = useCallback((nextMode: AIResponseMode) => {
    setResponseMode(nextMode);
    try {
      window.localStorage.setItem(FLOATING_RESPONSE_MODE_KEY, nextMode);
    } catch {
      // ignore
    }
  }, []);

  const handleCopyFloatingMessage = useCallback((msgId: string, content: string) => {
    void navigator.clipboard.writeText(content).then(() => {
      setCopiedMessageId(msgId);
      window.setTimeout(() => {
        setCopiedMessageId((prev) => (prev === msgId ? null : prev));
      }, 1600);
    }).catch(() => {});
  }, []);

  function renderResponseModePills(compact = false) {
    const items: { id: AIResponseMode; label: string; Icon: typeof Zap }[] = [
      { id: "quick", label: "Quick", Icon: Zap },
      { id: "conversation", label: "Conversation", Icon: MessageCircle },
      { id: "deep", label: "Deep", Icon: Brain },
    ];
    return (
      <div className="inline-flex items-center gap-0.5 rounded-lg border border-white/[0.08] bg-white/[0.03] p-0.5">
        {items.map(({ id, label, Icon }) => {
          const active = responseMode === id;
          return (
            <button
              key={id}
              type="button"
              disabled={isLoading}
              onClick={() => updateResponseMode(id)}
              title={`${label} mode`}
              aria-label={`${label} mode`}
              className={`inline-flex cursor-pointer items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-medium transition-colors disabled:opacity-45 ${
                active
                  ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.2)] text-[#dce9ff]"
                  : "border-transparent bg-transparent text-[#8ea1c2] hover:text-[#dce7fa]"
              }`}
            >
              <Icon size={compact ? 10 : 11} />
              {!compact && <span>{label}</span>}
            </button>
          );
        })}
      </div>
    );
  }

  function renderFloatingMessageMeta(msg: FloatingMessage, compact = false) {
    if (msg.isStreaming) return null;
    const isUser = msg.role === "user";
    const timeLabel = formatFloatingMessageTime(msg.created_at);
    const isCopied = copiedMessageId === msg.id;
    const copyText = isUser ? msg.content : stripToolCallTags(msg.content);

    return (
      <div
        className={`flex flex-wrap items-center gap-1.5 px-0.5 text-[9.5px] text-[#7c90b2] ${
          isUser ? "justify-end" : "justify-start"
        }`}
      >
        {timeLabel && <span>{timeLabel}</span>}
        {!isUser && msg.model && (
          <span className="max-w-[140px] truncate rounded border border-white/[0.08] bg-white/[0.04] px-1.5 py-0 text-[9px] text-[#9fb3d6]">
            {msg.model}
          </span>
        )}
        {copyText && (
          <button
            type="button"
            onClick={() => handleCopyFloatingMessage(msg.id, copyText)}
            className="inline-flex cursor-pointer items-center gap-1 rounded border-none bg-transparent px-1 py-0.5 text-[9.5px] text-[#8ca0c4] transition-colors hover:bg-white/[0.07] hover:text-white"
            title={isCopied ? "Copied" : "Copy message"}
            aria-label="Copy message"
          >
            {isCopied ? <Check size={compact ? 10 : 11} className="text-[#7be0b4]" /> : <Copy size={compact ? 10 : 11} />}
            {!compact && <span>{isCopied ? "Copied" : "Copy"}</span>}
          </button>
        )}
      </div>
    );
  }

  function renderGeneratedFiles(files: FileRecord[] | undefined, compact = false) {
    if (!files || files.length === 0) return null;
    return (
      <div className={`mt-1 flex w-full flex-col ${compact ? "gap-1.5" : "gap-2"}`}>
        {files.map((file) => {
          const isSaved = savedFileNoticeId === file.id;
          if (file.category === "image") {
            return (
              <div key={file.id} className={compact ? "max-w-[260px]" : "max-w-full"}>
                <GeneratedImageCard
                  file={file}
                  onPreview={(id) => {
                    if (compact) handleExpand();
                    setPreviewFileId(id);
                  }}
                />
              </div>
            );
          }

          return (
            <div
              key={file.id}
              className={`flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[#2b426b] bg-[#0e192e]/95 ${
                compact ? "px-2.5 py-1.5" : "px-3 py-2"
              }`}
            >
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <div
                  className={`grid shrink-0 place-items-center rounded-lg border border-white/10 bg-white/[0.05] text-[#9ec0ff] ${
                    compact ? "h-6 w-6" : "h-7 w-7"
                  }`}
                >
                  <FileText size={compact ? 12 : 14} />
                </div>
                <div className="min-w-0 flex-1">
                  <div
                    className={`truncate font-semibold text-[#e8edf8] ${
                      compact ? "text-[11px]" : "text-[12px]"
                    }`}
                    title={file.display_name}
                  >
                    {file.display_name}
                  </div>
                  <div className="flex items-center gap-1.5 text-[9.5px] text-[#8ca0c4]">
                    <span className="rounded bg-[#1a2945] px-1 py-0 font-semibold text-[#9ec0ff] uppercase">
                      {file.extension}
                    </span>
                    <span>{formatFileSize(file.size_bytes)}</span>
                  </div>
                </div>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => {
                    if (compact) handleExpand();
                    setPreviewFileId(file.id);
                  }}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/10 bg-white/[0.05] px-2 py-1 text-[10px] font-medium text-[#d4e2fa] transition-colors hover:bg-white/[0.12] hover:text-white"
                  title="Preview file"
                >
                  <Eye size={11} />
                  {!compact && <span>Preview</span>}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void openStoredFile(file.id).catch(() => {});
                  }}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/10 bg-white/[0.05] px-2 py-1 text-[10px] font-medium text-[#d4e2fa] transition-colors hover:bg-white/[0.12] hover:text-white"
                  title="Open in default app"
                >
                  <ExternalLink size={11} />
                  {!compact && <span>Open</span>}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void exportStoredFile(file.id)
                      .then(() => {
                        setSavedFileNoticeId(file.id);
                        window.setTimeout(() => {
                          setSavedFileNoticeId((cur) => (cur === file.id ? null : cur));
                        }, 1800);
                      })
                      .catch(() => {});
                  }}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/10 bg-white/[0.05] px-2 py-1 text-[10px] font-medium text-[#d4e2fa] transition-colors hover:bg-white/[0.12] hover:text-white"
                  title="Save to Downloads"
                >
                  {isSaved ? (
                    <Check size={11} className="text-[#7be0b4]" />
                  ) : (
                    <Download size={11} />
                  )}
                  {!compact && <span>{isSaved ? "Saved" : "Save"}</span>}
                </button>
              </div>
            </div>
          );
        })}
      </div>
    );
  }

  function handleMiniSubmit(e: React.FormEvent) {
    e.preventDefault();
    void submitMiniInput();
  }

  function handleStopStream() {
    if (activeStreamIdRef.current) {
      void cancelAIStream(activeStreamIdRef.current);
    }
  }

  const hasReadyAttachments = pendingAttachments.some(
    (a) => a.status === "ready" && Boolean(a.file),
  );

  const hasScreenCaptureAttachment = pendingAttachments.some(
    (a) =>
      a.status === "ready" &&
      (a.filename.startsWith("screen-snip-") || a.filename.startsWith("screen-full-")),
  );

  async function handleFloatingScreenCapture(
    captureMode: ScreenCaptureMode,
    openTextAfter = false,
  ) {
    if (isCapturingScreenRef.current || isLoadingRef.current) return;
    isCapturingScreenRef.current = true;
    setScreenMenuOpen(false);
    setScreenPermissionBanner(null);
    setIsCapturingScreen(true);
    ignoreBlurUntilRef.current = Date.now() + 8000;
    try {
      const res = await captureScreenVision({
        mode: captureMode,
        conversationId,
        hideFloatingBar: true,
      });
      ignoreBlurUntilRef.current = Date.now() + 600;
      if (res.permission_denied) {
        setIsVisible(true);
        if (openTextAfter || modeRef.current !== "minimized") {
          setMode("text");
          setLastExpandedMode("text");
        }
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
      const nextItem: PendingFloatingAttachment = {
        localId: crypto.randomUUID(),
        filename: res.file.display_name,
        sizeBytes: res.file.size_bytes,
        status: "ready",
        file: res.file,
        previewUrl,
      };
      setPendingAttachments((prev) => {
        if (prev.some((p) => p.file?.id === res.file!.id)) {
          return prev;
        }
        const next = [...prev, nextItem];
        pendingAttachmentsRef.current = next;
        return next;
      });
      setIsVisible(true);
      if (openTextAfter) {
        setMiniView("chat");
        setMode("text");
        setLastExpandedMode("text");
        setAppearKey((k) => k + 1);
      }
      window.setTimeout(() => {
        if (modeRef.current === "minimized") {
          miniInputRef.current?.focus();
        } else {
          inputRef.current?.focus();
        }
      }, 90);
    } catch (err) {
      setScreenPermissionBanner(`Screen Vision gagal: ${String(err)}`);
    } finally {
      isCapturingScreenRef.current = false;
      setIsCapturingScreen(false);
    }
  }

  const handleFloatingScreenCaptureRef = useRef(handleFloatingScreenCapture);
  handleFloatingScreenCaptureRef.current = handleFloatingScreenCapture;

  async function handleQuickActionSend(prompt: string) {
    if (isLoadingRef.current) return;
    const readyFiles = await consumeReadyAttachmentsAsync();
    if (readyFiles.length === 0) return;
    setInput("");
    setMiniInput("");
    void sendMessageToAera(prompt, {
      speakReply: false,
      responseMode: fvSettingsRef.current.floatingChatMode,
      attachments: readyFiles,
    });
  }

  function renderPendingAttachments(compact = false) {
    const showQuickChips =
      hasScreenCaptureAttachment &&
      svSettings.showQuickActions &&
      svSettings.quickActions.some((a) => a.enabled);
    if (
      pendingAttachments.length === 0 &&
      !screenMenuOpen &&
      !screenPermissionBanner &&
      !showQuickChips
    ) {
      return null;
    }
    return (
      <div
        className={`flex shrink-0 flex-col gap-1.5 ${
          compact ? "pt-0.5" : "border-t border-white/[0.06] bg-white/[0.015] px-3.5 pt-2 pb-1"
        }`}
      >
        {screenPermissionBanner && (
          <div className="flex flex-wrap items-center justify-between gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/12 px-2.5 py-1.5 text-[10.5px] text-amber-200">
            <span className="min-w-0 flex-1">{screenPermissionBanner}</span>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => void openScreenVisionSettings()}
                className="cursor-pointer rounded bg-amber-500/25 px-2 py-0.5 text-[10px] font-semibold text-amber-100 hover:bg-amber-500/35"
              >
                Buka Settings
              </button>
              <button
                type="button"
                onClick={() => setScreenPermissionBanner(null)}
                className="cursor-pointer p-0.5 text-amber-200/70 hover:text-white"
              >
                <X size={11} />
              </button>
            </div>
          </div>
        )}

        {screenMenuOpen && svSettings.enabled && (
          <div className="flex flex-wrap items-center justify-between gap-1.5 rounded-lg border border-white/[0.12] bg-black/40 px-2 py-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={() => void handleFloatingScreenCapture("area", false)}
                className="inline-flex cursor-pointer items-center gap-1 rounded-md bg-accent/25 px-2 py-1 text-[11px] font-semibold text-white hover:bg-accent/35"
              >
                <Crop size={11} />
                <span>Pilih Area</span>
              </button>
              <button
                type="button"
                onClick={() => void handleFloatingScreenCapture("fullscreen", false)}
                className="inline-flex cursor-pointer items-center gap-1 rounded-md border border-white/10 bg-white/[0.06] px-2 py-1 text-[11px] font-medium text-[#dce7fa] hover:bg-white/[0.12]"
              >
                <Monitor size={11} />
                <span>Layar Penuh</span>
              </button>
            </div>
            <button
              type="button"
              onClick={() => setScreenMenuOpen(false)}
              className="cursor-pointer p-0.5 text-[#8ea1c2] hover:text-white"
            >
              <X size={11} />
            </button>
          </div>
        )}

        {showQuickChips && (
          <div className="flex flex-wrap items-center gap-1">
            {svSettings.quickActions
              .filter((a) => a.enabled)
              .map((action) => (
                <button
                  key={action.id}
                  type="button"
                  disabled={isLoading}
                  onClick={() => void handleQuickActionSend(action.prompt)}
                  className="cursor-pointer rounded-full border border-accent/40 bg-accent/15 px-2 py-0.5 text-[10.5px] font-medium text-[#d8e6ff] transition hover:bg-accent/30 disabled:opacity-40"
                  title={action.prompt}
                >
                  {action.label}
                </button>
              ))}
          </div>
        )}

        {pendingAttachments.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            {pendingAttachments.map((att) => (
              <div
                key={att.localId}
                className={`inline-flex max-w-[220px] items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] ${
                  att.status === "error"
                    ? "border-[rgba(255,125,141,0.4)] bg-[rgba(255,125,141,0.12)] text-[#ffb0ba]"
                    : "border-white/[0.1] bg-white/[0.06] text-[#dce7fa]"
                }`}
                title={att.error || `${att.filename} (${formatFileSize(att.sizeBytes)})`}
              >
                {att.previewUrl ? (
                  <img
                    src={att.previewUrl}
                    alt={att.filename}
                    className="h-4 w-4 shrink-0 rounded object-cover"
                  />
                ) : (
                  <Paperclip size={11} className="shrink-0 text-accent" />
                )}
                <span className="truncate">{att.filename}</span>
                {att.status === "uploading" ? (
                  <span className="shrink-0 text-[10px] text-[#8ea1c2]">...</span>
                ) : att.status === "error" ? (
                  <span className="shrink-0 text-[10px] text-[#ff9aa8]">err</span>
                ) : (
                  !compact &&
                  att.sizeBytes > 0 && (
                    <span className="shrink-0 text-[10px] text-[#8ea1c2]">
                      {formatFileSize(att.sizeBytes)}
                    </span>
                  )
                )}
                <button
                  type="button"
                  onClick={() => removePendingAttachment(att.localId)}
                  className="ml-0.5 shrink-0 cursor-pointer text-[#8ea1c2] hover:text-white"
                  title="Remove attachment"
                >
                  <X size={11} />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    );
  }

  function renderPendingProposals(compact = false) {
    if (pendingProposals.length === 0 && !proposalNotice) return null;
    return (
      <div className="flex shrink-0 flex-col gap-1.5">
        {proposalNotice && (
          <div className="flex items-center justify-between rounded-lg border border-[rgba(74,214,161,0.3)] bg-[rgba(74,214,161,0.12)] px-2.5 py-1.5 text-[11px] text-[#7ee8be]">
            <span className="truncate">{proposalNotice}</span>
            <button
              type="button"
              onClick={() => setProposalNotice(null)}
              className="ml-2 cursor-pointer text-[#7ee8be]/80 hover:text-white"
            >
              <X size={11} />
            </button>
          </div>
        )}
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
              className={`flex flex-col gap-1.5 rounded-xl border ${
                compact ? "px-2.5 py-2 text-[11px]" : "px-3 py-2.5 text-[11.5px]"
              } ${
                isDestructive
                  ? "border-[rgba(255,125,141,0.45)] bg-[rgba(255,125,141,0.12)]"
                  : isCalendar
                    ? "border-[rgba(var(--aera-accent-rgb),0.4)] bg-[rgba(var(--aera-accent-rgb),0.12)]"
                    : "border-[rgba(var(--aera-accent-rgb),0.32)] bg-[rgba(22,34,53,0.92)]"
              }`}
            >
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5 font-semibold text-[#eef3fc]">
                    <span className="truncate">{prop.title}</span>
                    <span
                      className={`rounded-full px-1.5 py-0.5 text-[9px] font-bold uppercase ${
                        isDestructive
                          ? "bg-[rgba(255,125,141,0.22)] text-[#ffb0ba]"
                          : isCalendar
                            ? "bg-[rgba(var(--aera-accent-rgb),0.22)] text-[#cfe2ff]"
                            : "bg-white/10 text-[#b4c5e4]"
                      }`}
                    >
                      {isDestructive
                        ? "Confirm"
                        : isCalendar
                          ? "Calendar"
                          : "Task"}
                    </span>
                  </div>
                  <div className="mt-0.5 line-clamp-2 text-[10.5px] text-[#a5b6d6]">
                    {prop.summary}
                  </div>
                </div>
              </div>

              <div className="flex items-center justify-end gap-1.5">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    void rejectAIProposal(prop.id).then(() => {
                      setPendingProposals((prev) =>
                        prev.filter((p) => p.id !== prop.id),
                      );
                      setProposalNotice("Proposal rejected.");
                    });
                  }}
                  className="cursor-pointer rounded-md border border-white/10 bg-white/[0.05] px-2.5 py-1 text-[10.5px] font-medium text-[#b8c7e2] hover:bg-white/[0.1] disabled:opacity-50"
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
                        setPendingProposals((prev) =>
                          prev.filter((p) => p.id !== prop.id),
                        );
                        emitProductivityUpdated(outcome.affected_domains);
                        setProposalNotice(outcome.summary);
                      })
                      .catch((e) => setProposalNotice(String(e)))
                      .finally(() => setApprovingProposalId(null));
                  }}
                  className={`cursor-pointer rounded-md px-2.5 py-1 text-[10.5px] font-semibold disabled:opacity-50 ${
                    isDestructive
                      ? "bg-[rgba(255,125,141,0.25)] text-[#ffb0ba] hover:bg-[rgba(255,125,141,0.35)]"
                      : "bg-[rgba(74,214,161,0.22)] text-[#6ee7b7] hover:bg-[rgba(74,214,161,0.32)]"
                  }`}
                >
                  {busy
                    ? "Applying..."
                    : isDestructive
                      ? "Confirm"
                      : "Approve"}
                </button>
              </div>
            </div>
          );
        })}
      </div>
    );
  }

  const activeConversationTitle =
    conversations.find((c) => c.id === conversationId)?.title ??
    (conversationId ? "Active Chat" : "New Chat");

  function renderConversationPicker(compact = false) {
    if (!convPickerOpen) return null;
    return (
      <div
        className={`flex shrink-0 flex-col gap-1 rounded-xl border border-white/[0.09] bg-[#0a1224] p-1.5 ${
          compact ? "max-h-[150px]" : "max-h-[164px]"
        } overflow-y-auto`}
      >
        <button
          type="button"
          onClick={handleNewFloatingChat}
          className="flex cursor-pointer items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[11.5px] font-semibold text-accent transition-colors hover:bg-white/[0.07]"
        >
          <Plus size={12} />
          <span>New Conversation</span>
        </button>
        {conversations.length === 0 ? (
          <div className="px-2.5 py-2 text-[11px] text-[#7f93b5] italic">
            No saved conversations yet
          </div>
        ) : (
          conversations.slice(0, 20).map((conv) => {
            const active = conv.id === conversationId;
            return (
              <button
                key={conv.id}
                type="button"
                onClick={() => handleSelectConversation(conv.id)}
                className={`flex cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[11.5px] transition-colors ${
                  active
                    ? "bg-[rgba(var(--aera-accent-rgb),0.2)] font-semibold text-[#eef3fc]"
                    : "text-[#c4d2eb] hover:bg-white/[0.06] hover:text-white"
                }`}
              >
                <span className="flex min-w-0 items-center gap-1.5 truncate">
                  {conv.is_locked &&
                    (conv.is_unlocked ? (
                      <LockOpen size={11} className="shrink-0 text-[#5de6b2]" />
                    ) : (
                      <Lock size={11} className="shrink-0 text-[#f5c26b]" />
                    ))}
                  <span className="truncate">{conv.title}</span>
                </span>
                {active && <Check size={12} className="shrink-0 text-accent" />}
              </button>
            );
          })
        )}
      </div>
    );
  }

  function renderLockedConversationBanner(compact = false) {
    if (!isConvLocked) return null;
    return (
      <form
        onSubmit={(e) => void handleFloatingUnlock(e)}
        className={`flex shrink-0 flex-col gap-1.5 rounded-xl border border-[rgba(245,194,107,0.32)] bg-[rgba(245,194,107,0.08)] ${
          compact ? "p-2.5" : "mx-3.5 my-2.5 p-3"
        }`}
      >
        <div className="flex items-center gap-1.5 text-[11.5px] font-semibold text-[#f8d084]">
          <Lock size={12} />
          <span>Percakapan Terkunci — masukkan password untuk membuka</span>
        </div>
        <div className="flex items-center gap-1.5">
          <input
            type="password"
            value={fbUnlockPassword}
            onChange={(e) => {
              setFbUnlockPassword(e.target.value);
              if (fbUnlockError) setFbUnlockError("");
            }}
            placeholder="Password..."
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            data-form-type="other"
            className="min-w-0 flex-1 rounded-lg border border-white/12 bg-black/35 px-2.5 py-1.5 text-[12px] text-white outline-none placeholder:text-white/35 focus:border-[#f5c26b]/70"
          />
          <button
            type="submit"
            disabled={fbUnlocking || !fbUnlockPassword}
            className="shrink-0 cursor-pointer rounded-lg border-none bg-accent px-3 py-1.5 text-[11.5px] font-semibold text-white hover:brightness-110 disabled:opacity-45"
          >
            {fbUnlocking ? "..." : "Buka"}
          </button>
        </div>
        {fbUnlockError && (
          <p className="m-0 text-[11px] text-[#ff9aa8]">{fbUnlockError}</p>
        )}
      </form>
    );
  }

  const panelAlpha = Math.max(0.7, Math.min(1, fvSettings.floatingOpacity ?? 0.94));
  const floatingSurfaceStyle: React.CSSProperties =
    designStyle === "monochrome"
      ? {
          borderColor: "rgba(255, 255, 255, 0.11)",
          backgroundColor: `rgba(11, 11, 14, ${panelAlpha})`,
          backgroundImage: "none",
          boxShadow: "none",
        }
      : {
          borderColor: "rgba(var(--aera-accent-rgb), 0.30)",
          backgroundImage: `radial-gradient(circle at 82% 12%, rgba(var(--aera-accent-rgb), 0.20), transparent 50%), radial-gradient(circle at 18% 88%, rgba(var(--aera-accent-rgb), 0.13), transparent 48%), linear-gradient(160deg, rgba(10, 16, 29, ${panelAlpha}) 0%, rgba(15, 24, 43, ${panelAlpha}) 55%, rgba(12, 20, 36, ${panelAlpha}) 100%)`,
          boxShadow: "none",
        };

  // --- MODE 4: FLOATING QUICK NOTES (Apple Notes-style right over any app!) ---
  if (mode === "notes") {
    return (
      <div className="flex h-screen w-screen items-end justify-center p-0.5">
        <div
          key={`notes-${appearKey}`}
          style={floatingSurfaceStyle}
          className="aera-floating-enter aera-floating-surface flex h-full w-full flex-col overflow-hidden rounded-[22px] border"
        >
          {/* Compact Notes Header (draggable) */}
          <div
            onMouseDown={handleDragMouseDown}
            className="flex shrink-0 cursor-grab items-center justify-between gap-2 border-b border-white/[0.07] px-3.5 py-2.5 select-none active:cursor-grabbing"
          >
            <div className="flex items-center gap-1.5">
              <GripVertical size={13} className="shrink-0 text-[#667899]" />
              {activeNoteId !== "list" ? (
                <button
                  type="button"
                  onClick={() => {
                    void persistFloatingNote().finally(() => setActiveNoteId("list"));
                  }}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-1.5 py-1 text-[12px] font-semibold text-accent hover:bg-white/[0.06]"
                >
                  <ArrowLeft size={13} />
                  <span>Notes</span>
                </button>
              ) : (
                <div className="flex items-center gap-2">
                  <div className="grid h-6 w-6 place-items-center rounded-lg bg-[rgba(var(--aera-accent-rgb),0.18)] text-[#9fc0ff]">
                    <FileText size={13} />
                  </div>
                  <span className="text-[12.5px] font-semibold text-[#edf2fa]">
                    Quick Notes
                  </span>
                </div>
              )}

              {activeNoteId !== "list" && (
                <span className="text-[10.5px] text-[#8ea1c2]">
                  {noteSaveState === "saving"
                    ? "Saving..."
                    : noteSaveState === "saved"
                      ? "Saved"
                      : "Draft"}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1">
              {activeNoteId === "list" ? (
                <button
                  type="button"
                  onClick={() => openFloatingNotes(true)}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-accent px-2.5 py-1 text-[11px] font-semibold text-white hover:brightness-110"
                >
                  <Plus size={12} />
                  New Note
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => setNotePinned((v) => !v)}
                  className={`grid h-7 w-7 cursor-pointer place-items-center rounded-lg border transition-colors ${
                    notePinned
                      ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.18)] text-accent"
                      : "border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                  }`}
                  title={notePinned ? "Unpin note" : "Pin note"}
                >
                  <Pin size={12} />
                </button>
              )}

              <button
                type="button"
                onClick={() => {
                  void persistFloatingNote();
                  setMode("text");
                  setLastExpandedMode("text");
                  window.setTimeout(() => inputRef.current?.focus(), 60);
                }}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="Back to Floating Chat"
              >
                <MessageSquare size={13} />
              </button>

              <button
                type="button"
                onClick={handleMinimize}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="Minimize to Mini Widget (⌘M)"
              >
                <Minimize2 size={13} />
              </button>

              <button
                type="button"
                onClick={closeFloatingBar}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#9eb0cf] hover:bg-[rgba(255,125,141,0.16)] hover:text-[#ff9aa8]"
                title="Close"
              >
                <X size={13} />
              </button>
            </div>
          </div>

          {/* Notes List OR Borderless Apple Notes-style Editor */}
          {activeNoteId === "list" ? (
            <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-3.5">
              {notesList.length === 0 ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2.5 text-center">
                  <p className="m-0 text-[12.5px] text-[#8ea1c2]">
                    Belum ada catatan. Mulai catat ide cepat dari mana saja!
                  </p>
                  <button
                    type="button"
                    onClick={() => openFloatingNotes(true)}
                    className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[12px] font-semibold text-white hover:brightness-110"
                  >
                    <Plus size={13} />
                    Buat Catatan Baru
                  </button>
                </div>
              ) : (
                notesList.slice(0, 25).map((note) => (
                  <button
                    key={note.id}
                    type="button"
                    onClick={() => openExistingFloatingNote(note)}
                    className="flex cursor-pointer flex-col gap-1 rounded-[12px] border border-white/[0.08] bg-white/[0.035] px-3 py-2.5 text-left transition-colors hover:border-[rgba(var(--aera-accent-rgb),0.4)] hover:bg-white/[0.07]"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-[13px] font-semibold text-[#eef3fc]">
                        {note.title || "Untitled Note"}
                      </span>
                      {note.is_pinned && (
                        <Pin size={11} className="shrink-0 text-accent" />
                      )}
                    </div>
                    <p className="m-0 line-clamp-2 text-[11.5px] leading-[1.45] text-[#9eb0cf]">
                      {note.content.trim() || "Empty note..."}
                    </p>
                  </button>
                ))
              )}
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col px-4 pt-3.5 pb-4">
              <input
                ref={noteTitleRef}
                type="text"
                value={noteTitle}
                onChange={(e) => setNoteTitle(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    noteBodyRef.current?.focus();
                  }
                }}
                placeholder="Title"
                className="w-full border-none bg-transparent p-0 text-[20px] font-bold tracking-[-0.02em] text-[#f1f5fd] outline-none placeholder:text-white/25"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                data-form-type="other"
              />
              <textarea
                ref={noteBodyRef}
                value={noteContent}
                onChange={(e) => setNoteContent(e.target.value)}
                onKeyDown={(e) => {
                  handleFormatShortcut(e, noteBodyRef.current, noteContent, setNoteContent);
                }}
                placeholder="Start writing your note..."
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="off"
                spellCheck={false}
                data-form-type="other"
                className="mt-2.5 min-h-0 w-full flex-1 resize-none border-none bg-transparent p-0 font-sans text-[13.5px] leading-[1.68] text-[#e6ecf8] outline-none placeholder:text-white/25"
              />
            </div>
          )}
        </div>
      </div>
    );
  }

  // --- MODE 3: MINIMIZED MINI WIDGET (Bottom-Right — shows live chat, approvals, conversation picker & quick notes!) ---
  if (mode === "minimized") {
    const miniVisualState: VoiceVisualState = isLoading
      ? "processing"
      : voiceSessionActive
        ? voiceVisualState
        : "idle";

    const statusText = activeLiveStatus
      ? `${activeLiveStatus}...`
      : voiceSessionActive
        ? voicePaused
          ? "Voice paused"
          : voiceVisualState === "calibrating"
            ? "Calibrating mic..."
            : voiceVisualState === "speaking"
              ? "Aera Speaking..."
              : voiceVisualState === "user_speaking"
                ? "Hearing you..."
                : "Listening..."
        : pendingProposals.length > 0
          ? `${pendingProposals.length} pending approval`
          : messages.length > 0
            ? `${messages.length} messages · ⌥A`
            : "Ready · ⌥A";

    const hasCustomMiniHeight = miniView === "notes" || miniChatSize !== null;
    const activeMiniDims =
      miniView === "notes"
        ? miniNotesSize
        : (miniChatSize ?? miniChatComputedSizeRef.current);

    return (
      <div className="flex h-screen w-screen items-end justify-end p-0.5">
        <div
          key={`mini-${appearKey}`}
          style={floatingSurfaceStyle}
          onDragEnter={handleHtmlDragEnter}
          onDragOver={handleHtmlDragOver}
          onDragLeave={handleHtmlDragLeave}
          onDrop={handleHtmlDrop}
          className={`aera-floating-enter aera-floating-surface relative flex w-full flex-col gap-2 overflow-hidden rounded-[18px] border px-3.5 py-2.5 ${
            hasCustomMiniHeight ? "h-full" : "max-h-full"
          }`}
        >
          {renderDragOverlay(true)}
          {/* Live dimension badge while dragging edges/corners */}
          {isResizingMiniNotes && (
            <div className="pointer-events-none absolute top-2 right-10 z-40 rounded-md border border-[rgba(122,167,255,0.45)] bg-[rgba(11,18,34,0.92)] px-2 py-0.5 text-[10px] font-semibold text-[#c5d8ff] shadow-lg">
              {activeMiniDims.width} × {activeMiniDims.height}px
            </div>
          )}

          {/* Edge & Corner Resize Handles for ALL Minimized Views (Mini Chat & Mini Notes) */}
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("top", e)}
            className="absolute inset-x-3 top-0 z-20 h-1.5 cursor-ns-resize"
            title="Drag to resize height"
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("bottom", e)}
            className="absolute inset-x-3 bottom-0 z-20 h-1.5 cursor-ns-resize"
            title="Drag to resize height"
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("left", e)}
            className="absolute inset-y-3 left-0 z-20 w-1.5 cursor-ew-resize"
            title="Drag to resize width"
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("right", e)}
            className="absolute inset-y-3 right-0 z-20 w-1.5 cursor-ew-resize"
            title="Drag to resize width"
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("top-left", e)}
            onDoubleClick={resetCurrentMinimizedSize}
            className="absolute top-0 left-0 z-30 h-3.5 w-3.5 cursor-nwse-resize"
            title={
              miniView === "notes"
                ? "Drag corner to resize (double-click to reset)"
                : "Drag corner to resize (double-click to reset to Auto)"
            }
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("top-right", e)}
            onDoubleClick={resetCurrentMinimizedSize}
            className="absolute top-0 right-0 z-30 h-3.5 w-3.5 cursor-nesw-resize"
            title={
              miniView === "notes"
                ? "Drag corner to resize (double-click to reset)"
                : "Drag corner to resize (double-click to reset to Auto)"
            }
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("bottom-left", e)}
            onDoubleClick={resetCurrentMinimizedSize}
            className="absolute bottom-0 left-0 z-30 h-3.5 w-3.5 cursor-nesw-resize"
            title={
              miniView === "notes"
                ? "Drag corner to resize (double-click to reset)"
                : "Drag corner to resize (double-click to reset to Auto)"
            }
          />
          <div
            data-no-drag
            onMouseDown={(e) => startMinimizedResize("bottom-right", e)}
            onDoubleClick={resetCurrentMinimizedSize}
            className="group absolute right-0.5 bottom-0.5 z-30 flex h-4 w-4 cursor-nwse-resize items-end justify-end p-1"
            title={
              miniView === "notes"
                ? "Drag corner to resize (double-click to reset)"
                : "Drag corner to resize (double-click to reset to Auto)"
            }
          >
            <svg
              width="10"
              height="10"
              viewBox="0 0 10 10"
              className="text-white/30 transition-colors group-hover:text-[#7da6ff]"
            >
              <path
                d="M9 1L1 9M9 5L5 9"
                stroke="currentColor"
                strokeWidth="1.4"
                strokeLinecap="round"
              />
            </svg>
          </div>
          {/* Top row: Drag Handle + Orb + Identity + Live Status + Controls */}
          <div
            onMouseDown={handleDragMouseDown}
            className="flex shrink-0 cursor-grab items-center justify-between gap-1.5 select-none active:cursor-grabbing"
          >
            <div
              className="grid h-7 w-4 shrink-0 place-items-center text-[#667899] hover:text-[#9eb0cf]"
              title="Drag to move"
            >
              <GripVertical size={13} />
            </div>
            <button
              type="button"
              onClick={handleExpand}
              className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 bg-transparent p-0 text-left"
              title="Expand Aera Floating Bar"
            >
              <AeraMiniOrb state={miniVisualState} audioLevel={audioLevel} />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span className="text-[12.5px] font-semibold text-[#edf2fa]">
                    Aera
                  </span>
                  {voiceSessionActive && (
                    <span className="rounded-full bg-[rgba(74,214,161,0.16)] px-1.5 py-0.5 text-[9.5px] font-semibold text-[#5eead4]">
                      Voice
                    </span>
                  )}
                </div>
                <div
                  className={`truncate text-[11px] ${
                    isLoading || (voiceSessionActive && !voicePaused)
                      ? "aera-shimmer-text font-medium"
                      : "text-[#8ea1c2]"
                  }`}
                >
                  {statusText}
                </div>
              </div>
            </button>

            <div className="flex shrink-0 items-center gap-1">
              {miniView === "chat" && renderResponseModePills(true)}
              <button
                type="button"
                onClick={() => {
                  if (miniView === "notes") {
                    void persistFloatingNote();
                    setMiniView("chat");
                  }
                  void refreshConversationsList();
                  setConvPickerOpen((v) => !v);
                }}
                className={`grid h-7 w-7 cursor-pointer place-items-center rounded-lg border transition-colors ${
                  convPickerOpen
                    ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.2)] text-white"
                    : "border-white/[0.08] bg-white/[0.05] text-[#cbd8f0] hover:bg-white/[0.12]"
                }`}
                title={`Switch conversation (${activeConversationTitle})`}
              >
                <ChevronDown size={13} />
              </button>
              <button
                type="button"
                onClick={toggleMinimizedNotes}
                className={`grid h-7 w-7 cursor-pointer place-items-center rounded-lg border transition-colors ${
                  miniView === "notes"
                    ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.2)] text-white"
                    : "border-white/[0.08] bg-white/[0.05] text-[#cbd8f0] hover:bg-white/[0.12]"
                }`}
                title={miniView === "notes" ? "Back to Mini Chat" : "Write Quick Notes here"}
              >
                <FileText size={12} />
              </button>
              {voiceSessionActive && (
                <button
                  type="button"
                  onClick={() => void handlePauseResumeVoice()}
                  className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.05] text-[#cbd8f0] hover:bg-white/[0.12]"
                  title={voicePaused ? "Resume voice" : "Pause voice"}
                >
                  {voicePaused ? <Play size={12} /> : <Pause size={12} />}
                </button>
              )}
              <button
                type="button"
                onClick={handleExpand}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.05] text-[#cbd8f0] hover:bg-white/[0.12]"
                title="Expand Floating Bar"
                aria-label="Expand Floating Bar"
              >
                <Maximize2 size={12} />
              </button>
              <button
                type="button"
                onClick={closeFloatingBar}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.05] text-[#9eb0cf] hover:bg-[rgba(255,125,141,0.16)] hover:text-[#ff9aa8]"
                title="Close Floating Bar (Esc)"
                aria-label="Close Floating Bar"
              >
                <X size={13} />
              </button>
            </div>
          </div>

          {/* Active Timer / Ringing Alarm Banner inside Minimized Widget */}
          <TimerAlarmOverlay compact />

          {/* Conversation Picker Drawer inside Mini Widget */}
          {renderConversationPicker(true)}

          {miniView === "notes" ? (
            <div className="flex min-h-0 flex-1 flex-col gap-2 border-t border-white/[0.07] pt-2">
              {/* Compact Mini Notes Toolbar */}
              <div className="flex shrink-0 items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  {activeNoteId !== "list" ? (
                    <button
                      type="button"
                      onClick={() => {
                        void persistFloatingNote().finally(() => setActiveNoteId("list"));
                      }}
                      className="inline-flex cursor-pointer items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-semibold text-accent hover:bg-white/[0.06]"
                    >
                      <ArrowLeft size={11} />
                      <span>All Notes</span>
                    </button>
                  ) : (
                    <span className="text-[11px] font-semibold text-[#cbd8f0]">
                      Quick Notes
                    </span>
                  )}
                  {activeNoteId !== "list" && (
                    <span className="text-[10px] text-[#7f93b5]">
                      {noteSaveState === "saving"
                        ? "Saving..."
                        : noteSaveState === "saved"
                          ? "Saved"
                          : "Draft"}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1">
                  {/* Quick Size Presets (S / M / L) for Minimized Notes */}
                  <div
                    data-no-drag
                    className="mr-0.5 inline-flex items-center rounded-md border border-white/[0.08] bg-white/[0.03] p-0.5 text-[9.5px]"
                    title="Quick size presets (or drag any edge/corner)"
                  >
                    {MINI_NOTES_PRESETS.map((preset) => {
                      const active =
                        Math.abs(miniNotesSize.width - preset.width) <= 16 &&
                        Math.abs(miniNotesSize.height - preset.height) <= 16;
                      return (
                        <button
                          key={preset.id}
                          type="button"
                          onClick={() =>
                            setMiniNotesSize({ width: preset.width, height: preset.height })
                          }
                          className={`cursor-pointer rounded px-1.5 py-0.5 font-semibold transition-colors ${
                            active
                              ? "bg-[rgba(var(--aera-accent-rgb),0.28)] text-white"
                              : "text-[#8ea1c2] hover:text-[#dce7fa]"
                          }`}
                        >
                          {preset.id}
                        </button>
                      );
                    })}
                  </div>
                  {activeNoteId !== "list" && (
                    <button
                      type="button"
                      onClick={() => setNotePinned((v) => !v)}
                      className={`grid h-6 w-6 cursor-pointer place-items-center rounded-md border transition-colors ${
                        notePinned
                          ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.18)] text-accent"
                          : "border-white/[0.08] bg-white/[0.04] text-[#9eb0cf] hover:bg-white/[0.1]"
                      }`}
                      title={notePinned ? "Unpin note" : "Pin note"}
                    >
                      <Pin size={10} />
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      void persistFloatingNote().finally(() => startNewFloatingNoteDraft());
                    }}
                    className="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md bg-accent px-2 text-[10.5px] font-semibold text-white hover:brightness-110"
                    title="Create new note"
                  >
                    <Plus size={10} />
                    New
                  </button>
                </div>
              </div>

              {/* Compact Mini Notes List OR Inline Editor */}
              {activeNoteId === "list" ? (
                <div className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto pr-0.5">
                  {notesList.length === 0 ? (
                    <div className="flex flex-1 flex-col items-center justify-center gap-2 py-6 text-center">
                      <span className="text-[11.5px] text-[#8ea1c2]">
                        Belum ada catatan.
                      </span>
                      <button
                        type="button"
                        onClick={startNewFloatingNoteDraft}
                        className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-accent px-2.5 py-1 text-[11px] font-semibold text-white hover:brightness-110"
                      >
                        <Plus size={11} />
                        Tulis Catatan
                      </button>
                    </div>
                  ) : (
                    notesList.slice(0, 20).map((note) => (
                      <button
                        key={note.id}
                        type="button"
                        onClick={() => openExistingFloatingNote(note)}
                        className="flex cursor-pointer flex-col gap-0.5 rounded-[10px] border border-white/[0.07] bg-white/[0.035] px-2.5 py-2 text-left transition-colors hover:border-[rgba(var(--aera-accent-rgb),0.4)] hover:bg-white/[0.07]"
                      >
                        <div className="flex items-center justify-between gap-1.5">
                          <span className="truncate text-[12px] font-semibold text-[#eef3fc]">
                            {note.title || "Untitled Note"}
                          </span>
                          {note.is_pinned && (
                            <Pin size={10} className="shrink-0 text-accent" />
                          )}
                        </div>
                        <p className="m-0 line-clamp-1 text-[11px] text-[#9eb0cf]">
                          {note.content.trim() || "Empty note..."}
                        </p>
                      </button>
                    ))
                  )}
                </div>
              ) : (
                <div className="flex min-h-0 flex-1 flex-col px-0.5 pt-0.5">
                  <input
                    ref={noteTitleRef}
                    type="text"
                    value={noteTitle}
                    onChange={(e) => setNoteTitle(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        noteBodyRef.current?.focus();
                      }
                    }}
                    placeholder="Note title..."
                    className="w-full border-none bg-transparent p-0 text-[16px] font-bold tracking-[-0.015em] text-[#f1f5fd] outline-none placeholder:text-white/25"
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="off"
                    spellCheck={false}
                    data-form-type="other"
                  />
                  <textarea
                    ref={noteBodyRef}
                    value={noteContent}
                    onChange={(e) => setNoteContent(e.target.value)}
                    onKeyDown={(e) => {
                      handleFormatShortcut(e, noteBodyRef.current, noteContent, setNoteContent);
                    }}
                    placeholder="Start writing your note..."
                    autoComplete="off"
                    autoCorrect="off"
                    autoCapitalize="off"
                    spellCheck={false}
                    data-form-type="other"
                    className="mt-2 min-h-0 w-full flex-1 resize-none border-none bg-transparent p-0 font-sans text-[13.5px] leading-[1.65] text-[#e6ecf8] outline-none placeholder:text-white/25"
                  />
                  <div className="mt-1 flex shrink-0 items-center justify-between border-t border-white/[0.05] pt-1 pr-3 text-[10px] text-[#6d80a3]">
                    <span>
                      {isResizingMiniNotes
                        ? `${miniNotesSize.width} × ${miniNotesSize.height}px`
                        : `${noteContent.length} chars`}
                    </span>
                    <span>Drag edges/corners to resize</span>
                  </div>
                </div>
              )}
            </div>
          ) : (
            <>
              {/* Locked conversation inline unlock */}
              {renderLockedConversationBanner(true)}

              {/* Mini Scrollable Chat Output Area */}
              {messages.length > 0 ? (
                <div className="relative flex min-h-0 flex-1 flex-col">
                  {chatSearch.isOpen && (
                    <div className="mb-1.5 shrink-0">
                      <ChatSearchBar
                        compact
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
                  )}
                  <div
                    ref={miniChatScrollRef}
                    onScroll={handleMiniScroll}
                    onWheel={handleMiniWheel}
                    className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto border-t border-white/[0.07] pt-2 pr-0.5"
                  >
                  {(miniChatSize || (chatSearch.isOpen && chatSearch.query.trim())
                    ? messages
                    : messages.slice(-4)
                  ).map((msg) => {
                    const isUser = msg.role === "user";
                    const isThinking = !isUser && Boolean(msg.isStreaming) && !msg.content;
                    const isWorking = !isUser && Boolean(msg.isStreaming) && Boolean(msg.liveStatus);
                    const isSearchMatch =
                      chatSearch.isOpen && chatSearch.matchedIdSet.has(msg.id);
                    const isActiveSearchMatch =
                      chatSearch.isOpen && chatSearch.activeMatchId === msg.id;

                    return (
                      <div
                        key={msg.id}
                        data-message-id={msg.id}
                        data-user-bubble={isUser ? "true" : undefined}
                        className={`flex max-w-[94%] flex-col gap-0.5 rounded-[11px] transition-shadow ${
                          isUser ? "self-end" : "self-start"
                        } ${
                          isActiveSearchMatch
                            ? "ring-2 ring-accent"
                            : isSearchMatch
                              ? "ring-1 ring-accent/45"
                              : ""
                        }`}
                      >
                        {isThinking ? (
                          <ThinkingStatus
                            promptText={msg.thinkingPrompt ?? ""}
                            mode="quick"
                            liveStatus={msg.liveStatus}
                            compact
                          />
                        ) : (
                          <>
                            <div
                              className={`rounded-[11px] border px-2.5 py-1.5 text-[11.5px] leading-[1.5] [overflow-wrap:anywhere] ${
                                msg.isError
                                  ? "border-[rgba(255,90,90,0.35)] bg-[rgba(255,90,90,0.1)] text-[#ffb4b4]"
                                  : isUser
                                    ? "border-[rgba(var(--aera-accent-rgb),0.32)] bg-[rgba(var(--aera-accent-rgb),0.18)] whitespace-pre-wrap text-[#eef3fc]"
                                    : "border-white/[0.08] bg-white/[0.04] text-[#e8edf8]"
                              }`}
                            >
                              {isUser ? (
                                <div className="flex flex-col gap-1">
                                  {msg.attachments && msg.attachments.length > 0 && (
                                    <div className="flex flex-wrap gap-1">
                                      {msg.attachments.map((att) => (
                                        <span
                                          key={att.id}
                                          className="inline-flex max-w-[180px] items-center gap-1 rounded-md bg-white/10 px-1.5 py-0.5 text-[10px] text-[#dce7fa]"
                                        >
                                          <Paperclip size={9} className="shrink-0" />
                                          <span className="truncate">{att.name}</span>
                                        </span>
                                      ))}
                                    </div>
                                  )}
                                  <MarkdownMessage content={msg.content} />
                                </div>
                              ) : (
                                <MarkdownMessage content={stripToolCallTags(msg.content)} />
                              )}
                            </div>
                            {isWorking && (
                              <ThinkingStatus
                                promptText={msg.thinkingPrompt ?? ""}
                                mode={responseMode}
                                liveStatus={msg.liveStatus}
                                compact
                              />
                            )}
                            {renderGeneratedFiles(msg.generatedFiles, true)}
                            {renderFloatingMessageMeta(msg, true)}
                          </>
                        )}
                      </div>
                    );
                  })}
                  </div>
                  {showMiniScrollBtn && (
                    <button
                      type="button"
                      onClick={scrollMiniToBottom}
                      className="absolute right-1.5 bottom-1.5 z-10 grid h-6 w-6 cursor-pointer place-items-center rounded-full border border-white/15 bg-[#132038]/90 text-[#dbe7ff] shadow-md backdrop-blur-sm hover:bg-[#1c2e4f]"
                      title="Scroll to bottom"
                      aria-label="Scroll to bottom"
                    >
                      <ArrowDown size={12} />
                    </button>
                  )}
                </div>
              ) : miniChatSize ? (
                <div className="min-h-0 flex-1" />
              ) : null}

              {/* Approval Cards in Minimized Mode */}
              {renderPendingProposals(true)}

              {/* Pasted File Attachment Chips in Minimized Mode */}
              {renderPendingAttachments(true)}

              {/* Mini Quick Input (Enter to send, Cmd+Enter / Shift+Enter for new line, Cmd+V to paste files) */}
              <form onSubmit={handleMiniSubmit} className="flex shrink-0 items-end gap-1.5">
                <textarea
                  ref={miniInputRef}
                  rows={1}
                  value={miniInput}
                  onPaste={(e) => handlePasteEvent(e, "minimized")}
                  onChange={(e) => {
                    updateFloatingDraft(e.target.value);
                    const el = e.currentTarget;
                    el.style.height = "auto";
                    el.style.height = `${Math.min(76, Math.max(32, el.scrollHeight))}px`;
                  }}
                  onKeyDown={(e) => {
                    if (handleFormatShortcut(e, miniInputRef.current, miniInput, setMiniInput)) {
                      return;
                    }
                    if (e.key === "Enter") {
                      if (e.metaKey || e.ctrlKey) {
                        e.preventDefault();
                        const el = e.currentTarget;
                        const start = el.selectionStart ?? miniInput.length;
                        const end = el.selectionEnd ?? miniInput.length;
                        const nextValue =
                          miniInput.slice(0, start) + "\n" + miniInput.slice(end);
                        setMiniInput(nextValue);
                        window.requestAnimationFrame(() => {
                          if (!miniInputRef.current) return;
                          miniInputRef.current.selectionStart = start + 1;
                          miniInputRef.current.selectionEnd = start + 1;
                          miniInputRef.current.style.height = "auto";
                          miniInputRef.current.style.height = `${Math.min(76, Math.max(32, miniInputRef.current.scrollHeight))}px`;
                        });
                      } else if (!e.shiftKey) {
                        e.preventDefault();
                        void submitMiniInput();
                      }
                    }
                  }}
                  placeholder="Ask Aera quickly... (Drop/⌘V file, ⌘↵ newline)"
                  disabled={isLoading}
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  data-form-type="other"
                  className="max-h-[76px] min-h-[32px] flex-1 resize-none rounded-[10px] border border-white/[0.09] bg-white/[0.045] px-2.5 py-1.5 font-sans text-[12px] leading-[1.45] text-[#edf2fa] outline-none placeholder:text-white/35 focus:border-accent"
                />
                {svSettings.enabled && (
                  <button
                    type="button"
                    disabled={isLoading || isCapturingScreen}
                    onClick={() => setScreenMenuOpen((v) => !v)}
                    className={`grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] border transition-colors disabled:opacity-40 ${
                      screenMenuOpen || isCapturingScreen
                        ? "border-accent/60 bg-accent/25 text-white"
                        : "border-white/[0.1] bg-white/[0.05] text-[#c5d8ff] hover:bg-white/[0.12]"
                    }`}
                    title={`Screen Vision (${formatShortcutDisplay(svSettings.shortcut)})`}
                    aria-label="Screen Vision"
                  >
                    {isCapturingScreen ? (
                      <Loader2 size={13} className="animate-spin" />
                    ) : (
                      <ScanEye size={13} />
                    )}
                  </button>
                )}
                {isLoading ? (
                  <button
                    type="button"
                    onClick={handleStopStream}
                    className="grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] bg-[rgba(229,72,77,0.85)] text-white"
                    title="Stop generating"
                  >
                    <Square size={11} fill="currentColor" />
                  </button>
                ) : !miniInput.trim() && !hasReadyAttachments && pendingAttachments.length === 0 ? (
                  <button
                    type="button"
                    onClick={() => {
                      setConvPickerOpen(false);
                      setMode("voice");
                      setLastExpandedMode("voice");
                      if (!voiceSessionRef.current) {
                        void beginVoiceSession();
                      }
                    }}
                    className={`grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] border transition-colors ${
                      voiceSessionActive && !voicePaused
                        ? "border-[rgba(74,214,161,0.5)] bg-[rgba(74,214,161,0.2)] text-[#5eead4]"
                        : "border-white/[0.1] bg-white/[0.05] text-[#c5d8ff] hover:bg-white/[0.12]"
                    }`}
                    title="Record / Open Voice Mode (⌥⌘A)"
                    aria-label="Record / Open Voice Mode"
                  >
                    <Mic size={13} />
                  </button>
                ) : (
                  <button
                    type="submit"
                    className="grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] bg-accent text-white"
                    title="Send"
                    aria-label="Send"
                  >
                    <Send size={12} />
                  </button>
                )}
              </form>
            </>
          )}
        </div>
      </div>
    );
  }

  // --- MODE 2: VOICE MODE (Hybrid Orb + Waveform — Option + Cmd + A) ---
  if (mode === "voice") {
    return (
      <div className="flex h-screen w-screen items-end justify-center p-0.5">
        <div
          key={`voice-${appearKey}`}
          style={floatingSurfaceStyle}
          className="aera-floating-enter aera-floating-surface flex w-full flex-col justify-between rounded-[22px] border p-4"
        >
          {/* Top Bar (draggable) */}
          <div
            onMouseDown={handleDragMouseDown}
            className="flex cursor-grab items-center justify-between gap-2 select-none active:cursor-grabbing"
          >
            <div className="flex items-center gap-1.5">
              <GripVertical size={13} className="shrink-0 text-[#667899]" />
              <span className="inline-flex items-center gap-1.5 rounded-full border border-[rgba(var(--aera-accent-rgb),0.35)] bg-[rgba(var(--aera-accent-rgb),0.14)] px-2.5 py-0.5 text-[11px] font-semibold text-[#c5d8ff]">
                <Mic size={11} />
                Voice Mode
              </span>
              <button
                type="button"
                onClick={() =>
                  setVoiceLocale((prev) => (prev === "id-ID" ? "en-US" : "id-ID"))
                }
                className="cursor-pointer rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 text-[10.5px] font-medium text-[#a8bad9] hover:bg-white/[0.1]"
                title="Switch speech recognition language"
              >
                {voiceLocale === "id-ID" ? "ID" : "EN"}
              </button>
              <button
                type="button"
                onClick={() => {
                  const nextMuted = !voiceTtsMuted;
                  setVoiceTtsMuted(nextMuted);
                  if (nextMuted && voiceVisualState === "speaking") {
                    void stopVoiceSpeaking().catch(() => {});
                    scheduleListeningResume(300);
                  }
                }}
                className={`grid h-6 w-6 cursor-pointer place-items-center rounded-md border transition-colors ${
                  voiceTtsMuted
                    ? "border-[rgba(255,125,141,0.35)] bg-[rgba(255,125,141,0.14)] text-[#ffb0ba]"
                    : "border-white/[0.08] bg-white/[0.04] text-[#a8bad9] hover:bg-white/[0.1]"
                }`}
                title={voiceTtsMuted ? "Unmute Aera spoken replies" : "Mute Aera spoken replies (text-only replies)"}
              >
                {voiceTtsMuted ? <VolumeX size={12} /> : <Volume2 size={12} />}
              </button>
            </div>

            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => {
                  setMode("text");
                  setLastExpandedMode("text");
                  window.setTimeout(() => inputRef.current?.focus(), 60);
                }}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="Switch to Text Mode (⌥A)"
              >
                <MessageSquare size={13} />
              </button>
              <button
                type="button"
                onClick={handleMinimize}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="Minimize to Mini Widget (⌘M, keeps voice session active)"
              >
                <Minimize2 size={13} />
              </button>
              <button
                type="button"
                onClick={closeFloatingBar}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#9eb0cf] hover:bg-[rgba(255,125,141,0.16)] hover:text-[#ff9aa8]"
                title="Hide window"
              >
                <X size={13} />
              </button>
            </div>
          </div>

          {/* Voice Capture Mode Switcher: Manual (default) | Auto | Meeting */}
          <div className="mt-2.5 flex items-center justify-between gap-2">
            <div className="inline-flex rounded-lg border border-white/[0.08] bg-white/[0.03] p-0.5 text-[11px]">
              {(
                [
                  { id: "manual", label: "Manual" },
                  { id: "auto", label: "Auto" },
                  { id: "meeting", label: "Meeting" },
                ] as const
              ).map((opt) => {
                const active = voiceCaptureMode === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => {
                      if (voiceCaptureMode === opt.id) return;
                      if (voiceSessionActive) {
                        void handleEndVoiceSession();
                      }
                      setVoiceError(null);
                      setVoiceCaptureMode(opt.id);
                    }}
                    className={`cursor-pointer rounded-md px-2.5 py-1 font-semibold transition-colors ${
                      active
                        ? "bg-[rgba(var(--aera-accent-rgb),0.24)] text-[#eef3fc]"
                        : "text-[#8ea1c2] hover:text-[#dce7fa]"
                    }`}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>

            {voiceCaptureMode === "meeting" ? (
              <span className="text-[11px] font-medium text-[#9eb6df]">
                {voiceSessionActive
                  ? meetingProcessTiming === "after_stop"
                    ? `${String(Math.floor(meetingElapsedSec / 60)).padStart(2, "0")}:${String(meetingElapsedSec % 60).padStart(2, "0")} · Batch${pendingMeetingAudioCount > 0 ? ` (${pendingMeetingAudioCount})` : ""}`
                    : `${String(Math.floor(meetingElapsedSec / 60)).padStart(2, "0")}:${String(meetingElapsedSec % 60).padStart(2, "0")} · ${meetingSegments.length} seg${meetingChunkBusy ? " · ..." : ""}`
                  : "Long recording + Summary"}
              </span>
            ) : (
              <span className="text-[10.5px] text-[#7f93b5]">
                {voiceCaptureMode === "manual" ? "Space: Start / Stop & Send" : "Hands-free Auto-VAD"}
              </span>
            )}
          </div>

          {/* Meeting Processing Mode Toggle: Transcribe All First vs Live Chunks */}
          {voiceCaptureMode === "meeting" && (
            <div className="mt-2 flex items-center justify-between gap-2 rounded-lg border border-white/[0.07] bg-white/[0.025] px-2.5 py-1.5 text-[10.5px]">
              <span className="text-[#8ea1c2]">Proses:</span>
              <div className="inline-flex rounded-md border border-white/[0.08] bg-black/25 p-0.5">
                {(
                  [
                    { id: "after_stop", label: "Transkrip Dulu (Batch)" },
                    { id: "live_chunk", label: "Live Berkala" },
                  ] as const
                ).map((opt) => {
                  const active = meetingProcessTiming === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      disabled={voiceSessionActive}
                      onClick={() => {
                        setMeetingProcessTiming(opt.id);
                        const updated = { ...fvSettingsRef.current, meetingProcessTiming: opt.id };
                        fvSettingsRef.current = updated;
                        setFvSettings(updated);
                        void saveFloatingVoiceSettings(updated).catch(() => {});
                      }}
                      className={`cursor-pointer rounded px-2 py-0.5 font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-55 ${
                        active
                          ? "bg-[rgba(74,214,161,0.22)] text-[#7ee8be]"
                          : "text-[#8ea1c2] hover:text-[#dce7fa]"
                      }`}
                      title={
                        opt.id === "after_stop"
                          ? "Rekam & transkrip penuh dulu tanpa jeda, baru diproses setelah Stop"
                          : `Proses potongan audio berkala setiap ${fvSettings.meetingChunkSeconds} detik`
                      }
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* Centerpiece: Hybrid Orb + Real-Time Waveform */}
          <div className="my-3 flex flex-col items-center justify-center gap-2">
            <VoiceOrbWaveform
              state={isLoading ? "processing" : voiceVisualState}
              audioLevel={audioLevel}
              waveform={waveform}
              compact={Boolean(lastVoiceTurn)}
            />

            {/* Real-time multi-line Live Transcript (Manual & Auto modes) */}
            {partialTranscript &&
              voiceCaptureMode !== "meeting" &&
              (voiceVisualState === "listening" ||
                voiceVisualState === "user_speaking" ||
                isLoading) && (
                <div className="mt-1 max-h-[84px] w-full overflow-y-auto rounded-[12px] border border-[rgba(var(--aera-accent-rgb),0.24)] bg-white/[0.04] px-3 py-2 text-left text-[12px] leading-[1.55] text-[#e6effd]">
                  <div className="mb-0.5 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-[#7fa4e8] uppercase">
                    <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#5eead4]" />
                    Live Transcript
                  </div>
                  <p className="m-0 whitespace-pre-wrap">{partialTranscript}</p>
                </div>
              )}

            {activeLiveStatus && isLoading && (
              <div className="mt-0.5">
                <ThinkingStatus
                  promptText={partialTranscript}
                  mode="quick"
                  liveStatus={activeLiveStatus}
                  compact
                />
              </div>
            )}

            {voiceError && (
              <div className="mt-1 rounded-xl border border-[rgba(255,125,141,0.3)] bg-[rgba(255,125,141,0.1)] px-3 py-2 text-center text-[11.5px] text-[#ffb4be]">
                {voiceError}
              </div>
            )}

            {voicePermissions && !voicePermissions.ready && (
              <button
                type="button"
                onClick={() => void beginVoiceSession()}
                className="mt-1 cursor-pointer rounded-lg bg-accent px-3.5 py-1.5 text-[12px] font-semibold text-white hover:brightness-110"
              >
                Grant Microphone & Speech Access
              </button>
            )}
          </div>

          {/* Meeting Live Transcript Preview (combines saved chunks + real-time partial words!) */}
          {voiceCaptureMode === "meeting" && (meetingSegments.length > 0 || partialTranscript) && (
            <div className="mb-2.5 max-h-[96px] overflow-y-auto rounded-[12px] border border-[rgba(var(--aera-accent-rgb),0.22)] bg-white/[0.035] px-3 py-2 text-[11.5px] leading-[1.55] text-[#dce7fa]">
              <div className="mb-0.5 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-[#7fa4e8] uppercase">
                {voiceSessionActive && !voicePaused && (
                  <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#5eead4]" />
                )}
                Live Meeting Transcript
                {meetingSegments.length > 0 ? ` (${meetingSegments.length})` : ""}
              </div>
              <p className="m-0 whitespace-pre-wrap">
                {meetingSegments.slice(-3).join(" ")}
                {meetingSegments.length > 0 && partialTranscript ? " " : ""}
                {partialTranscript && (
                  <span className="text-[#9fc0ff]">{partialTranscript}</span>
                )}
              </p>
            </div>
          )}

          {/* Transcript + AERA Text Response (shown only after AERA replies — Spek 5.3) */}
          {lastVoiceTurn && (
            <div className="mb-3 max-h-[140px] overflow-y-auto rounded-[14px] border border-white/[0.08] bg-white/[0.035] px-3 py-2.5 text-[12px] leading-[1.55]">
              <div className="mb-1 flex items-center justify-between gap-2 text-[11px] font-medium text-[#9eb6df]">
                <span className="truncate">
                  You: <span className="text-[#dce7fa]">{lastVoiceTurn.userText}</span>
                </span>
                {voiceCaptureMode === "meeting" && lastVoiceTurn.assistantText && (
                  <button
                    type="button"
                    disabled={meetingSummarySaved}
                    onClick={() => void handleSaveMeetingSummaryToNotes()}
                    className={`inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-md px-2 py-0.5 text-[10.5px] font-semibold transition-colors ${
                      meetingSummarySaved
                        ? "bg-[rgba(74,214,161,0.2)] text-[#7ee8be]"
                        : "bg-[rgba(var(--aera-accent-rgb),0.2)] text-[#dce7fa] hover:bg-[rgba(var(--aera-accent-rgb),0.32)]"
                    }`}
                  >
                    <FileText size={10} />
                    {meetingSummarySaved ? "Saved to Notes" : "Save to Notes"}
                  </button>
                )}
              </div>
              <div className="text-[#e8edf8]">
                <MarkdownMessage content={lastVoiceTurn.assistantText} />
              </div>
            </div>
          )}

          {/* Approval Cards in Voice Mode */}
          {(pendingProposals.length > 0 || proposalNotice) && (
            <div className="mb-2.5">{renderPendingProposals(true)}</div>
          )}

          {/* Voice Session Controls: Send Now / Interrupt / Summarize, Pause / Resume & End Session */}
          <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
            {voiceSessionActive && !voicePaused && !isLoading && voiceVisualState === "speaking" && (
              <button
                type="button"
                onClick={() => void handleSendVoiceNow()}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-[rgba(251,191,36,0.4)] bg-[rgba(251,191,36,0.16)] px-3.5 py-1.5 text-[12px] font-semibold text-[#fde68a] hover:bg-[rgba(251,191,36,0.24)]"
                title="Interrupt Aera and speak now (Space)"
              >
                <Square size={11} fill="currentColor" />
                Interrupt
              </button>
            )}

            {voiceSessionActive &&
              !isLoading &&
              voiceCaptureMode === "meeting" && (
                <button
                  type="button"
                  onClick={() => void handleStopAndSummarizeMeeting()}
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-[rgba(74,214,161,0.5)] bg-[rgba(74,214,161,0.2)] px-3.5 py-1.5 text-[12px] font-semibold text-[#7ee8be] hover:bg-[rgba(74,214,161,0.3)]"
                  title="Stop meeting recording and generate structured summary (Space)"
                >
                  <Sparkles size={12} />
                  Stop &amp; Summarize
                </button>
              )}

            {voiceSessionActive &&
              !voicePaused &&
              !isLoading &&
              voiceCaptureMode !== "meeting" &&
              (voiceVisualState === "listening" ||
                voiceVisualState === "user_speaking" ||
                voiceVisualState === "calibrating") && (
                <button
                  type="button"
                  onClick={() => void handleSendVoiceNow()}
                  className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-[12px] font-semibold transition-colors ${
                    voiceCaptureMode === "manual" ||
                    voiceHasSpeech ||
                    voiceVisualState === "user_speaking"
                      ? "border-[rgba(74,214,161,0.5)] bg-[rgba(74,214,161,0.2)] text-[#7ee8be] hover:bg-[rgba(74,214,161,0.3)]"
                      : "border-white/15 bg-white/[0.06] text-[#cbd8f0] hover:bg-white/[0.12]"
                  }`}
                  title="Finish speaking and send now (Space)"
                >
                  <Send size={12} />
                  {voiceCaptureMode === "manual" ? "Stop & Send" : "Send Now"}
                </button>
              )}

            <button
              type="button"
              onClick={() => void handlePauseResumeVoice()}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-4 py-1.5 text-[12px] font-semibold transition-colors ${
                voiceSessionActive && !voicePaused
                  ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.18)] text-[#edf2fa]"
                  : "border-white/15 bg-white/[0.06] text-[#dce7fa] hover:bg-white/[0.12]"
              }`}
            >
              {!voiceSessionActive ? (
                <>
                  <Mic size={13} />
                  {voiceCaptureMode === "meeting" ? "Start Meeting" : "Start Listening"}
                </>
              ) : voicePaused ? (
                <>
                  <Play size={13} />
                  {voiceCaptureMode === "manual" ? "Listen Again" : "Resume"}
                </>
              ) : (
                <>
                  <Pause size={13} />
                  Pause
                </>
              )}
            </button>

            {voiceSessionActive && (
              <button
                type="button"
                onClick={() => void handleEndVoiceSession()}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-[rgba(255,125,141,0.3)] bg-[rgba(255,125,141,0.12)] px-4 py-1.5 text-[12px] font-semibold text-[#ff9aa8] hover:bg-[rgba(255,125,141,0.2)]"
              >
                <MicOff size={13} />
                End
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }

  // --- MODE 1: TEXT MODE (Adaptive Floating Panel — Bottom-Center Dock, Option + A) ---
  return (
    <div className="flex h-screen w-screen items-end justify-center p-0.5">
      <div
        key={`text-${appearKey}`}
        style={floatingSurfaceStyle}
        onDragEnter={handleHtmlDragEnter}
        onDragOver={handleHtmlDragOver}
        onDragLeave={handleHtmlDragLeave}
        onDrop={handleHtmlDrop}
        className="aera-floating-enter aera-floating-surface relative flex max-h-full w-full flex-col overflow-hidden rounded-[22px] border"
      >
        {renderDragOverlay(false)}
        {/* Compact Header Bar (draggable) */}
        <div
          onMouseDown={handleDragMouseDown}
          className="flex shrink-0 cursor-grab items-center justify-between gap-2 border-b border-white/[0.07] px-3 py-2 select-none active:cursor-grabbing"
        >
          <div className="flex min-w-0 items-center gap-1.5">
            <GripVertical size={13} className="shrink-0 text-[#667899]" />
            <div className="grid h-6 w-6 shrink-0 place-items-center rounded-lg bg-[rgba(var(--aera-accent-rgb),0.18)] text-[#9fc0ff]">
              <AeraLogo size={14} />
            </div>
            <button
              type="button"
              onClick={() => {
                void refreshConversationsList();
                setConvPickerOpen((v) => !v);
              }}
              className="flex max-w-[230px] cursor-pointer items-center gap-1 rounded-lg border border-white/[0.07] bg-white/[0.03] px-2 py-0.5 text-left text-[12px] font-semibold text-[#edf2fa] transition-colors hover:bg-white/[0.08]"
              title="Switch conversation"
            >
              <span className="truncate">{activeConversationTitle}</span>
              <ChevronDown
                size={12}
                className={`shrink-0 text-[#8ea1c2] transition-transform ${
                  convPickerOpen ? "rotate-180" : ""
                }`}
              />
            </button>
            <span className="shrink-0 rounded-md border border-white/[0.08] bg-white/[0.04] px-1.5 py-0.5 text-[10px] font-medium text-[#8ea1c2]">
              ⌥A
            </span>
          </div>

          <div className="flex shrink-0 items-center gap-1">
            <button
              type="button"
              onClick={() => openFloatingNotes(false)}
              className="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2 text-[11px] font-medium text-[#cbd8f0] hover:bg-white/[0.1]"
              title="Open Quick Notes"
            >
              <FileText size={12} className="text-accent" />
              <span>Notes</span>
            </button>

            <button
              type="button"
              onClick={() => setAutoMinimizeOnSend((v) => !v)}
              className={`cursor-pointer rounded-md border px-2 py-0.5 text-[10.5px] font-medium transition-colors ${
                autoMinimizeOnSend
                  ? "border-[rgba(var(--aera-accent-rgb),0.45)] bg-[rgba(var(--aera-accent-rgb),0.18)] text-[#dce9ff]"
                  : "border-white/[0.08] bg-white/[0.03] text-[#8ea1c2] hover:text-[#dce7fa]"
              }`}
              title="Automatically minimize to Mini Widget right after pressing Enter"
            >
              Auto-dock
            </button>

            <button
              type="button"
              onClick={() => {
                setMode("voice");
                setLastExpandedMode("voice");
                if (!voiceSessionActive) {
                  void beginVoiceSession();
                }
              }}
              className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
              title="Switch to Voice Mode (⌥⌘A)"
            >
              <Mic size={13} />
            </button>

            {messages.length > 0 && (
              <button
                type="button"
                onClick={handleNewFloatingChat}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="New Floating Chat"
              >
                <Plus size={13} />
              </button>
            )}

            {conversationId && (
              <button
                type="button"
                onClick={() => {
                  void openConversationInMain(conversationId);
                  closeFloatingBar();
                }}
                className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
                title="Open conversation in main Aera window"
              >
                <ArrowUpRight size={13} />
              </button>
            )}

            <button
              type="button"
              onClick={handleMinimize}
              className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#b4c5e4] hover:bg-white/[0.1]"
              title="Minimize to Mini Widget (⌘M)"
            >
              <Minimize2 size={13} />
            </button>

            <button
              type="button"
              onClick={closeFloatingBar}
              className="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.08] bg-white/[0.04] text-[#9eb0cf] hover:bg-[rgba(255,125,141,0.16)] hover:text-[#ff9aa8]"
              title="Close Floating Bar (keeps chat history)"
            >
              <X size={13} />
            </button>
          </div>
        </div>

        {/* Active Timer / Ringing Alarm Banner inside Expanded Text Mode */}
        <div className="px-3.5 pt-1.5 empty:hidden">
          <TimerAlarmOverlay compact />
        </div>

        {/* Conversation Picker Drawer inside Expanded Text Mode */}
        {convPickerOpen && (
          <div className="border-b border-white/[0.07] px-3.5 py-2">
            {renderConversationPicker(false)}
          </div>
        )}

        {/* Locked conversation inline unlock */}
        {renderLockedConversationBanner(false)}

        {/* Conversation Area ABOVE Input Bar (grows upward, scrollable at max height) */}
        {messages.length > 0 && (
          <div className="relative flex min-h-0 flex-1 flex-col">
            {chatSearch.isOpen && (
              <div className="px-3.5 pt-2">
                <ChatSearchBar
                  compact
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
            )}
            <div
              ref={chatScrollRef}
              onScroll={handleFloatingScroll}
              onWheel={handleFloatingWheel}
              className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-y-auto px-3.5 py-3"
            >
            {messages.map((msg) => {
              const isUser = msg.role === "user";
              const isThinking = !isUser && Boolean(msg.isStreaming) && !msg.content;
              const isWorking = !isUser && Boolean(msg.isStreaming) && Boolean(msg.liveStatus);
              const isSearchMatch =
                chatSearch.isOpen && chatSearch.matchedIdSet.has(msg.id);
              const isActiveSearchMatch =
                chatSearch.isOpen && chatSearch.activeMatchId === msg.id;

              return (
                <div
                  key={msg.id}
                  data-message-id={msg.id}
                  data-user-bubble={isUser ? "true" : undefined}
                  className={`flex max-w-[92%] flex-col gap-1 rounded-[13px] transition-shadow ${
                    isUser ? "self-end" : "self-start"
                  } ${
                    isActiveSearchMatch
                      ? "ring-2 ring-accent"
                      : isSearchMatch
                        ? "ring-1 ring-accent/45"
                        : ""
                  }`}
                >
                  {isThinking ? (
                    <ThinkingStatus
                      promptText={msg.thinkingPrompt ?? ""}
                      mode="quick"
                      liveStatus={msg.liveStatus}
                    />
                  ) : (
                    <>
                      <div
                        className={`rounded-[13px] border px-3 py-2 text-[12.5px] leading-[1.6] [overflow-wrap:anywhere] ${
                          msg.isError
                            ? "border-[rgba(255,90,90,0.35)] bg-[rgba(255,90,90,0.1)] text-[#ffb4b4]"
                            : isUser
                              ? "border-[rgba(var(--aera-accent-rgb),0.32)] bg-[rgba(var(--aera-accent-rgb),0.18)] whitespace-pre-wrap text-[#eef3fc]"
                              : "border-white/[0.08] bg-white/[0.04] text-[#e8edf8]"
                        }`}
                      >
                        {isUser ? (
                          <div className="flex flex-col gap-1">
                            {msg.attachments && msg.attachments.length > 0 && (
                              <div className="flex flex-wrap gap-1">
                                {msg.attachments.map((att) => (
                                  <span
                                    key={att.id}
                                    className="inline-flex max-w-[220px] items-center gap-1 rounded-md bg-white/10 px-1.5 py-0.5 text-[10.5px] text-[#dce7fa]"
                                  >
                                    <Paperclip size={10} className="shrink-0" />
                                    <span className="truncate">{att.name}</span>
                                  </span>
                                ))}
                              </div>
                            )}
                            <MarkdownMessage content={msg.content} />
                          </div>
                        ) : (
                          <MarkdownMessage content={stripToolCallTags(msg.content)} />
                        )}
                      </div>
                      {isWorking && (
                        <ThinkingStatus
                          promptText={msg.thinkingPrompt ?? ""}
                          mode={responseMode}
                          liveStatus={msg.liveStatus}
                          compact
                        />
                      )}
                      {renderGeneratedFiles(msg.generatedFiles, false)}
                      {renderFloatingMessageMeta(msg, false)}
                    </>
                  )}
                </div>
              );
            })}
            </div>
            {showFloatingScrollBtn && (
              <button
                type="button"
                onClick={scrollFloatingToBottom}
                className="absolute right-3 bottom-2 z-10 grid h-7 w-7 cursor-pointer place-items-center rounded-full border border-white/15 bg-[#132038]/90 text-[#dbe7ff] shadow-md backdrop-blur-sm hover:bg-[#1c2e4f]"
                title="Scroll to bottom"
                aria-label="Scroll to bottom"
              >
                <ArrowDown size={13} />
              </button>
            )}
          </div>
        )}

        {/* Approval Cards in Expanded Text Mode */}
        {(pendingProposals.length > 0 || proposalNotice) && (
          <div className="px-3.5 pt-2 pb-1">{renderPendingProposals(false)}</div>
        )}

        {/* Pasted File Attachment Chips in Expanded Text Mode */}
        {renderPendingAttachments(false)}

        {/* Spotlight-style Input Bar at Bottom */}
        <div className="flex shrink-0 flex-col border-t border-white/[0.06] bg-white/[0.025] px-3.5 pt-2 pb-2">
          <div className="flex items-end gap-2">
            <textarea
              ref={inputRef}
              rows={1}
              value={input}
              onPaste={(e) => handlePasteEvent(e, "expanded")}
              onChange={(e) => updateFloatingDraft(e.target.value)}
              onKeyDown={(e) => {
                if (handleFormatShortcut(e, inputRef.current, input, setInput)) {
                  return;
                }
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleTextSubmit();
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  closeFloatingBar();
                }
              }}
              placeholder="Just ask Aera... (Drop or ⌘V files, Enter to send)"
              disabled={isLoading}
              className="max-h-[96px] min-h-[36px] flex-1 resize-none border-none bg-transparent py-1.5 font-sans text-[13.5px] leading-5 text-[#f1f5fd] outline-none placeholder:text-white/38"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              data-form-type="other"
            />

            {svSettings.enabled && (
              <button
                type="button"
                disabled={isLoading || isCapturingScreen}
                onClick={() => setScreenMenuOpen((v) => !v)}
                className={`grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border transition-colors disabled:opacity-40 ${
                  screenMenuOpen || isCapturingScreen
                    ? "border-accent/60 bg-accent/25 text-white"
                    : "border-white/[0.1] bg-white/[0.05] text-[#c5d8ff] hover:bg-white/[0.12]"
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

            {isLoading ? (
              <button
                type="button"
                onClick={handleStopStream}
                className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] bg-[rgba(229,72,77,0.88)] text-white hover:bg-[rgba(229,72,77,1)]"
                title="Stop generating"
              >
                <Square size={12} fill="currentColor" />
              </button>
            ) : !input.trim() && !hasReadyAttachments && pendingAttachments.length === 0 ? (
              <button
                type="button"
                onClick={() => {
                  setConvPickerOpen(false);
                  setMode("voice");
                  setLastExpandedMode("voice");
                  if (!voiceSessionRef.current) {
                    void beginVoiceSession();
                  }
                }}
                className={`grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border transition-colors ${
                  voiceSessionActive && !voicePaused
                    ? "border-[rgba(74,214,161,0.5)] bg-[rgba(74,214,161,0.2)] text-[#5eead4]"
                    : "border-white/[0.1] bg-white/[0.05] text-[#c5d8ff] hover:bg-white/[0.12]"
                }`}
                title="Record / Open Voice Mode (⌥⌘A)"
                aria-label="Record / Open Voice Mode"
              >
                <Mic size={15} />
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void handleTextSubmit()}
                className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] bg-accent text-white transition-all hover:brightness-110"
                title="Send message"
                aria-label="Send message"
              >
                <Send size={14} />
              </button>
            )}
          </div>

          <div className="mt-1.5 flex items-center justify-between gap-2 pt-0.5">
            {renderResponseModePills(false)}
            <span className="text-[10px] text-[#6d80a3]">
              Enter to send · Shift + Enter for new line
            </span>
          </div>
        </div>
      </div>
      <FilePreviewModal
        fileId={previewFileId}
        onClose={() => setPreviewFileId(null)}
      />
    </div>
  );
}
