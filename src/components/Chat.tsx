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
} from "../services/conversation";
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
  conversationId: string;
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

export default function Chat({ conversationId }: ChatProps) {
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

  // Ref untuk textarea auto-resize dan pembatalan stream
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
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
    isNearBottomRef.current = true;
    setShowScrollToBottom(false);

    async function loadMessages() {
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

  // Menjalankan streaming AI (dengan fallback non-streaming) dan menyimpan respons sekali ke SQLite
  async function streamAndPersistAssistantResponse(
    prompt: string,
    targetMode: AIResponseMode,
  ) {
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
          prompt,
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
        response = await generateAIResponse(prompt, targetMode);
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

      await streamAndPersistAssistantResponse(content, mode);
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
    if (isLoading) return;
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
      await streamAndPersistAssistantResponse(updated.content, targetMode);
    } catch (error) {
      setEditError(String(error));
    } finally {
      setIsLoading(false);
    }
  }

  // Meregenerasi respons asisten dari prompt user sebelumnya
  async function handleRegenerateMessage(assistantMessageId: string) {
    if (isLoading) return;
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
      await streamAndPersistAssistantResponse(target.prompt, targetMode);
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

  // Mengirim pesan saat pengguna menekan Enter (Shift+Enter untuk baris baru)
  function handleKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void handleSend();
    }
  }

  return (
    <div className="chat-layout">
      {/* Area percakapan */}
      <div
        ref={conversationScrollRef}
        className="chat-conversation"
        onScroll={handleConversationScroll}
      >
        {isInitializing ? (
          <div className="chat-empty">
            <div className="chat-empty-icon">
              <Sparkles size={27} />
            </div>
            <p>Loading your conversation...</p>
          </div>
        ) : messages.length === 0 ? (
          <div className="chat-empty">
            <div className="chat-empty-icon">
              <Sparkles size={27} />
            </div>

            <h2>What’s on your mind?</h2>

            <p>
              Ask Aera anything — brainstorm ideas, write code, or organize your day.
            </p>

            <div className="chat-suggestions">
              {[
                "Help me organize my day",
                "Explain SQLite FTS5 indexing with an example",
                "Draft a clean TypeScript utility function",
              ].map((suggestion) => (
                <button
                  key={suggestion}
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
          <div className="chat-message-list">
            {messages.map((message) => {
              const isEditing = editingMessageId === message.id;
              const isCopied = copiedMessageId === message.id;
              const timeLabel = formatMessageTime(message.created_at);

              return (
                <div
                  key={message.id}
                  className={`chat-message ${message.role} ${
                    message.isError ? "error" : ""
                  }`}
                >
                  {message.role === "assistant" && (
                    <div className="chat-avatar" aria-hidden="true">
                      <Sparkles size={15} />
                    </div>
                  )}

                  <div className="chat-message-body">
                    {isEditing ? (
                      <div className="chat-message-edit-box">
                        <textarea
                          className="chat-message-edit-input"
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
                          aria-label="Edit message"
                        />

                        {editError && (
                          <span className="chat-message-edit-error" role="alert">
                            {editError}
                          </span>
                        )}

                        <div className="chat-message-edit-actions">
                          <span className="chat-message-edit-note">
                            Saving replaces subsequent replies and regenerates.
                          </span>
                          <div className="chat-message-edit-buttons">
                            <button
                              type="button"
                              className="chat-message-edit-btn cancel"
                              onClick={cancelEditingMessage}
                              disabled={isLoading}
                            >
                              <X size={13} />
                              Cancel
                            </button>
                            <button
                              type="button"
                              className="chat-message-edit-btn save"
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
                      <div className="chat-message-content">
                        {message.role === "assistant" ? (
                          message.isStreaming && !message.content ? (
                            <div className="chat-thinking" aria-label="Aera is thinking">
                              <span className="chat-thinking-dot" />
                              <span className="chat-thinking-dot" />
                              <span className="chat-thinking-dot" />
                              <span className="chat-thinking-label">Aera is thinking...</span>
                            </div>
                          ) : (
                            <MarkdownMessage content={message.content} />
                          )
                        ) : (
                          message.content
                        )}
                      </div>
                    )}

                    {/* Bilah aksi pesan (tampil saat hover/focus) */}
                    {!isEditing && !message.isStreaming && (
                      <div className="chat-message-actions">
                        {timeLabel && (
                          <span className="chat-message-time">{timeLabel}</span>
                        )}

                        <button
                          type="button"
                          className="chat-message-action-btn"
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
                            className="chat-message-action-btn"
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
                            className="chat-message-action-btn"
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
            className="chat-scroll-bottom-btn"
            onClick={scrollToBottom}
            aria-label="Scroll to bottom"
            title="Scroll to bottom"
          >
            <ArrowDown size={15} />
          </button>
        )}
      </div>

      {/* Area input dan kontrol mode AI */}
      <div className="chat-composer-wrapper">
        <div className="chat-composer">
          <textarea
            ref={textareaRef}
            value={input}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={handleKeyDown}
            placeholder="Message Aera..."
            rows={1}
            disabled={isLoading}
          />

          {isLoading ? (
            <button
              type="button"
              className="chat-send-button stop"
              onClick={handleStopStream}
              aria-label="Stop generating"
              title="Stop generating"
            >
              <Square size={13} fill="currentColor" />
            </button>
          ) : (
            <button
              type="button"
              className="chat-send-button"
              onClick={() => void handleSend()}
              disabled={!input.trim()}
              aria-label="Send message"
            >
              <Send size={15} strokeWidth={2} />
            </button>
          )}
        </div>

        <div className="chat-composer-footer">
          <div className="chat-mode-selector">
            {responseModes.map((item) => {
              const Icon = item.icon;

              return (
                <button
                  key={item.id}
                  className={mode === item.id ? "active" : ""}
                  onClick={() => setMode(item.id)}
                  disabled={isLoading}
                >
                  <Icon size={13} />
                  {item.label}
                </button>
              );
            })}
          </div>

          <span className="chat-hint">
            Enter to send · Shift + Enter for new line
          </span>
        </div>
      </div>
    </div>
  );
}
