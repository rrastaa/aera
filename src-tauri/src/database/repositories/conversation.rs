use std::collections::HashSet;

use rusqlite::params;
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;
use crate::security::conversation_crypto;

#[derive(Debug, Serialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub archived_at: Option<String>,
    pub is_locked: bool,
    pub is_unlocked: bool,
}

#[derive(Debug, Serialize)]
pub struct ConversationSearchResult {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub archived_at: Option<String>,
    pub match_source: String,
    pub snippet: Option<String>,
}

pub fn create(database: &Database, title: String) -> Result<Conversation, String> {
    let connection = database.connection()?;
    let id = Uuid::new_v4().to_string();

    connection
        .execute(
            "INSERT INTO conversations (id, title)
         VALUES (?1, ?2)",
            params![id, title],
        )
        .map_err(|error| error.to_string())?;

    connection
        .query_row(
            "SELECT id, title, created_at, updated_at, archived_at, COALESCE(is_locked, 0)
         FROM conversations WHERE id = ?1",
            [&id],
            |row| {
                let cid: String = row.get(0)?;
                let is_locked = row.get::<_, i64>(5)? != 0;
                Ok(Conversation {
                    is_unlocked: !is_locked || conversation_crypto::is_conversation_unlocked_in_ram(&cid),
                    id: cid,
                    title: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                    archived_at: row.get(4)?,
                    is_locked,
                })
            },
        )
        .map_err(|error| error.to_string())
}

