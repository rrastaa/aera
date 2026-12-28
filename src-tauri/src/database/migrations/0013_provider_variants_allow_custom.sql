-- Rebuild provider_variants to allow 'custom' in provider_id CHECK constraint while preserving existing rows and base_url
CREATE TABLE provider_variants_new (
    id TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL CHECK (
        provider_id IN ('tokenmurah', 'openai', 'gemini', 'custom')
    ),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    base_url TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO provider_variants_new (id, provider_id, name, description, base_url, enabled, created_at, updated_at)
SELECT id, provider_id, name, description, base_url, enabled, created_at, updated_at
FROM provider_variants;

DROP TABLE provider_variants;
ALTER TABLE provider_variants_new RENAME TO provider_variants;

CREATE INDEX IF NOT EXISTS idx_provider_variants_provider_enabled
ON provider_variants(provider_id, enabled, updated_at DESC);

CREATE UNIQUE INDEX IF NOT EXISTS idx_provider_variants_unique_name
ON provider_variants(provider_id, lower(trim(name)));
