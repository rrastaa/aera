import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronUp, Search, X } from "lucide-react";

export interface SearchableChatMessage {
  id: string;
  role: string;
  content: string;
}

interface UseChatSearchOptions {
  messages: SearchableChatMessage[];
  containerRef: React.RefObject<HTMLDivElement | null>;
  enabled: boolean;
  onJumpToMatch?: () => void;
}

export function useChatSearch({
  messages,
  containerRef,
  enabled,
  onJumpToMatch,
}: UseChatSearchOptions) {
  const [isOpen, setIsOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [activeMatchIndex, setActiveMatchIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const matchedIds = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const ids: string[] = [];
    for (const msg of messages) {
      if (msg.content.toLowerCase().includes(q)) {
        ids.push(msg.id);
      }
    }
    return ids;
  }, [messages, query]);

  const activeMatchId =
    matchedIds.length > 0
      ? matchedIds[Math.min(activeMatchIndex, matchedIds.length - 1)]
      : null;

  const openSearch = useCallback(() => {
    setIsOpen(true);
    window.requestAnimationFrame(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
  }, []);

  const closeSearch = useCallback(() => {
    setIsOpen(false);
    setQuery("");
    setActiveMatchIndex(0);
  }, []);

  const nextMatch = useCallback(() => {
    if (matchedIds.length === 0) return;
    setActiveMatchIndex((prev) => (prev + 1) % matchedIds.length);
  }, [matchedIds.length]);

  const prevMatch = useCallback(() => {
    if (matchedIds.length === 0) return;
    setActiveMatchIndex((prev) =>
      prev <= 0 ? matchedIds.length - 1 : prev - 1,
    );
  }, [matchedIds.length]);

  // Reset active index when query changes
  useEffect(() => {
    setActiveMatchIndex(matchedIds.length > 0 ? matchedIds.length - 1 : 0);
  }, [query, matchedIds.length]);

  // Global Cmd+F / Ctrl+F listener when this chat surface is active
  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.metaKey || event.ctrlKey) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === "f"
      ) {
        event.preventDefault();
        event.stopPropagation();
        openSearch();
        return;
      }
      if (isOpen && event.key === "Escape") {
        event.preventDefault();
        closeSearch();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [enabled, isOpen, openSearch, closeSearch]);

  // Scroll container to active match
  useEffect(() => {
    if (!isOpen || !activeMatchId || !containerRef.current) return;
    onJumpToMatch?.();
    const container = containerRef.current;
    const escapedId =
      typeof CSS !== "undefined" && typeof CSS.escape === "function"
        ? CSS.escape(activeMatchId)
        : activeMatchId.replace(/"/g, '\\"');
    const target = container.querySelector<HTMLElement>(
      `[data-message-id="${escapedId}"]`,
    );
    if (target) {
      target.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }, [isOpen, activeMatchId, activeMatchIndex, containerRef, onJumpToMatch]);

  const matchedIdSet = useMemo(() => new Set(matchedIds), [matchedIds]);

  return {
    isOpen,
    query,
    setQuery,
    inputRef,
    matchedIds,
    matchedIdSet,
    activeMatchId,
    activeMatchIndex:
      matchedIds.length > 0
        ? Math.min(activeMatchIndex, matchedIds.length - 1)
        : -1,
    openSearch,
    closeSearch,
    nextMatch,
    prevMatch,
  };
}

interface ChatSearchBarProps {
  isOpen: boolean;
  query: string;
  onQueryChange: (val: string) => void;
  inputRef: React.RefObject<HTMLInputElement | null>;
  matchCount: number;
  activeMatchIndex: number;
  onNext: () => void;
  onPrev: () => void;
  onClose: () => void;
  compact?: boolean;
}

export default function ChatSearchBar({
  isOpen,
  query,
  onQueryChange,
  inputRef,
  matchCount,
  activeMatchIndex,
  onNext,
  onPrev,
  onClose,
  compact = false,
}: ChatSearchBarProps) {
  if (!isOpen) return null;

  const counterText =
    query.trim().length === 0
      ? ""
      : matchCount === 0
        ? "0 / 0"
        : `${activeMatchIndex + 1} / ${matchCount}`;

  return (
    <div
      className={`flex items-center gap-1.5 border border-[#2c3f63] bg-[#0e172a]/95 shadow-[0_10px_28px_rgba(2,6,18,0.55)] backdrop-blur-md ${
        compact
          ? "rounded-xl px-2 py-1"
          : "rounded-xl px-2.5 py-1.5"
      }`}
    >
      <Search
        size={compact ? 12 : 14}
        className="shrink-0 text-[#8ca0c4]"
        aria-hidden="true"
      />
      <input
        ref={inputRef}
        type="text"
        value={query}
        onChange={(e) => onQueryChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            if (e.shiftKey) onPrev();
            else onNext();
          } else if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
        }}
        placeholder="Find in chat..."
        aria-label="Find in chat"
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        className={`min-w-0 flex-1 border-none bg-transparent text-[#eef3ff] outline-none placeholder:text-[#6f82a3] ${
          compact ? "w-28 text-[11px]" : "w-48 text-[12px]"
        }`}
      />
      {counterText && (
        <span
          className={`shrink-0 font-mono text-[#9eb2d4] ${
            compact ? "text-[10px]" : "text-[11px]"
          }`}
        >
          {counterText}
        </span>
      )}
      <button
        type="button"
        onClick={onPrev}
        disabled={matchCount === 0}
        className="grid h-6 w-6 shrink-0 cursor-pointer place-items-center rounded-md border-none bg-transparent text-[#b9ceff] hover:bg-white/[0.08] disabled:cursor-default disabled:opacity-35"
        title="Previous match (Shift+Enter)"
        aria-label="Previous match"
      >
        <ChevronUp size={compact ? 13 : 14} />
      </button>
      <button
        type="button"
        onClick={onNext}
        disabled={matchCount === 0}
        className="grid h-6 w-6 shrink-0 cursor-pointer place-items-center rounded-md border-none bg-transparent text-[#b9ceff] hover:bg-white/[0.08] disabled:cursor-default disabled:opacity-35"
        title="Next match (Enter)"
        aria-label="Next match"
      >
        <ChevronDown size={compact ? 13 : 14} />
      </button>
      <button
        type="button"
        onClick={onClose}
        className="grid h-6 w-6 shrink-0 cursor-pointer place-items-center rounded-md border-none bg-transparent text-[#8fa2c4] hover:bg-white/[0.08] hover:text-white"
        title="Close search (Esc)"
        aria-label="Close search"
      >
        <X size={compact ? 13 : 14} />
      </button>
    </div>
  );
}
