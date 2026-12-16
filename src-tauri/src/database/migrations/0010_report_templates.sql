CREATE TABLE IF NOT EXISTS report_templates (
    id TEXT PRIMARY KEY,
    file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT,
    template_format TEXT NOT NULL CHECK (template_format IN ('docx', 'pdf')),
    default_output_format TEXT NOT NULL DEFAULT 'same' CHECK (default_output_format IN ('docx', 'pdf', 'both', 'same')),
    profile_json TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_report_templates_file_id ON report_templates (file_id);
CREATE INDEX IF NOT EXISTS idx_report_templates_updated_at ON report_templates (updated_at DESC);
