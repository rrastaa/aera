import { invoke } from "@tauri-apps/api/core";

export type MemoryCategory =
  | "personal"
  | "preferences"
  | "projects"
  | "learning"
  | "goals"
  | "general";

export interface MemorySource {
  id: string;
  memory_id: string;
  source_type: "conversation" | "message";
  source_id: string;
  created_at: string;
}

export interface PersonalMemory {
  id: string;
  content: string;
  category: MemoryCategory;
  importance: number;
  confidence: number;
  source_conversation_id: string | null;
  created_at: string;
  updated_at: string;
  sources: MemorySource[];
}

export function listMemories(
  category?: MemoryCategory | "all",
  query?: string,
): Promise<PersonalMemory[]> {
  return invoke<PersonalMemory[]>("list_memories", {
    category: category && category !== "all" ? category : null,
    query: query?.trim() ? query.trim() : null,
  });
}

export function getMemory(id: string): Promise<PersonalMemory | null> {
  return invoke<PersonalMemory | null>("get_memory", { id });
}

export function createMemory(
  content: string,
  category: MemoryCategory,
  importance: number,
  confidence: number,
): Promise<PersonalMemory> {
  return invoke<PersonalMemory>("create_memory", {
    content,
    category,
    importance,
    confidence,
  });
}

export function updateMemory(
  id: string,
  content: string,
  category: MemoryCategory,
  importance: number,
  confidence: number,
): Promise<PersonalMemory> {
  return invoke<PersonalMemory>("update_memory", {
    id,
    content,
    category,
    importance,
    confidence,
  });
}

export function deleteMemory(id: string): Promise<void> {
  return invoke<void>("delete_memory", { id });
}
