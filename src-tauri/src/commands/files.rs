use base64::Engine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use crate::ai::gateway::AIGateway;
use crate::database::repositories::files::{
    self as repo, ConversationFileEntry, FileFilter, FileRecord,
};
use crate::files::{
    adapters,
    image_gen::{self, ImageGenerationOutcome, ImageGenerationSpec},
    security::MAX_UPLOAD_BYTES,
    storage, tools,
};
use crate::productivity::tools::{ToolCallRequest, ToolDefinition, ToolExecutionResult};
use crate::security::EncryptedVaultStore;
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
pub fn upload_file_from_path(
    file_path: String,
    conversation_id: Option<String>,
    message_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<UploadFileResponse, String> {
    let path = PathBuf::from(file_path.trim());
    if path.as_os_str().is_empty() {
        return Err("File path cannot be empty.".to_string());
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Invalid file path containing parent traversal.".to_string());
    }
    let metadata = std::fs::metadata(&path)
        .map_err(|e| format!("Cannot access file '{}': {e}", path.display()))?;
    if !metadata.is_file() {
        return Err(
            "Folders cannot be attached directly. Please drop individual files.".to_string(),
        );
    }
    if metadata.len() as usize > MAX_UPLOAD_BYTES {
        let max_mb = MAX_UPLOAD_BYTES / (1024 * 1024);
        return Err(format!(
            "File exceeds the maximum allowed size of {max_mb} MB."
        ));
    }

    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid file name.".to_string())?;
    let bytes =
        std::fs::read(&path).map_err(|e| format!("Failed reading file '{filename}': {e}"))?;

    let stored = storage::store_uploaded_file(
        &state.database,
        &state.app_data_dir,
        filename,
        None,
        &bytes,
        conversation_id.as_deref(),
        message_id.as_deref(),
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

    if record.extension.eq_ignore_ascii_case("html") || record.extension.eq_ignore_ascii_case("htm")
    {
        const MAX_HTML_PREVIEW_BYTES: usize = 512 * 1024;
        let truncated = bytes.len() > MAX_HTML_PREVIEW_BYTES;
        let slice = &bytes[..bytes.len().min(MAX_HTML_PREVIEW_BYTES)];
        let html_text = String::from_utf8_lossy(slice).into_owned();
        return Ok(FilePreviewResponse {
            preview_kind: "html".to_string(),
            text_preview: Some(html_text),
            data_url: None,
            provenance_note: Some("HTML document".to_string()),
            truncated,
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

#[tauri::command]
pub async fn generate_image_file(
    spec: ImageGenerationSpec,
    conversation_id: Option<String>,
    message_id: Option<String>,
    state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<ImageGenerationOutcome, String> {
    let store = EncryptedVaultStore::new(&state.app_data_dir);
    image_gen::generate_and_store_image(
        &state.database,
        &state.app_data_dir,
        gateway.http_client(),
        &store,
        &spec,
        conversation_id.as_deref(),
        message_id.as_deref(),
    )
    .await
}

#[tauri::command]
pub fn list_report_templates(
    state: State<'_, AppState>,
) -> Result<Vec<repo::ReportTemplateRecord>, String> {
    repo::list_report_templates(&state.database)
}

#[tauri::command]
pub fn save_report_template(
    file_id: String,
    name: String,
    description: Option<String>,
    default_output_format: Option<String>,
    state: State<'_, AppState>,
) -> Result<repo::ReportTemplateRecord, String> {
    let file = repo::get_file(&state.database, &file_id)?
        .ok_or_else(|| "File not found in File Library.".to_string())?;
    let ext = file.extension.to_ascii_lowercase();
    if ext != "docx" && ext != "pdf" {
        return Err("Report templates must be .docx or .pdf files.".to_string());
    }

    // Automatically run Python template inspection to cache its style & outline DNA
    let profile_json =
        match crate::files::python_reports::inspect_report_template(&state.database, &state.app_data_dir, &file_id) {
            Ok(profile) => serde_json::to_string(&profile).ok(),
            Err(_) => None,
        };

    repo::create_report_template(
        &state.database,
        &file_id,
        &name,
        description.as_deref(),
        &ext,
        default_output_format.as_deref().unwrap_or("same"),
        profile_json.as_deref(),
    )
}

#[tauri::command]
pub fn delete_report_template(
    template_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    repo::delete_report_template(&state.database, &template_id)
}

#[tauri::command]
pub fn inspect_report_template_command(
    file_id: String,
    state: State<'_, AppState>,
) -> Result<crate::files::python_reports::ReportTemplateProfile, String> {
    crate::files::python_reports::inspect_report_template(
        &state.database,
        &state.app_data_dir,
        &file_id,
    )
}

#[tauri::command]
pub fn check_screen_vision_permission() -> bool {
    crate::native::macos_bridge::screen_capture_permission_status()
}

#[tauri::command]
pub fn request_screen_vision_permission() -> bool {
    crate::native::macos_bridge::request_screen_capture_permission()
}

#[tauri::command]
pub fn open_screen_vision_settings() -> Result<(), String> {
    crate::native::macos_bridge::open_screen_recording_settings()
}

#[tauri::command]
pub async fn capture_screen_vision(
    app: tauri::AppHandle,
    mode: String,
    max_dimension_px: Option<u32>,
    conversation_id: Option<String>,
    hide_floating_bar: Option<bool>,
    state: State<'_, AppState>,
) -> Result<crate::files::screen_vision::ScreenCaptureOutcome, String> {
    use tauri::Manager;
    let should_hide_fb = hide_floating_bar.unwrap_or(false);
    let was_fb_visible = if should_hide_fb {
        app.get_webview_window("floating-bar")
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
    } else {
        false
    };

    if was_fb_visible {
        #[cfg(target_os = "macos")]
        {
            let _ = crate::native::macos_bridge::hide_floating_window();
        }
        if let Some(w) = app.get_webview_window("floating-bar") {
            let _ = w.hide();
        }
        tokio::time::sleep(std::time::Duration::from_millis(130)).await;
    }

    let app_data_dir = state.app_data_dir.clone();
    let capture_mode = crate::files::screen_vision::ScreenCaptureMode::parse(&mode);

    let raw_capture = tokio::task::spawn_blocking(move || {
        crate::files::screen_vision::capture_screen_raw(
            &app_data_dir,
            capture_mode,
            max_dimension_px,
        )
    })
    .await
    .map_err(|e| format!("Screen capture task failed: {e}"))??;

    let outcome = crate::files::screen_vision::persist_raw_screen_capture(
        &state.database,
        &state.app_data_dir,
        raw_capture,
        conversation_id.as_deref(),
    )?;

    if was_fb_visible {
        if let Some(w) = app.get_webview_window("floating-bar") {
            let _ = w.show();
            let _ = w.set_focus();
        }
    }

    Ok(outcome)
}
