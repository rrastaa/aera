-- Long-term personal memory storage (separate from conversation history and user preferences)
CREATE TABLE IF NOT EXISTS personal_memories (
    id TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general' CHECK (
        category IN ('personal', 'preferences', 'projects', 'learning', 'goals', 'general')
    ),
    importance INTEGER NOT NULL DEFAULT 3 CHECK (importance BETWEEN 1 AND 5),
    confidence REAL NOT NULL DEFAULT 0.8 CHECK (confidence BETWEEN 0.0 AND 1.0),
    source_conversation_id TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,

    FOREIGN KEY (source_conversation_id)
        REFERENCES conversations(id)
        ON DELETE SET NULL
);

-- Provenance links from memories to conversations or specific messages
CREATE TABLE IF NOT EXISTS memory_sources (
    id TEXT PRIMARY KEY,
    memory_id TEXT NOT NULL,
    source_type TEXT NOT NULL CHECK (source_type IN ('conversation', 'message')),
    source_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,

    FOREIGN KEY (memory_id)
        REFERENCES personal_memories(id)
        ON DELETE CASCADE,

    UNIQUE(memory_id, source_type, source_id)
);

CREATE INDEX IF NOT EXISTS idx_personal_memories_category_updated
ON personal_memories(category, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_personal_memories_importance_updated
ON personal_memories(importance DESC, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_memory_sources_memory_id
ON memory_sources(memory_id);

CREATE INDEX IF NOT EXISTS idx_memory_sources_source
ON memory_sources(source_type, source_id);
