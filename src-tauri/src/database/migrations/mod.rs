use rusqlite::Connection;

const INITIAL_MIGRATION: &str = include_str!("0001_initial.sql");
const SEARCH_FTS_MIGRATION: &str = include_str!("0002_conversation_search_fts.sql");
const PERSONAL_MEMORIES_MIGRATION: &str = include_str!("0003_personal_memories.sql");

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

    Ok(())
}
