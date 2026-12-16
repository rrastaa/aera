CREATE TABLE IF NOT EXISTS aera_timers (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('timer', 'alarm')),
    label TEXT NOT NULL,
    duration_seconds INTEGER NOT NULL DEFAULT 0,
    remaining_seconds INTEGER NOT NULL DEFAULT 0,
    target_at_ms INTEGER,
    alarm_time_hm TEXT,
    repeat_days TEXT,
    status TEXT NOT NULL DEFAULT 'running' CHECK (status IN ('running', 'paused', 'ringing', 'completed', 'dismissed')),
    sound_name TEXT NOT NULL DEFAULT 'Glass',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_aera_timers_status ON aera_timers (status, target_at_ms);
