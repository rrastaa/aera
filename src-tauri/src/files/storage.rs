use std::fs;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::database::Database;
use crate::database::repositories::files::{
    self as repo, ConversationFileEntry, FileFilter, FileRecord, NewFileRecord,
};
use crate::files::adapters;
use crate::files::security::{
    MAX_GENERATED_BYTES, MAX_UPLOAD_BYTES, detect_and_validate_file, resolve_safe_storage_path,
    sanitize_filename, sha256_hex, validate_export_path,
};

#[derive(Debug, Clone)]
pub struct StoredFileResult {
    pub record: FileRecord,
    pub deduplicated: bool,
}

/// Imports an uploaded file into `<app_data_dir>/files/uploads/`, validates MIME/size/magic bytes,
/// deduplicates by SHA-256, records metadata in SQLite, and optionally links it to a conversation.
pub fn store_uploaded_file(
    db: &Database,
    app_data_dir: &Path,
    original_filename: &str,
    claimed_mime: Option<&str>,
    bytes: &[u8],
    conversation_id: Option<&str>,
    message_id: Option<&str>,
) -> Result<StoredFileResult, String> {
    let detected =
        detect_and_validate_file(original_filename, claimed_mime, bytes, MAX_UPLOAD_BYTES)?;

    let hash = sha256_hex(bytes);

    // Prevent accidental duplicate imports of identical uploaded files
    if let Some(existing) = repo::find_by_sha256_and_kind(db, &hash, "uploaded")? {
        if let Ok(full_path) = resolve_safe_storage_path(app_data_dir, &existing.storage_rel_path) {
            if full_path.exists() {
                if let Some(conv_id) = conversation_id {
                    let _ = repo::link_file_to_conversation(
                        db,
                        &existing.id,
                        conv_id,
                        message_id,
                        "attachment",
                    );
                }
                return Ok(StoredFileResult {
                    record: existing,
                    deduplicated: true,
                });
            }
        }
    }

    let file_id = Uuid::new_v4().to_string();
    let display_name =
        sanitize_filename(original_filename, "attachment", Some(&detected.extension));
    let rel_path = format!("uploads/{}.{}", file_id, detected.extension);
    let abs_path = resolve_safe_storage_path(app_data_dir, &rel_path)?;

    if let Some(parent) = abs_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create uploads directory: {e}"))?;
    }
    fs::write(&abs_path, bytes)
        .map_err(|e| format!("Failed to persist uploaded file to disk: {e}"))?;

    let inspection = adapters::quick_inspect_bytes(&detected.extension, &detected.mime_type, bytes);

    let record = repo::insert_file(
        db,
        &NewFileRecord {
            id: file_id.clone(),
            original_name: original_filename.to_string(),
            display_name,
            extension: detected.extension,
            mime_type: detected.mime_type,
            category: detected.category,
            source_kind: "uploaded".to_string(),
            storage_rel_path: rel_path,
            size_bytes: bytes.len() as i64,
            sha256: hash,
            status: "ready".to_string(),
            page_count: inspection.page_count,
            sheet_count: inspection.sheet_count,
            slide_count: inspection.slide_count,
            image_width: inspection.image_width,
            image_height: inspection.image_height,
            summary_text: inspection.summary_text,
            metadata_json: inspection.metadata_json,
        },
    )?;

    if let Some(conv_id) = conversation_id {
        let _ = repo::link_file_to_conversation(db, &record.id, conv_id, message_id, "attachment");
    }

    Ok(StoredFileResult {
        record,
        deduplicated: false,
    })
}

