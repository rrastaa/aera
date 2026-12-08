import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  ArrowUpRight,
  Check,
  ChevronDown,
  FileText,
  GripVertical,
  Maximize2,
  MessageSquare,
  Mic,
  MicOff,
  Minimize2,
  Paperclip,
  Pause,
  Pin,
  Play,
  Plus,
  Send,
  Sparkles,
  Square,
  X,
} from "lucide-react";

import MarkdownMessage from "./MarkdownMessage";
import ThinkingStatus from "./ThinkingStatus";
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
  formatFileSize,
  getFilePreview,
  linkFilesToMessage,
  uploadBrowserFile,
  uploadFileFromPath,
  type FileRecord,
} from "../services/files";
import {
  getClipboardFilePaths,
  getVoicePermissions,
  hideFloatingBar,
  openConversationInMain,
  pauseVoiceListening,
  pollVoiceState,
  requestVoicePermissions,
  setFloatingBarLayout,
  speakVoiceText,
  startFloatingBarDrag,
  startVoiceListening,
  stopVoiceSession,
  stopVoiceSpeaking,
  type FloatingBarMode,
  type NativeVoicePermissions,
} from "../services/floatingBar";

interface FloatingMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  isStreaming?: boolean;
  isError?: boolean;
  liveStatus?: string | null;
  thinkingPrompt?: string;
  attachments?: { id: string; name: string; category: string }[];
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

function stripToolCallTags(text: string): string {
  return text
    .replace(/<aera_tool_call>[\s\S]*?<\/aera_tool_call>/g, "")
    .replace(/<aera_tool_call>[\s\S]*$/g, "")
    .trim();
}

