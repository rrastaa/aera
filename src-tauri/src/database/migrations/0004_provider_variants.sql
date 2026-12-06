-- User-defined provider variants (multiple independently managed keys per AI provider)
CREATE TABLE IF NOT EXISTS provider_variants (
    id TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL CHECK (
        provider_id IN ('tokenmurah', 'openai', 'gemini')
    ),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_provider_variants_provider_enabled
ON provider_variants(provider_id, enabled, updated_at DESC);

CREATE UNIQUE INDEX IF NOT EXISTS idx_provider_variants_unique_name
ON provider_variants(provider_id, lower(trim(name)));
