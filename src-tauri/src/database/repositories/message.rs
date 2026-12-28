use rusqlite::params;
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;
use crate::security::conversation_crypto;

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
    #[serde(default)]
    pub context_refs_json: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RegenerateTarget {
    pub prompt: String,
    pub mode: Option<String>,
}

pub fn create(
    database: &Database,
    conversation_id: String,
    role: String,
    content: String,
    model: Option<String>,
    mode: Option<String>,
) -> Result<Message, String> {
    create_with_context_refs(database, conversation_id, role, content, model, mode, None)
}

pub fn create_with_context_refs(
    database: &Database,
    conversation_id: String,
    role: String,
    content: String,
    model: Option<String>,
    mode: Option<String>,
    context_refs_json: Option<String>,
) -> Result<Message, String> {
    let is_locked = conversation_crypto::is_conversation_locked_in_db(database, &conversation_id)?;
    let encrypted_content =
        conversation_crypto::encrypt_message_content(is_locked, &conversation_id, &content)?;

    let mut connection = database.connection()?;

    let id = Uuid::new_v4().to_string();

    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            "INSERT INTO messages (
            id, conversation_id, role, content, model, mode, context_refs_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                conversation_id,
                role,
                encrypted_content,
                model,
                mode,
                context_refs_json
            ],
        )
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            "UPDATE conversations
         SET updated_at = CURRENT_TIMESTAMP
         WHERE id = ?1",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    let mut message = transaction
        .query_row(
            "SELECT id, conversation_id, role, content,
                model, mode, token_count, created_at, context_refs_json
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
                    context_refs_json: row.get(8)?,
                })
            },
        )
        .map_err(|error| error.to_string())?;

    transaction.commit().map_err(|error| error.to_string())?;
    message.content = content;

    Ok(message)
}

pub fn list(database: &Database, conversation_id: String) -> Result<Vec<Message>, String> {
    if conversation_crypto::is_conversation_locked_in_db(database, &conversation_id)?
        && !conversation_crypto::is_conversation_unlocked_in_ram(&conversation_id)
    {
        return Err("CONVERSATION_LOCKED".to_string());
    }

    let connection = database.connection()?;

    let mut statement = connection
        .prepare(
            "SELECT id, conversation_id, role, content,
                model, mode, token_count, created_at, context_refs_json
         FROM messages
         WHERE conversation_id = ?1
         ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|error| error.to_string())?;

    let rows = statement
        .query_map([&conversation_id], |row| {
            Ok(Message {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                model: row.get(4)?,
                mode: row.get(5)?,
                token_count: row.get(6)?,
                created_at: row.get(7)?,
                context_refs_json: row.get(8)?,
            })
        })
        .map_err(|error| error.to_string())?;

    let mut out = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    for msg in &mut out {
        msg.content = conversation_crypto::decrypt_message_content(&conversation_id, &msg.content)?;
    }
    Ok(out)
}

// Memperbarui pesan user dan menghapus pesan setelahnya secara transaksional
pub fn update_and_truncate_after(
    database: &Database,
    conversation_id: String,
    message_id: String,
    content: String,
) -> Result<Message, String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("Message content cannot be empty".to_string());
    }

    let mut connection = database.connection()?;
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let (rowid, created_at, role): (i64, String, String) = transaction
        .query_row(
            "SELECT rowid, created_at, role
             FROM messages
             WHERE id = ?1 AND conversation_id = ?2",
            params![message_id, conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| "Message not found in conversation".to_string())?;

    if role != "user" {
        return Err("Only user messages can be edited".to_string());
    }

    let is_locked = conversation_crypto::is_conversation_locked_in_db(database, &conversation_id)?;
    let encrypted_trimmed =
        conversation_crypto::encrypt_message_content(is_locked, &conversation_id, trimmed)?;

    transaction
        .execute(
            "UPDATE messages SET content = ?1 WHERE id = ?2",
            params![encrypted_trimmed, message_id],
        )
        .map_err(|error| error.to_string())?;

    // Hapus pesan-pesan setelahnya agar tidak ada respons asisten yang usang
    transaction
        .execute(
            "DELETE FROM messages
             WHERE conversation_id = ?1
               AND (created_at > ?2 OR (created_at = ?2 AND rowid > ?3))",
            params![conversation_id, created_at, rowid],
        )
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            "UPDATE conversations SET updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    let mut updated = transaction
        .query_row(
            "SELECT id, conversation_id, role, content,
                    model, mode, token_count, created_at, context_refs_json
             FROM messages WHERE id = ?1",
            [&message_id],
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
                    context_refs_json: row.get(8)?,
                })
            },
        )
        .map_err(|error| error.to_string())?;

    transaction.commit().map_err(|error| error.to_string())?;
    updated.content = trimmed.to_string();

    Ok(updated)
}