export default function FloatingBarApp() {
  const [isVisible, setIsVisible] = useState(false);
  const [mode, setMode] = useState<FloatingBarMode>("text");
  const [miniView, setMiniView] = useState<"chat" | "notes">("chat");
  const [appearKey, setAppearKey] = useState(0);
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
  const noteSavingRef = useRef(false);
  const lastSavedNoteRef = useRef({ title: "", content: "", pinned: false });
  const noteTitleRef = useRef<HTMLInputElement | null>(null);
  const noteBodyRef = useRef<HTMLTextAreaElement | null>(null);
  const [messages, setMessages] = useState<FloatingMessage[]>([]);
  const [input, setInput] = useState("");
  const [miniInput, setMiniInput] = useState("");
  const [pendingAttachments, setPendingAttachments] = useState<PendingFloatingAttachment[]>([]);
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
  const [voiceLocale, setVoiceLocale] = useState<"id-ID" | "en-US">("id-ID");

  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const miniInputRef = useRef<HTMLTextAreaElement | null>(null);
  const chatScrollRef = useRef<HTMLDivElement | null>(null);
  const miniChatScrollRef = useRef<HTMLDivElement | null>(null);
  const activeStreamIdRef = useRef<string | null>(null);
  const skipHistoryLoadForIdRef = useRef<string | null>(null);
  const ignoreBlurUntilRef = useRef<number>(0);
  const isVisibleRef = useRef<boolean>(isVisible);
  const modeRef = useRef<FloatingBarMode>(mode);
  const miniViewRef = useRef<"chat" | "notes">(miniView);
  const voiceSessionRef = useRef<boolean>(voiceSessionActive);
  const voicePausedRef = useRef<boolean>(voicePaused);
  const isLoadingRef = useRef<boolean>(isLoading);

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
    isLoadingRef.current = isLoading;
  }, [isLoading]);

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
      window.setTimeout(() => noteBodyRef.current?.focus(), 60);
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

  // Load persisted floating bar conversation from SQLite on mount (never overwrite an active streaming send!)
  useEffect(() => {
    if (!conversationId) {
      setPendingProposals([]);
      return;
    }
    void refreshProposals(conversationId);
    if (skipHistoryLoadForIdRef.current === conversationId) {
      skipHistoryLoadForIdRef.current = null;
      return;
    }
    void listMessages(conversationId)
      .then((rows) => {
        if (isLoadingRef.current) return;
        setMessages(
          rows.map((m) => ({
            id: m.id,
            role: m.role === "user" ? "user" : "assistant",
            content: m.content,
          })),
        );
      })
      .catch(() => {
        setConversationId(null);
        try {
          window.localStorage.removeItem(FLOATING_CONV_STORAGE_KEY);
        } catch {
          // ignore
        }
      });
  }, [conversationId, refreshProposals]);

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

  // Adaptive window height & Bottom-Center / Bottom-Right docking
  // Stays closed at app startup until activated via Option+A / Option+Cmd+A!
  useEffect(() => {
    if (!isVisible) return;

    let width = 640;
    let height = 132;
    const proposalBonus = pendingProposals.length > 0 ? Math.min(148, pendingProposals.length * 98) : 0;
    const pickerBonus = convPickerOpen ? 168 : 0;
    const attachmentBonus = pendingAttachments.length > 0 ? 46 : 0;

    if (mode === "minimized") {
      width = 368;
      if (miniView === "notes") {
        height = (activeNoteId === "list" ? 310 : 340) + pickerBonus;
      } else if (
        messages.length === 0 &&
        pendingProposals.length === 0 &&
        !convPickerOpen &&
        pendingAttachments.length === 0
      ) {
        height = 128;
      } else {
        const recent = messages.slice(-3);
        const estLines = recent.reduce((sum, m) => {
          const chars = m.content.length;
          return sum + Math.max(2, Math.ceil(chars / 42) + 1);
        }, 0);
        const chatPx = messages.length > 0 ? Math.min(200, Math.max(82, estLines * 19 + 20)) : 0;
        height = Math.min(490, 128 + chatPx + proposalBonus + pickerBonus + attachmentBonus);
      }
    } else if (mode === "notes") {
      width = 580;
      height = activeNoteId === "list" ? 390 : 450;
    } else if (mode === "voice") {
      width = 420;
      height = Math.min(540, (lastVoiceTurn ? 446 : 316) + proposalBonus);
    } else {
      // Adaptive Text Mode: grows upward above input bar based on message count & content length
      width = 640;
      if (
        messages.length === 0 &&
        pendingProposals.length === 0 &&
        !convPickerOpen &&
        pendingAttachments.length === 0
      ) {
        height = 132;
      } else {
        const estimatedLines = messages.reduce((sum, m) => {
          const chars = m.content.length;
          return sum + Math.max(2, Math.ceil(chars / 68) + 2);
        }, 0);
        const contentPx = messages.length > 0 ? Math.min(360, Math.max(120, estimatedLines * 22 + 32)) : 0;
        height = Math.min(590, 128 + contentPx + proposalBonus + pickerBonus + attachmentBonus);
      }
    }

    ignoreBlurUntilRef.current = Date.now() + 260;
    void setFloatingBarLayout(mode, width, height, mode !== "minimized");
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
  ]);

  // Auto-scroll chat area (both Expanded Text Mode and Minimized Mini Widget) to latest streaming chunk
  useEffect(() => {
    if (mode === "text" && chatScrollRef.current) {
      chatScrollRef.current.scrollTop = chatScrollRef.current.scrollHeight;
    } else if (mode === "minimized" && miniChatScrollRef.current) {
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

        try {
          const res = await uploadBrowserFile(file, conversationId, null);
          setPendingAttachments((prev) =>
            prev.map((item) =>
              item.localId === localId
                ? {
                    ...item,
                    status: "ready",
                    filename: res.file.display_name,
                    file: res.file,
                    sizeBytes: res.file.size_bytes,
                  }
                : item,
            ),
          );
          window.dispatchEvent(new CustomEvent("files-updated"));
        } catch (err) {
          setPendingAttachments((prev) =>
            prev.map((item) =>
              item.localId === localId
                ? { ...item, status: "error", error: String(err) }
                : item,
            ),
          );
        }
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
          setPendingAttachments((prev) =>
            prev.map((item) =>
              item.localId === localId
                ? { ...item, status: "error", error: String(err) }
                : item,
            ),
          );
        }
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
      setActiveLiveStatus("Thinking");
      if (options?.speakReply) {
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

        const savedAssistant = await createMessage(
          convId,
          "assistant",
          finalClean,
          response.model,
          options?.responseMode ?? "quick",
        );

        upsertAssistant(() => ({
          id: savedAssistant.id,
          role: "assistant",
          content: finalClean,
          isStreaming: false,
          liveStatus: null,
        }));

        if (options?.speakReply) {
          setLastVoiceTurn({ userText: prompt, assistantText: finalClean });
          if (voiceSessionRef.current && !voicePausedRef.current) {
            setVoiceVisualState("speaking");
            setActiveLiveStatus("Aera Speaking");
            await speakVoiceText(finalClean, voiceLocale).catch(() => {
              // If TTS fails, fall back cleanly to listening
              if (voiceSessionRef.current && !voicePausedRef.current) {
                void startVoiceListening(voiceLocale).catch(() => {});
                setVoiceVisualState("listening");
              }
            });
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
          void startVoiceListening(voiceLocale).catch(() => {});
          setVoiceVisualState("listening");
        }
      } finally {
        if (activeStreamIdRef.current === streamId) {
          activeStreamIdRef.current = null;
        }
        setIsLoading(false);
        setActiveLiveStatus(null);
        void refreshProposals(conversationId ?? window.localStorage.getItem(FLOATING_CONV_STORAGE_KEY));
      }
    },
    [conversationId, ensureConversation, messages.length, refreshProposals, voiceLocale],
  );

  // Voice Mode lifecycle helpers
  const beginVoiceSession = useCallback(async () => {
    setVoiceError(null);
    try {
      let perms = await getVoicePermissions();
      if (!perms.ready) {
        perms = await requestVoicePermissions();
      }
      setVoicePermissions(perms);
      if (!perms.ready) {
        setVoiceError(
          "Izinkan Microphone & Speech Recognition di macOS System Settings → Privacy & Security.",
        );
        setVoiceSessionActive(false);
        setVoiceVisualState("idle");
        return;
      }

      await startVoiceListening(voiceLocale);
      setVoiceSessionActive(true);
      setVoicePaused(false);
      setPartialTranscript("");
      setVoiceVisualState("listening");
    } catch (err) {
      setVoiceError(String(err));
      setVoiceSessionActive(false);
      setVoiceVisualState("idle");
    }
  }, [voiceLocale]);

  const handlePauseResumeVoice = useCallback(async () => {
    if (!voiceSessionActive) {
      await beginVoiceSession();
      return;
    }
    if (voicePaused) {
      setVoiceError(null);
      setVoicePaused(false);
      await startVoiceListening(voiceLocale).catch((e) =>
        setVoiceError(String(e)),
      );
      setVoiceVisualState("listening");
    } else {
      setVoicePaused(true);
      await stopVoiceSpeaking().catch(() => {});
      await pauseVoiceListening().catch(() => {});
      setVoiceVisualState("paused");
      setAudioLevel(0);
    }
  }, [voiceSessionActive, voicePaused, voiceLocale, beginVoiceSession]);

  const handleEndVoiceSession = useCallback(async () => {
    setVoiceSessionActive(false);
    setVoicePaused(false);
    setVoiceVisualState("idle");
    setAudioLevel(0);
    setWaveform(Array(16).fill(0.1));
    setPartialTranscript("");
    setActiveLiveStatus(null);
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
            if (st.waveform && st.waveform.length > 0) {
              setWaveform(st.waveform);
            }
            if (st.partial_transcript) {
              setPartialTranscript(st.partial_transcript);
            }
          }

          // User finished speaking an utterance -> send automatically to AERA AI!
          if (st.utterance_ready && st.final_transcript.trim() && !isLoadingRef.current) {
            setPartialTranscript(st.final_transcript.trim());
            void sendMessageToAera(st.final_transcript.trim(), {
              speakReply: true,
              responseMode: "quick",
            });
            return;
          }

          // AERA finished speaking -> automatically resume Listening unless paused/ended!
          if (st.speech_finished && voiceSessionRef.current && !voicePausedRef.current && !isLoadingRef.current) {
            setActiveLiveStatus(null);
            setPartialTranscript("");
            setVoiceVisualState("listening");
            void startVoiceListening(voiceLocale).catch(() => {});
            return;
          }

          if (!isLoadingRef.current && !voicePausedRef.current) {
            if (st.state === "listening") setVoiceVisualState("listening");
            else if (st.state === "user_speaking") setVoiceVisualState("user_speaking");
            else if (st.state === "speaking") setVoiceVisualState("speaking");
          }
        })
        .catch(() => {});
    }, 75);

    return () => window.clearInterval(timer);
  }, [voiceSessionActive, voiceLocale, sendMessageToAera]);

  // Press Escape anywhere in Floating Bar (Text, Voice, Notes, or Mini Widget) to save & hide cleanly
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
  }, [convPickerOpen, persistFloatingNote, closeFloatingBar]);

  // Listen to global shortcuts Option+A (text) & Option+Cmd+A (voice) + blur auto-minimize + native Escape
  useEffect(() => {
    let unlistenActivate: (() => void) | null = null;
    let unlistenBlur: (() => void) | null = null;
    let unlistenEscape: (() => void) | null = null;

    void listen<{ mode: "text" | "voice" }>(
      "aera:floating-bar-activate",
      (event) => {
        const next = event.payload?.mode === "voice" ? "voice" : "text";
        ignoreBlurUntilRef.current = Date.now() + 350;
        setIsVisible(true);
        setMiniView("chat");
        setMode(next);
        setLastExpandedMode(next);
        setAppearKey((k) => k + 1);

        if (next === "text") {
          window.setTimeout(() => inputRef.current?.focus(), 60);
        } else if (next === "voice" && !voiceSessionRef.current) {
          void beginVoiceSession();
        }
      },
    ).then((fn) => {
      unlistenActivate = fn;
    });

    void listen("aera:floating-bar-blur", () => {
      if (!isVisibleRef.current || Date.now() < ignoreBlurUntilRef.current) return;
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
      unlistenActivate?.();
      unlistenBlur?.();
      unlistenEscape?.();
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
      window.setTimeout(() => inputRef.current?.focus(), 60);
    } else if (target === "notes" && activeNoteId !== "list") {
      window.setTimeout(() => noteBodyRef.current?.focus(), 60);
    }
  }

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

  function consumeReadyAttachments(): FileRecord[] {
    const ready = pendingAttachments
      .filter((a) => a.status === "ready" && a.file)
      .map((a) => a.file as FileRecord);
    if (ready.length > 0) {
      setPendingAttachments((prev) => {
        prev.forEach((p) => {
          if (p.status === "ready" && p.previewUrl?.startsWith("blob:")) {
            URL.revokeObjectURL(p.previewUrl);
          }
        });
        return prev.filter((p) => p.status !== "ready");
      });
    }
    return ready;
  }

  function handleTextSubmit() {
    const trimmed = input.trim();
    const readyFiles = consumeReadyAttachments();
    if ((!trimmed && readyFiles.length === 0) || isLoading) return;
    setInput("");
    if (autoMinimizeOnSend) {
      setLastExpandedMode("text");
      setMiniView("chat");
      setMode("minimized");
    }
    void sendMessageToAera(trimmed, {
      speakReply: false,
      responseMode: "quick",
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

  function submitMiniInput() {
    const trimmed = miniInput.trim();
    const readyFiles = consumeReadyAttachments();
    if ((!trimmed && readyFiles.length === 0) || isLoading) return;
    setMiniInput("");
    if (miniInputRef.current) {
      miniInputRef.current.style.height = "auto";
    }
    void sendMessageToAera(trimmed, {
      speakReply: false,
      responseMode: "quick",
      attachments: readyFiles,
    });
  }

  function handleMiniSubmit(e: React.FormEvent) {
    e.preventDefault();
    submitMiniInput();
  }

  function handleStopStream() {
    if (activeStreamIdRef.current) {
      void cancelAIStream(activeStreamIdRef.current);
    }
  }

  const hasReadyAttachments = pendingAttachments.some(
    (a) => a.status === "ready" && Boolean(a.file),
  );

  function renderPendingAttachments(compact = false) {
    if (pendingAttachments.length === 0) return null;
    return (
      <div
        className={`flex shrink-0 flex-wrap items-center gap-1.5 ${
          compact ? "pt-0.5" : "border-t border-white/[0.06] bg-white/[0.015] px-3.5 pt-2 pb-1"
        }`}
      >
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
                    ? "border-[rgba(107,156,255,0.4)] bg-[rgba(107,156,255,0.12)]"
                    : "border-[rgba(107,156,255,0.32)] bg-[rgba(22,34,53,0.92)]"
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
                            ? "bg-[rgba(107,156,255,0.22)] text-[#cfe2ff]"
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
                    ? "bg-[rgba(107,156,255,0.2)] font-semibold text-[#eef3fc]"
                    : "text-[#c4d2eb] hover:bg-white/[0.06] hover:text-white"
                }`}
              >
                <span className="truncate">{conv.title}</span>
                {active && <Check size={12} className="shrink-0 text-accent" />}
              </button>
            );
          })
        )}
      </div>
    );
  }

  // --- MODE 4: FLOATING QUICK NOTES (Apple Notes-style right over any app!) ---
  if (mode === "notes") {
    return (
      <div className="flex h-screen w-screen items-end justify-center p-0.5">
        <div
          key={`notes-${appearKey}`}
          className="aera-floating-enter flex h-full w-full flex-col overflow-hidden rounded-[22px] border border-[rgba(122,167,255,0.34)] bg-[rgba(11,18,34,0.96)] backdrop-blur-2xl"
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
                  <div className="grid h-6 w-6 place-items-center rounded-lg bg-[rgba(107,156,255,0.18)] text-[#9fc0ff]">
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
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-[#527ff0] px-2.5 py-1 text-[11px] font-semibold text-white hover:brightness-110"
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
                      ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-accent"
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
                title="Minimize to Mini Widget"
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
                    className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#527ff0] px-3 py-1.5 text-[12px] font-semibold text-white hover:brightness-110"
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
                    className="flex cursor-pointer flex-col gap-1 rounded-[12px] border border-white/[0.08] bg-white/[0.035] px-3 py-2.5 text-left transition-colors hover:border-[rgba(107,156,255,0.4)] hover:bg-white/[0.07]"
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
              />
              <textarea
                ref={noteBodyRef}
                value={noteContent}
                onChange={(e) => setNoteContent(e.target.value)}
                placeholder="Start writing your note..."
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

    return (
      <div className="flex h-screen w-screen items-end justify-end p-0.5">
        <div
          key={`mini-${appearKey}`}
          className="aera-floating-enter flex max-h-full w-full flex-col gap-2 overflow-hidden rounded-[18px] border border-[rgba(122,167,255,0.32)] bg-[rgba(12,19,35,0.96)] px-3.5 py-2.5 backdrop-blur-xl"
        >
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
                    ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.2)] text-white"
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
                    ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.2)] text-white"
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
                  {activeNoteId !== "list" && (
                    <button
                      type="button"
                      onClick={() => setNotePinned((v) => !v)}
                      className={`grid h-6 w-6 cursor-pointer place-items-center rounded-md border transition-colors ${
                        notePinned
                          ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-accent"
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
                    className="inline-flex h-6 cursor-pointer items-center gap-1 rounded-md bg-[#527ff0] px-2 text-[10.5px] font-semibold text-white hover:brightness-110"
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
                        className="inline-flex cursor-pointer items-center gap-1 rounded-lg bg-[#527ff0] px-2.5 py-1 text-[11px] font-semibold text-white hover:brightness-110"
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
                        className="flex cursor-pointer flex-col gap-0.5 rounded-[10px] border border-white/[0.07] bg-white/[0.035] px-2.5 py-2 text-left transition-colors hover:border-[rgba(107,156,255,0.4)] hover:bg-white/[0.07]"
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
                <div className="flex min-h-0 flex-1 flex-col">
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
                    className="w-full border-none bg-transparent p-0 text-[15px] font-bold tracking-[-0.015em] text-[#f1f5fd] outline-none placeholder:text-white/25"
                    autoComplete="off"
                  />
                  <textarea
                    ref={noteBodyRef}
                    value={noteContent}
                    onChange={(e) => setNoteContent(e.target.value)}
                    placeholder="Start writing your note..."
                    className="mt-1.5 min-h-0 w-full flex-1 resize-none border-none bg-transparent p-0 font-sans text-[12.5px] leading-[1.6] text-[#e6ecf8] outline-none placeholder:text-white/25"
                  />
                </div>
              )}
            </div>
          ) : (
            <>
              {/* Mini Scrollable Chat Output Area */}
              {messages.length > 0 && (
                <div
                  ref={miniChatScrollRef}
                  className="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto border-t border-white/[0.07] pt-2 pr-0.5"
                >
                  {messages.slice(-4).map((msg) => {
                    const isUser = msg.role === "user";
                    const isThinking = !isUser && Boolean(msg.isStreaming) && !msg.content;
                    const isWorking = !isUser && Boolean(msg.isStreaming) && Boolean(msg.liveStatus);

                    return (
                      <div
                        key={msg.id}
                        className={`flex max-w-[94%] flex-col gap-0.5 ${
                          isUser ? "self-end" : "self-start"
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
                                    ? "border-[rgba(114,152,255,0.22)] bg-[rgba(83,124,220,0.2)] whitespace-pre-wrap text-[#eef3fc]"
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
                                  <span>{msg.content}</span>
                                </div>
                              ) : (
                                <MarkdownMessage content={stripToolCallTags(msg.content)} />
                              )}
                            </div>
                            {isWorking && (
                              <ThinkingStatus
                                promptText={msg.thinkingPrompt ?? ""}
                                mode="quick"
                                liveStatus={msg.liveStatus}
                                compact
                              />
                            )}
                          </>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}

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
                    setMiniInput(e.target.value);
                    const el = e.currentTarget;
                    el.style.height = "auto";
                    el.style.height = `${Math.min(76, Math.max(32, el.scrollHeight))}px`;
                  }}
                  onKeyDown={(e) => {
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
                        submitMiniInput();
                      }
                    }
                  }}
                  placeholder="Ask Aera quickly... (⌘V file, ⌘↵ newline)"
                  disabled={isLoading}
                  className="max-h-[76px] min-h-[32px] flex-1 resize-none rounded-[10px] border border-white/[0.09] bg-white/[0.045] px-2.5 py-1.5 font-sans text-[12px] leading-[1.45] text-[#edf2fa] outline-none placeholder:text-white/35 focus:border-[#7298ff]"
                />
                {isLoading ? (
                  <button
                    type="button"
                    onClick={handleStopStream}
                    className="grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] bg-[rgba(229,72,77,0.85)] text-white"
                    title="Stop generating"
                  >
                    <Square size={11} fill="currentColor" />
                  </button>
                ) : (
                  <button
                    type="submit"
                    disabled={!miniInput.trim() && !hasReadyAttachments}
                    className="grid h-8 w-8 shrink-0 cursor-pointer place-items-center rounded-[10px] bg-[#527ff0] text-white disabled:opacity-40"
                    title="Send"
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
          className="aera-floating-enter flex w-full flex-col justify-between rounded-[22px] border border-[rgba(122,167,255,0.34)] bg-[rgba(11,18,34,0.96)] p-4 backdrop-blur-2xl"
        >
          {/* Top Bar (draggable) */}
          <div
            onMouseDown={handleDragMouseDown}
            className="flex cursor-grab items-center justify-between gap-2 select-none active:cursor-grabbing"
          >
            <div className="flex items-center gap-1.5">
              <GripVertical size={13} className="shrink-0 text-[#667899]" />
              <span className="inline-flex items-center gap-1.5 rounded-full border border-[rgba(107,156,255,0.35)] bg-[rgba(107,156,255,0.14)] px-2.5 py-0.5 text-[11px] font-semibold text-[#c5d8ff]">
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
                title="Minimize to Mini Widget (keeps voice session active)"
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

          {/* Centerpiece: Hybrid Orb + Real-Time Waveform */}
          <div className="my-4 flex flex-col items-center justify-center gap-2">
            <VoiceOrbWaveform
              state={isLoading ? "processing" : voiceVisualState}
              audioLevel={audioLevel}
              waveform={waveform}
              compact={Boolean(lastVoiceTurn)}
            />

            {/* Live partial speech caption while user is speaking */}
            {partialTranscript && voiceVisualState === "user_speaking" && (
              <p className="m-0 max-w-[340px] truncate text-center text-[12px] text-[#a9c0e6] italic">
                “{partialTranscript}”
              </p>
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
                className="mt-1 cursor-pointer rounded-lg bg-[#527ff0] px-3.5 py-1.5 text-[12px] font-semibold text-white hover:brightness-110"
              >
                Grant Microphone & Speech Access
              </button>
            )}
          </div>

          {/* Transcript + AERA Text Response (shown only after AERA replies — Spek 5.3) */}
          {lastVoiceTurn && (
            <div className="mb-3 max-h-[124px] overflow-y-auto rounded-[14px] border border-white/[0.08] bg-white/[0.035] px-3 py-2.5 text-[12px] leading-[1.55]">
              <div className="mb-1 text-[11px] font-medium text-[#9eb6df]">
                You: <span className="text-[#dce7fa]">{lastVoiceTurn.userText}</span>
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

          {/* Voice Session Controls: Pause / Resume & End Session */}
          <div className="flex items-center justify-center gap-2.5 pt-1">
            <button
              type="button"
              onClick={() => void handlePauseResumeVoice()}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-4 py-1.5 text-[12px] font-semibold transition-colors ${
                voiceSessionActive && !voicePaused
                  ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#edf2fa]"
                  : "border-white/15 bg-white/[0.06] text-[#dce7fa] hover:bg-white/[0.12]"
              }`}
            >
              {!voiceSessionActive ? (
                <>
                  <Mic size={13} />
                  Start Listening
                </>
              ) : voicePaused ? (
                <>
                  <Play size={13} />
                  Resume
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
                End Session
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
        className="aera-floating-enter flex max-h-full w-full flex-col overflow-hidden rounded-[22px] border border-[rgba(122,167,255,0.34)] bg-[rgba(11,18,34,0.96)] backdrop-blur-2xl"
      >
        {/* Compact Header Bar (draggable) */}
        <div
          onMouseDown={handleDragMouseDown}
          className="flex shrink-0 cursor-grab items-center justify-between gap-2 border-b border-white/[0.07] px-3 py-2 select-none active:cursor-grabbing"
        >
          <div className="flex min-w-0 items-center gap-1.5">
            <GripVertical size={13} className="shrink-0 text-[#667899]" />
            <div className="grid h-6 w-6 shrink-0 place-items-center rounded-lg bg-[rgba(107,156,255,0.18)] text-[#9fc0ff]">
              <Sparkles size={13} />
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
                  ? "border-[rgba(107,156,255,0.45)] bg-[rgba(107,156,255,0.18)] text-[#dce9ff]"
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
              title="Minimize to Mini Widget"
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

        {/* Conversation Picker Drawer inside Expanded Text Mode */}
        {convPickerOpen && (
          <div className="border-b border-white/[0.07] px-3.5 py-2">
            {renderConversationPicker(false)}
          </div>
        )}

        {/* Conversation Area ABOVE Input Bar (grows upward, scrollable at max height) */}
        {messages.length > 0 && (
          <div
            ref={chatScrollRef}
            className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-y-auto px-3.5 py-3"
          >
            {messages.map((msg) => {
              const isUser = msg.role === "user";
              const isThinking = !isUser && Boolean(msg.isStreaming) && !msg.content;
              const isWorking = !isUser && Boolean(msg.isStreaming) && Boolean(msg.liveStatus);

              return (
                <div
                  key={msg.id}
                  className={`flex max-w-[92%] flex-col gap-1 ${
                    isUser ? "self-end" : "self-start"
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
                              ? "border-[rgba(114,152,255,0.22)] bg-[rgba(83,124,220,0.2)] whitespace-pre-wrap text-[#eef3fc]"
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
                            <span>{msg.content}</span>
                          </div>
                        ) : (
                          <MarkdownMessage content={stripToolCallTags(msg.content)} />
                        )}
                      </div>
                      {isWorking && (
                        <ThinkingStatus
                          promptText={msg.thinkingPrompt ?? ""}
                          mode="quick"
                          liveStatus={msg.liveStatus}
                          compact
                        />
                      )}
                    </>
                  )}
                </div>
              );
            })}
          </div>
        )}

        {/* Approval Cards in Expanded Text Mode */}
        {(pendingProposals.length > 0 || proposalNotice) && (
          <div className="px-3.5 pt-2 pb-1">{renderPendingProposals(false)}</div>
        )}

        {/* Pasted File Attachment Chips in Expanded Text Mode */}
        {renderPendingAttachments(false)}

        {/* Spotlight-style Input Bar at Bottom */}
        <div className="flex shrink-0 items-end gap-2 border-t border-white/[0.06] bg-white/[0.025] px-3.5 py-2.5">
          <textarea
            ref={inputRef}
            rows={1}
            value={input}
            onPaste={(e) => handlePasteEvent(e, "expanded")}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                handleTextSubmit();
              } else if (e.key === "Escape") {
                e.preventDefault();
                closeFloatingBar();
              }
            }}
            placeholder="Just ask Aera... (⌘V to paste files, Enter to send)"
            disabled={isLoading}
            className="max-h-[96px] min-h-[36px] flex-1 resize-none border-none bg-transparent py-1.5 font-sans text-[13.5px] leading-5 text-[#f1f5fd] outline-none placeholder:text-white/38"
            autoComplete="off"
            spellCheck={false}
          />

          {isLoading ? (
            <button
              type="button"
              onClick={handleStopStream}
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] bg-[rgba(229,72,77,0.88)] text-white hover:bg-[rgba(229,72,77,1)]"
              title="Stop generating"
            >
              <Square size={12} fill="currentColor" />
            </button>
          ) : (
            <button
              type="button"
              onClick={handleTextSubmit}
              disabled={!input.trim() && !hasReadyAttachments}
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] bg-[#527ff0] text-white transition-all hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-40"
              title="Send message"
            >
              <Send size={14} />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
