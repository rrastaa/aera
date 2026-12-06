use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::State;

use crate::database::repositories::files::{
    self as repo, ConversationFileEntry, FileFilter, FileRecord,
};
use crate::files::{adapters, storage, tools};
use crate::productivity::tools::{ToolCallRequest, ToolDefinition, ToolExecutionResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct UploadFileResponse {
    pub file: FileRecord,
    pub deduplicated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FilePreviewResponse {
    pub file: FileRecord,
    pub preview_kind: String, // "image" | "text" | "spreadsheet" | "metadata"
    pub text_preview: Option<String>,
    pub data_url: Option<String>,
    pub provenance_note: Option<String>,
    pub truncated: bool,
    pub conversation_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadFilePayload {
    pub filename: String,
    pub mime_type: Option<String>,
    pub content_base64: String,
    pub conversation_id: Option<String>,
    pub message_id: Option<String>,
}

#[tauri::command]
pub fn upload_file_attachment(
    payload: UploadFilePayload,
    state: State<'_, AppState>,
) -> Result<UploadFileResponse, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.content_base64.trim())
        .map_err(|e| format!("Invalid base64 upload payload: {e}"))?;

    let stored = storage::store_uploaded_file(
        &state.database,
        &state.app_data_dir,
        &payload.filename,
        payload.mime_type.as_deref(),
        &bytes,
        payload.conversation_id.as_deref(),
        payload.message_id.as_deref(),
    )?;

    Ok(UploadFileResponse {
        file: stored.record,
        deduplicated: stored.deduplicated,
    })
}

#[tauri::command]
pub fn link_files_to_message(
    file_ids: Vec<String>,
    conversation_id: String,
    message_id: String,
    link_role: Option<String>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let role = link_role.as_deref().unwrap_or("attachment");
    let mut linked = 0usize;
    for fid in file_ids {
        let _ = repo::link_file_to_conversation(
            &state.database,
            &fid,
            &conversation_id,
            Some(&message_id),
            role,
        )?;
        linked += 1;
    }
    Ok(linked)
}

#[tauri::command]
pub fn list_files(
    filter: Option<FileFilter>,
    state: State<'_, AppState>,
) -> Result<Vec<FileRecord>, String> {
    storage::list_library_files(&state.database, &filter.unwrap_or_default())
}

#[tauri::command]
pub fn list_conversation_files(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ConversationFileEntry>, String> {
    storage::list_conversation_files(&state.database, &conversation_id)
}

#[tauri::command]
pub fn get_file_preview(
    file_id: String,
    state: State<'_, AppState>,
) -> Result<FilePreviewResponse, String> {
    let (record, bytes) = storage::read_file_bytes(&state.database, &state.app_data_dir, &file_id)?;
    let conversation_ids = repo::list_file_conversation_ids(&state.database, &file_id)?;

    if record.category == "image" || record.mime_type.starts_with("image/") {
        let b64 = adapters::encode_base64(&bytes);
        return Ok(FilePreviewResponse {
            data_url: Some(format!("data:{};base64,{}", record.mime_type, b64)),
            preview_kind: "image".to_string(),
            text_preview: record.summary_text.clone(),
            provenance_note: Some("Image preview".to_string()),
            truncated: false,
            conversation_ids,
            file: record,
        });
    }

    match adapters::extract_document_representation(
        &record.extension,
        &record.mime_type,
        &bytes,
        16_000,
        None,
    ) {
        Ok(doc) => Ok(FilePreviewResponse {
            preview_kind: if record.category == "spreadsheet" {
                "spreadsheet".to_string()
            } else {
                "text".to_string()
            },
            text_preview: Some(doc.text),
            data_url: None,
            provenance_note: Some(doc.provenance_note),
            truncated: doc.truncated,
            conversation_ids,
            file: record,
        }),
        Err(_) => Ok(FilePreviewResponse {
            preview_kind: "metadata".to_string(),
            text_preview: record.summary_text.clone(),
            data_url: None,
            provenance_note: None,
            truncated: false,
            conversation_ids,
            file: record,
        }),
    }
}

#[tauri::command]
pub fn rename_stored_file(
    file_id: String,
    new_name: String,
    state: State<'_, AppState>,
) -> Result<FileRecord, String> {
    repo::rename_file(&state.database, &file_id, &new_name)
}

#[tauri::command]
pub fn delete_stored_file(file_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    storage::delete_stored_file(&state.database, &state.app_data_dir, &file_id)
}

#[tauri::command]
pub fn export_stored_file(
    file_id: String,
    destination_dir: Option<String>,
    custom_filename: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let dest = destination_dir.as_deref().map(PathBuf::from);
    let saved = storage::export_stored_file(
        &state.database,
        &state.app_data_dir,
        &file_id,
        dest.as_deref(),
        custom_filename.as_deref(),
    )?;
    Ok(saved.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn open_stored_file(file_id: String, state: State<'_, AppState>) -> Result<String, String> {
    let (_, path) = storage::get_stored_file_path(&state.database, &state.app_data_dir, &file_id)?;
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Failed to open file with macOS default app: {e}"))?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = &path;
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn list_file_tools() -> Vec<ToolDefinition> {
    tools::file_tool_definitions()
}

#[tauri::command]
pub fn execute_file_tool_command(
    request: ToolCallRequest,
    conversation_id: Option<String>,
    message_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<ToolExecutionResult, String> {
    let ctx = tools::FileToolContext {
        conversation_id,
        message_id,
        model_used: None,
        provider_used: None,
    };
    let (res, _) = tools::execute_file_tool(&state.database, &state.app_data_dir, &request, &ctx);
    Ok(res)
}
