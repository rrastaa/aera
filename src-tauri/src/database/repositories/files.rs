use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub id: String,
    pub original_name: String,
    pub display_name: String,
    pub extension: String,
    pub mime_type: String,
    pub category: String,
    pub source_kind: String, // "uploaded" | "generated"
    pub storage_rel_path: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub status: String, // "uploading" | "processing" | "ready" | "failed"
    pub page_count: Option<i64>,
    pub sheet_count: Option<i64>,
    pub slide_count: Option<i64>,
    pub image_width: Option<i64>,
    pub image_height: Option<i64>,
    pub summary_text: Option<String>,
    pub metadata_json: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileConversationLink {
    pub id: String,
    pub file_id: String,
    pub conversation_id: String,
    pub message_id: Option<String>,
    pub link_role: String, // "attachment" | "generated" | "reference"
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationFileEntry {
    pub file: FileRecord,
    pub link_role: String,
    pub message_id: Option<String>,
    pub linked_at: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileProcessingJob {
    pub id: String,
    pub file_id: String,
    pub conversation_id: Option<String>,
    pub job_type: String,
    pub status: String,
    pub model_used: Option<String>,
    pub provider_used: Option<String>,
    pub detail_json: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileGenerationJob {
    pub id: String,
    pub conversation_id: Option<String>,
    pub message_id: Option<String>,
    pub output_file_id: Option<String>,
    pub output_format: String,
    pub title: String,
    pub status: String,
    pub model_used: Option<String>,
    pub provider_used: Option<String>,
    pub spec_json: Option<String>,
    pub validation_summary: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FileFilter {
    pub source_kind: Option<String>,
    pub category: Option<String>,
    pub conversation_id: Option<String>,
    pub search: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewFileRecord {
    pub id: String,
    pub original_name: String,
    pub display_name: String,
    pub extension: String,
    pub mime_type: String,
    pub category: String,
    pub source_kind: String,
    pub storage_rel_path: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub status: String,
    pub page_count: Option<i64>,
    pub sheet_count: Option<i64>,
    pub slide_count: Option<i64>,
    pub image_width: Option<i64>,
    pub image_height: Option<i64>,
    pub summary_text: Option<String>,
    pub metadata_json: Option<String>,
}

fn map_file_row(row: &rusqlite::Row<'_>) -> Result<FileRecord, rusqlite::Error> {
    Ok(FileRecord {
        id: row.get(0)?,
        original_name: row.get(1)?,
        display_name: row.get(2)?,
        extension: row.get(3)?,
        mime_type: row.get(4)?,
        category: row.get(5)?,
        source_kind: row.get(6)?,
        storage_rel_path: row.get(7)?,
        size_bytes: row.get(8)?,
        sha256: row.get(9)?,
        status: row.get(10)?,
        page_count: row.get(11)?,
        sheet_count: row.get(12)?,
        slide_count: row.get(13)?,
        image_width: row.get(14)?,
        image_height: row.get(15)?,
        summary_text: row.get(16)?,
        metadata_json: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
    })
}

const FILE_COLUMNS: &str = "id, original_name, display_name, extension, mime_type, category, source_kind, storage_rel_path, size_bytes, sha256, status, page_count, sheet_count, slide_count, image_width, image_height, summary_text, metadata_json, created_at, updated_at";

pub fn insert_file(db: &Database, input: &NewFileRecord) -> Result<FileRecord, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO files (
            id, original_name, display_name, extension, mime_type, category,
            source_kind, storage_rel_path, size_bytes, sha256, status,
            page_count, sheet_count, slide_count, image_width, image_height,
            summary_text, metadata_json
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            input.id,
            input.original_name,
            input.display_name,
            input.extension,
            input.mime_type,
            input.category,
            input.source_kind,
            input.storage_rel_path,
            input.size_bytes,
            input.sha256,
            input.status,
            input.page_count,
            input.sheet_count,
            input.slide_count,
            input.image_width,
            input.image_height,
            input.summary_text,
            input.metadata_json,
        ],
    )
    .map_err(|e| format!("Failed to insert file metadata: {e}"))?;

    drop(conn);
    get_file(db, &input.id)?.ok_or_else(|| "Inserted file record not found".to_string())
}

pub fn get_file(db: &Database, file_id: &str) -> Result<Option<FileRecord>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let sql = format!("SELECT {FILE_COLUMNS} FROM files WHERE id = ?1");
    conn.query_row(&sql, [file_id], map_file_row)
        .optional()
        .map_err(|e| format!("Failed to fetch file: {e}"))
}

pub fn find_by_sha256_and_kind(
    db: &Database,
    sha256: &str,
    source_kind: &str,
) -> Result<Option<FileRecord>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let sql = format!(
        "SELECT {FILE_COLUMNS} FROM files WHERE sha256 = ?1 AND source_kind = ?2 ORDER BY created_at DESC LIMIT 1"
    );
    conn.query_row(&sql, params![sha256, source_kind], map_file_row)
        .optional()
        .map_err(|e| format!("Failed to look up file hash: {e}"))
}

pub fn list_files(db: &Database, filter: &FileFilter) -> Result<Vec<FileRecord>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let mut clauses: Vec<String> = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(kind) = filter
        .source_kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        bind_values.push(kind.to_string());
        clauses.push(format!("f.source_kind = ?{}", bind_values.len()));
    }

    if let Some(cat) = filter
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        bind_values.push(cat.to_string());
        clauses.push(format!("f.category = ?{}", bind_values.len()));
    }

    if let Some(conv_id) = filter
        .conversation_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        bind_values.push(conv_id.to_string());
        clauses.push(format!(
            "EXISTS(SELECT 1 FROM file_conversation_links l WHERE l.file_id = f.id AND l.conversation_id = ?{})",
            bind_values.len()
        ));
    }

    if let Some(query) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pattern = format!("%{}%", query.to_lowercase());
        bind_values.push(pattern);
        let idx = bind_values.len();
        clauses.push(format!(
            "(LOWER(f.display_name) LIKE ?{idx} OR LOWER(f.original_name) LIKE ?{idx} OR LOWER(f.extension) LIKE ?{idx} OR LOWER(COALESCE(f.summary_text, '')) LIKE ?{idx})"
        ));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let sql = format!(
        "SELECT f.id, f.original_name, f.display_name, f.extension, f.mime_type, f.category,
                f.source_kind, f.storage_rel_path, f.size_bytes, f.sha256, f.status,
                f.page_count, f.sheet_count, f.slide_count, f.image_width, f.image_height,
                f.summary_text, f.metadata_json, f.created_at, f.updated_at
         FROM files f
         {where_sql}
         ORDER BY f.created_at DESC"
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(bind_values.iter()), map_file_row)
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn rename_file(
    db: &Database,
    file_id: &str,
    new_display_name: &str,
) -> Result<FileRecord, String> {
    let trimmed = new_display_name.trim();
    if trimmed.is_empty() {
        return Err("File name cannot be empty.".to_string());
    }
    let conn = db.connection().map_err(|e| e.to_string())?;
    let affected = conn
        .execute(
            "UPDATE files SET display_name = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
            params![trimmed, file_id],
        )
        .map_err(|e| format!("Failed to rename file: {e}"))?;
    if affected == 0 {
        return Err(format!("File '{file_id}' not found."));
    }
    drop(conn);
    get_file(db, file_id)?.ok_or_else(|| "Renamed file not found".to_string())
}

