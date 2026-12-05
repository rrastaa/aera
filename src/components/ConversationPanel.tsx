import { useEffect, useRef, useState } from "react";
import {
  Archive,
  ArchiveRestore,
  Check,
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

  return (
    <aside className="chat-conversations-panel" aria-label="Conversations">
      <div className="chat-conversations-header">
        <span className="chat-conversations-title">Conversations</span>
        <div className="chat-conversations-header-actions">
          <button
            type="button"
            className="sidebar-add-button"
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
            className="sidebar-add-button"
            onClick={onClose}
            title="Hide conversations"
            aria-label="Hide conversations"
          >
            <X size={15} />
          </button>
        </div>
      </div>

      <div className="sidebar-search">
        <Search size={13} className="sidebar-search-icon" aria-hidden="true" />
        <input
          type="text"
          className="sidebar-search-input"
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
            className="sidebar-search-clear"
            onClick={() => setSearchQuery("")}
            title="Clear search"
            aria-label="Clear search"
          >
            <X size={12} />
          </button>
        )}
      </div>

      {!isSearchActive && (
        <div className="sidebar-view-tabs" role="tablist" aria-label="Conversation views">
          <button
            type="button"
            role="tab"
            aria-selected={conversationView === "active"}
            className={`sidebar-view-tab ${conversationView === "active" ? "active" : ""}`}
            onClick={() => setConversationView("active")}
          >
            Active
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={conversationView === "archived"}
            className={`sidebar-view-tab ${conversationView === "archived" ? "active" : ""}`}
            onClick={() => setConversationView("archived")}
          >
            Archived
            {archivedConversations.length > 0 && (
              <span className="sidebar-view-count">{archivedConversations.length}</span>
            )}
          </button>
        </div>
      )}

      <div className="chat-conversation-panel-list">
        {isSearchActive && isSearching && searchResults.length === 0 ? (
          <div className="sidebar-conversation-empty">Searching...</div>
        ) : isSearchActive && searchError ? (
          <div className="sidebar-conversation-empty error">{searchError}</div>
        ) : isSearchActive && searchResults.length === 0 ? (
          <div className="sidebar-conversation-empty">No matching conversations.</div>
        ) : !isSearchActive &&
          conversationView === "archived" &&
          archivedConversations.length === 0 ? (
          <div className="sidebar-conversation-empty">No archived conversations.</div>
        ) : !isSearchActive &&
          conversationView === "active" &&
          conversations.length === 0 ? (
          <div className="sidebar-conversation-empty">No conversations yet.</div>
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
                className={`sidebar-conversation-item ${
                  activeConversationId === conversation.id ? "active" : ""
                } ${isEditing ? "editing" : ""}`}
              >
                {isEditing ? (
                  <div className="sidebar-conversation-rename-wrapper">
                    <div className="sidebar-conversation-rename-row">
                      <input
                        ref={renameInputRef}
                        className="sidebar-conversation-rename-input"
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
                        className="sidebar-conversation-rename-btn save"
                        onClick={() => void saveRename(conversation)}
                        disabled={isRenaming}
                        title="Save title"
                        aria-label="Save title"
                      >
                        <Check size={13} />
                      </button>

                      <button
                        type="button"
                        className="sidebar-conversation-rename-btn cancel"
                        onClick={cancelRename}
                        disabled={isRenaming}
                        title="Cancel rename"
                        aria-label="Cancel rename"
                      >
                        <X size={13} />
                      </button>
                    </div>

                    {renameError && (
                      <span className="sidebar-conversation-rename-error" role="alert">
                        {renameError}
                      </span>
                    )}
                  </div>
                ) : (
                  <>
                    <button
                      type="button"
                      className="sidebar-conversation-select"
                      onClick={() => onSelectConversation(conversation.id)}
                      title={conversation.title}
                    >
                      <MessageSquare size={14} className="sidebar-conversation-icon" />
                      <div className="sidebar-conversation-meta">
                        <div className="sidebar-conversation-title-row">
                          <span className="sidebar-conversation-title">
                            {conversation.title}
                          </span>
                          {isSearchActive && isArchived && (
                            <span className="sidebar-conversation-badge">Archived</span>
                          )}
                        </div>
                        {searchItem?.match_source === "message" && searchItem.snippet && (
                          <span className="sidebar-conversation-snippet">
                            {searchItem.snippet}
                          </span>
                        )}
                      </div>
                    </button>

                    <div className="sidebar-conversation-actions">
                      <button
                        type="button"
                        className="sidebar-conversation-edit"
                        onClick={() => startRename(conversation)}
                        title="Rename conversation"
                        aria-label={`Rename ${conversation.title}`}
                      >
                        <Pencil size={13} />
                      </button>

                      {isArchived ? (
                        <button
                          type="button"
                          className="sidebar-conversation-restore"
                          onClick={() => void onRestoreConversation(conversation.id)}
                          title="Restore conversation"
                          aria-label={`Restore ${conversation.title}`}
                        >
                          <ArchiveRestore size={13} />
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="sidebar-conversation-archive"
                          onClick={() => void onArchiveConversation(conversation.id)}
                          title="Archive conversation"
                          aria-label={`Archive ${conversation.title}`}
                        >
                          <Archive size={13} />
                        </button>
                      )}

                      <button
                        type="button"
                        className="sidebar-conversation-delete"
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
