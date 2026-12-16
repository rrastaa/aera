import { useEffect, useRef, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  Check,
  Lock,
  LockOpen,
  MessageSquare,
  Pencil,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";
import type { Conversation, ConversationSearchResult } from "../services/conversation";

interface ConversationPanelProps {
  conversations: Conversation[];
  archivedConversations: Conversation[];
  activeConversationId: string | null;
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
  onClose: () => void;
}

// Panel manajemen percakapan yang terintegrasi di dalam halaman AI Chat
export default function ConversationPanel({
  conversations,
  archivedConversations,
  activeConversationId,
  onNewChat,
  onSelectConversation,
  onDeleteConversation,
  onRenameConversation,
  onArchiveConversation,
  onRestoreConversation,
  onSearchConversations,
  onClose,
}: ConversationPanelProps) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState("");
  const [renameError, setRenameError] = useState("");
  const [isRenaming, setIsRenaming] = useState(false);
  const renameInputRef = useRef<HTMLInputElement | null>(null);

  const [conversationView, setConversationView] = useState<"active" | "archived">("active");
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<ConversationSearchResult[]>([]);
  const [isSearching, setIsSearching] = useState(false);
  const [searchError, setSearchError] = useState("");
  const searchRequestIdRef = useRef(0);
  const onSearchRef = useRef(onSearchConversations);
  onSearchRef.current = onSearchConversations;

  const isSearchActive = searchQuery.trim().length > 0;

  useEffect(() => {
    const trimmed = searchQuery.trim();
    if (!trimmed) {
      searchRequestIdRef.current += 1;
      setSearchResults([]);
      setIsSearching(false);
      setSearchError("");
      return;
    }

    const requestId = ++searchRequestIdRef.current;
    setIsSearching(true);
    setSearchError("");

    const timer = window.setTimeout(async () => {
      try {
        const results = await onSearchRef.current(trimmed);
        if (searchRequestIdRef.current === requestId) {
          setSearchResults(results);
        }
      } catch (error) {
        if (searchRequestIdRef.current === requestId) {
          setSearchError(String(error));
          setSearchResults([]);
        }
      } finally {
        if (searchRequestIdRef.current === requestId) {
          setIsSearching(false);
        }
      }
    }, 200);

    return () => window.clearTimeout(timer);
  }, [searchQuery, conversations, archivedConversations]);

  useEffect(() => {
    if (editingId && renameInputRef.current) {
      renameInputRef.current.focus();
      renameInputRef.current.select();
    }
  }, [editingId]);

  function startRename(conversation: Conversation) {
    setEditingId(conversation.id);
    setEditingTitle(conversation.title);
    setRenameError("");
  }

  function cancelRename() {
    if (isRenaming) return;
    setEditingId(null);
    setEditingTitle("");
    setRenameError("");
  }

  async function saveRename(conversation: Conversation) {
    if (isRenaming) return;

    const trimmedTitle = editingTitle.trim();
    if (!trimmedTitle) {
      setRenameError("Title cannot be empty.");
      renameInputRef.current?.focus();
      return;
    }

    const boundedTitle = trimmedTitle.slice(0, 60);
    if (boundedTitle === conversation.title) {
      cancelRename();
      return;
    }

    setIsRenaming(true);
    setRenameError("");

    try {
      await onRenameConversation(conversation.id, boundedTitle);
      setEditingId(null);
      setEditingTitle("");
    } catch (error) {
      setRenameError(String(error));
    } finally {
      setIsRenaming(false);
    }
  }

  const displayedList = isSearchActive
    ? searchResults
    : conversationView === "archived"
      ? archivedConversations
      : conversations;

  const headerBtnClasses =
    "flex h-[26px] w-[26px] cursor-pointer items-center justify-center rounded-[7px] border-none bg-transparent text-text-secondary transition-all duration-200 hover:bg-white/[0.08] hover:text-text";

  return (
    <aside
      className="flex w-[272px] min-w-[272px] flex-col overflow-hidden rounded-2xl border border-[rgba(155,190,255,0.14)] bg-[rgba(16,25,45,0.85)] px-3 py-[14px] shadow-[0_16px_36px_rgba(3,7,18,0.35)]"
      aria-label="Conversations"
    >
      <div className="flex items-center justify-between px-1 pb-2.5">
        <span className="text-[12px] font-bold tracking-[0.06em] text-text-secondary uppercase">
          Conversations
        </span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            className={headerBtnClasses}
            onClick={() => {
              setConversationView("active");
              setSearchQuery("");
              onNewChat();
            }}
            title="New Chat"
            aria-label="New Chat"
          >
            <Plus size={15} />
          </button>
          <button
            type="button"
            className={headerBtnClasses}
            onClick={onClose}
            title="Hide conversations"
            aria-label="Hide conversations"
          >
            <X size={15} />
          </button>
        </div>
      </div>

      <div className="relative mb-2 flex items-center">
        <Search
          size={13}
          className="pointer-events-none absolute left-[9px] text-text-secondary"
          aria-hidden="true"
        />
        <input
          type="text"
          className="w-full rounded-lg border border-white/[0.08] bg-white/[0.04] py-1.5 pr-[26px] pl-7 font-inherit text-[12px] text-text transition-[border-color,background-color] duration-200 outline-none placeholder:text-text-secondary placeholder:opacity-70 focus:border-[rgba(110,160,255,0.65)] focus:bg-white/[0.06]"
          value={searchQuery}
          onChange={(event) => setSearchQuery(event.target.value)}
          placeholder="Search conversations..."
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          aria-label="Search conversations"
        />
        {searchQuery && (
          <button
            type="button"
            className="absolute right-1.5 flex h-[18px] w-[18px] cursor-pointer items-center justify-center rounded border-none bg-white/[0.08] text-text-secondary hover:bg-white/[0.14] hover:text-text"
            onClick={() => setSearchQuery("")}
            title="Clear search"
            aria-label="Clear search"
          >
            <X size={12} />
          </button>
        )}
      </div>

      {!isSearchActive && (
        <div
          className="mb-2 grid grid-cols-2 gap-1 rounded-lg border border-white/[0.06] bg-white/[0.03] p-[3px]"
          role="tablist"
          aria-label="Conversation views"
        >
          <button
            type="button"
            role="tab"
            aria-selected={conversationView === "active"}
            className={`flex cursor-pointer items-center justify-center gap-[5px] rounded-[6px] border-none px-2 py-1 text-[11px] font-medium transition-all duration-200 ${
              conversationView === "active"
                ? "bg-[rgba(110,160,255,0.16)] text-text"
                : "bg-transparent text-text-secondary"
            }`}
            onClick={() => setConversationView("active")}
          >
            Active
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={conversationView === "archived"}
            className={`flex cursor-pointer items-center justify-center gap-[5px] rounded-[6px] border-none px-2 py-1 text-[11px] font-medium transition-all duration-200 ${
              conversationView === "archived"
                ? "bg-[rgba(110,160,255,0.16)] text-text"
                : "bg-transparent text-text-secondary"
            }`}
            onClick={() => setConversationView("archived")}
          >
            Archived
            {archivedConversations.length > 0 && (
              <span className="rounded-full bg-white/10 px-[5px] text-[10px]">
                {archivedConversations.length}
              </span>
            )}
          </button>
        </div>
      )}

      <div className="scrollbar-transparent flex min-h-0 flex-1 flex-col gap-[3px] overflow-y-auto">
        {isSearchActive && isSearching && searchResults.length === 0 ? (
          <div className="px-2.5 py-3 text-center text-[12px] text-text-secondary opacity-80">
            Searching...
          </div>
        ) : isSearchActive && searchError ? (
          <div className="px-2.5 py-3 text-center text-[12px] text-[#ff8a8a] opacity-100">
            {searchError}
          </div>
        ) : isSearchActive && searchResults.length === 0 ? (
          <div className="px-2.5 py-3 text-center text-[12px] text-text-secondary opacity-80">
            No matching conversations.
          </div>
        ) : !isSearchActive &&
          conversationView === "archived" &&
          archivedConversations.length === 0 ? (
          <div className="px-2.5 py-3 text-center text-[12px] text-text-secondary opacity-80">
            No archived conversations.
          </div>
        ) : !isSearchActive &&
          conversationView === "active" &&
          conversations.length === 0 ? (
          <div className="px-2.5 py-3 text-center text-[12px] text-text-secondary opacity-80">
            No conversations yet.
          </div>
        ) : (
          displayedList.map((conversation) => {
            const isEditing = editingId === conversation.id;
            const isArchived = conversation.archived_at !== null;
            const searchItem =
              isSearchActive && "match_source" in conversation
                ? (conversation as ConversationSearchResult)
                : null;

            return (
              <div
                key={conversation.id}
                className={`group flex w-full min-w-0 items-center rounded-lg transition-colors duration-200 ${
                  isEditing
                    ? "bg-[rgba(110,160,255,0.08)] px-2 py-1.5"
                    : activeConversationId === conversation.id
                      ? "bg-[rgba(110,160,255,0.12)] text-text"
                      : "bg-transparent text-text-secondary hover:bg-white/[0.05]"
                }`}
              >
                {isEditing ? (
                  <div className="flex w-full min-w-0 flex-col gap-1">
                    <div className="flex w-full min-w-0 items-center gap-1">
                      <input
                        ref={renameInputRef}
                        className="min-w-0 flex-1 rounded-[6px] border border-[rgba(110,160,255,0.35)] bg-[rgba(10,15,28,0.72)] px-2 py-[5px] font-inherit text-[12px] text-text transition-[border-color,box-shadow] duration-200 outline-none focus:border-[rgba(110,160,255,0.75)] focus:shadow-[0_0_0_2px_rgba(110,160,255,0.15)]"
                        type="text"
                        value={editingTitle}
                        maxLength={60}
                        disabled={isRenaming}
                        autoComplete="off"
                        autoCorrect="off"
                        autoCapitalize="off"
                        spellCheck={false}
                        aria-label={`Rename ${conversation.title}`}
                        onChange={(event) => {
                          setEditingTitle(event.target.value);
                          if (renameError) setRenameError("");
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") {
                            event.preventDefault();
                            void saveRename(conversation);
                          } else if (event.key === "Escape") {
                            event.preventDefault();
                            cancelRename();
                          }
                        }}
                      />

                      <button
                        type="button"
                        className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[6px] border-none bg-white/[0.06] text-text-secondary transition-all duration-200 hover:bg-[rgba(110,160,255,0.22)] hover:text-[#9ec2ff] disabled:cursor-not-allowed disabled:opacity-50"
                        onClick={() => void saveRename(conversation)}
                        disabled={isRenaming}
                        title="Save title"
                        aria-label="Save title"
                      >
                        <Check size={13} />
                      </button>

                      <button
                        type="button"
                        className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[6px] border-none bg-white/[0.06] text-text-secondary transition-all duration-200 hover:bg-[rgba(255,90,90,0.15)] hover:text-[#ff8a8a] disabled:cursor-not-allowed disabled:opacity-50"
                        onClick={cancelRename}
                        disabled={isRenaming}
                        title="Cancel rename"
                        aria-label="Cancel rename"
                      >
                        <X size={13} />
                      </button>
                    </div>

                    {renameError && (
                      <span
                        className="pl-0.5 text-[11px] text-[#ff8a8a]"
                        role="alert"
                      >
                        {renameError}
                      </span>
                    )}
                  </div>
                ) : (
                  <>
                    <button
                      type="button"
                      className="flex min-w-0 flex-1 cursor-pointer items-center gap-[9px] border-none bg-transparent px-2.5 py-2 text-left text-inherit"
                      onClick={() => onSelectConversation(conversation.id)}
                      title={conversation.title}
                    >
                      {conversation.is_locked ? (
                        conversation.is_unlocked ? (
                          <LockOpen
                            size={14}
                            className="shrink-0 text-[#5de6b2]"
                            aria-label="Unlocked in this session"
                          />
                        ) : (
                          <Lock
                            size={14}
                            className="shrink-0 text-[#f5c26b]"
                            aria-label="Locked conversation"
                          />
                        )
                      ) : (
                        <MessageSquare size={14} className="shrink-0" />
                      )}
                      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <div className="flex min-w-0 items-center gap-1.5">
                          <span className="truncate text-[12px]">
                            {conversation.title}
                          </span>
                          {isSearchActive && isArchived && (
                            <span className="shrink-0 rounded-full bg-[rgba(110,160,255,0.16)] px-1.5 py-[1px] text-[10px] font-medium text-[#9ec2ff]">
                              Archived
                            </span>
                          )}
                        </div>
                        {searchItem?.match_source === "message" && searchItem.snippet && (
                          <span className="truncate text-[11px] text-text-secondary opacity-78">
                            {searchItem.snippet}
                          </span>
                        )}
                      </div>
                    </button>

                    <div className="mr-[5px] hidden shrink-0 items-center gap-0.5 group-focus-within:flex group-hover:flex">
                      <button
                        type="button"
                        className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-[6px] border-none bg-transparent text-text-secondary transition-all duration-200 hover:bg-[rgba(110,160,255,0.16)] hover:text-[#8ab4ff]"
                        onClick={() => startRename(conversation)}
                        title="Rename conversation"
                        aria-label={`Rename ${conversation.title}`}
                      >
                        <Pencil size={13} />
                      </button>

                      {isArchived ? (
                        <button
                          type="button"
                          className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-[6px] border-none bg-transparent text-text-secondary transition-all duration-200 hover:bg-[rgba(110,160,255,0.16)] hover:text-[#8ab4ff]"
                          onClick={() => void onRestoreConversation(conversation.id)}
                          title="Restore conversation"
                          aria-label={`Restore ${conversation.title}`}
                        >
                          <ArchiveRestore size={13} />
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-[6px] border-none bg-transparent text-text-secondary transition-all duration-200 hover:bg-[rgba(110,160,255,0.16)] hover:text-[#8ab4ff]"
                          onClick={() => void onArchiveConversation(conversation.id)}
                          title="Archive conversation"
                          aria-label={`Archive ${conversation.title}`}
                        >
                          <Archive size={13} />
                        </button>
                      )}

                      <button
                        type="button"
                        className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-[6px] border-none bg-transparent text-text-secondary transition-all duration-200 hover:bg-[rgba(255,90,90,0.12)] hover:text-[#ff7777]"
                        onClick={() =>
                          onDeleteConversation({
                            id: conversation.id,
                            title: conversation.title,
                            isArchived,
                          })
                        }
                        title={isArchived ? "Delete permanently" : "Delete conversation"}
                        aria-label={`Delete ${conversation.title}`}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </>
                )}
              </div>
            );
          })
        )}
      </div>
    </aside>
  );
}
