-- Full-text search index for conversation titles and message content
CREATE VIRTUAL TABLE IF NOT EXISTS conversation_search_fts USING fts5(
    conversation_id UNINDEXED,
    source_type UNINDEXED,
    message_id UNINDEXED,
    content,
    tokenize = 'unicode61'
);

-- Optimize active vs archived conversation listing
CREATE INDEX IF NOT EXISTS idx_conversations_archived_updated
ON conversations(archived_at, updated_at DESC);

-- Backfill existing conversation titles
INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
SELECT id, 'title', NULL, title
FROM conversations;

-- Backfill existing message contents
INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
SELECT conversation_id, 'message', id, content
FROM messages;

-- Keep FTS index synchronized on conversation insert
CREATE TRIGGER IF NOT EXISTS trg_conversations_fts_insert
AFTER INSERT ON conversations
BEGIN
    INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
    VALUES (NEW.id, 'title', NULL, NEW.title);
END;

-- Keep FTS index synchronized on conversation rename
CREATE TRIGGER IF NOT EXISTS trg_conversations_fts_update
AFTER UPDATE OF title ON conversations
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = OLD.id AND source_type = 'title';

    INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
    VALUES (NEW.id, 'title', NULL, NEW.title);
END;

-- Remove all searchable entries when a conversation is deleted
CREATE TRIGGER IF NOT EXISTS trg_conversations_fts_delete
AFTER DELETE ON conversations
BEGIN
    DELETE FROM conversation_search_fts
    WHERE conversation_id = OLD.id;
END;

-- Keep FTS index synchronized on message insert
CREATE TRIGGER IF NOT EXISTS trg_messages_fts_insert
AFTER INSERT ON messages
BEGIN
    INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
    VALUES (NEW.conversation_id, 'message', NEW.id, NEW.content);
END;

-- Keep FTS index synchronized on message update
CREATE TRIGGER IF NOT EXISTS trg_messages_fts_update
AFTER UPDATE OF content ON messages
BEGIN
    DELETE FROM conversation_search_fts
    WHERE message_id = OLD.id AND source_type = 'message';

    INSERT INTO conversation_search_fts (conversation_id, source_type, message_id, content)
    VALUES (NEW.conversation_id, 'message', NEW.id, NEW.content);
END;

-- Remove message entry when a message is deleted
CREATE TRIGGER IF NOT EXISTS trg_messages_fts_delete
AFTER DELETE ON messages
BEGIN
    DELETE FROM conversation_search_fts
    WHERE message_id = OLD.id AND source_type = 'message';
END;