/// Persists an AI-generated file into `<app_data_dir>/files/generated/` with integrity validation.
pub fn store_generated_file(
    db: &Database,
    app_data_dir: &Path,
    filename: &str,
    expected_ext: &str,
    bytes: &[u8],
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    summary_text: Option<String>,
) -> Result<FileRecord, String> {
    let clean_name = sanitize_filename(filename, "generated-file", Some(expected_ext));
    let detected = detect_and_validate_file(&clean_name, None, bytes, MAX_GENERATED_BYTES)?;

    let file_id = Uuid::new_v4().to_string();
    let hash = sha256_hex(bytes);
    let rel_path = format!("generated/{}.{}", file_id, detected.extension);
    let abs_path = resolve_safe_storage_path(app_data_dir, &rel_path)?;

    if let Some(parent) = abs_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create generated files directory: {e}"))?;
    }
    fs::write(&abs_path, bytes)
        .map_err(|e| format!("Failed to write generated file to disk: {e}"))?;

    let inspection = adapters::quick_inspect_bytes(&detected.extension, &detected.mime_type, bytes);

    let record = repo::insert_file(
        db,
        &NewFileRecord {
            id: file_id.clone(),
            original_name: clean_name.clone(),
            display_name: clean_name,
            extension: detected.extension,
            mime_type: detected.mime_type,
            category: detected.category,
            source_kind: "generated".to_string(),
            storage_rel_path: rel_path,
            size_bytes: bytes.len() as i64,
            sha256: hash,
            status: "ready".to_string(),
            page_count: inspection.page_count,
            sheet_count: inspection.sheet_count,
            slide_count: inspection.slide_count,
            image_width: inspection.image_width,
            image_height: inspection.image_height,
            summary_text: summary_text.or(inspection.summary_text),
            metadata_json: inspection.metadata_json,
        },
    )?;

    if let Some(conv_id) = conversation_id {
        let _ = repo::link_file_to_conversation(db, &record.id, conv_id, message_id, "generated");
    }

    Ok(record)
}

pub fn read_file_bytes(
    db: &Database,
    app_data_dir: &Path,
    file_id: &str,
) -> Result<(FileRecord, Vec<u8>), String> {
    let record =
        repo::get_file(db, file_id)?.ok_or_else(|| format!("File '{file_id}' not found."))?;
    let abs_path = resolve_safe_storage_path(app_data_dir, &record.storage_rel_path)?;
    let bytes = fs::read(&abs_path)
        .map_err(|e| format!("Failed to read stored file '{}': {e}", record.display_name))?;
    Ok((record, bytes))
}

pub fn get_stored_file_path(
    db: &Database,
    app_data_dir: &Path,
    file_id: &str,
) -> Result<(FileRecord, PathBuf), String> {
    let record =
        repo::get_file(db, file_id)?.ok_or_else(|| format!("File '{file_id}' not found."))?;
    let abs_path = resolve_safe_storage_path(app_data_dir, &record.storage_rel_path)?;
    if !abs_path.exists() {
        return Err(format!(
            "Stored file '{}' is missing from disk.",
            record.display_name
        ));
    }
    Ok((record, abs_path))
}

pub fn delete_stored_file(
    db: &Database,
    app_data_dir: &Path,
    file_id: &str,
) -> Result<bool, String> {
    let Some(removed) = repo::delete_file(db, file_id)? else {
        return Ok(false);
    };
    if let Ok(abs_path) = resolve_safe_storage_path(app_data_dir, &removed.storage_rel_path) {
        if abs_path.exists() {
            let _ = fs::remove_file(abs_path);
        }
    }
    Ok(true)
}

/// Copies a stored file safely to a destination path (or ~/Downloads when destination_dir is None).
pub fn export_stored_file(
    db: &Database,
    app_data_dir: &Path,
    file_id: &str,
    destination_dir: Option<&Path>,
    custom_filename: Option<&str>,
) -> Result<PathBuf, String> {
    let (record, src_path) = get_stored_file_path(db, app_data_dir, file_id)?;

    let target_dir = match destination_dir {
        Some(dir) => dir.to_path_buf(),
        None => {
            if let Ok(home) = std::env::var("HOME") {
                let dl = PathBuf::from(home).join("Downloads");
                if dl.exists() {
                    dl
                } else {
                    app_data_dir.join("exports")
                }
            } else {
                app_data_dir.join("exports")
            }
        }
    };
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed to prepare export directory: {e}"))?;

    let desired_name = sanitize_filename(
        custom_filename.unwrap_or(&record.display_name),
        "aera-file",
        Some(&record.extension),
    );
    let mut candidate = target_dir.join(&desired_name);
    if candidate.exists() {
        let stem = Path::new(&desired_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("aera-file");
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
        candidate = target_dir.join(format!("{stem}-{ts}.{}", record.extension));
    }

    let safe_dest = validate_export_path(&candidate)?;
    fs::copy(&src_path, &safe_dest)
        .map_err(|e| format!("Failed to export file to '{}': {e}", safe_dest.display()))?;
    Ok(safe_dest)
}

pub fn list_library_files(db: &Database, filter: &FileFilter) -> Result<Vec<FileRecord>, String> {
    repo::list_files(db, filter)
}

pub fn list_conversation_files(
    db: &Database,
    conversation_id: &str,
) -> Result<Vec<ConversationFileEntry>, String> {
    repo::list_conversation_files(db, conversation_id)
}
