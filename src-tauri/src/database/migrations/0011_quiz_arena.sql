CREATE TABLE IF NOT EXISTS quiz_sets (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    source_mode TEXT NOT NULL DEFAULT 'strict',
    source_summary TEXT NOT NULL DEFAULT '',
    difficulty TEXT NOT NULL DEFAULT 'medium',
    question_type TEXT NOT NULL DEFAULT 'mcq',
    questions_json TEXT NOT NULL,
    best_score INTEGER NOT NULL DEFAULT 0,
    best_accuracy REAL NOT NULL DEFAULT 0.0,
    play_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS quiz_attempts (
    id TEXT PRIMARY KEY,
    quiz_id TEXT NOT NULL REFERENCES quiz_sets(id) ON DELETE CASCADE,
    score INTEGER NOT NULL,
    correct_count INTEGER NOT NULL,
    total_count INTEGER NOT NULL,
    max_streak INTEGER NOT NULL DEFAULT 0,
    answers_json TEXT NOT NULL DEFAULT '[]',
    completed_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_quiz_sets_updated_at ON quiz_sets(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_quiz_attempts_quiz_id ON quiz_attempts(quiz_id, completed_at DESC);
