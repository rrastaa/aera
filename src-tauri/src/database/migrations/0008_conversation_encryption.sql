ALTER TABLE conversations ADD COLUMN is_locked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN lock_salt TEXT;
ALTER TABLE conversations ADD COLUMN lock_verifier TEXT;