pub fn list(database: &Database) -> Result<Vec<Conversation>, String> {
    let connection = database.connection()?;

    let mut statement = connection
        .prepare(
            "SELECT id, title, created_at, updated_at, archived_at, COALESCE(is_locked, 0)
         FROM conversations
         WHERE archived_at IS NULL
         ORDER BY updated_at DESC",
        )
        .map_err(|error| error.to_string())?;

    let rows = statement
        .query_map([], |row| {
            let cid: String = row.get(0)?;
            let is_locked = row.get::<_, i64>(5)? != 0;
            Ok(Conversation {
                is_unlocked: !is_locked || conversation_crypto::is_conversation_unlocked_in_ram(&cid),
                id: cid,
                title: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                archived_at: row.get(4)?,
                is_locked,
            })
        })
        .map_err(|error| error.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

// Memperbarui judul percakapan
pub fn update_title(
    database: &Database,
    conversation_id: String,
    title: String,
) -> Result<(), String> {
    // Pastikan judul tidak kosong
    let title = title.trim();

    if title.is_empty() {
        return Err("Conversation title cannot be empty".to_string());
    }

    // Batasi panjang judul agar Sidebar tetap rapi
    let title: String = title.chars().take(60).collect();

    // Simpan judul baru ke SQLite
    let connection = database.connection()?;

    let rows_affected = connection
        .execute(
            "UPDATE conversations SET title = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
            rusqlite::params![title, conversation_id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Conversation not found".to_string());
    }

    Ok(())
}

// Memperbarui judul percakapan lama tanpa mengubah updated_at agar urutan riwayat tetap terjaga
pub fn update_title_preserving_timestamp(
    database: &Database,
    conversation_id: &str,
    title: String,
) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Conversation title cannot be empty".to_string());
    }

    let title: String = title.chars().take(60).collect();
    let connection = database.connection()?;

    let rows_affected = connection
        .execute(
            "UPDATE conversations SET title = ?1 WHERE id = ?2",
            rusqlite::params![title, conversation_id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Conversation not found".to_string());
    }

    Ok(())
}

// Menghapus percakapan berdasarkan ID
pub fn delete(database: &Database, conversation_id: String) -> Result<(), String> {
    // Mengakses koneksi SQLite
    let connection = database.connection()?;

    // Menghapus percakapan
    let rows_affected = connection
        .execute(
            "DELETE FROM conversations WHERE id = ?1",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Conversation not found".to_string());
    }

    Ok(())
}

// Mengarsipkan percakapan tanpa menghapus data
pub fn archive(database: &Database, conversation_id: String) -> Result<(), String> {
    if conversation_id.trim().is_empty() {
        return Err("Conversation ID cannot be empty".to_string());
    }

    let connection = database.connection()?;

    let rows_affected = connection
        .execute(
            "UPDATE conversations
             SET archived_at = CURRENT_TIMESTAMP
             WHERE id = ?1 AND archived_at IS NULL",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Conversation not found or already archived".to_string());
    }

    Ok(())
}

// Mengembalikan percakapan yang diarsipkan ke daftar aktif
pub fn restore(database: &Database, conversation_id: String) -> Result<(), String> {
    if conversation_id.trim().is_empty() {
        return Err("Conversation ID cannot be empty".to_string());
    }

    let connection = database.connection()?;

    let rows_affected = connection
        .execute(
            "UPDATE conversations
             SET archived_at = NULL
             WHERE id = ?1 AND archived_at IS NOT NULL",
            [&conversation_id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Archived conversation not found".to_string());
    }

    Ok(())
}

// Mengambil daftar percakapan yang diarsipkan
pub fn list_archived(database: &Database) -> Result<Vec<Conversation>, String> {
    let connection = database.connection()?;

    let mut statement = connection
        .prepare(
            "SELECT id, title, created_at, updated_at, archived_at, COALESCE(is_locked, 0)
             FROM conversations
             WHERE archived_at IS NOT NULL
             ORDER BY archived_at DESC, updated_at DESC",
        )
        .map_err(|error| error.to_string())?;

    let rows = statement
        .query_map([], |row| {
            let cid: String = row.get(0)?;
            let is_locked = row.get::<_, i64>(5)? != 0;
            Ok(Conversation {
                is_unlocked: !is_locked || conversation_crypto::is_conversation_unlocked_in_ram(&cid),
                id: cid,
                title: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
                archived_at: row.get(4)?,
                is_locked,
            })
        })
        .map_err(|error| error.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

// Membangun query FTS5 dengan prefix wildcard untuk pencarian kata parsial
fn build_fts_query(raw_query: &str) -> Option<String> {
    let tokens: Vec<String> = raw_query
        .split_whitespace()
        .filter_map(|token| {
            let cleaned: String = token
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{cleaned}\"*"))
            }
        })
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

// Mengambil potongan teks singkat di sekitar kata kunci yang cocok
fn extract_snippet(content: &str, query: &str) -> String {
    let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let max_chars = 84;

    if normalized.chars().count() <= max_chars {
        return normalized;
    }

    let lower = normalized.to_lowercase();
    let first_term = query.split_whitespace().next().unwrap_or("").to_lowercase();

    let match_byte_idx = if !first_term.is_empty() {
        lower.find(&first_term).unwrap_or(0)
    } else {
        0
    };

    let match_char_idx = normalized[..match_byte_idx].chars().count();
    let start_char = match_char_idx.saturating_sub(24);
    let snippet_chars: String = normalized
        .chars()
        .skip(start_char)
        .take(max_chars)
        .collect();

    let total_chars = normalized.chars().count();
    let prefix = if start_char > 0 { "…" } else { "" };
    let suffix = if start_char + max_chars < total_chars {
        "…"
    } else {
        ""
    };

    format!("{prefix}{snippet_chars}{suffix}")
}

// Mencari percakapan berdasarkan judul dan isi pesan (FTS5 + fallback LIKE)
pub fn search(
    database: &Database,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<ConversationSearchResult>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let max_results = limit.unwrap_or(30).clamp(1, 50);
    let connection = database.connection()?;

    let mut results: Vec<ConversationSearchResult> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    // 1. Pencarian utama melalui indeks SQLite FTS5
    if let Some(fts_query) = build_fts_query(trimmed) {
        let mut statement = connection
            .prepare(
                "SELECT
                    c.id,
                    c.title,
                    c.created_at,
                    c.updated_at,
                    c.archived_at,
                    f.source_type,
                    f.content
                 FROM conversation_search_fts f
                 INNER JOIN conversations c ON c.id = f.conversation_id
                 WHERE conversation_search_fts MATCH ?1
                 ORDER BY
                    CASE WHEN f.source_type = 'title' THEN 0 ELSE 1 END,
                    bm25(conversation_search_fts),
                    c.updated_at DESC
                 LIMIT ?2",
            )
            .map_err(|error| error.to_string())?;

        // Ambil kandidat lebih banyak agar deduplikasi per percakapan tetap memenuhi limit
        let candidate_limit = (max_results * 4) as i64;
        let rows = statement
            .query_map(params![fts_query, candidate_limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ))
            })
            .map_err(|error| error.to_string())?;

        for row in rows {
            let (id, title, created_at, updated_at, archived_at, source_type, content) =
                row.map_err(|error| error.to_string())?;
            // Skip encrypted message blobs in FTS (decrypted message search runs below)
            if source_type == "message"
                && (content.starts_with(conversation_crypto::APP_ENC_PREFIX)
                    || content.starts_with(conversation_crypto::LOCK_ENC_PREFIX))
            {
                continue;
            }
            if source_type == "message"
                && conversation_crypto::is_conversation_locked_in_db(database, &id).unwrap_or(false)
                && !conversation_crypto::is_conversation_unlocked_in_ram(&id)
            {
                continue;
            }

            if seen_ids.insert(id.clone()) {
                let snippet = if source_type == "message" {
                    Some(extract_snippet(&content, trimmed))
                } else {
                    None
                };

                results.push(ConversationSearchResult {
                    id,
                    title,
                    created_at,
                    updated_at,
                    archived_at,
                    match_source: source_type,
                    snippet,
                });

                if results.len() >= max_results {
                    break;
                }
            }
        }
    }

    // 2. Fallback LIKE berparameter untuk substring di tengah kata atau karakter khusus
    if results.len() < max_results {
        let escaped = trimmed
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let like_pattern = format!("%{escaped}%");
        let remaining = (max_results - results.len()) as i64;

        let mut title_stmt = connection
            .prepare(
                "SELECT id, title, created_at, updated_at, archived_at
                 FROM conversations
                 WHERE title LIKE ?1 ESCAPE '\\'
                 ORDER BY updated_at DESC
                 LIMIT ?2",
            )
            .map_err(|error| error.to_string())?;

        let title_rows = title_stmt
            .query_map(params![like_pattern, (remaining * 2)], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|error| error.to_string())?;

        for row in title_rows {
            if results.len() >= max_results {
                break;
            }
            let (id, title, created_at, updated_at, archived_at) =
                row.map_err(|error| error.to_string())?;
            if seen_ids.insert(id.clone()) {
                results.push(ConversationSearchResult {
                    id,
                    title,
                    created_at,
                    updated_at,
                    archived_at,
                    match_source: "title".to_string(),
                    snippet: None,
                });
            }
        }

        if results.len() < max_results {
            // Encrypted-at-rest message search: decrypts unlocked conversations in memory
            // and completely skips password-locked conversations that are not unlocked in RAM!
            let query_lower = trimmed.to_lowercase();
            let mut msg_stmt = connection
                .prepare(
                    "SELECT c.id, c.title, c.created_at, c.updated_at, c.archived_at, COALESCE(c.is_locked, 0), m.content
                     FROM messages m
                     INNER JOIN conversations c ON c.id = m.conversation_id
                     ORDER BY c.updated_at DESC, m.created_at DESC",
                )
                .map_err(|error| error.to_string())?;

            let msg_rows = msg_stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)? != 0,
                        row.get::<_, String>(6)?,
                    ))
                })
                .map_err(|error| error.to_string())?;

            for row in msg_rows {
                if results.len() >= max_results {
                    break;
                }
                let (id, title, created_at, updated_at, archived_at, is_locked, stored_content) =
                    row.map_err(|error| error.to_string())?;
                if seen_ids.contains(&id) {
                    continue;
                }
                if is_locked && !conversation_crypto::is_conversation_unlocked_in_ram(&id) {
                    continue;
                }
                let Ok(plain) = conversation_crypto::decrypt_message_content(&id, &stored_content)
                else {
                    continue;
                };
                if plain.to_lowercase().contains(&query_lower) && seen_ids.insert(id.clone()) {
                    results.push(ConversationSearchResult {
                        id,
                        title,
                        created_at,
                        updated_at,
                        archived_at,
                        match_source: "message".to_string(),
                        snippet: Some(extract_snippet(&plain, trimmed)),
                    });
                }
            }
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::message;
    use std::path::PathBuf;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_test_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to initialize test database");
        (db, path)
    }

    #[test]
    fn test_search_and_archive_lifecycle() {
        let (db, path) = temp_db();

        // Create conversations and messages
        let conv1 = create(&db, "Rust Architecture".to_string()).unwrap();
        let conv2 = create(&db, "Weekend Trip".to_string()).unwrap();

        message::create(
            &db,
            conv1.id.clone(),
            "user".to_string(),
            "How does SQLite FTS5 indexing work?".to_string(),
            None,
            None,
        )
        .unwrap();

        message::create(
            &db,
            conv2.id.clone(),
            "assistant".to_string(),
            "You should pack a warm jacket for Kyoto.".to_string(),
            None,
            None,
        )
        .unwrap();

        // Empty query returns empty
        assert!(search(&db, "   ".to_string(), None).unwrap().is_empty());

        // Search by title
        let title_hits = search(&db, "Rust".to_string(), None).unwrap();
        assert_eq!(title_hits.len(), 1);
        assert_eq!(title_hits[0].id, conv1.id);
        assert_eq!(title_hits[0].match_source, "title");

        // Search by user message
        let user_hits = search(&db, "FTS5".to_string(), None).unwrap();
        assert_eq!(user_hits.len(), 1);
        assert_eq!(user_hits[0].id, conv1.id);
        assert_eq!(user_hits[0].match_source, "message");
        assert!(user_hits[0].snippet.as_deref().unwrap().contains("FTS5"));

        // Search by assistant response & partial word
        let assistant_hits = search(&db, "Kyo".to_string(), None).unwrap();
        assert_eq!(assistant_hits.len(), 1);
        assert_eq!(assistant_hits[0].id, conv2.id);

        // Rename updates FTS index
        update_title(&db, conv2.id.clone(), "Kyoto Itinerary".to_string()).unwrap();
        let renamed_hits = search(&db, "Itinerary".to_string(), None).unwrap();
        assert_eq!(renamed_hits.len(), 1);
        assert_eq!(renamed_hits[0].id, conv2.id);

        // Archive separates active and archived lists while keeping search working
        archive(&db, conv1.id.clone()).unwrap();
        let active = list(&db).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, conv2.id);

        let archived = list_archived(&db).unwrap();
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].id, conv1.id);
        assert!(archived[0].archived_at.is_some());

        let archived_search = search(&db, "FTS5".to_string(), None).unwrap();
        assert_eq!(archived_search.len(), 1);
        assert!(archived_search[0].archived_at.is_some());

        // Restore returns conversation to active list
        restore(&db, conv1.id.clone()).unwrap();
        assert_eq!(list(&db).unwrap().len(), 2);
        assert!(list_archived(&db).unwrap().is_empty());

        // Delete removes conversation from FTS index
        delete(&db, conv1.id.clone()).unwrap();
        assert!(search(&db, "FTS5".to_string(), None).unwrap().is_empty());

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
