use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryCategory {
    Personal,
    Preferences,
    Projects,
    Learning,
    Goals,
    General,
}

impl MemoryCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Preferences => "preferences",
            Self::Projects => "projects",
            Self::Learning => "learning",
            Self::Goals => "goals",
            Self::General => "general",
        }
    }

    pub fn from_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "personal" => Ok(Self::Personal),
            "preferences" => Ok(Self::Preferences),
            "projects" => Ok(Self::Projects),
            "learning" => Ok(Self::Learning),
            "goals" => Ok(Self::Goals),
            "general" => Ok(Self::General),
            other => Err(format!("Invalid memory category: '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemorySourceType {
    Conversation,
    Message,
}

impl MemorySourceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Message => "message",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySource {
    pub id: String,
    pub memory_id: String,
    pub source_type: String,
    pub source_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMemorySource {
    pub source_type: MemorySourceType,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonalMemory {
    pub id: String,
    pub content: String,
    pub category: String,
    pub importance: i64,
    pub confidence: f64,
    pub source_conversation_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub sources: Vec<MemorySource>,
}

#[derive(Debug, Clone)]
pub struct CreateMemoryInput {
    pub content: String,
    pub category: MemoryCategory,
    pub importance: i64,
    pub confidence: f64,
    pub source_conversation_id: Option<String>,
    pub sources: Vec<NewMemorySource>,
}

#[derive(Debug, Clone)]
pub struct UpdateMemoryInput {
    pub content: String,
    pub category: MemoryCategory,
    pub importance: i64,
    pub confidence: f64,
}

pub fn validate_content(content: &str) -> Result<String, String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("Memory content cannot be empty".to_string());
    }
    let bounded: String = trimmed.chars().take(500).collect();
    Ok(bounded)
}

pub fn validate_importance(importance: i64) -> Result<i64, String> {
    if !(1..=5).contains(&importance) {
        return Err("Memory importance must be between 1 and 5".to_string());
    }
    Ok(importance)
}

pub fn validate_confidence(confidence: f64) -> Result<f64, String> {
    if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
        return Err("Memory confidence must be between 0.0 and 1.0".to_string());
    }
    Ok(confidence)
}

