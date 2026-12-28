import { invoke } from "@tauri-apps/api/core";

export type ContextMentionKind =
  | "task"
  | "note"
  | "file"
  | "schedule"
  | "conversation"
  | "quiz"
  | "memory"
  | "smart";

export interface ContextRef {
  kind: ContextMentionKind;
  id: string;
  filter?: string | null;
  label: string;
  subtitle?: string | null;
}

export interface ContextMentionSuggestion {
  kind: ContextMentionKind;
  id: string;
  filter?: string | null;
  label: string;
  subtitle: string;
  badge: string;
}

export interface MentionTriggerMatch {
  startIdx: number;
  endIdx: number;
  kindFilter: ContextMentionKind | null;
  query: string;
}

const SLASH_PREFIX_MAP: Record<string, ContextMentionKind> = {
  "t-": "task",
  "n-": "note",
  "f-": "file",
  "s-": "schedule",
  "c-": "conversation",
  "q-": "quiz",
  "m-": "memory",
};

/**
 * Detects an active `/...` or `@...` context mention token ending at `cursorPos`.
 * Only triggers at start of input or immediately after whitespace.
 */
export function parseContextMentionTrigger(
  text: string,
  cursorPos: number,
): MentionTriggerMatch | null {
  const before = text.slice(0, cursorPos);
  const match = before.match(/(?:^|\s)([/@][^\s]*)$/);
  if (!match) return null;

  const token = match[1];
  const startIdx = before.length - token.length;
  const endIdx = cursorPos;
  const rawBody = token.slice(1); // strip '/' or '@'
  const lowerBody = rawBody.toLowerCase();

  if (token.startsWith("/")) {
    for (const [prefix, kind] of Object.entries(SLASH_PREFIX_MAP)) {
      if (lowerBody.startsWith(prefix)) {
        return {
          startIdx,
          endIdx,
          kindFilter: kind,
          query: rawBody.slice(prefix.length),
        };
      }
    }
  }

  return {
    startIdx,
    endIdx,
    kindFilter: null,
    query: rawBody,
  };
}

export async function searchContextMentions(
  query: string,
  kindFilter?: ContextMentionKind | null,
): Promise<ContextMentionSuggestion[]> {
  return await invoke<ContextMentionSuggestion[]>("search_context_mentions", {
    query,
    kindFilter: kindFilter ?? null,
  });
}

export async function previewContextRef(contextRef: ContextRef): Promise<string> {
  return await invoke<string>("preview_context_ref", { contextRef });
}
