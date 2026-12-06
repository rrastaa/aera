-- Migration v6: AERA Adaptive Multimodal Intelligence & File Workspace
-- Stores metadata and relationships only; binary file contents live in app_data_dir/files/.

CREATE TABLE IF NOT EXISTS files (
    id TEXT PRIMARY KEY,
    original_name TEXT NOT NULL,
    display_name TEXT NOT NULL,
    extension TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    category TEXT NOT NULL CHECK (
        category IN ('document', 'spreadsheet', 'presentation', 'image', 'code', 'other')
    ),
    source_kind TEXT NOT NULL CHECK (
        source_kind IN ('uploaded', 'generated')
    ),
    storage_rel_path TEXT NOT NULL UNIQUE,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    sha256 TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ready' CHECK (
        status IN ('uploading', 'processing', 'ready', 'failed')
    ),
    page_count INTEGER,
    sheet_count INTEGER,
    slide_count INTEGER,
    image_width INTEGER,
    image_height INTEGER,
    summary_text TEXT,
    metadata_json TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_files_sha256 ON files(sha256);
CREATE INDEX IF NOT EXISTS idx_files_source_kind ON files(source_kind, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_files_category ON files(category, created_at DESC);

CREATE TABLE IF NOT EXISTS file_conversation_links (
    id TEXT PRIMARY KEY,
    file_id TEXT NOT NULL,
    conversation_id TEXT NOT NULL,
    message_id TEXT,
    link_role TEXT NOT NULL CHECK (
        link_role IN ('attachment', 'generated', 'reference')
    ),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (file_id) REFERENCES files(id) ON DELETE CASCADE,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_file_conv_links_conv
    ON file_conversation_links(conversation_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_file_conv_links_msg
    ON file_conversation_links(message_id);
CREATE INDEX IF NOT EXISTS idx_file_conv_links_file
    ON file_conversation_links(file_id);

CREATE TABLE IF NOT EXISTS file_processing_jobs (
    id TEXT PRIMARY KEY,
    file_id TEXT NOT NULL,
    conversation_id TEXT,
    job_type TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN ('queued', 'running', 'completed', 'failed', 'cancelled')
    ),
    model_used TEXT,
    provider_used TEXT,
    detail_json TEXT,
    error_message TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (file_id) REFERENCES files(id) ON DELETE CASCADE,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_file_proc_jobs_file
    ON file_processing_jobs(file_id, created_at DESC);

CREATE TABLE IF NOT EXISTS file_generation_jobs (
    id TEXT PRIMARY KEY,
    conversation_id TEXT,
    message_id TEXT,
    output_file_id TEXT,
    output_format TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN ('queued', 'running', 'completed', 'failed', 'cancelled')
    ),
    model_used TEXT,
    provider_used TEXT,
    spec_json TEXT,
    validation_summary TEXT,
    error_message TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE SET NULL,
    FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE SET NULL,
    FOREIGN KEY (output_file_id) REFERENCES files(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_file_gen_jobs_conv
    ON file_generation_jobs(conversation_id, created_at DESC);
