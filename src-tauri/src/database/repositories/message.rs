
use rusqlite::params;
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Serialize)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub token_count: Option<i64>,
    pub created_at: String,
}

pub fn create(
    database: &Database,
    conversation_id: String,
    role: String,
    content: String,
    model: Option<String>,
    mode: Option<String>,
) -> Result<Message, String> {
    let mut connection = database.connection()?;

    let id = Uuid::new_v4().to_string();

    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    transaction.execute(
        "INSERT INTO messages (
            id, conversation_id, role, content, model, mode
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            conversation_id,
            role,
            content,
            model,
            mode
        ],
    ).map_err(|error| error.to_string())?;

    transaction.execute(
        "UPDATE conversations
         SET updated_at = CURRENT_TIMESTAMP
         WHERE id = ?1",
        [&conversation_id],
    ).map_err(|error| error.to_string())?;

    let message = transaction.query_row(
        "SELECT id, conversation_id, role, content,
                model, mode, token_count, created_at
         FROM messages WHERE id = ?1",
        [&id],
        |row| {
            Ok(Message {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                model: row.get(4)?,
                mode: row.get(5)?,
                token_count: row.get(6)?,
                created_at: row.get(7)?,
            })
        },
    ).map_err(|error| error.to_string())?;

    transaction.commit()
        .map_err(|error| error.to_string())?;

    Ok(message)
}

pub fn list(
    database: &Database,
    conversation_id: String,
) -> Result<Vec<Message>, String> {
    let connection = database.connection()?;

    let mut statement = connection.prepare(
        "SELECT id, conversation_id, role, content,
                model, mode, token_count, created_at
         FROM messages
         WHERE conversation_id = ?1
         ORDER BY created_at ASC, rowid ASC"
    ).map_err(|error| error.to_string())?;

    let rows = statement.query_map(
        [&conversation_id],
        |row| {
            Ok(Message {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                model: row.get(4)?,
                mode: row.get(5)?,
                token_count: row.get(6)?,
                created_at: row.get(7)?,
            })
        },
    ).map_err(|error| error.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}
