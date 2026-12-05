import { useState, useRef, useEffect } from "react";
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
} from "lucide-react";

import type { AIResponseMode } from "../services/ai";
import {
  cancelAIStream,
  generateAIResponse,
  generateAIResponseStream,
} from "../services/ai";

import {
  createMessage,
  editUserMessage,
  listMessages,
  prepareRegenerateAssistantMessage,
  updateConversationTitle,
  generateConversationTitle,
  type Conversation,
  type ConversationSearchResult,
} from "../services/conversation";
import ConversationPanel from "./ConversationPanel";
import MarkdownMessage from "./MarkdownMessage";

// Pilihan mode respons AI
const responseModes = [
  { id: "quick", label: "Quick", icon: Zap },
  { id: "conversation", label: "Conversation", icon: MessageCircle },
  { id: "deep", label: "Deep", icon: Brain },
] as const;

// Tipe data untuk setiap pesan di UI
interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  created_at: string;
  model?: string | null;
  isStreaming?: boolean;
  isError?: boolean;
}

interface ChatProps {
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
  const [showConversations, setShowConversations] = useState(false);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [isInitializing, setIsInitializing] = useState(true);
  const [input, setInput] = useState("");
  const [mode, setMode] = useState<AIResponseMode>("conversation");
  const [isLoading, setIsLoading] = useState(false);

  // State untuk salin pesan & edit pesan user
  const [copiedMessageId, setCopiedMessageId] = useState<string | null>(null);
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
  const activeStreamIdRef = useRef<string | null>(null);
  const cancelledStreamRef = useRef(false);
  const activeConversationRef = useRef(conversationId);
  activeConversationRef.current = conversationId;