// Menghapus respons asisten (dan pesan setelahnya) lalu mengembalikan prompt user sebelumnya
pub fn prepare_regenerate(
    database: &Database,
    conversation_id: String,
    assistant_message_id: String,
) -> Result<RegenerateTarget, String> {
    let mut connection = database.connection()?;
    let transaction = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let (rowid, created_at, role): (i64, String, String) = transaction
        .query_row(
            "SELECT rowid, created_at, role
             FROM messages
             WHERE id = ?1 AND conversation_id = ?2",
            params![assistant_message_id, conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| "Assistant message not found in conversation".to_string())?;

    if role != "assistant" {
        return Err("Only assistant messages can be regenerated".to_string());
    }

    let (raw_prompt, mode): (String, Option<String>) = transaction
        .query_row(
            "SELECT content, mode
             FROM messages
             WHERE conversation_id = ?1
               AND role = 'user'
               AND (created_at < ?2 OR (created_at = ?2 AND rowid < ?3))
             ORDER BY created_at DESC, rowid DESC
             LIMIT 1",
            params![conversation_id, created_at, rowid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| "No preceding user prompt found to regenerate".to_string())?;

    let prompt = conversation_crypto::decrypt_message_content(&conversation_id, &raw_prompt)?;

    transaction
        .execute(
            "DELETE FROM messages
             WHERE conversation_id = ?1
               AND (created_at > ?2 OR (created_at = ?2 AND rowid >= ?3))",
            params![conversation_id, created_at, rowid],
        )
        .map_err(|error| error.to_string())?;

    transaction
        .execute(
            "UPDATE conversations SET updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    transaction.commit().map_err(|error| error.to_string())?;

    Ok(RegenerateTarget { prompt, mode })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::conversation;
    use std::path::PathBuf;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_msg_test_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn test_edit_and_regenerate_transactions() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Test Chat".to_string()).unwrap();

        let u1 = create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "First prompt".to_string(),
            None,
            Some("quick".to_string()),
        )
        .unwrap();
        let a1 = create(
            &db,
            conv.id.clone(),
            "assistant".to_string(),
            "First reply".to_string(),
            None,
            Some("quick".to_string()),
        )
        .unwrap();
        let _u2 = create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Second prompt".to_string(),
            None,
            None,
        )
        .unwrap();
        let a2 = create(
            &db,
            conv.id.clone(),
            "assistant".to_string(),
            "Second reply".to_string(),
            None,
            None,
        )
        .unwrap();

        // Prepare regenerate on a2 should remove a2 and return u2's prompt
        let regen = prepare_regenerate(&db, conv.id.clone(), a2.id.clone()).unwrap();
        assert_eq!(regen.prompt, "Second prompt");
        assert_eq!(list(&db, conv.id.clone()).unwrap().len(), 3);

        // Editing u1 should update u1 and remove a1 and u2
        let edited = update_and_truncate_after(
            &db,
            conv.id.clone(),
            u1.id.clone(),
            "Edited first prompt".to_string(),
        )
        .unwrap();
        assert_eq!(edited.content, "Edited first prompt");
        let remaining = list(&db, conv.id.clone()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, u1.id);

        // Cannot edit assistant message
        assert!(
            update_and_truncate_after(&db, conv.id.clone(), a1.id, "Hack".to_string()).is_err()
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
