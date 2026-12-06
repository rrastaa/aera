-- Step 66: AERA Productivity System Data Architecture
-- Native Task Management, Unified Calendar, External Integrations, Sync, Reminders & AI Proposals
-- Note: OAuth tokens and secrets are NEVER stored in SQLite (stored exclusively in EncryptedVaultStore).

-- 1. Projects
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    color TEXT NOT NULL DEFAULT '#6b9cff',
    icon TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_projects_archived_order
ON projects(archived, sort_order ASC, updated_at DESC);

-- 2. Tasks (AERA native task manager - independent of Apple Reminders)
CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT,
    status TEXT NOT NULL DEFAULT 'inbox' CHECK (
        status IN ('inbox', 'todo', 'in_progress', 'done', 'cancelled')
    ),
    priority TEXT NOT NULL DEFAULT 'medium' CHECK (
        priority IN ('low', 'medium', 'high', 'urgent')
    ),
    due_at TEXT,
    start_at TEXT,
    completed_at TEXT,
    estimated_minutes INTEGER CHECK (estimated_minutes IS NULL OR estimated_minutes >= 0),
    actual_minutes INTEGER CHECK (actual_minutes IS NULL OR actual_minutes >= 0),
    category TEXT,
    recurrence_rule TEXT,
    recurrence_timezone TEXT,
    reminder_at TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_tasks_status_archived ON tasks(archived, status, sort_order ASC);
CREATE INDEX IF NOT EXISTS idx_tasks_project ON tasks(project_id, archived, status);
CREATE INDEX IF NOT EXISTS idx_tasks_due_at ON tasks(due_at);
CREATE INDEX IF NOT EXISTS idx_tasks_priority ON tasks(priority, status);
CREATE INDEX IF NOT EXISTS idx_tasks_reminder_at ON tasks(reminder_at);