#[allow(dead_code)]
pub fn update_file_status(
    db: &Database,
    file_id: &str,
    status: &str,
    summary_text: Option<&str>,
) -> Result<(), String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE files
         SET status = ?1,
             summary_text = COALESCE(?2, summary_text),
             updated_at = CURRENT_TIMESTAMP
         WHERE id = ?3",
        params![status, summary_text, file_id],
    )
    .map_err(|e| format!("Failed to update file status: {e}"))?;
    Ok(())
}

pub fn delete_file(db: &Database, file_id: &str) -> Result<Option<FileRecord>, String> {
    let existing = get_file(db, file_id)?;
    if existing.is_none() {
        return Ok(None);
    }
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM files WHERE id = ?1", [file_id])
        .map_err(|e| format!("Failed to delete file record: {e}"))?;
    Ok(existing)
}

pub fn link_file_to_conversation(
    db: &Database,
    file_id: &str,
    conversation_id: &str,
    message_id: Option<&str>,
    link_role: &str,
) -> Result<FileConversationLink, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;

    // Avoid exact duplicate links for the same (file, conversation, message, role)
    let existing: Option<FileConversationLink> = conn
        .query_row(
            "SELECT id, file_id, conversation_id, message_id, link_role, created_at
             FROM file_conversation_links
             WHERE file_id = ?1
               AND conversation_id = ?2
               AND COALESCE(message_id, '') = COALESCE(?3, '')
               AND link_role = ?4
             LIMIT 1",
            params![file_id, conversation_id, message_id, link_role],
            |row| {
                Ok(FileConversationLink {
                    id: row.get(0)?,
                    file_id: row.get(1)?,
                    conversation_id: row.get(2)?,
                    message_id: row.get(3)?,
                    link_role: row.get(4)?,
                    created_at: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some(link) = existing {
        return Ok(link);
    }

    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO file_conversation_links (id, file_id, conversation_id, message_id, link_role)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, file_id, conversation_id, message_id, link_role],
    )
    .map_err(|e| format!("Failed to link file to conversation: {e}"))?;

    conn.query_row(
        "SELECT id, file_id, conversation_id, message_id, link_role, created_at
         FROM file_conversation_links WHERE id = ?1",
        [&id],
        |row| {
            Ok(FileConversationLink {
                id: row.get(0)?,
                file_id: row.get(1)?,
                conversation_id: row.get(2)?,
                message_id: row.get(3)?,
                link_role: row.get(4)?,
                created_at: row.get(5)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub fn list_conversation_files(
    db: &Database,
    conversation_id: &str,
) -> Result<Vec<ConversationFileEntry>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT f.id, f.original_name, f.display_name, f.extension, f.mime_type, f.category,
                    f.source_kind, f.storage_rel_path, f.size_bytes, f.sha256, f.status,
                    f.page_count, f.sheet_count, f.slide_count, f.image_width, f.image_height,
                    f.summary_text, f.metadata_json, f.created_at, f.updated_at,
                    l.link_role, l.message_id, l.created_at
             FROM file_conversation_links l
             INNER JOIN files f ON f.id = l.file_id
             WHERE l.conversation_id = ?1
             ORDER BY l.created_at ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([conversation_id], |row| {
            let file = map_file_row(row)?;
            Ok(ConversationFileEntry {
                file,
                link_role: row.get(20)?,
                message_id: row.get(21)?,
                linked_at: row.get(22)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn list_file_conversation_ids(db: &Database, file_id: &str) -> Result<Vec<String>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT conversation_id FROM file_conversation_links WHERE file_id = ?1 ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([file_id], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn create_processing_job(
    db: &Database,
    file_id: &str,
    conversation_id: Option<&str>,
    job_type: &str,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<FileProcessingJob, String> {
    let id = Uuid::new_v4().to_string();
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO file_processing_jobs (id, file_id, conversation_id, job_type, status, model_used, provider_used)
         VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6)",
        params![id, file_id, conversation_id, job_type, model_used, provider_used],
    )
    .map_err(|e| e.to_string())?;
    conn.query_row(
        "SELECT id, file_id, conversation_id, job_type, status, model_used, provider_used, detail_json, error_message, created_at, updated_at
         FROM file_processing_jobs WHERE id = ?1",
        [&id],
        |row| {
            Ok(FileProcessingJob {
                id: row.get(0)?,
                file_id: row.get(1)?,
                conversation_id: row.get(2)?,
                job_type: row.get(3)?,
                status: row.get(4)?,
                model_used: row.get(5)?,
                provider_used: row.get(6)?,
                detail_json: row.get(7)?,
                error_message: row.get(8)?,
                created_at: row.get(9)?,
                updated_at: row.get(10)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

#[allow(dead_code)]
pub fn update_processing_job(
    db: &Database,
    job_id: &str,
    status: &str,
    detail_json: Option<&str>,
    error_message: Option<&str>,
) -> Result<(), String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE file_processing_jobs
         SET status = ?1, detail_json = ?2, error_message = ?3, updated_at = CURRENT_TIMESTAMP
         WHERE id = ?4",
        params![status, detail_json, error_message, job_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn create_generation_job(
    db: &Database,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    output_format: &str,
    title: &str,
    model_used: Option<&str>,
    provider_used: Option<&str>,
    spec_json: Option<&str>,
) -> Result<FileGenerationJob, String> {
    let id = Uuid::new_v4().to_string();
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO file_generation_jobs (id, conversation_id, message_id, output_format, title, status, model_used, provider_used, spec_json)
         VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, ?7, ?8)",
        params![
            id,
            conversation_id,
            message_id,
            output_format,
            title,
            model_used,
            provider_used,
            spec_json
        ],
    )
    .map_err(|e| e.to_string())?;
    conn.query_row(
        "SELECT id, conversation_id, message_id, output_file_id, output_format, title, status, model_used, provider_used, spec_json, validation_summary, error_message, created_at, updated_at
         FROM file_generation_jobs WHERE id = ?1",
        [&id],
        |row| {
            Ok(FileGenerationJob {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                message_id: row.get(2)?,
                output_file_id: row.get(3)?,
                output_format: row.get(4)?,
                title: row.get(5)?,
                status: row.get(6)?,
                model_used: row.get(7)?,
                provider_used: row.get(8)?,
                spec_json: row.get(9)?,
                validation_summary: row.get(10)?,
                error_message: row.get(11)?,
                created_at: row.get(12)?,
                updated_at: row.get(13)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub fn finish_generation_job(
    db: &Database,
    job_id: &str,
    status: &str,
    output_file_id: Option<&str>,
    validation_summary: Option<&str>,
    error_message: Option<&str>,
) -> Result<(), String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE file_generation_jobs
         SET status = ?1,
             output_file_id = ?2,
             validation_summary = ?3,
             error_message = ?4,
             updated_at = CURRENT_TIMESTAMP
         WHERE id = ?5",
        params![
            status,
            output_file_id,
            validation_summary,
            error_message,
            job_id
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ============================================================
// REPORT TEMPLATES REPOSITORY
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTemplateRecord {
    pub id: String,
    pub file_id: String,
    pub name: String,
    pub description: Option<String>,
    pub template_format: String, // "docx" | "pdf"
    pub default_output_format: String, // "docx" | "pdf" | "both" | "same"
    pub profile_json: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

fn map_report_template_row(row: &rusqlite::Row<'_>) -> Result<ReportTemplateRecord, rusqlite::Error> {
    Ok(ReportTemplateRecord {
        id: row.get(0)?,
        file_id: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        template_format: row.get(4)?,
        default_output_format: row.get(5)?,
        profile_json: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn create_report_template(
    db: &Database,
    file_id: &str,
    name: &str,
    description: Option<&str>,
    template_format: &str,
    default_output_format: &str,
    profile_json: Option<&str>,
) -> Result<ReportTemplateRecord, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Template name cannot be empty.".to_string());
    }
    let fmt = match template_format.trim().to_ascii_lowercase().as_str() {
        "docx" => "docx",
        "pdf" => "pdf",
        other => return Err(format!("Unsupported template format '{other}'. Use .docx or .pdf.")),
    };
    let out_fmt = match default_output_format.trim().to_ascii_lowercase().as_str() {
        "docx" => "docx",
        "pdf" => "pdf",
        "both" => "both",
        _ => "same",
    };

    let id = Uuid::new_v4().to_string();
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO report_templates (id, file_id, name, description, template_format, default_output_format, profile_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            file_id,
            clean_name,
            description.map(str::trim).filter(|s| !s.is_empty()),
            fmt,
            out_fmt,
            profile_json
        ],
    )
    .map_err(|e| format!("Failed saving report template: {e}"))?;

    conn.query_row(
        "SELECT id, file_id, name, description, template_format, default_output_format, profile_json, created_at, updated_at
         FROM report_templates WHERE id = ?1",
        params![id],
        map_report_template_row,
    )
    .map_err(|e| format!("Failed loading created report template: {e}"))
}

pub fn list_report_templates(db: &Database) -> Result<Vec<ReportTemplateRecord>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, file_id, name, description, template_format, default_output_format, profile_json, created_at, updated_at
             FROM report_templates
             ORDER BY updated_at DESC, created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_report_template_row)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        if let Ok(rec) = r {
            out.push(rec);
        }
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn get_report_template(
    db: &Database,
    template_id: &str,
) -> Result<Option<ReportTemplateRecord>, String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.query_row(
        "SELECT id, file_id, name, description, template_format, default_output_format, profile_json, created_at, updated_at
         FROM report_templates WHERE id = ?1",
        params![template_id],
        map_report_template_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn delete_report_template(db: &Database, template_id: &str) -> Result<(), String> {
    let conn = db.connection().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM report_templates WHERE id = ?1", params![template_id])
        .map_err(|e| format!("Failed deleting report template: {e}"))?;
    Ok(())
}
