use rusqlite::Connection;

const INITIAL_MIGRATION: &str = include_str!("0001_initial.sql");
const SEARCH_FTS_MIGRATION: &str = include_str!("0002_conversation_search_fts.sql");
const PERSONAL_MEMORIES_MIGRATION: &str = include_str!("0003_personal_memories.sql");
const PROVIDER_VARIANTS_MIGRATION: &str = include_str!("0004_provider_variants.sql");
const PRODUCTIVITY_SYSTEM_MIGRATION: &str = include_str!("0005_productivity_system.sql");
const FILE_WORKSPACE_MIGRATION: &str = include_str!("0006_file_workspace.sql");
const TASK_NOTES_MIGRATION: &str = include_str!("0007_task_notes.sql");
const CONVERSATION_ENCRYPTION_MIGRATION: &str = include_str!("0008_conversation_encryption.sql");
const TIMERS_AND_ALARMS_MIGRATION: &str = include_str!("0009_timers_and_alarms.sql");
const REPORT_TEMPLATES_MIGRATION: &str = include_str!("0010_report_templates.sql");

fn apply_migration(
    connection: &mut Connection,
    version: i64,
    name: &str,
    sql: &str,
) -> Result<(), rusqlite::Error> {
    let applied: bool = connection.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM schema_migrations WHERE version = ?1
        )",
        [version],
        |row| row.get(0),
    )?;

    if !applied {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.execute(
            "INSERT INTO schema_migrations (version, name)
             VALUES (?1, ?2)",
            (version, name),
        )?;
        transaction.commit()?;
    }

    Ok(())
}

pub fn run_migrations(connection: &mut Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        ",
    )?;

    apply_migration(connection, 1, "initial_schema", INITIAL_MIGRATION)?;
    apply_migration(
        connection,
        2,
        "conversation_search_fts",
        SEARCH_FTS_MIGRATION,
    )?;
    apply_migration(
        connection,
        3,
        "personal_memories",
        PERSONAL_MEMORIES_MIGRATION,
    )?;
    apply_migration(
        connection,
        4,
        "provider_variants",
        PROVIDER_VARIANTS_MIGRATION,
    )?;
    apply_migration(
        connection,
        5,
        "productivity_system",
        PRODUCTIVITY_SYSTEM_MIGRATION,
    )?;
    apply_migration(connection, 6, "file_workspace", FILE_WORKSPACE_MIGRATION)?;
    apply_migration(connection, 7, "task_notes", TASK_NOTES_MIGRATION)?;
    apply_migration(
        connection,
        8,
        "conversation_encryption",
        CONVERSATION_ENCRYPTION_MIGRATION,
    )?;
    apply_migration(
        connection,
        9,
        "timers_and_alarms",
        TIMERS_AND_ALARMS_MIGRATION,
    )?;
    apply_migration(
        connection,
        10,
        "report_templates",
        REPORT_TEMPLATES_MIGRATION,
    )?;

    Ok(())
}