// Menormalkan teks untuk deteksi duplikat memori
fn normalize_text(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fetch_sources_tx(tx: &Transaction<'_>, memory_id: &str) -> Result<Vec<MemorySource>, String> {
    let mut stmt = tx
        .prepare(
            "SELECT id, memory_id, source_type, source_id, created_at
             FROM memory_sources
             WHERE memory_id = ?1
             ORDER BY created_at ASC, rowid ASC",
        )
        .map_err(|error| error.to_string())?;

    let rows = stmt
        .query_map([memory_id], |row| {
            Ok(MemorySource {
                id: row.get(0)?,
                memory_id: row.get(1)?,
                source_type: row.get(2)?,
                source_id: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|error| error.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())
}

fn fetch_memory_tx(tx: &Transaction<'_>, id: &str) -> Result<Option<PersonalMemory>, String> {
    let row = tx
        .query_row(
            "SELECT id, content, category, importance, confidence,
                    source_conversation_id, created_at, updated_at
             FROM personal_memories
             WHERE id = ?1",
            [id],
            |row| {
                Ok(PersonalMemory {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    category: row.get(2)?,
                    importance: row.get(3)?,
                    confidence: row.get(4)?,
                    source_conversation_id: row.get(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                    sources: Vec::new(),
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())?;

    match row {
        Some(mut memory) => {
            memory.sources = fetch_sources_tx(tx, &memory.id)?;
            Ok(Some(memory))
        }
        None => Ok(None),
    }
}

fn insert_sources_tx(
    tx: &Transaction<'_>,
    memory_id: &str,
    sources: &[NewMemorySource],
) -> Result<(), String> {
    for src in sources {
        let source_id = src.source_id.trim();
        if source_id.is_empty() {
            continue;
        }
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT OR IGNORE INTO memory_sources (id, memory_id, source_type, source_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, memory_id, src.source_type.as_str(), source_id],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

// Membuat memori baru atau menggabungkan jika ditemukan duplikat yang sama persis
pub fn create(database: &Database, input: CreateMemoryInput) -> Result<PersonalMemory, String> {
    let content = validate_content(&input.content)?;
    let importance = validate_importance(input.importance)?;
    let confidence = validate_confidence(input.confidence)?;
    let category_str = input.category.as_str();
    let normalized_new = normalize_text(&content);

    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    // Cek apakah memori dengan isi yang sama sudah ada
    let mut duplicate_id: Option<(String, i64, f64)> = None;
    {
        let mut stmt = tx
            .prepare(
                "SELECT id, content, importance, confidence
                 FROM personal_memories
                 WHERE category = ?1",
            )
            .map_err(|error| error.to_string())?;

        let rows = stmt
            .query_map([category_str], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, f64>(3)?,
                ))
            })
            .map_err(|error| error.to_string())?;

        for row in rows {
            let (id, existing_content, existing_imp, existing_conf) =
                row.map_err(|error| error.to_string())?;
            if normalize_text(&existing_content) == normalized_new {
                duplicate_id = Some((id, existing_imp, existing_conf));
                break;
            }
        }
    }

    let memory_id = if let Some((existing_id, existing_imp, existing_conf)) = duplicate_id {
        let merged_importance = existing_imp.max(importance);
        let merged_confidence = existing_conf.max(confidence);

        tx.execute(
            "UPDATE personal_memories
             SET importance = ?1,
                 confidence = ?2,
                 source_conversation_id = COALESCE(source_conversation_id, ?3),
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?4",
            params![
                merged_importance,
                merged_confidence,
                input.source_conversation_id,
                existing_id
            ],
        )
        .map_err(|error| error.to_string())?;

        insert_sources_tx(&tx, &existing_id, &input.sources)?;
        existing_id
    } else {
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO personal_memories (
                id, content, category, importance, confidence, source_conversation_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                content,
                category_str,
                importance,
                confidence,
                input.source_conversation_id
            ],
        )
        .map_err(|error| error.to_string())?;

        insert_sources_tx(&tx, &id, &input.sources)?;
        id
    };

    let saved = fetch_memory_tx(&tx, &memory_id)?
        .ok_or_else(|| "Failed to retrieve saved memory".to_string())?;

    tx.commit().map_err(|error| error.to_string())?;
    Ok(saved)
}

pub fn get_by_id(database: &Database, id: &str) -> Result<Option<PersonalMemory>, String> {
    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;
    let result = fetch_memory_tx(&tx, id)?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(result)
}

pub fn list(
    database: &Database,
    category: Option<MemoryCategory>,
    limit: Option<usize>,
) -> Result<Vec<PersonalMemory>, String> {
    let max_rows = limit.unwrap_or(200).clamp(1, 500) as i64;
    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let mut memories = Vec::new();
    {
        let mut stmt = match &category {
            Some(_) => tx
                .prepare(
                    "SELECT id, content, category, importance, confidence,
                            source_conversation_id, created_at, updated_at
                     FROM personal_memories
                     WHERE category = ?1
                     ORDER BY importance DESC, updated_at DESC, rowid DESC
                     LIMIT ?2",
                )
                .map_err(|error| error.to_string())?,
            None => tx
                .prepare(
                    "SELECT id, content, category, importance, confidence,
                            source_conversation_id, created_at, updated_at
                     FROM personal_memories
                     ORDER BY importance DESC, updated_at DESC, rowid DESC
                     LIMIT ?1",
                )
                .map_err(|error| error.to_string())?,
        };

        let mapper = |row: &rusqlite::Row<'_>| {
            Ok(PersonalMemory {
                id: row.get(0)?,
                content: row.get(1)?,
                category: row.get(2)?,
                importance: row.get(3)?,
                confidence: row.get(4)?,
                source_conversation_id: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                sources: Vec::new(),
            })
        };

        let rows = match &category {
            Some(cat) => stmt
                .query_map(params![cat.as_str(), max_rows], mapper)
                .map_err(|error| error.to_string())?,
            None => stmt
                .query_map(params![max_rows], mapper)
                .map_err(|error| error.to_string())?,
        };

        for row in rows {
            memories.push(row.map_err(|error| error.to_string())?);
        }
    }

    for memory in &mut memories {
        memory.sources = fetch_sources_tx(&tx, &memory.id)?;
    }

    tx.commit().map_err(|error| error.to_string())?;
    Ok(memories)
}

pub fn search(
    database: &Database,
    query: &str,
    category: Option<MemoryCategory>,
    limit: Option<usize>,
) -> Result<Vec<PersonalMemory>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return list(database, category, limit);
    }

    let max_rows = limit.unwrap_or(100).clamp(1, 500) as i64;
    let escaped = trimmed
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("%{escaped}%");

    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let mut memories = Vec::new();
    {
        let mut stmt = match &category {
            Some(_) => tx
                .prepare(
                    "SELECT id, content, category, importance, confidence,
                            source_conversation_id, created_at, updated_at
                     FROM personal_memories
                     WHERE category = ?1 AND content LIKE ?2 ESCAPE '\\'
                     ORDER BY importance DESC, updated_at DESC, rowid DESC
                     LIMIT ?3",
                )
                .map_err(|error| error.to_string())?,
            None => tx
                .prepare(
                    "SELECT id, content, category, importance, confidence,
                            source_conversation_id, created_at, updated_at
                     FROM personal_memories
                     WHERE content LIKE ?1 ESCAPE '\\'
                     ORDER BY importance DESC, updated_at DESC, rowid DESC
                     LIMIT ?2",
                )
                .map_err(|error| error.to_string())?,
        };

        let mapper = |row: &rusqlite::Row<'_>| {
            Ok(PersonalMemory {
                id: row.get(0)?,
                content: row.get(1)?,
                category: row.get(2)?,
                importance: row.get(3)?,
                confidence: row.get(4)?,
                source_conversation_id: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                sources: Vec::new(),
            })
        };

        let rows = match &category {
            Some(cat) => stmt
                .query_map(params![cat.as_str(), pattern, max_rows], mapper)
                .map_err(|error| error.to_string())?,
            None => stmt
                .query_map(params![pattern, max_rows], mapper)
                .map_err(|error| error.to_string())?,
        };

        for row in rows {
            memories.push(row.map_err(|error| error.to_string())?);
        }
    }

    for memory in &mut memories {
        memory.sources = fetch_sources_tx(&tx, &memory.id)?;
    }

    tx.commit().map_err(|error| error.to_string())?;
    Ok(memories)
}

pub fn update(
    database: &Database,
    id: &str,
    input: UpdateMemoryInput,
) -> Result<PersonalMemory, String> {
    if id.trim().is_empty() {
        return Err("Memory ID cannot be empty".to_string());
    }

    let content = validate_content(&input.content)?;
    let importance = validate_importance(input.importance)?;
    let confidence = validate_confidence(input.confidence)?;

    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    let rows_affected = tx
        .execute(
            "UPDATE personal_memories
             SET content = ?1,
                 category = ?2,
                 importance = ?3,
                 confidence = ?4,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?5",
            params![content, input.category.as_str(), importance, confidence, id],
        )
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Memory not found".to_string());
    }

    let updated = fetch_memory_tx(&tx, id)?.ok_or_else(|| "Memory not found".to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(updated)
}

pub fn delete(database: &Database, id: &str) -> Result<(), String> {
    if id.trim().is_empty() {
        return Err("Memory ID cannot be empty".to_string());
    }

    let connection = database.connection()?;
    let rows_affected = connection
        .execute("DELETE FROM personal_memories WHERE id = ?1", [id])
        .map_err(|error| error.to_string())?;

    if rows_affected == 0 {
        return Err("Memory not found".to_string());
    }

    Ok(())
}

pub fn add_source(
    database: &Database,
    memory_id: &str,
    source_type: MemorySourceType,
    source_id: &str,
) -> Result<MemorySource, String> {
    if memory_id.trim().is_empty() || source_id.trim().is_empty() {
        return Err("Memory ID and source ID cannot be empty".to_string());
    }

    let mut connection = database.connection()?;
    let tx = connection
        .transaction()
        .map_err(|error| error.to_string())?;

    if fetch_memory_tx(&tx, memory_id)?.is_none() {
        return Err("Memory not found".to_string());
    }

    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources (id, memory_id, source_type, source_id)
         VALUES (?1, ?2, ?3, ?4)",
        params![id, memory_id, source_type.as_str(), source_id.trim()],
    )
    .map_err(|error| error.to_string())?;

    let saved = tx
        .query_row(
            "SELECT id, memory_id, source_type, source_id, created_at
             FROM memory_sources
             WHERE memory_id = ?1 AND source_type = ?2 AND source_id = ?3",
            params![memory_id, source_type.as_str(), source_id.trim()],
            |row| {
                Ok(MemorySource {
                    id: row.get(0)?,
                    memory_id: row.get(1)?,
                    source_type: row.get(2)?,
                    source_id: row.get(3)?,
                    created_at: row.get(4)?,
                })
            },
        )
        .map_err(|error| error.to_string())?;

    tx.commit().map_err(|error| error.to_string())?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::{conversation, message};
    use std::path::PathBuf;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_mem_test_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn migration_v3_and_constraints_are_enforced() {
        let (db, path) = temp_db();
        assert_eq!(db.migration_version().unwrap(), 3);

        // Importance and confidence validation
        assert!(validate_importance(0).is_err());
        assert!(validate_importance(6).is_err());
        assert!(validate_confidence(-0.1).is_err());
        assert!(validate_confidence(1.1).is_err());
        assert!(validate_confidence(f64::NAN).is_err());

        // DB-level CHECK constraints
        let conn = db.connection().unwrap();
        assert!(
            conn.execute(
                "INSERT INTO personal_memories (id, content, category, importance, confidence)
                 VALUES ('m1', 'test', 'general', 9, 0.8)",
                [],
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "INSERT INTO personal_memories (id, content, category, importance, confidence)
                 VALUES ('m2', 'test', 'general', 3, 1.5)",
                [],
            )
            .is_err()
        );
        drop(conn);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn crud_dedup_sources_and_cascade_preserve_conversations() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Memory Source Chat".to_string()).unwrap();
        let msg = message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "My project is Aera".to_string(),
            None,
            None,
        )
        .unwrap();

        let created = create(
            &db,
            CreateMemoryInput {
                content: "User is building Aera".to_string(),
                category: MemoryCategory::Projects,
                importance: 3,
                confidence: 0.75,
                source_conversation_id: Some(conv.id.clone()),
                sources: vec![NewMemorySource {
                    source_type: MemorySourceType::Conversation,
                    source_id: conv.id.clone(),
                }],
            },
        )
        .unwrap();
        assert_eq!(created.sources.len(), 1);

        // Duplicate content in same category merges instead of creating a second row
        let merged = create(
            &db,
            CreateMemoryInput {
                content: "  user   is building   Aera ".to_string(),
                category: MemoryCategory::Projects,
                importance: 5,
                confidence: 0.9,
                source_conversation_id: Some(conv.id.clone()),
                sources: vec![NewMemorySource {
                    source_type: MemorySourceType::Message,
                    source_id: msg.id.clone(),
                }],
            },
        )
        .unwrap();

        assert_eq!(merged.id, created.id);
        assert_eq!(merged.importance, 5);
        assert_eq!(merged.confidence, 0.9);
        assert_eq!(merged.sources.len(), 2);
        assert_eq!(list(&db, None, None).unwrap().len(), 1);

        // Search and update
        assert_eq!(
            search(&db, "Aera", Some(MemoryCategory::Projects), None)
                .unwrap()
                .len(),
            1
        );
        assert!(
            search(&db, "Aera", Some(MemoryCategory::Goals), None)
                .unwrap()
                .is_empty()
        );

        let updated = update(
            &db,
            &created.id,
            UpdateMemoryInput {
                content: "User is building Aera Desktop".to_string(),
                category: MemoryCategory::Projects,
                importance: 4,
                confidence: 0.95,
            },
        )
        .unwrap();
        assert_eq!(updated.content, "User is building Aera Desktop");

        // Deleting memory removes memory_sources but preserves conversation & messages
        delete(&db, &created.id).unwrap();
        assert!(get_by_id(&db, &created.id).unwrap().is_none());
        assert_eq!(message::list(&db, conv.id.clone()).unwrap().len(), 1);

        // Deleting conversation sets source_conversation_id to NULL without deleting memory
        let mem2 = create(
            &db,
            CreateMemoryInput {
                content: "User lives in Jakarta".to_string(),
                category: MemoryCategory::Personal,
                importance: 4,
                confidence: 0.9,
                source_conversation_id: Some(conv.id.clone()),
                sources: vec![],
            },
        )
        .unwrap();
        conversation::delete(&db, conv.id).unwrap();
        let after_conv_del = get_by_id(&db, &mem2.id).unwrap().unwrap();
        assert!(after_conv_del.source_conversation_id.is_none());

        drop(db);
        let _ = std::fs::remove_file(path);
    }
}