-- 3. Subtasks
CREATE TABLE IF NOT EXISTS subtasks (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    completed INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_subtasks_task_order ON subtasks(task_id, sort_order ASC);

-- 4. External Connections (metadata only; credentials live in EncryptedVaultStore via credential_ref)
CREATE TABLE IF NOT EXISTS external_connections (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL CHECK (
        provider IN ('apple_calendar', 'google_calendar', 'apple_reminders')
    ),
    account_label TEXT NOT NULL CHECK (length(trim(account_label)) > 0),
    account_email TEXT,
    status TEXT NOT NULL DEFAULT 'disconnected' CHECK (
        status IN ('disconnected', 'connected', 'permission_denied', 'error', 'needs_reauth')
    ),
    credential_ref TEXT,
    last_synced_at TEXT,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_external_connections_provider ON external_connections(provider, status);

-- 5. Native & Unified Calendars
CREATE TABLE IF NOT EXISTS calendars (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    color TEXT NOT NULL DEFAULT '#6b9cff',
    source TEXT NOT NULL DEFAULT 'aera' CHECK (source IN ('aera', 'apple', 'google')),
    timezone TEXT NOT NULL DEFAULT 'UTC',
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    is_visible INTEGER NOT NULL DEFAULT 1 CHECK (is_visible IN (0, 1)),
    is_read_only INTEGER NOT NULL DEFAULT 0 CHECK (is_read_only IN (0, 1)),
    external_connection_id TEXT REFERENCES external_connections(id) ON DELETE SET NULL,
    external_calendar_id TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_calendars_source_visible ON calendars(source, is_visible);
CREATE UNIQUE INDEX IF NOT EXISTS idx_calendars_external_unique
ON calendars(external_connection_id, external_calendar_id)
WHERE external_connection_id IS NOT NULL AND external_calendar_id IS NOT NULL;

-- Seed default native AERA calendar idempotently
INSERT OR IGNORE INTO calendars (
    id, name, description, color, source, timezone, is_default, is_visible, is_read_only
) VALUES (
    'aera-default-calendar',
    'Personal',
    'AERA native personal calendar',
    '#6b9cff',
    'aera',
    'UTC',
    1,
    1,
    0
);

-- 6. Calendar Events (UTC timestamps + explicit timezone + recurrence rule without infinite rows)
CREATE TABLE IF NOT EXISTS calendar_events (
    id TEXT PRIMARY KEY,
    calendar_id TEXT NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT,
    location TEXT,
    start_at TEXT NOT NULL,
    end_at TEXT NOT NULL,
    all_day INTEGER NOT NULL DEFAULT 0 CHECK (all_day IN (0, 1)),
    timezone TEXT NOT NULL DEFAULT 'UTC',
    recurrence_rule TEXT,
    status TEXT NOT NULL DEFAULT 'confirmed' CHECK (
        status IN ('confirmed', 'tentative', 'cancelled')
    ),
    source TEXT NOT NULL DEFAULT 'aera' CHECK (source IN ('aera', 'apple', 'google')),
    is_task_session INTEGER NOT NULL DEFAULT 0 CHECK (is_task_session IN (0, 1)),
    session_completed INTEGER NOT NULL DEFAULT 0 CHECK (session_completed IN (0, 1)),
    external_event_id TEXT,
    external_etag TEXT,
    last_synced_at TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_calendar_events_range ON calendar_events(calendar_id, start_at, end_at);
CREATE INDEX IF NOT EXISTS idx_calendar_events_time ON calendar_events(start_at, end_at);
CREATE INDEX IF NOT EXISTS idx_calendar_events_task ON calendar_events(task_id);
CREATE INDEX IF NOT EXISTS idx_calendar_events_source ON calendar_events(source, status);

-- 7. Scheduled Task Sessions (many sessions per task; completing a session never auto-completes the task)
CREATE TABLE IF NOT EXISTS task_sessions (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    calendar_event_id TEXT NOT NULL REFERENCES calendar_events(id) ON DELETE CASCADE,
    planned_minutes INTEGER NOT NULL CHECK (planned_minutes > 0),
    actual_minutes INTEGER CHECK (actual_minutes IS NULL OR actual_minutes >= 0),
    status TEXT NOT NULL DEFAULT 'scheduled' CHECK (
        status IN ('scheduled', 'in_progress', 'completed', 'skipped')
    ),
    notes TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(calendar_event_id)
);

CREATE INDEX IF NOT EXISTS idx_task_sessions_task ON task_sessions(task_id, status);

-- 8. Selective External Calendar Mappings
CREATE TABLE IF NOT EXISTS external_calendar_mappings (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    external_calendar_id TEXT NOT NULL,
    external_calendar_name TEXT NOT NULL,
    external_color TEXT,
    local_calendar_id TEXT REFERENCES calendars(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    sync_direction TEXT NOT NULL DEFAULT 'import_only' CHECK (
        sync_direction IN ('import_only', 'export_only', 'two_way')
    ),
    sync_token TEXT,
    last_synced_at TEXT,
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(connection_id, external_calendar_id)
);

CREATE INDEX IF NOT EXISTS idx_ext_cal_map_conn_enabled
ON external_calendar_mappings(connection_id, enabled);

-- 9. External Event Mappings (idempotent duplicate prevention)
CREATE TABLE IF NOT EXISTS external_event_mappings (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    mapping_id TEXT NOT NULL REFERENCES external_calendar_mappings(id) ON DELETE CASCADE,
    local_event_id TEXT NOT NULL REFERENCES calendar_events(id) ON DELETE CASCADE,
    external_event_id TEXT NOT NULL,
    external_etag TEXT,
    local_updated_at TEXT NOT NULL,
    external_updated_at TEXT,
    last_synced_at TEXT NOT NULL,
    sync_hash TEXT NOT NULL,
    UNIQUE(connection_id, external_event_id),
    UNIQUE(connection_id, local_event_id)
);

-- 10. External Task Mappings (Apple Reminders optional integration)
CREATE TABLE IF NOT EXISTS external_task_mappings (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    external_list_id TEXT NOT NULL,
    external_list_name TEXT NOT NULL,
    external_task_id TEXT NOT NULL,
    local_task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    sync_direction TEXT NOT NULL DEFAULT 'two_way' CHECK (
        sync_direction IN ('import_only', 'export_only', 'two_way')
    ),
    last_synced_at TEXT NOT NULL,
    external_updated_at TEXT,
    sync_hash TEXT NOT NULL,
    UNIQUE(connection_id, external_task_id),
    UNIQUE(connection_id, local_task_id)
);

CREATE INDEX IF NOT EXISTS idx_ext_task_map_conn ON external_task_mappings(connection_id, external_list_id);

-- 11. Synchronization State
CREATE TABLE IF NOT EXISTS sync_state (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    cursor_token TEXT,
    status TEXT NOT NULL DEFAULT 'idle' CHECK (
        status IN ('idle', 'running', 'succeeded', 'failed')
    ),
    retry_count INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    next_retry_at TEXT,
    last_started_at TEXT,
    last_completed_at TEXT,
    last_error TEXT,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(connection_id, scope)
);

-- 12. Synchronization Queue (bounded retry backoff for outbound operations)
CREATE TABLE IF NOT EXISTS sync_queue (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('event', 'task')),
    entity_id TEXT NOT NULL,
    operation TEXT NOT NULL CHECK (operation IN ('create', 'update', 'delete')),
    payload_json TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts INTEGER NOT NULL DEFAULT 5 CHECK (max_attempts > 0),
    next_attempt_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'processing', 'completed', 'failed')
    ),
    last_error TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_sync_queue_pending
ON sync_queue(status, next_attempt_at ASC);

-- 13. Synchronization Conflicts (requires explicit user resolution)
CREATE TABLE IF NOT EXISTS sync_conflicts (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES external_connections(id) ON DELETE CASCADE,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('event', 'task')),
    local_entity_id TEXT NOT NULL,
    external_entity_id TEXT NOT NULL,
    local_snapshot_json TEXT NOT NULL,
    external_snapshot_json TEXT NOT NULL,
    conflict_reason TEXT NOT NULL,
    resolution_status TEXT NOT NULL DEFAULT 'pending' CHECK (
        resolution_status IN ('pending', 'kept_local', 'kept_external', 'merged', 'dismissed')
    ),
    resolved_at TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_sync_conflicts_status
ON sync_conflicts(resolution_status, created_at DESC);

-- 14. Persistent Reminder & Notification Schedules
CREATE TABLE IF NOT EXISTS reminder_schedules (
    id TEXT PRIMARY KEY,
    entity_type TEXT NOT NULL CHECK (
        entity_type IN ('task_due', 'task_upcoming', 'task_overdue', 'task_reminder', 'session', 'daily_briefing')
    ),
    entity_id TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    scheduled_for TEXT NOT NULL,
    timezone TEXT NOT NULL DEFAULT 'UTC',
    recurrence_rule TEXT,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'delivered', 'cancelled', 'expired')
    ),
    native_identifier TEXT,
    delivered_at TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(entity_type, entity_id, scheduled_for)
);

CREATE INDEX IF NOT EXISTS idx_reminder_schedules_due
ON reminder_schedules(status, scheduled_for ASC);

-- 15. AI Task & Scheduling Proposals (never silently applied; requires explicit user approval)
CREATE TABLE IF NOT EXISTS ai_proposals (
    id TEXT PRIMARY KEY,
    proposal_type TEXT NOT NULL CHECK (
        proposal_type IN ('task_creation', 'task_breakdown', 'schedule_plan', 'reschedule')
    ),
    conversation_id TEXT REFERENCES conversations(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (
        status IN ('pending', 'approved', 'rejected', 'applied', 'failed')
    ),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    reviewed_at TEXT,
    applied_at TEXT,
    result_json TEXT
);

CREATE INDEX IF NOT EXISTS idx_ai_proposals_status
ON ai_proposals(status, created_at DESC);