  // Memuat riwayat pesan setiap kali percakapan aktif berubah
  useEffect(() => {
    let cancelled = false;

    setEditingMessageId(null);
    setEditingContent("");
    setEditError("");
    setHistoryIndex(null);
    draftInputRef.current = "";
    isNearBottomRef.current = true;
    setShowScrollToBottom(false);

    async function loadMessages() {
      if (!conversationId) {
        setMessages([]);
        setIsInitializing(false);
        return;
      }

      setIsInitializing(true);
      setMessages([]);

      try {
        const savedMessages = await listMessages(conversationId);

        if (!cancelled) {
          setMessages(
            savedMessages.map((message) => ({
              id: message.id,
              role: message.role as "user" | "assistant",
              content: message.content,
              created_at: message.created_at,
              model: message.model,
            })),
          );
        }
      } catch (error) {
        console.error("Failed to load messages:", error);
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
  }, [conversationId]);

  // Menyesuaikan tinggi textarea secara otomatis sesuai isi
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 160)}px`;
  }, [input]);

  // Scroll otomatis hanya jika pengguna memang berada dekat bagian bawah
  useEffect(() => {
    if (isNearBottomRef.current) {
      bottomRef.current?.scrollIntoView({
        behavior: "smooth",
        block: "end",
      });
    }
  }, [messages, isLoading]);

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

  // Menjalankan streaming AI (dengan fallback non-streaming) menggunakan riwayat percakapan dari SQLite
  async function streamAndPersistAssistantResponse(
    targetMode: AIResponseMode,
  ) {
    if (!conversationId) return;
    const targetConversationId = conversationId;
    const streamId = crypto.randomUUID();
    activeStreamIdRef.current = streamId;
    cancelledStreamRef.current = false;

    let accumulatedContent = "";
    const placeholderId = `stream-${streamId}`;

    setMessages((previous) => [
      ...previous,
      {
        id: placeholderId,
        role: "assistant",
        content: "",
        created_at: new Date().toISOString(),
        isStreaming: true,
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
            setMessages((previous) =>
              previous.map((msg) =>
                msg.id === placeholderId
                  ? { ...msg, content: accumulatedContent }
                  : msg,
              ),
            );
          },
        );
      } catch (streamError) {
        // Jika dibatalkan oleh pengguna atau sudah menerima chunk, jangan fallback
        if (cancelledStreamRef.current || accumulatedContent.length > 0) {
          throw streamError;
        }
        // Fallback ke endpoint non-streaming standar
        response = await generateAIResponse(targetConversationId, targetMode);
      }

      if (activeConversationRef.current !== targetConversationId) return;

      const savedAssistantMessage = await createMessage(
        targetConversationId,
        "assistant",
        response.content,
        response.model,
        targetMode,
      );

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
                isStreaming: false,
              }
            : msg,
        ),
      );
    } catch (error) {
      if (activeConversationRef.current !== targetConversationId) return;

      // Jika stream dibatalkan setelah menerima sebagian teks, simpan teks parsial sekali saja
      if (cancelledStreamRef.current && accumulatedContent.trim().length > 0) {
        try {
          const savedPartial = await createMessage(
            targetConversationId,
            "assistant",
            accumulatedContent,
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
      if (activeStreamIdRef.current === streamId) {
        activeStreamIdRef.current = null;
      }
      cancelledStreamRef.current = false;
    }
  }

  // Mengirim pesan baru dan menyimpannya ke SQLite
  async function handleSend() {
    const content = input.trim();
    if (!conversationId || !content || isLoading) return;

    const isFirstMessage = messages.length === 0;
    setInput("");
    setHistoryIndex(null);
    draftInputRef.current = "";
    setIsLoading(true);
    isNearBottomRef.current = true;

    try {
      const savedUserMessage = await createMessage(
        conversationId,
        "user",
        content,
        null,
        mode,
      );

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
        },
      ]);

      await streamAndPersistAssistantResponse(mode);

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
      await streamAndPersistAssistantResponse(targetMode);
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
      await streamAndPersistAssistantResponse(targetMode);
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

  // Mengirim pesan saat pengguna menekan Enter, serta navigasi history ArrowUp/ArrowDown seperti terminal
  function handleKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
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
      const atStart =
        target.selectionStart === 0 && target.selectionEnd === 0;
      const isSingleLine = !input.includes("\n");
      if (!atStart && !isSingleLine && historyIndex === null) return;

      event.preventDefault();
      if (historyIndex === null) {
        draftInputRef.current = input;
        const nextIdx = userHistory.length - 1;
        setHistoryIndex(nextIdx);
        setInput(userHistory[nextIdx]);
      } else if (historyIndex > 0) {
        const nextIdx = historyIndex - 1;
        setHistoryIndex(nextIdx);
        setInput(userHistory[nextIdx]);
      }
      return;
    }

    if (event.key === "ArrowDown" && historyIndex !== null) {
      const atEnd =
        target.selectionStart === input.length &&
        target.selectionEnd === input.length;
      const isSingleLine = !input.includes("\n");
      if (!atEnd && !isSingleLine) return;

      event.preventDefault();
      if (historyIndex < userHistory.length - 1) {
        const nextIdx = historyIndex + 1;
        setHistoryIndex(nextIdx);
        setInput(userHistory[nextIdx]);
      } else {
        setHistoryIndex(null);
        setInput(draftInputRef.current);
      }
    }
  }

  const activeConversation =
    conversations.find((c) => c.id === conversationId) ??
    archivedConversations.find((c) => c.id === conversationId) ??
    null;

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

      <div className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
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

        {/* Area percakapan */}
        <div
          ref={conversationScrollRef}
          className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain"
          onScroll={handleConversationScroll}
        >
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
              <Sparkles size={27} />
            </div>
            <p className="mt-4 text-[13px] text-[#8998b2]">
              Loading your conversation...
            </p>
          </div>
        ) : messages.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center p-6 text-center">
            <div className="grid h-[58px] w-[58px] place-items-center rounded-[18px] border border-[rgba(120,157,255,0.2)] bg-[rgba(100,143,255,0.12)] text-[#a9c0ff]">
              <Sparkles size={27} />
            </div>

            <h2 className="mt-[22px] mb-2 text-[24px] tracking-[-0.7px]">
              What’s on your mind?
            </h2>

            <p className="text-[13px] text-[#8998b2]">
              Ask Aera anything — brainstorm ideas, write code, or organize your day.
            </p>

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

              return (
                <div
                  key={message.id}
                  className={`group flex max-w-[85%] min-w-0 items-start gap-[11px] ${
                    isUser ? "self-end" : "self-start"
                  }`}
                >
                  {!isUser && (
                    <div
                      className="grid h-[30px] w-[30px] shrink-0 place-items-center rounded-[10px] bg-[rgba(100,143,255,0.13)] text-[#a9c0ff]"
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
                    ) : (
                      <div
                        className={`max-w-full min-w-0 rounded-[14px] border px-[15px] py-3 text-[13px] leading-[1.7] [overflow-wrap:anywhere] ${
                          message.isError
                            ? "border-[rgba(255,90,90,0.35)] bg-[rgba(255,90,90,0.1)] text-[#ffb4b4]"
                            : isUser
                              ? "border-[rgba(114,152,255,0.2)] bg-[rgba(83,124,220,0.16)] whitespace-pre-wrap text-[#e8edf8]"
                              : "border-[#26334d] bg-[#121a2b] text-[#e8edf8]"
                        }`}
                      >
                        {message.role === "assistant" ? (
                          message.isStreaming && !message.content ? (
                            <div
                              className="inline-flex items-center gap-[5px]"
                              aria-label="Aera is thinking"
                            >
                              <span className="h-1.5 w-1.5 animate-chat-pulse rounded-full bg-[#8ab4ff]" />
                              <span className="h-1.5 w-1.5 animate-chat-pulse rounded-full bg-[#8ab4ff] [animation-delay:0.2s]" />
                              <span className="h-1.5 w-1.5 animate-chat-pulse rounded-full bg-[#8ab4ff] [animation-delay:0.4s]" />
                              <span className="ml-1.5 text-[12.5px] text-[#9db0d1]">
                                Aera is thinking...
                              </span>
                            </div>
                          ) : (
                            <MarkdownMessage
                              content={message.content}
                              onSelectOptions={(selectedText) => {
                                setInput(selectedText);
                                textareaRef.current?.focus();
                              }}
                            />
                          )
                        ) : (
                          message.content
                        )}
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
        <div className="flex min-h-16 w-full items-center gap-3 rounded-[20px] border border-white/10 bg-white/[0.045] py-2.5 pr-3 pl-5 focus-within:border-[#7298ff]">
          <textarea
            ref={textareaRef}
            className="m-0 max-h-[140px] min-h-10 w-full min-w-0 flex-1 resize-none overflow-y-auto border-none bg-transparent py-2.5 text-left font-inherit text-[14px] leading-5 text-white shadow-none outline-none placeholder:text-white/40 placeholder:opacity-100"
            value={input}
            onChange={(event) => {
              setInput(event.target.value);
              if (historyIndex !== null) {
                setHistoryIndex(null);
              }
            }}
            onKeyDown={handleKeyDown}
            placeholder="Message Aera..."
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
            <button
              type="button"
              className="grid h-9 w-9 shrink-0 cursor-pointer place-items-center rounded-[11px] border-none bg-[#527ff0] p-0 text-white disabled:cursor-not-allowed disabled:opacity-40"
              onClick={() => void handleSend()}
              disabled={!input.trim()}
              aria-label="Send message"
            >
              <Send size={15} strokeWidth={2} />
            </button>
          )}
        </div>

        <div className="mt-3 flex items-center justify-between gap-3 max-[650px]:flex-col max-[650px]:items-start">
          <div className="flex flex-wrap gap-[5px]">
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
          </div>

          <span className="text-right text-[10px] text-[#71809b] max-[650px]:text-left">
            Enter to send · Shift + Enter for new line
          </span>
        </div>
      </div>
    </div>
    </div>
  );
}
