-- ============================================================
-- Migration 0007: Task Notes Workspace
-- ============================================================

CREATE TABLE IF NOT EXISTS task_notes (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    content TEXT NOT NULL DEFAULT '',
    project_id TEXT NULL REFERENCES projects(id) ON DELETE SET NULL,
    accent_color TEXT NULL,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_task_notes_order
    ON task_notes (archived, is_pinned DESC, updated_at DESC);

CREATE INDEX IF NOT EXISTS idx_task_notes_project
    ON task_notes (project_id);
