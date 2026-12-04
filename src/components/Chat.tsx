
import { useState, useRef, useEffect } from "react";
import {
    Send,
    Sparkles,
    Zap,
    MessageCircle,
    Brain,
    //   Plus,
} from "lucide-react";

import type { AIResponseMode } from "../services/ai";
import { generateMockAIResponse } from "../services/ai";

import {
    createMessage,
    listMessages,
    updateConversationTitle,
} from "../services/conversation";

// Pilihan mode respons AI
const responseModes = [
    { id: "quick", label: "Quick", icon: Zap },
    { id: "conversation", label: "Conversation", icon: MessageCircle },
    { id: "deep", label: "Deep", icon: Brain },
] as const;



// Tipe data untuk setiap pesan
interface ChatMessage {
    id: string;
    role: "user" | "assistant";
    content: string;
}
// Props yang diterima dari App
interface ChatProps {
    conversationId: string;
}

export default function Chat({ conversationId }: ChatProps) {


    // Menyimpan pesan selama sesi UI
    const [messages, setMessages] = useState<ChatMessage[]>([]);

    // Menandai proses pemuatan riwayat percakapan
    const [isInitializing, setIsInitializing] = useState(true);

    // Menyimpan teks input pengguna
    const [input, setInput] = useState("");

    // Menyimpan mode AI yang dipilih
    const [mode, setMode] = useState<AIResponseMode>("conversation");

    // Menandai ketika Aera sedang memproses pesan
    const [isLoading, setIsLoading] = useState(false);

    // Mengirim pesan ke tampilan chat (belum ke backend)


    // Memuat pesan setiap kali percakapan aktif berubah
    useEffect(() => {
        let cancelled = false;

        async function loadMessages() {
            setIsInitializing(true);
            setMessages([]);

            try {
                // Ambil pesan berdasarkan percakapan yang dipilih
                const savedMessages = await listMessages(conversationId);

                if (!cancelled) {
                    setMessages(
                        savedMessages.map((message) => ({
                            id: message.id,
                            role: message.role as "user" | "assistant",
                            content: message.content,
                        }))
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

        // Mencegah update state setelah effect dibatalkan
        return () => {
            cancelled = true;
        };
    }, [conversationId]);


    // Menandai posisi paling bawah percakapan
    const bottomRef = useRef<HTMLDivElement>(null);

    // Scroll otomatis saat pesan atau loading berubah
    useEffect(() => {
        bottomRef.current?.scrollIntoView({
            behavior: "smooth",
            block: "end",
        });
    }, [messages, isLoading]);

    // Mengirim pesan dan menyimpannya ke SQLite
    async function handleSend() {
        const content = input.trim();

        // Pastikan percakapan tersedia dan pesan tidak kosong
        if (!conversationId || !content || isLoading) return;

        setInput("");
        setIsLoading(true);

        try {
            // 1. Simpan pesan user ke SQLite
            const savedUserMessage = await createMessage(
                conversationId,
                "user",
                content,
                null,
                mode
            );

            // 2. Perbarui judul hanya pada pesan pertama
            if (messages.length === 0) {
                // Ambil maksimal 60 karakter sebagai judul
                const title =
                    content.length > 60
                        ? `${content.slice(0, 57)}...`
                        : content;

                // Simpan judul baru ke SQLite
                await updateConversationTitle(conversationId, title);

                // Beri tahu App bahwa judul percakapan berubah
                window.dispatchEvent(
                    new CustomEvent("conversation-updated")
                );
            }

            // 3. Tampilkan pesan user
            setMessages((previous) => [
                ...previous,
                {
                    id: savedUserMessage.id,
                    role: "user",
                    content: savedUserMessage.content,
                },
            ]);

            // 4. Minta respons dari Mock AI
            const response = await generateMockAIResponse(content, mode);

            // 5. Simpan jawaban Aera ke SQLite
            const savedAssistantMessage = await createMessage(
                conversationId,
                "assistant",
                response.content,
                response.model,
                mode
            );

            // 6. Tampilkan jawaban Aera
            setMessages((previous) => [
                ...previous,
                {
                    id: savedAssistantMessage.id,
                    role: "assistant",
                    content: savedAssistantMessage.content,
                },
            ]);
        } catch (error) {
            // Tampilkan error jika proses gagal
            const errorMessage: ChatMessage = {
                id: crypto.randomUUID(),
                role: "assistant",
                content: `Sorry, something went wrong: ${String(error)}`,
            };

            setMessages((previous) => [...previous, errorMessage]);
        } finally {
            // Aktifkan kembali input
            setIsLoading(false);
        }
    }






    // Mengirim pesan saat pengguna menekan Enter
    function handleKeyDown(event: React.KeyboardEvent<HTMLTextAreaElement>) {
        if (event.key === "Enter" && !event.shiftKey) {
            event.preventDefault();
            handleSend();
        }
    }

    return (
        <div className="chat-layout">

            {/* Area percakapan */}
            <div className="chat-conversation">
                {isInitializing ? (
                    // Tampilan ketika Aera sedang memuat riwayat
                    <div className="chat-empty">
                        <div className="chat-empty-icon">
                            <Sparkles size={27} />
                        </div>
                        <p>Loading your conversations...</p>
                    </div>
                ) : messages.length === 0 ? (
                    // Tampilan awal ketika belum ada pesan
                    <div className="chat-empty">
                        <div className="chat-empty-icon">
                            <Sparkles size={27} />
                        </div>

                        <h2>What’s on your mind?</h2>

                        <p>
                            Ask Aera anything. Let's figure it out together.
                        </p>

                        <div className="chat-suggestions">
                            {[
                                "Help me organize my day",
                                "Explain something complex",
                                "Give me some fresh ideas",
                            ].map((suggestion) => (
                                <button
                                    key={suggestion}
                                    onClick={() => setInput(suggestion)}
                                >
                                    {suggestion}
                                </button>
                            ))}
                        </div>
                    </div>
                ) : (
                    // Menampilkan seluruh pesan
                    <div className="chat-message-list">
                        {messages.map((message) => (
                            <div
                                key={message.id}
                                className={`chat-message ${message.role}`}
                            >
                                {message.role === "assistant" && (
                                    <div className="chat-avatar">
                                        <Sparkles size={15} />
                                    </div>
                                )}

                                <div className="chat-message-content">
                                    {message.content}
                                </div>
                            </div>
                        ))}
                        {isLoading && (
                            <div className="chat-message assistant">
                                <div className="chat-avatar">
                                    <Sparkles size={15} />
                                </div>

                                <div className="chat-message-content">
                                    Aera is thinking...
                                </div>
                            </div>
                        )}
                        <div ref={bottomRef} />
                    </div>
                )}
            </div>

            {/* Area input dan kontrol mode AI */}
            <div className="chat-composer-wrapper">
                <div className="chat-composer">

                    <textarea
                        value={input}
                        onChange={(event) => setInput(event.target.value)}
                        onKeyDown={handleKeyDown}
                        placeholder="Message Aera..."
                        rows={1}
                    />

                    <button
                        className="chat-send-button"
                        onClick={handleSend}
                        disabled={!input.trim() || isLoading}
                        aria-label="Send message"
                    >
                        <Send size={15} strokeWidth={2} />
                    </button>
                </div>

                <div className="chat-composer-footer">
                    {/* Pemilihan mode respons */}
                    <div className="chat-mode-selector">
                        {responseModes.map((item) => {
                            const Icon = item.icon;

                            return (
                                <button
                                    key={item.id}
                                    className={mode === item.id ? "active" : ""}
                                    onClick={() => setMode(item.id)}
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
