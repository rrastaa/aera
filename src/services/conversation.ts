
import { invoke } from "@tauri-apps/api/core";

export interface Conversation {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  archived_at: string | null;
  is_locked?: boolean;
  is_unlocked?: boolean;
}

export interface ConversationSearchResult extends Conversation {
  match_source: "title" | "message";
  snippet: string | null;
}

export interface Message {
  id: string;
  conversation_id: string;
  role: string;
  content: string;
  model: string | null;
  mode: string | null;
  token_count: number | null;
  created_at: string;
  context_refs_json?: string | null;
}

export function createConversation(title: string) {
  return invoke<Conversation>("create_conversation", { title });
}

export function listConversations() {
  return invoke<Conversation[]>("list_conversations");
}

export function createMessage(
  conversationId: string,
  role: string,
  content: string,
  model: string | null = null,
  mode: string | null = null,
  contextRefsJson: string | null = null,
) {
  return invoke<Message>("create_message", {
    conversationId,
    role,
    content,
    model,
    mode,
    contextRefsJson,
  });
}

export function listMessages(conversationId: string) {
  return invoke<Message[]>("list_messages", {
    conversationId,
  });
}

export interface RegenerateTarget {
  prompt: string;
  mode: string | null;
}

export function editUserMessage(
  conversationId: string,
  messageId: string,
  content: string,
) {
  return invoke<Message>("edit_user_message", {
    conversationId,
    messageId,
    content,
  });
}

export function prepareRegenerateAssistantMessage(
  conversationId: string,
  assistantMessageId: string,
) {
  return invoke<RegenerateTarget>("prepare_regenerate_assistant_message", {
    conversationId,
    assistantMessageId,
  });
}

// Menghapus percakapan berdasarkan ID
export async function deleteConversation(
  conversationId: string
): Promise<void> {
  // Memanggil Tauri Command untuk menghapus percakapan
  return await invoke("delete_conversation", {
    conversationId,
  });
}

// Memperbarui judul percakapan melalui Rust
export async function updateConversationTitle(
  conversationId: string,
  title: string
): Promise<void> {
  return await invoke("update_conversation_title", {
    conversationId,
    title,
  });
}

// Mencari percakapan berdasarkan judul dan isi pesan
export function searchConversations(query: string, limit?: number) {
  return invoke<ConversationSearchResult[]>("search_conversations", {
    query,
    limit,
  });
}

// Mengarsipkan percakapan tanpa menghapus data
export async function archiveConversation(
  conversationId: string
): Promise<void> {
  return await invoke("archive_conversation", {
    conversationId,
  });
}

// Memulihkan percakapan yang diarsipkan
export async function restoreConversation(
  conversationId: string
): Promise<void> {
  return await invoke("restore_conversation", {
    conversationId,
  });
}

// Menghasilkan judul ringkas otomatis (2–5 kata) untuk percakapan menggunakan AI
export async function generateConversationTitle(
  conversationId: string
): Promise<string> {
  return await invoke("generate_conversation_title", {
    conversationId,
  });
}

// Merapikan judul percakapan lama yang masih berupa kalimat mentah di background
export async function summarizeExistingConversationTitles(): Promise<number> {
  return await invoke("summarize_existing_conversation_titles");
}

// Mengambil daftar percakapan yang diarsipkan
export function listArchivedConversations() {
  return invoke<Conversation[]>("list_archived_conversations");
}

// Mengunci percakapan dengan password khusus (enkripsi ulang pesan dengan kunci turunan PBKDF2)
export function lockConversation(conversationId: string, password: string) {
  return invoke<void>("lock_conversation", {
    conversationId,
    password,
  });
}

// Membuka percakapan terkunci ke RAM sesi aktif (terkunci kembali saat relock / restart AERA)
export function unlockConversation(conversationId: string, password: string) {
  return invoke<void>("unlock_conversation", {
    conversationId,
    password,
  });
}

// Mengunci ulang percakapan yang sedang terbuka di RAM tanpa menghapus proteksi password
export function relockConversation(conversationId: string) {
  return invoke<void>("relock_conversation", {
    conversationId,
  });
}

// Menghapus kunci password secara permanen (kembali ke enkripsi database lokal otomatis)
export function removeConversationLock(conversationId: string, password: string) {
  return invoke<void>("remove_conversation_lock", {
    conversationId,
    password,
  });
}
