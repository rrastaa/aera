import { emit, listen } from "@tauri-apps/api/event";

export const PROMPT_DRAFT_PREFIX = "aera:promptDraft:";
export const GLOBAL_DRAFT_KEY = "__global__";
const PROMPT_DRAFT_EVENT = "aera:prompt-draft-changed";

export interface PromptDraftEventPayload {
  conversationId: string;
  text: string;
  sourceId: string;
}

function storageKey(conversationId?: string | null): string {
  const clean = conversationId?.trim();
  return `${PROMPT_DRAFT_PREFIX}${clean && clean.length > 0 ? clean : GLOBAL_DRAFT_KEY}`;
}

export function normalizeDraftConversationKey(conversationId?: string | null): string {
  const clean = conversationId?.trim();
  return clean && clean.length > 0 ? clean : GLOBAL_DRAFT_KEY;
}

export function loadPromptDraft(conversationId?: string | null): string {
  try {
    return window.localStorage.getItem(storageKey(conversationId)) ?? "";
  } catch {
    return "";
  }
}

export function savePromptDraft(
  conversationId: string | null | undefined,
  text: string,
  sourceId: string,
): void {
  const key = storageKey(conversationId);
  try {
    if (text.length === 0) {
      window.localStorage.removeItem(key);
    } else {
      window.localStorage.setItem(key, text);
    }
  } catch {
    // ignore storage errors
  }

  const payload: PromptDraftEventPayload = {
    conversationId: normalizeDraftConversationKey(conversationId),
    text,
    sourceId,
  };
  void emit(PROMPT_DRAFT_EVENT, payload).catch(() => {});
}

export function subscribePromptDrafts(
  onChange: (payload: PromptDraftEventPayload) => void,
): () => void {
  let unlistenTauri: (() => void) | undefined;
  let disposed = false;

  void listen<PromptDraftEventPayload>(PROMPT_DRAFT_EVENT, (event) => {
    if (!disposed && event.payload) {
      onChange(event.payload);
    }
  })
    .then((fn) => {
      if (disposed) fn();
      else unlistenTauri = fn;
    })
    .catch(() => {});

  const onStorage = (e: StorageEvent) => {
    if (!e.key || !e.key.startsWith(PROMPT_DRAFT_PREFIX)) return;
    const convKey = e.key.slice(PROMPT_DRAFT_PREFIX.length) || GLOBAL_DRAFT_KEY;
    onChange({
      conversationId: convKey,
      text: e.newValue ?? "",
      sourceId: "__storage__",
    });
  };
  window.addEventListener("storage", onStorage);

  return () => {
    disposed = true;
    unlistenTauri?.();
    window.removeEventListener("storage", onStorage);
  };
}
