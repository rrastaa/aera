use crate::ai::providers::mock::MockProvider;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

use crate::ai::{
    adaptive_router::{self, AdaptiveRoutingInput, AttachmentRoutingContext},
    catalog::{self, ModelCatalogEntry},
    error::AIError,
    gateway::{self, AIGateway},
    identity, memory as ai_memory, preferences,
    providers::{
        AIFileAttachment, AIMessage, AIRequest, AIResponse, AIResponseMode, ProviderCapabilities,
        ProviderCapability, ProviderMetadata, ProviderRegistry, SUPPORTED_PROVIDERS,
        StreamCancelToken, StreamProvider, VariantBoundProvider, is_supported_provider,
        provider_display_name,
    },
    routing::RoutingConfig,
    title as ai_title, web_tools,
};

use crate::database::{
    Database,
    repositories::{
        conversation as conversation_repo,
        files::{self as file_repo, ConversationFileEntry, FileRecord},
        message,
        provider_variant::{self, ProviderVariantRecord},
        settings,
    },
};
use crate::files::{
    adapters as file_adapters, image_gen as file_image_gen, security::wrap_untrusted_file_content,
    storage as file_storage, tools as file_tools,
};
use crate::security::{CredentialStore, EncryptedVaultStore};
use crate::state::AppState;
use std::path::Path;

const ROUTING_SETTING_KEY: &str = "ai.routing";

fn models_cache_setting_key(provider: &str) -> String {
    format!("ai.models_cache.{provider}")
}

fn variant_models_cache_setting_key(variant_id: &str) -> String {
    format!("ai.models_cache.variant.{variant_id}")
}

fn record_provider_verification(database: &Database, provider_id: &str, verified: bool) {
    if is_supported_provider(provider_id) {
        let key = format!("security.verified.{provider_id}");
        let _ = settings::set(database, &key, if verified { "true" } else { "false" });
    }
}

fn record_variant_verification(database: &Database, variant_id: &str, verified: bool) {
    let key = format!("security.verified.variant.{}", variant_id.trim());
    let _ = settings::set(database, &key, if verified { "true" } else { "false" });
}

fn format_ai_error(provider_id: &str, error: &AIError) -> String {
    let label = provider_display_name(provider_id);
    match error {
        AIError::Authentication => {
            format!("Authentication failed for {label}. Please verify your API key in Settings.")
        }
        AIError::InvalidRequest { status } => format!(
            "{label} rejected the request or model identifier (HTTP {status}). Check the selected model in Settings."
        ),
        AIError::RateLimited => format!(
            "{label} rate limit reached (HTTP 429). Wait a moment or configure a fallback provider."
        ),
        AIError::Timeout => format!("Request to {label} timed out."),
        AIError::Network => format!("Network connection to {label} failed."),
        AIError::Server { status } => format!("{label} returned a server error (HTTP {status})."),
        AIError::Cancelled => "AI stream cancelled by user.".to_string(),
        AIError::Unknown(msg) => format!("{label} error: {msg}"),
    }
}

// Memuat RoutingConfig aktif dari SQLite; bila belum pernah disimpan atau masih template kosong,
// gunakan preset multi-provider terverifikasi. Jika JSON rusak atau tidak valid, kembalikan error eksplisit.
pub(crate) fn load_effective_routing_config(database: &Database) -> Result<RoutingConfig, String> {
    let Some(saved_config) = settings::get(database, ROUTING_SETTING_KEY)? else {
        return Ok(RoutingConfig::recommended_defaults());
    };

    let config: RoutingConfig = serde_json::from_str(&saved_config)
        .map_err(|error| format!("Invalid routing configuration: {error}"))?;

    let all_empty = config.quick.model.trim().is_empty()
        && config.conversation.model.trim().is_empty()
        && config.deep.model.trim().is_empty();
    if all_empty {
        return Ok(RoutingConfig::recommended_defaults());
    }

    config.normalized()
}

// Memuat riwayat pesan percakapan dari SQLite secara kronologis tanpa duplikasi
fn load_conversation_history(
    database: &Database,
    conversation_id: &str,
) -> Result<Vec<AIMessage>, String> {
    if conversation_id.trim().is_empty() {
        return Err("Conversation ID cannot be empty".to_string());
    }

    let messages = message::list(database, conversation_id.to_string())?;
    if messages.is_empty() {
        return Err("Conversation not found or has no messages".to_string());
    }

    Ok(messages
        .into_iter()
        .map(|item| AIMessage {
            role: item.role,
            content: item.content,
        })
        .collect())
}

// Menyusun payload pesan lengkap (identitas sistem AERA + preferensi pengguna + memori relevan + riwayat kronologis SQLite)
fn build_request_messages(
    database: &Database,
    conversation_id: &str,
) -> Result<Vec<AIMessage>, String> {
    let history = load_conversation_history(database, conversation_id)?;
    let user_preferences = preferences::load(database)?;

    let latest_user_query = history
        .iter()
        .rev()
        .find(|msg| msg.role == "user")
        .map(|msg| msg.content.as_str())
        .unwrap_or("");

    let always_recall = ai_memory::is_always_recall_memory_enabled(database);
    let relevant_memories =
        ai_memory::retrieve_memories_for_turn(database, latest_user_query, always_recall)?;

    let mut built =
        identity::with_system_context(history.clone(), &user_preferences, &relevant_memories);

    // Selalu sertakan tanggal & waktu lokal aktual dari jam sistem Mac pengguna pada setiap percakapan
    if let Some(sys_msg) = built.first_mut().filter(|m| m.role == "system") {
        let local_now = chrono::Local::now();
        let utc_now = chrono::Utc::now();
        let time_block = format!(
            "Current System Date & Time (User's Local Mac Clock):\n\
             - Local Date: {}\n\
             - Local Time: {} (UTC offset {})\n\
             - Local RFC3339: {}\n\
             - UTC RFC3339: {}\n\
             Use this exact local date and time whenever the user asks about the current date/time or refers to relative dates like 'hari ini', 'besok', 'today', or 'tomorrow'.",
            local_now.format("%A, %Y-%m-%d"),
            local_now.format("%H:%M:%S"),
            local_now.format("%:z"),
            local_now.to_rfc3339(),
            utc_now.to_rfc3339(),
        );
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&time_block);
    }

    if let Ok(outcome) = crate::productivity::chat_orchestrator::orchestrate_chat_productivity_turn(
        database,
        conversation_id,
        &history,
    ) {
        if let Some(prod_block) = outcome.context_prompt_block {
            if let Some(sys_msg) = built.first_mut().filter(|m| m.role == "system") {
                sys_msg.content.push_str("\n\n");
                sys_msg.content.push_str(&prod_block);
            }
        }
    }

    Ok(built)
}

// Mengekstrak kandidat memori dari pesan user terakhir tanpa memengaruhi hasil respons AI
fn extract_memories_for_latest_user_turn(
    database: &Database,
    conversation_id: &str,
) -> Vec<ai_memory::MemoryUpdateSummary> {
    if let Ok(saved_messages) = message::list(database, conversation_id.to_string()) {
        if let Some(last_user) = saved_messages.iter().rev().find(|m| m.role == "user") {
            if let Ok(updates) = ai_memory::extract_and_store_with_updates(
                database,
                conversation_id,
                &last_user.id,
                &last_user.content,
            ) {
                return updates;
            }
        }
    }
    Vec::new()
}

// Menyusun AIRequest agar jalur streaming dan non-streaming selalu menyertakan system prompt AERA
fn build_ai_request(messages: Vec<AIMessage>, model: String) -> AIRequest {
    AIRequest::new(messages, model)
}

fn build_ai_request_with_attachments(
    messages: Vec<AIMessage>,
    model: String,
    attachments: Vec<AIFileAttachment>,
) -> AIRequest {
    AIRequest::new(messages, model).with_attachments(attachments)
}

fn load_cached_models_for_variant_entry(
    database: &Database,
    variant: &ProviderVariantRecord,
    available: bool,
) -> Vec<ModelCatalogEntry> {
    let cache_key = variant_models_cache_setting_key(&variant.id);
    let cached: Vec<String> = settings::get(database, &cache_key)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let has_refreshed = !cached.is_empty();
    catalog::build_variant_catalog(
        &variant.provider_id,
        &variant.id,
        &cached,
        has_refreshed,
        available,
    )
    .unwrap_or_default()
}

fn resolve_turn_file_context(
    database: &Database,
    app_data_dir: Option<&Path>,
    conversation_id: &str,
    explicit_file_ids: Option<&[String]>,
) -> (
    Vec<ConversationFileEntry>,
    Vec<FileRecord>,
    Vec<AttachmentRoutingContext>,
) {
    let conv_files =
        file_repo::list_conversation_files(database, conversation_id).unwrap_or_default();

    let active_records: Vec<FileRecord> = if let Some(ids) = explicit_file_ids {
        let mut recs = Vec::new();
        for fid in ids {
            if let Ok(Some(rec)) = file_repo::get_file(database, fid) {
                recs.push(rec);
            }
        }
        recs
    } else {
        // Check if the latest user message in this conversation has directly linked attachments
        let latest_user_msg_id = message::list(database, conversation_id.to_string())
            .ok()
            .and_then(|msgs| {
                msgs.into_iter()
                    .rev()
                    .find(|m| m.role == "user")
                    .map(|m| m.id)
            });
        if let Some(uid) = latest_user_msg_id {
            conv_files
                .iter()
                .filter(|entry| {
                    entry.link_role == "attachment"
                        && entry.message_id.as_deref() == Some(uid.as_str())
                })
                .map(|entry| entry.file.clone())
                .collect()
        } else {
            Vec::new()
        }
    };

    let routing_contexts: Vec<AttachmentRoutingContext> = active_records
        .iter()
        .map(|rec| {
            let has_adapted_text = if rec.category == "image" || rec.mime_type.starts_with("image/")
            {
                false
            } else if rec.mime_type.eq_ignore_ascii_case("application/pdf") {
                app_data_dir
                    .and_then(|dir| file_storage::read_file_bytes(database, dir, &rec.id).ok())
                    .and_then(|(_, bytes)| {
                        file_adapters::extract_document_representation(
                            &rec.extension,
                            &rec.mime_type,
                            &bytes,
                            1_500,
                            Some((1, 2)),
                        )
                        .ok()
                    })
                    .map(|doc| {
                        !doc.text.contains("No embedded text layer detected")
                            && !doc.text.trim().is_empty()
                    })
                    .unwrap_or(false)
            } else {
                true
            };

            AttachmentRoutingContext {
                mime_type: rec.mime_type.clone(),
                category: rec.category.clone(),
                size_bytes: rec.size_bytes,
                page_count: rec.page_count,
                sheet_count: rec.sheet_count,
                has_adapted_text,
            }
        })
        .collect();

    (conv_files, active_records, routing_contexts)
}

fn prepare_multimodal_attachments(
    database: &Database,
    app_data_dir: Option<&Path>,
    records: &[FileRecord],
    capabilities: &ProviderCapabilities,
) -> Vec<AIFileAttachment> {
    let Some(dir) = app_data_dir else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for rec in records {
        let Ok((_, bytes)) = file_storage::read_file_bytes(database, dir, &rec.id) else {
            continue;
        };

        let is_image = rec.category == "image" || rec.mime_type.starts_with("image/");
        let is_pdf = rec.mime_type.eq_ignore_ascii_case("application/pdf");

        let inline_base64 = if is_image && capabilities.image_input {
            Some(file_adapters::encode_base64(&bytes))
        } else if is_pdf && capabilities.pdf_input && bytes.len() <= 10 * 1024 * 1024 {
            Some(file_adapters::encode_base64(&bytes))
        } else {
            None
        };

        let adapted_text = if is_image {
            Some(format!(
                "[Attached image: {} ({}, {} bytes, file_id={})]",
                rec.display_name, rec.mime_type, rec.size_bytes, rec.id
            ))
        } else if is_pdf && inline_base64.is_some() {
            // Native PDF binary is attached; also include deterministic pixel color & font summary
            let visual_note = file_adapters::summarize_pdf_visual_metadata(&bytes, &[1, 2, 3])
                .map(|s| format!("\n{s}"))
                .unwrap_or_default();
            Some(format!(
                "[Attached PDF sent natively: {} ({} bytes, pages={:?}, file_id={})]{}",
                rec.display_name, rec.size_bytes, rec.page_count, rec.id, visual_note
            ))
        } else {
            file_adapters::extract_document_representation(
                &rec.extension,
                &rec.mime_type,
                &bytes,
                22_000,
                None,
            )
            .ok()
            .map(|doc| {
                wrap_untrusted_file_content(
                    &rec.id,
                    &rec.display_name,
                    &format!("Provenance: {}\n\n{}", doc.provenance_note, doc.text),
                )
            })
        };

        let should_render_pdf_vision_pages = is_pdf
            && inline_base64.is_none()
            && capabilities.image_input
            && bytes.len() <= 25 * 1024 * 1024;

        out.push(AIFileAttachment {
            file_id: rec.id.clone(),
            filename: rec.display_name.clone(),
            mime_type: rec.mime_type.clone(),
            category: rec.category.clone(),
            inline_base64,
            adapted_text,
        });

        // For vision models without native PDF binary input (e.g. OpenAI / TokenMurah vision),
        // render up to the first 4 PDF pages via macOS PDFKit so the model genuinely sees colors, layout & illustrations.
        if should_render_pdf_vision_pages {
            let stored_path = file_storage::get_stored_file_path(database, dir, &rec.id)
                .ok()
                .map(|(_, p)| p);
            let path_str = stored_path.as_deref().and_then(|p| p.to_str());
            let fallback_b64 = if path_str.is_none() {
                Some(file_adapters::encode_base64(&bytes))
            } else {
                None
            };
            if let Ok(vis) = crate::native::macos_bridge::inspect_and_render_pdf(
                path_str,
                fallback_b64.as_deref(),
                &[1, 2, 3, 4],
                1080,
                true,
            ) {
                for page in vis.rendered_pages {
                    if let Some(png_b64) = page.png_base64 {
                        let accents = if page.accent_colors.is_empty() {
                            "none".to_string()
                        } else {
                            page.accent_colors.join(", ")
                        };
                        out.push(AIFileAttachment {
                            file_id: format!("{}#page-{}", rec.id, page.page_number),
                            filename: format!(
                                "{} (Page {} visual preview)",
                                rec.display_name, page.page_number
                            ),
                            mime_type: "image/png".to_string(),
                            category: "image".to_string(),
                            inline_base64: Some(png_b64),
                            adapted_text: Some(format!(
                                "[Rendered visual preview of PDF '{}' Page {} ({}x{} px, dominant_bg={}, accents={})]",
                                rec.display_name,
                                page.page_number,
                                page.width,
                                page.height,
                                page.dominant_bg_hex,
                                accents
                            )),
                        });
                    }
                }
            }
        }
    }
    out
}

fn describe_tool_activity(tool_name: &str, arguments: &serde_json::Value) -> String {
    match tool_name {
        "web_search" => {
            if let Some(q) = arguments
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let short: String = q.chars().take(42).collect();
                format!("Searching the web for \"{short}\"")
            } else {
                "Searching the web".to_string()
            }
        }
        "fetch_webpage" => {
            if let Some(url) = arguments.get("url").and_then(|v| v.as_str()) {
                let host = url
                    .trim()
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .trim_start_matches("www.");
                if !host.is_empty() {
                    return format!("Reading {host}");
                }
            }
            "Reading website".to_string()
        }
        "inspect_pdf_visuals" => "Inspecting PDF visuals & colors".to_string(),
        "inspect_pptx_template" => "Inspecting presentation template".to_string(),
        "analyze_document" | "inspect_attachment" | "get_file_metadata" => {
            "Analyzing document".to_string()
        }
        "search_document" => "Searching document".to_string(),
        "compare_documents" => "Comparing documents".to_string(),
        "inspect_spreadsheet" | "analyze_spreadsheet" => "Analyzing spreadsheet".to_string(),
        "create_presentation" => "Creating presentation".to_string(),
        "run_pptx_python" => "Building custom slides with Python".to_string(),
        "create_document" | "export_pdf" => "Creating document".to_string(),
        "create_spreadsheet" => "Creating spreadsheet".to_string(),
        "generate_image" => "Generating image".to_string(),
        "save_memory" | "update_memory" | "delete_memory" => "Updating memory".to_string(),
        "list_notes" | "search_notes" | "get_note" => "Checking notes".to_string(),
        "create_note" | "update_note" | "delete_note" | "convert_note_to_task" => {
            "Updating notes".to_string()
        }
        _ => "Processing tool".to_string(),
    }
}

/// Runs AI-directed file tools emitted in `<aera_tool_call>...</aera_tool_call>` blocks
/// with up to `MAX_FILE_TOOL_STEPS` multi-step execution and optional follow-up synthesis.
#[allow(clippy::too_many_arguments)]
async fn execute_ai_file_tool_loop<S>(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    primary_bound: &VariantBoundProvider,
    model_id: &str,
    provider_id: &str,
    conversation_id: &str,
    base_messages: &[AIMessage],
    initial_response: AIResponse,
    initial_memory_updates: Vec<ai_memory::MemoryUpdateSummary>,
    mut on_status: S,
) -> AIResponse
where
    S: FnMut(&str),
{
    let mut response = initial_response;
    let mut generated_files: Vec<FileRecord> = Vec::new();
    let mut memory_updates: Vec<ai_memory::MemoryUpdateSummary> = initial_memory_updates;
    let mut notes_mutated = false;
    let mut messages = base_messages.to_vec();
    let web_enabled = web_tools::is_web_access_enabled(database);

    let mut step = 0usize;
    let mut last_tool_summaries: Vec<String> = Vec::new();
    while step < file_tools::MAX_FILE_TOOL_STEPS {
        let (clean_text, calls) = file_tools::extract_tool_calls_from_response(&response.content);
        if calls.is_empty() {
            break;
        }
        step += 1;

        let mut tool_summaries: Vec<String> = Vec::new();
        let mut had_read_tool = false;
        let ctx = file_tools::FileToolContext {
            conversation_id: Some(conversation_id.to_string()),
            message_id: None,
            model_used: Some(model_id.to_string()),
            provider_used: Some(provider_id.to_string()),
        };

        for call in calls.into_iter().take(file_tools::MAX_FILE_TOOL_STEPS) {
            let activity = describe_tool_activity(&call.tool_name, &call.arguments);
            on_status(&activity);

            if crate::productivity::notes_tools::is_note_tool_name(&call.tool_name) {
                let (res, mutated) =
                    crate::productivity::notes_tools::execute_note_tool(database, &call);
                if mutated {
                    notes_mutated = true;
                }
                if matches!(
                    res.risk_level,
                    crate::productivity::tools::ToolRiskLevel::Read
                ) {
                    had_read_tool = true;
                }
                let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
                let bounded_payload: String = payload_str.chars().take(18_000).collect();
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}\nData: {}",
                    res.tool_name, res.ok, res.summary, bounded_payload
                ));
                continue;
            }

            if ai_memory::is_memory_tool_name(&call.tool_name) {
                let (res, maybe_update) =
                    ai_memory::execute_memory_tool(database, conversation_id, &call);
                if let Some(upd) = maybe_update {
                    if !memory_updates
                        .iter()
                        .any(|m| m.id == upd.id && m.action == upd.action)
                    {
                        memory_updates.push(upd);
                    }
                }
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}",
                    res.tool_name, res.ok, res.summary
                ));
                continue;
            }

            if web_tools::is_web_tool_name(&call.tool_name) {
                if !web_enabled {
                    tool_summaries.push(format!(
                        "Tool `{}` (ok=false): On-demand web access is disabled in Settings.",
                        call.tool_name
                    ));
                    had_read_tool = true;
                    continue;
                }
                let res = web_tools::execute_web_tool(
                    gateway.http_client(),
                    database,
                    credentials,
                    &call,
                )
                .await;
                had_read_tool = true;
                let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
                let bounded_payload: String = payload_str.chars().take(18_000).collect();
                tool_summaries.push(format!(
                    "Tool `{}` (ok={}): {}\nError: {}\nData: {}",
                    res.tool_name,
                    res.ok,
                    res.summary,
                    res.error.as_deref().unwrap_or("none"),
                    bounded_payload
                ));
                continue;
            }

            if !file_tools::is_file_tool_name(&call.tool_name) {
                continue;
            }
            let Some(dir) = app_data_dir else {
                continue;
            };
            if call.tool_name == "generate_image" {
                match serde_json::from_value::<file_image_gen::ImageGenerationSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(img_spec) => {
                        match file_image_gen::generate_and_store_image(
                            database,
                            dir,
                            gateway.http_client(),
                            credentials,
                            &img_spec,
                            Some(conversation_id),
                            None,
                        )
                        .await
                        {
                            Ok(outcome) => {
                                tool_summaries.push(format!(
                                    "Tool `generate_image` (ok=true): Generated '{}' via {} ({})",
                                    outcome.file.display_name,
                                    outcome.provider_used,
                                    outcome.model_used
                                ));
                                generated_files.push(outcome.file);
                            }
                            Err(err) => {
                                tool_summaries
                                    .push(format!("Tool `generate_image` (ok=false): {}", err));
                            }
                        }
                    }
                    Err(err) => {
                        tool_summaries.push(format!(
                            "Tool `generate_image` (ok=false): Invalid image prompt arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            if call.tool_name == "run_pptx_python" {
                let venv_python = dir.join("python-pptx-venv").join("bin").join("python3");
                if !venv_python.exists() {
                    on_status("Setting up Python slide engine");
                }
                match serde_json::from_value::<crate::files::python_pptx::PythonPptxSpec>(
                    call.arguments.clone(),
                ) {
                    Ok(py_spec) => {
                        on_status("Building custom slides with Python");
                        match crate::files::python_pptx::generate_presentation_with_python(
                            database,
                            dir,
                            &py_spec,
                            Some(conversation_id),
                            None,
                            Some(model_id),
                            Some(provider_id),
                        ) {
                            Ok(outcome) => {
                                tool_summaries.push(format!(
                                    "Tool `run_pptx_python` (ok=true): Generated '{}' ({})",
                                    outcome.file.display_name, outcome.validation_summary
                                ));
                                generated_files.push(outcome.file);
                            }
                            Err(err) => {
                                // Feed Python traceback back to AI so it automatically self-heals and retries
                                had_read_tool = true;
                                tool_summaries
                                    .push(format!("Tool `run_pptx_python` (ok=false): {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        had_read_tool = true;
                        tool_summaries.push(format!(
                            "Tool `run_pptx_python` (ok=false): Invalid arguments: {err}"
                        ));
                    }
                }
                continue;
            }
            let (res, maybe_file) = file_tools::execute_file_tool(database, dir, &call, &ctx);
            if matches!(
                res.risk_level,
                crate::productivity::tools::ToolRiskLevel::Read
            ) {
                had_read_tool = true;
            }
            if let Some(gen_file) = maybe_file {
                generated_files.push(gen_file);
            }
            let payload_str = serde_json::to_string(&res.data).unwrap_or_default();
            let bounded_payload: String = payload_str.chars().take(18_000).collect();
            tool_summaries.push(format!(
                "Tool `{}` (ok={}): {}\nData: {}",
                res.tool_name, res.ok, res.summary, bounded_payload
            ));
        }

        last_tool_summaries = tool_summaries.clone();

        if !had_read_tool {
            // Generation-only step finished: clean XML tags and ensure concise confirmation text
            response.content = if clean_text.is_empty() {
                if !generated_files.is_empty() {
                    let names: Vec<&str> = generated_files
                        .iter()
                        .map(|f| f.display_name.as_str())
                        .collect();
                    format!(
                        "I have generated the requested file(s): **{}**. You can preview, open, or save them directly from the card below.",
                        names.join(", ")
                    )
                } else {
                    tool_summaries.join("\n")
                }
            } else {
                clean_text
            };
            break;
        }

        // Read/inspection tool executed: feed tool results back so AI can synthesize final answer or generate a file
        messages.push(AIMessage {
            role: "assistant".to_string(),
            content: if clean_text.is_empty() {
                "Inspecting the requested file data...".to_string()
            } else {
                clean_text.clone()
            },
        });
        messages.push(AIMessage {
            role: "user".to_string(),
            content: format!(
                "[AERA TOOL EXECUTION RESULTS — Use these factual results to answer the user or invoke a file generation tool if requested. Do not re-call the exact same read tool.]\n\n{}",
                tool_summaries.join("\n\n")
            ),
        });

        on_status("Synthesizing answer");
        let follow_req = build_ai_request(messages.clone(), model_id.to_string());
        match gateway
            .generate_with_provider(primary_bound, follow_req)
            .await
        {
            Ok(next_resp) => {
                response.content = next_resp.content;
            }
            Err(_) => {
                response.content = if clean_text.is_empty() {
                    tool_summaries.join("\n")
                } else {
                    clean_text
                };
                break;
            }
        }
    }

    // Strip any stray tool XML if max steps reached; NEVER return an empty assistant string
    let (final_clean, _) = file_tools::extract_tool_calls_from_response(&response.content);
    response.content = final_clean;

    if response.content.trim().is_empty() {
        if !generated_files.is_empty() {
            let names: Vec<&str> = generated_files
                .iter()
                .map(|f| f.display_name.as_str())
                .collect();
            response.content = format!(
                "File sudah berhasil dibuat: **{}**. Kamu bisa preview, buka, atau simpan langsung dari kartu di bawah.",
                names.join(", ")
            );
        } else if !last_tool_summaries.is_empty() {
            // One final plain-text synthesis pass forbidding further tool calls
            messages.push(AIMessage {
                role: "user".to_string(),
                content: "[FINAL RESPONSE REQUIRED — Do NOT emit any <aera_tool_call> tags. Directly explain the tool results or limitations to the user in plain text.]".to_string(),
            });
            on_status("Synthesizing answer");
            let final_req = build_ai_request(messages, model_id.to_string());
            if let Ok(final_resp) = gateway
                .generate_with_provider(primary_bound, final_req)
                .await
            {
                let (plain, _) = file_tools::extract_tool_calls_from_response(&final_resp.content);
                if !plain.trim().is_empty() {
                    response.content = plain;
                }
            }
            if response.content.trim().is_empty() {
                let first_line = last_tool_summaries
                    .first()
                    .and_then(|s| s.lines().next())
                    .unwrap_or("Aksi tool selesai dijalankan tanpa ringkasan teks dari model.");
                response.content = format!(
                    "Aku sudah mencoba memproses permintaan tersebut ({first_line}), namun model tidak mengembalikan penjelasan teks. Coba tanyakan ulang dengan lebih spesifik atau gunakan mode Conversation/Deep."
                );
            }
        }
    }

    if !generated_files.is_empty() {
        response = response.with_generated_files(generated_files);
    }
    if !memory_updates.is_empty() {
        response = response.with_memory_updates(memory_updates);
    }
    if notes_mutated {
        response = response.with_notes_updated(true);
    }

    response
}

// Menjalankan generasi non-streaming berbasis Provider -> Provider Variant -> Credential -> Shared Adapter -> Model
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn execute_non_streaming_with_variants(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    conversation_id: &str,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    execute_non_streaming_with_variants_and_files(
        database,
        None,
        gateway,
        credentials,
        conversation_id,
        mode,
        None,
    )
    .await
}

pub(crate) async fn execute_non_streaming_with_variants_and_files(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    conversation_id: &str,
    mode: AIResponseMode,
    attachment_file_ids: Option<&[String]>,
) -> Result<AIResponse, String> {
    let initial_memory_updates = extract_memories_for_latest_user_turn(database, conversation_id);
    let mut messages = build_request_messages(database, conversation_id)?;

    let latest_user_prompt = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();

    let (conv_files, active_files, routing_contexts) =
        resolve_turn_file_context(database, app_data_dir, conversation_id, attachment_file_ids);

    if let Some(file_prompt) =
        file_tools::build_file_workspace_system_prompt(&conv_files, &latest_user_prompt)
    {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&file_prompt);
        }
    }

    if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
        let web_prompt =
            web_tools::build_web_tools_system_prompt(web_tools::is_web_access_enabled(database));
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&web_prompt);
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&ai_memory::build_memory_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&crate::productivity::notes_tools::build_notes_tools_system_prompt());
    }

    let variants = provider_variant::list(database)?;
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    )?;

    let config = load_effective_routing_config(database)?;
    let adaptive = adaptive_router::resolve_adaptive_route(
        &config,
        &AdaptiveRoutingInput {
            mode,
            user_prompt: &latest_user_prompt,
            attachments: &routing_contexts,
            require_streaming: false,
            require_tool_calling: !active_files.is_empty(),
        },
        &variants,
        |vid| credentials.has_variant(vid).unwrap_or(false),
        |v| load_cached_models_for_variant_entry(database, v, true),
    )?;
    let resolved = adaptive.resolved;

    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::TextGeneration,
    )?;
    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::SystemInstruction,
    )?;

    let primary_vid = resolved
        .primary_variant_id
        .as_deref()
        .ok_or_else(|| "Primary variant ID is missing.".to_string())?;
    let primary_bound = registry.resolve_variant_provider(primary_vid, credentials)?;
    let primary_attachments = prepare_multimodal_attachments(
        database,
        app_data_dir,
        &active_files,
        &adaptive.primary_capabilities,
    );
    let primary_model_for_tools = resolved.primary_api_model.clone();
    let primary_request = build_ai_request_with_attachments(
        messages.clone(),
        resolved.primary_api_model,
        primary_attachments,
    );

    let fallback_bound: Option<(VariantBoundProvider, AIRequest)> = match &resolved.fallback {
        Some((fb_provider_id, Some(fb_vid), fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::TextGeneration)
                .is_ok()
            {
                let fb_caps = catalog::infer_model_capabilities(fb_provider_id, fb_model);
                let fb_atts =
                    prepare_multimodal_attachments(database, app_data_dir, &active_files, &fb_caps);
                registry
                    .resolve_variant_provider(fb_vid, credentials)
                    .ok()
                    .map(|p| {
                        (
                            p,
                            build_ai_request_with_attachments(
                                messages.clone(),
                                fb_model.clone(),
                                fb_atts,
                            ),
                        )
                    })
            } else {
                None
            }
        }
        _ => None,
    };

    match gateway
        .generate_with_fallback(
            &primary_bound,
            fallback_bound.as_ref().map(|(provider, request)| {
                (
                    provider as &dyn crate::ai::providers::AIProvider,
                    request.clone(),
                )
            }),
            primary_request,
        )
        .await
    {
        Ok(mut response) => {
            let mut routing_meta = adaptive.metadata;
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_prov, Some(fb_vid), fb_mod)) = &resolved.fallback {
                        record_variant_verification(database, fb_vid, true);
                        routing_meta.actual_provider = fb_prov.clone();
                        routing_meta.actual_variant_id = Some(fb_vid.clone());
                        routing_meta.actual_model = fb_mod.clone();
                        routing_meta.actual_model_display_name =
                            catalog::humanize_model_display_name(fb_prov, fb_mod);
                    }
                } else {
                    record_variant_verification(database, primary_vid, true);
                }
            }
            response = execute_ai_file_tool_loop(
                database,
                app_data_dir,
                gateway,
                credentials,
                &primary_bound,
                &primary_model_for_tools,
                &resolved.primary_provider,
                conversation_id,
                &messages,
                response,
                initial_memory_updates,
                |_| {},
            )
            .await;
            response = response.with_routing(routing_meta);
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_variant_verification(database, primary_vid, false);
            }
            Err(format_ai_error(&resolved.primary_provider, &error))
        }
    }
}

// Menjalankan generasi non-streaming terpusat lintas semua provider terdaftar (dipertahankan untuk pengujian registry langsung)
#[allow(dead_code)]
pub(crate) async fn execute_non_streaming_with_registry(
    database: &Database,
    gateway: &AIGateway,
    registry: &ProviderRegistry,
    conversation_id: &str,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    extract_memories_for_latest_user_turn(database, conversation_id);
    let messages = build_request_messages(database, conversation_id)?;

    let config = load_effective_routing_config(database)?;
    let resolved = config.resolve_for_mode(mode, |p| registry.is_available(p))?;

    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::TextGeneration,
    )?;
    registry.validate_capability(
        &resolved.primary_provider,
        ProviderCapability::SystemInstruction,
    )?;

    let primary_provider = registry.get(&resolved.primary_provider)?;
    let primary_request = build_ai_request(messages.clone(), resolved.primary_api_model);

    let fallback_pair = match &resolved.fallback {
        Some((fb_provider_id, _, fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::TextGeneration)
                .is_ok()
            {
                registry
                    .get(fb_provider_id)
                    .ok()
                    .map(|p| (p, build_ai_request(messages, fb_model.clone())))
            } else {
                None
            }
        }
        None => None,
    };

    match gateway
        .generate_with_fallback(
            primary_provider.as_ref(),
            fallback_pair
                .as_ref()
                .map(|(provider, request)| (provider.as_ref(), request.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => {
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_id, _, _)) = &resolved.fallback {
                        record_provider_verification(database, fb_id, true);
                    }
                } else {
                    record_provider_verification(database, &resolved.primary_provider, true);
                }
            }
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_provider_verification(database, &resolved.primary_provider, false);
            }
            Err(format_ai_error(&resolved.primary_provider, &error))
        }
    }
}

#[tauri::command]
pub async fn generate_ai_response(
    conversation_id: String,
    mode: AIResponseMode,
    attachment_file_ids: Option<Vec<String>>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIResponse, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    execute_non_streaming_with_variants_and_files(
        &app_state.database,
        Some(&app_state.app_data_dir),
        gateway.as_ref(),
        &store,
        &conversation_id,
        mode,
        attachment_file_ids.as_deref(),
    )
    .await
}

// Menyimpan status pembatalan untuk stream AI yang sedang berjalan
pub struct StreamRegistry {
    active: Mutex<HashMap<String, StreamCancelToken>>,
}

impl Default for StreamRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamRegistry {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
        }
    }

    fn register(&self, stream_id: &str) -> StreamCancelToken {
        let token = StreamCancelToken::new();
        if let Ok(mut map) = self.active.lock() {
            map.insert(stream_id.to_string(), token.clone());
        }
        token
    }

    pub fn cancel(&self, stream_id: &str) -> bool {
        if let Ok(map) = self.active.lock() {
            if let Some(token) = map.get(stream_id) {
                token.cancel();
                return true;
            }
        }
        false
    }

    fn remove(&self, stream_id: &str) {
        if let Ok(mut map) = self.active.lock() {
            map.remove(stream_id);
        }
    }

    #[cfg(test)]
    fn contains(&self, stream_id: &str) -> bool {
        self.active
            .lock()
            .map(|map| map.contains_key(stream_id))
            .unwrap_or(false)
    }
}

// Guard RAII untuk memastikan StreamRegistry selalu dibersihkan saat stream selesai, gagal, atau dibatalkan
struct StreamRegistrationGuard<'a> {
    registry: &'a StreamRegistry,
    stream_id: String,
}

impl<'a> StreamRegistrationGuard<'a> {
    fn register(registry: &'a StreamRegistry, stream_id: &str) -> (Self, StreamCancelToken) {
        let token = registry.register(stream_id);
        (
            Self {
                registry,
                stream_id: stream_id.to_string(),
            },
            token,
        )
    }
}

impl Drop for StreamRegistrationGuard<'_> {
    fn drop(&mut self) {
        self.registry.remove(&self.stream_id);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Chunk { delta: String },
    Status { status: String },
    Done { response: AIResponse },
    Error { message: String },
}

// Menjalankan streaming AI berbasis Provider -> Provider Variant -> Credential -> Shared Adapter -> Model
#[allow(dead_code)]
pub(crate) async fn execute_streaming_with_variants<F>(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    execute_streaming_with_variants_and_files(
        database,
        None,
        gateway,
        credentials,
        stream_registry,
        stream_id,
        conversation_id,
        mode,
        None,
        emit_event,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_streaming_with_variants_and_files<F>(
    database: &Database,
    app_data_dir: Option<&Path>,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    attachment_file_ids: Option<&[String]>,
    mut emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    let (_stream_guard, cancel_token) =
        StreamRegistrationGuard::register(stream_registry, stream_id);

    let initial_memory_updates = extract_memories_for_latest_user_turn(database, conversation_id);
    let mut messages = match build_request_messages(database, conversation_id) {
        Ok(msgs) => msgs,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let latest_user_prompt = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .unwrap_or_default();

    let (conv_files, active_files, routing_contexts) =
        resolve_turn_file_context(database, app_data_dir, conversation_id, attachment_file_ids);

    if let Some(file_prompt) =
        file_tools::build_file_workspace_system_prompt(&conv_files, &latest_user_prompt)
    {
        if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
            sys_msg.content.push_str("\n\n");
            sys_msg.content.push_str(&file_prompt);
        }
    }

    if let Some(sys_msg) = messages.first_mut().filter(|m| m.role == "system") {
        let web_prompt =
            web_tools::build_web_tools_system_prompt(web_tools::is_web_access_enabled(database));
        sys_msg.content.push_str("\n\n");
        sys_msg.content.push_str(&web_prompt);
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&ai_memory::build_memory_tools_system_prompt());
        sys_msg.content.push_str("\n\n");
        sys_msg
            .content
            .push_str(&crate::productivity::notes_tools::build_notes_tools_system_prompt());
    }

    let variants = match provider_variant::list(database) {
        Ok(v) => v,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let registry = match gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    ) {
        Ok(reg) => reg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let adaptive = match adaptive_router::resolve_adaptive_route(
        &config,
        &AdaptiveRoutingInput {
            mode,
            user_prompt: &latest_user_prompt,
            attachments: &routing_contexts,
            require_streaming: true,
            require_tool_calling: !active_files.is_empty(),
        },
        &variants,
        |vid| credentials.has_variant(vid).unwrap_or(false),
        |v| load_cached_models_for_variant_entry(database, v, true),
    ) {
        Ok(dec) => dec,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };
    let resolved = adaptive.resolved;

    if registry
        .validate_capability(&resolved.primary_provider, ProviderCapability::Streaming)
        .is_err()
        || registry
            .validate_capability(&resolved.primary_provider, ProviderCapability::Cancellation)
            .is_err()
    {
        let msg = format!(
            "Unsupported capability: streaming is not supported by provider '{}'",
            provider_display_name(&resolved.primary_provider)
        );
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    }

    let Some(primary_vid) = resolved.primary_variant_id.clone() else {
        let msg = "Primary variant ID is missing.".to_string();
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    };

    let primary_bound = match registry.resolve_variant_provider(&primary_vid, credentials) {
        Ok(bound) => bound,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let primary_attachments = prepare_multimodal_attachments(
        database,
        app_data_dir,
        &active_files,
        &adaptive.primary_capabilities,
    );
    let primary_model_for_tools = resolved.primary_api_model.clone();
    let primary_request = build_ai_request_with_attachments(
        messages.clone(),
        resolved.primary_api_model,
        primary_attachments,
    );

    let fallback_bound: Option<(VariantBoundProvider, AIRequest)> = match &resolved.fallback {
        Some((fb_provider_id, Some(fb_vid), fb_model)) => {
            if registry
                .validate_capability(fb_provider_id, ProviderCapability::Streaming)
                .is_ok()
            {
                let fb_caps = catalog::infer_model_capabilities(fb_provider_id, fb_model);
                let fb_atts =
                    prepare_multimodal_attachments(database, app_data_dir, &active_files, &fb_caps);
                registry
                    .resolve_variant_provider(fb_vid, credentials)
                    .ok()
                    .map(|p| {
                        (
                            p,
                            build_ai_request_with_attachments(
                                messages.clone(),
                                fb_model.clone(),
                                fb_atts,
                            ),
                        )
                    })
            } else {
                None
            }
        }
        _ => None,
    };

    let mut stream_filter = file_tools::ToolCallStreamFilter::new();
    let final_result = gateway::execute_stream_with_fallback(
        &primary_bound,
        fallback_bound
            .as_ref()
            .map(|(provider, request)| (provider as &dyn StreamProvider, request.clone())),
        primary_request,
        &cancel_token,
        |delta| {
            let safe_delta = stream_filter.push(delta);
            if !safe_delta.is_empty() {
                emit_event(StreamEvent::Chunk { delta: safe_delta });
            }
        },
    )
    .await;
    let remaining_safe = stream_filter.finish();
    if !remaining_safe.is_empty() {
        emit_event(StreamEvent::Chunk {
            delta: remaining_safe,
        });
    }

    match final_result {
        Ok(mut response) => {
            let mut routing_meta = adaptive.metadata;
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_prov, Some(fb_vid), fb_mod)) = &resolved.fallback {
                        record_variant_verification(database, fb_vid, true);
                        routing_meta.actual_provider = fb_prov.clone();
                        routing_meta.actual_variant_id = Some(fb_vid.clone());
                        routing_meta.actual_model = fb_mod.clone();
                        routing_meta.actual_model_display_name =
                            catalog::humanize_model_display_name(fb_prov, fb_mod);
                    }
                } else {
                    record_variant_verification(database, &primary_vid, true);
                }
            }
            response = execute_ai_file_tool_loop(
                database,
                app_data_dir,
                gateway,
                credentials,
                &primary_bound,
                &primary_model_for_tools,
                &resolved.primary_provider,
                conversation_id,
                &messages,
                response,
                initial_memory_updates,
                |status| {
                    emit_event(StreamEvent::Status {
                        status: status.to_string(),
                    });
                },
            )
            .await;
            response = response.with_routing(routing_meta);
            emit_event(StreamEvent::Done {
                response: response.clone(),
            });
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_variant_verification(database, &primary_vid, false);
            }
            let msg = format_ai_error(&resolved.primary_provider, &error);
            emit_event(StreamEvent::Error {
                message: msg.clone(),
            });
            Err(msg)
        }
    }
}

// Menjalankan streaming AI lintas provider dengan jaminan tepat satu terminal event (Done ATAU Error)
// dan pembersihan otomatis StreamRegistry lewat RAII guard (dipertahankan untuk pengujian unit registry).
#[allow(dead_code)]
pub(crate) async fn execute_streaming_with_registry<F>(
    database: &Database,
    registry: &ProviderRegistry,
    stream_registry: &StreamRegistry,
    stream_id: &str,
    conversation_id: &str,
    mode: AIResponseMode,
    mut emit_event: F,
) -> Result<AIResponse, String>
where
    F: FnMut(StreamEvent) + Send,
{
    let (_stream_guard, cancel_token) =
        StreamRegistrationGuard::register(stream_registry, stream_id);

    extract_memories_for_latest_user_turn(database, conversation_id);
    let messages = match build_request_messages(database, conversation_id) {
        Ok(msgs) => msgs,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let resolved = match config.resolve_for_mode(mode, |p| registry.is_available(p)) {
        Ok(r) => r,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    if registry
        .validate_capability(&resolved.primary_provider, ProviderCapability::Streaming)
        .is_err()
        || registry
            .validate_capability(&resolved.primary_provider, ProviderCapability::Cancellation)
            .is_err()
    {
        let msg = format!(
            "Unsupported capability: streaming is not supported by provider '{}'",
            provider_display_name(&resolved.primary_provider)
        );
        emit_event(StreamEvent::Error {
            message: msg.clone(),
        });
        return Err(msg);
    }

    let primary_stream = match registry.get_stream(&resolved.primary_provider) {
        Ok(provider) => provider,
        Err(err) => {
            emit_event(StreamEvent::Error {
                message: err.clone(),
            });
            return Err(err);
        }
    };

    let primary_request = build_ai_request(messages.clone(), resolved.primary_api_model);

    let fallback_stream_pair: Option<(Arc<dyn StreamProvider>, AIRequest)> =
        match &resolved.fallback {
            Some((fb_provider_id, _, fb_model)) => registry
                .get_stream(fb_provider_id)
                .ok()
                .map(|p| (p, build_ai_request(messages, fb_model.clone()))),
            None => None,
        };

    let final_result = gateway::execute_stream_with_fallback(
        primary_stream.as_ref(),
        fallback_stream_pair
            .as_ref()
            .map(|(provider, request)| (provider.as_ref(), request.clone())),
        primary_request,
        &cancel_token,
        |delta| {
            emit_event(StreamEvent::Chunk {
                delta: delta.to_string(),
            });
        },
    )
    .await;

    match final_result {
        Ok(response) => {
            if let Some(meta) = &response.fallback {
                if meta.fallback_used {
                    if let Some((fb_id, _, _)) = &resolved.fallback {
                        record_provider_verification(database, fb_id, true);
                    }
                } else {
                    record_provider_verification(database, &resolved.primary_provider, true);
                }
            }
            emit_event(StreamEvent::Done {
                response: response.clone(),
            });
            Ok(response)
        }
        Err(error) => {
            if error == AIError::Authentication {
                record_provider_verification(database, &resolved.primary_provider, false);
            }
            let msg = format_ai_error(&resolved.primary_provider, &error);
            emit_event(StreamEvent::Error {
                message: msg.clone(),
            });
            Err(msg)
        }
    }
}

#[tauri::command]
pub fn get_web_search_config(
    app_state: State<'_, AppState>,
) -> Result<web_tools::WebSearchConfigStatus, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    Ok(web_tools::get_web_search_config_status(
        &app_state.database,
        &store,
    ))
}

#[tauri::command]
pub fn save_web_search_config(
    provider: String,
    api_key: Option<String>,
    clear_key: Option<bool>,
    app_state: State<'_, AppState>,
) -> Result<web_tools::WebSearchConfigStatus, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    web_tools::save_web_search_config(
        &app_state.database,
        &store,
        &provider,
        api_key.as_deref(),
        clear_key.unwrap_or(false),
    )
}

#[tauri::command]
pub async fn generate_ai_response_stream(
    stream_id: String,
    conversation_id: String,
    mode: AIResponseMode,
    attachment_file_ids: Option<Vec<String>>,
    on_event: Channel<StreamEvent>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> Result<AIResponse, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);

    execute_streaming_with_variants_and_files(
        &app_state.database,
        Some(&app_state.app_data_dir),
        gateway.as_ref(),
        &store,
        stream_registry.as_ref(),
        &stream_id,
        &conversation_id,
        mode,
        attachment_file_ids.as_deref(),
        |event| {
            let _ = on_event.send(event);
        },
    )
    .await
}

#[tauri::command]
pub fn cancel_ai_stream(
    stream_id: String,
    stream_registry: State<'_, Arc<StreamRegistry>>,
) -> bool {
    stream_registry.cancel(&stream_id)
}

#[tauri::command]
pub fn list_providers_metadata(
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<ProviderMetadata>, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        &store,
    )?;
    Ok(registry.list_metadata())
}

#[tauri::command]
pub fn get_routing_config(app_state: State<'_, AppState>) -> Result<RoutingConfig, String> {
    if let Some(saved) = settings::get(&app_state.database, ROUTING_SETTING_KEY)? {
        if let Ok(parsed) = serde_json::from_str::<RoutingConfig>(&saved) {
            let all_empty = parsed.quick.model.trim().is_empty()
                && parsed.conversation.model.trim().is_empty()
                && parsed.deep.model.trim().is_empty();
            if !all_empty {
                return Ok(parsed.normalized().unwrap_or(parsed));
            }
        }
    }

    // Untuk instalasi baru tanpa routing tersimpan, isi variant_id awal hanya bila tersedia varian aktif tunggal yang jelas.
    let mut defaults = RoutingConfig::recommended_defaults();
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database).unwrap_or_default();
    let pick_active = |provider_id: &str| -> Option<String> {
        variants
            .iter()
            .find(|v| {
                v.provider_id == provider_id
                    && v.enabled
                    && store.has_variant(&v.id).unwrap_or(false)
            })
            .map(|v| v.id.clone())
    };
    for mode in [
        AIResponseMode::Quick,
        AIResponseMode::Conversation,
        AIResponseMode::Deep,
    ] {
        let route = defaults.get_route_mut(mode);
        route.variant_id = pick_active(&route.provider);
        if let Some(fb_p) = &route.fallback_provider {
            route.fallback_variant_id = pick_active(fb_p);
        }
    }
    Ok(defaults)
}

#[tauri::command]
pub fn save_routing_config(
    config: RoutingConfig,
    app_state: State<'_, AppState>,
) -> Result<RoutingConfig, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let normalized = config.validate_with_variants(
        |vid| variants.iter().find(|v| v.id == vid).cloned(),
        |vid| store.has_variant(vid).unwrap_or(false),
    )?;
    let serialized = serde_json::to_string(&normalized)
        .map_err(|err| format!("Failed to serialize routing configuration: {err}"))?;
    settings::set(&app_state.database, ROUTING_SETTING_KEY, &serialized)?;
    Ok(normalized)
}

fn load_cached_dynamic_models(database: &Database, provider: &str) -> Vec<String> {
    settings::get(database, &models_cache_setting_key(provider))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn load_cached_variant_models(database: &Database, variant_id: &str) -> Option<Vec<String>> {
    settings::get(database, &variant_models_cache_setting_key(variant_id))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
}

fn save_cached_variant_models(database: &Database, variant_id: &str, models: &[String]) {
    if let Ok(serialized) = serde_json::to_string(models) {
        let _ = settings::set(
            database,
            &variant_models_cache_setting_key(variant_id),
            &serialized,
        );
    }
}

pub(crate) async fn list_models_for_variant_with_store(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    provider_id: &str,
    variant: &ProviderVariantRecord,
    refresh: bool,
) -> Result<Vec<ModelCatalogEntry>, String> {
    if variant.provider_id != provider_id {
        return Err(format!(
            "Variant '{}' belongs to {} and not {}.",
            variant.name,
            provider_display_name(&variant.provider_id),
            provider_display_name(provider_id)
        ));
    }

    let variants = vec![variant.clone()];
    let registry = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    )?;
    registry.validate_capability(provider_id, ProviderCapability::DynamicModelListing)?;

    let available = registry.is_variant_available(&variant.id);

    let (dynamic_ids, has_refreshed) = if refresh {
        let api_key = credentials.get_variant(&variant.id)?.ok_or_else(|| {
            format!(
                "Variant '{}' ({}) has no API key configured. Add its API key first.",
                variant.name,
                provider_display_name(provider_id)
            )
        })?;

        let (_, adapter) = registry.get_variant_adapter(&variant.id)?;
        let fetched = adapter.list_models_with_api_key(&api_key).await?;
        record_variant_verification(database, &variant.id, true);
        save_cached_variant_models(database, &variant.id, &fetched);
        (fetched, true)
    } else if let Some(cached) = load_cached_variant_models(database, &variant.id) {
        (cached, true)
    } else {
        (Vec::new(), false)
    };

    catalog::build_variant_catalog(
        provider_id,
        &variant.id,
        &dynamic_ids,
        has_refreshed,
        available,
    )
}

#[tauri::command]
pub async fn list_provider_models(
    provider: String,
    variant_id: Option<String>,
    refresh: bool,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let provider_id = provider.trim();
    if !is_supported_provider(provider_id) {
        return Err(format!("Unsupported provider '{provider_id}'"));
    }

    let store = EncryptedVaultStore::new(&app_state.app_data_dir);

    if let Some(vid) = variant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let variant = provider_variant::get(&app_state.database, vid)?
            .ok_or_else(|| format!("Provider variant '{}' was not found.", vid))?;
        return list_models_for_variant_with_store(
            &app_state.database,
            gateway.as_ref(),
            &store,
            provider_id,
            &variant,
            refresh,
        )
        .await;
    }

    // Bila `variant_id` tidak dikirim: cari varian aktif & terkonfigurasi milik provider jika ada
    let variants = provider_variant::list_by_provider(&app_state.database, provider_id)?;
    if let Some(first_configured) = variants
        .iter()
        .find(|v| v.enabled && store.has_variant(&v.id).unwrap_or(false))
        .or_else(|| variants.first())
    {
        return list_models_for_variant_with_store(
            &app_state.database,
            gateway.as_ref(),
            &store,
            provider_id,
            first_configured,
            refresh,
        )
        .await;
    }

    if refresh {
        return Err(format!(
            "No variant configured for {}. Add a variant and API key in Settings first.",
            provider_display_name(provider_id)
        ));
    }

    let cached = load_cached_dynamic_models(&app_state.database, provider_id);
    catalog::build_provider_catalog(provider_id, &cached, false)
}

#[tauri::command]
pub fn list_unified_model_catalog(
    app_state: State<'_, AppState>,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let store = EncryptedVaultStore::new(&app_state.app_data_dir);
    let variants = provider_variant::list(&app_state.database)?;
    let mut dynamic_by_provider = BTreeMap::new();

    for provider in SUPPORTED_PROVIDERS {
        let mut combined = load_cached_dynamic_models(&app_state.database, provider);
        for v in variants.iter().filter(|v| v.provider_id == provider) {
            if let Some(cached) = load_cached_variant_models(&app_state.database, &v.id) {
                combined.extend(cached);
            }
        }
        dynamic_by_provider.insert(provider.to_string(), combined);
    }

    Ok(catalog::build_unified_catalog(
        |provider| {
            variants.iter().any(|v| {
                v.provider_id == provider && v.enabled && store.has_variant(&v.id).unwrap_or(false)
            })
        },
        &dynamic_by_provider,
    ))
}

// Mengambil daftar model TokenMurah untuk kompatibilitas halaman pengaturan
#[tauri::command]
pub async fn list_tokenmurah_models(
    variant_id: Option<String>,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<Vec<String>, String> {
    let entries = list_provider_models(
        "tokenmurah".to_string(),
        variant_id,
        true,
        app_state,
        gateway,
    )
    .await?;
    Ok(entries.into_iter().map(|e| e.api_model_id).collect())
}

// Command khusus untuk menguji AI Chat tanpa API key
#[tauri::command]
pub async fn generate_mock_ai_response(
    message: String,
    mode: AIResponseMode,
) -> Result<AIResponse, String> {
    // Mock hanya boleh digunakan pada development build
    #[cfg(debug_assertions)]
    {
        let gateway = AIGateway::new();
        let provider = MockProvider::success();

        // Menentukan nama model berdasarkan mode yang dipilih
        let model = match mode {
            AIResponseMode::Quick => "mock-quick",
            AIResponseMode::Conversation => "mock-conversation",
            AIResponseMode::Deep => "mock-deep",
        };

        // Menyiapkan request untuk Mock Provider
        let request = AIRequest::new(
            vec![AIMessage {
                role: "user".to_string(),
                content: message,
            }],
            model,
        );

        // Memproses request melalui AI Gateway
        gateway
            .generate_with_provider(&provider, request)
            .await
            .map_err(|error| format!("Mock AI failed: {error:?}"))
    }

    // Menolak penggunaan Mock pada production build
    #[cfg(not(debug_assertions))]
    {
        let _ = (message, mode);
        Err("Mock AI hanya tersedia pada development build".to_string())
    }
}

// Menghasilkan ringkasan judul percakapan lewat mode Quick berbasis Provider Variant (fallback lokal jika gagal/offline)
pub(crate) async fn summarize_title_with_variants(
    database: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let fallback = ai_title::fallback_summary_title(first_user_message);

    let Ok(variants) = provider_variant::list(database) else {
        return fallback;
    };
    let Ok(registry) = gateway::build_centralized_registry_with_variants(
        gateway.http_client(),
        &variants,
        credentials,
    ) else {
        return fallback;
    };

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(_) => return fallback,
    };

    let quick_route = config.get_route(AIResponseMode::Quick).clone();
    let prompt_messages = ai_title::build_title_prompt(first_user_message, assistant_preview);

    let resolve_route_variant = |provider_id: &str, vid_opt: &Option<String>| -> Option<String> {
        if let Some(vid) = vid_opt.as_deref() {
            if registry.is_variant_available(vid) {
                return Some(vid.to_string());
            }
        }
        variants
            .iter()
            .find(|v| v.provider_id == provider_id && registry.is_variant_available(&v.id))
            .map(|v| v.id.clone())
    };

    let (primary_vid, primary_model, secondary_opt) =
        if let Some(pvid) = resolve_route_variant(&quick_route.provider, &quick_route.variant_id) {
            let fb = match (&quick_route.fallback_provider, &quick_route.fallback_model) {
                (Some(fb_p), Some(fb_m)) => {
                    resolve_route_variant(fb_p, &quick_route.fallback_variant_id)
                        .map(|fb_vid| (fb_p.clone(), fb_vid, fb_m.clone()))
                }
                _ => None,
            };
            (pvid, quick_route.model, fb)
        } else if let (Some(fb_p), Some(fb_m)) =
            (&quick_route.fallback_provider, &quick_route.fallback_model)
        {
            if let Some(fb_vid) = resolve_route_variant(fb_p, &quick_route.fallback_variant_id) {
                (fb_vid, fb_m.clone(), None)
            } else {
                return fallback;
            }
        } else {
            return fallback;
        };

    let Ok(primary_bound) = registry.resolve_variant_provider(&primary_vid, credentials) else {
        return fallback;
    };
    let Ok(primary_entry) = catalog::resolve_and_validate_model(
        &variants
            .iter()
            .find(|v| v.id == primary_vid)
            .map(|v| v.provider_id.clone())
            .unwrap_or_default(),
        &primary_model,
        true,
    ) else {
        return fallback;
    };

    let primary_request = build_ai_request(prompt_messages.clone(), primary_entry.api_model_id);
    let fallback_pair = secondary_opt.and_then(|(fb_pid, fb_vid, fb_model)| {
        let fb_entry = catalog::resolve_and_validate_model(&fb_pid, &fb_model, true).ok()?;
        let fb_bound = registry
            .resolve_variant_provider(&fb_vid, credentials)
            .ok()?;
        Some((
            fb_bound,
            build_ai_request(prompt_messages, fb_entry.api_model_id),
        ))
    });

    match gateway
        .generate_with_fallback(
            &primary_bound,
            fallback_pair
                .as_ref()
                .map(|(p, req)| (p as &dyn crate::ai::providers::AIProvider, req.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => ai_title::sanitize_generated_title(&response.content).unwrap_or(fallback),
        Err(_) => fallback,
    }
}

// Menghasilkan ringkasan judul percakapan lewat mode Quick lintas provider terdaftar (dipertahankan untuk pengujian registry langsung)
#[allow(dead_code)]
pub(crate) async fn summarize_title_with_registry(
    database: &Database,
    gateway: &AIGateway,
    registry: &ProviderRegistry,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let fallback = ai_title::fallback_summary_title(first_user_message);

    let config = match load_effective_routing_config(database) {
        Ok(cfg) => cfg,
        Err(_) => return fallback,
    };

    let quick_route = config.get_route(AIResponseMode::Quick).clone();
    let prompt_messages = ai_title::build_title_prompt(first_user_message, assistant_preview);

    // Pilih primary Quick jika tersedia; jika primary Quick belum dikonfigurasi tapi fallback Quick tersedia, gunakan fallback Quick.
    let (primary_id, primary_model, secondary_opt) = if registry.is_available(&quick_route.provider)
    {
        let fb = match (&quick_route.fallback_provider, &quick_route.fallback_model) {
            (Some(fb_p), Some(fb_m)) if registry.is_available(fb_p) => {
                Some((fb_p.clone(), fb_m.clone()))
            }
            _ => None,
        };
        (quick_route.provider, quick_route.model, fb)
    } else if let (Some(fb_p), Some(fb_m)) =
        (&quick_route.fallback_provider, &quick_route.fallback_model)
    {
        if registry.is_available(fb_p) {
            (fb_p.clone(), fb_m.clone(), None)
        } else {
            return fallback;
        }
    } else {
        return fallback;
    };

    let Ok(primary_entry) = catalog::resolve_and_validate_model(&primary_id, &primary_model, true)
    else {
        return fallback;
    };
    let Ok(primary_provider) = registry.get(&primary_id) else {
        return fallback;
    };

    let primary_request = build_ai_request(prompt_messages.clone(), primary_entry.api_model_id);
    let fallback_pair = secondary_opt.and_then(|(fb_id, fb_model)| {
        let fb_entry = catalog::resolve_and_validate_model(&fb_id, &fb_model, true).ok()?;
        let fb_prov = registry.get(&fb_id).ok()?;
        Some((
            fb_prov,
            build_ai_request(prompt_messages, fb_entry.api_model_id),
        ))
    });

    match gateway
        .generate_with_fallback(
            primary_provider.as_ref(),
            fallback_pair
                .as_ref()
                .map(|(p, req)| (p.as_ref(), req.clone())),
            primary_request,
        )
        .await
    {
        Ok(response) => ai_title::sanitize_generated_title(&response.content).unwrap_or(fallback),
        Err(_) => fallback,
    }
}

async fn summarize_title_with_ai_or_fallback(
    app_data_dir: &std::path::Path,
    database: &Database,
    gateway: &AIGateway,
    first_user_message: &str,
    assistant_preview: Option<&str>,
) -> String {
    let store = EncryptedVaultStore::new(app_data_dir);
    summarize_title_with_variants(
        database,
        gateway,
        &store,
        first_user_message,
        assistant_preview,
    )
    .await
}

#[tauri::command]
pub async fn generate_conversation_title(
    conversation_id: String,
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<String, String> {
    let messages = message::list(&app_state.database, conversation_id.clone())?;
    let first_user = messages
        .iter()
        .find(|m| m.role == "user")
        .map(|m| m.content.clone())
        .ok_or_else(|| "Conversation has no user messages".to_string())?;

    let assistant_preview = messages
        .iter()
        .find(|m| m.role == "assistant")
        .map(|m| m.content.clone());

    let new_title = summarize_title_with_ai_or_fallback(
        &app_state.app_data_dir,
        &app_state.database,
        gateway.as_ref(),
        &first_user,
        assistant_preview.as_deref(),
    )
    .await;

    conversation_repo::update_title_preserving_timestamp(
        &app_state.database,
        &conversation_id,
        new_title.clone(),
    )?;

    Ok(new_title)
}

#[tauri::command]
pub async fn summarize_existing_conversation_titles(
    app_state: State<'_, AppState>,
    gateway: State<'_, Arc<AIGateway>>,
) -> Result<usize, String> {
    let mut all_conversations = conversation_repo::list(&app_state.database)?;
    let archived = conversation_repo::list_archived(&app_state.database)?;
    all_conversations.extend(archived);

    let mut updated_count = 0usize;

    for conv in all_conversations {
        if updated_count >= 20 {
            break;
        }

        let Ok(messages) = message::list(&app_state.database, conv.id.clone()) else {
            continue;
        };

        let Some(first_user) = messages.iter().find(|m| m.role == "user") else {
            continue;
        };

        if !ai_title::should_summarize_existing_title(&conv.title, &first_user.content) {
            continue;
        }

        let assistant_preview = messages
            .iter()
            .find(|m| m.role == "assistant")
            .map(|m| m.content.as_str());

        let summarized = summarize_title_with_ai_or_fallback(
            &app_state.app_data_dir,
            &app_state.database,
            gateway.as_ref(),
            &first_user.content,
            assistant_preview,
        )
        .await;

        if summarized != conv.title
            && conversation_repo::update_title_preserving_timestamp(
                &app_state.database,
                &conv.id,
                summarized,
            )
            .is_ok()
        {
            updated_count += 1;
        }
    }

    Ok(updated_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::conversation;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_ai_hist_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    #[test]
    fn loads_chronological_history_isolated_per_conversation() {
        let (db, path) = temp_db();
        let conv_a = conversation::create(&db, "Conv A".to_string()).unwrap();
        let conv_b = conversation::create(&db, "Conv B".to_string()).unwrap();

        message::create(
            &db,
            conv_a.id.clone(),
            "user".to_string(),
            "First".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv_a.id.clone(),
            "assistant".to_string(),
            "Reply 1".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv_a.id.clone(),
            "user".to_string(),
            "Second".to_string(),
            None,
            None,
        )
        .unwrap();

        message::create(
            &db,
            conv_b.id.clone(),
            "user".to_string(),
            "Other chat".to_string(),
            None,
            None,
        )
        .unwrap();

        let hist_a = load_conversation_history(&db, &conv_a.id).unwrap();
        assert_eq!(hist_a.len(), 3);
        assert_eq!(hist_a[0].role, "user");
        assert_eq!(hist_a[0].content, "First");
        assert_eq!(hist_a[1].role, "assistant");
        assert_eq!(hist_a[1].content, "Reply 1");
        assert_eq!(hist_a[2].role, "user");
        assert_eq!(hist_a[2].content, "Second");

        let hist_b = load_conversation_history(&db, &conv_b.id).unwrap();
        assert_eq!(hist_b.len(), 1);
        assert_eq!(hist_b[0].content, "Other chat");

        assert!(load_conversation_history(&db, "").is_err());
        assert!(load_conversation_history(&db, "nonexistent-id").is_err());

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn builds_request_with_single_system_identity_and_chronological_history() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Identity Test".to_string()).unwrap();

        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Hi Aera".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv.id.clone(),
            "assistant".to_string(),
            "Hello! How can I help?".to_string(),
            None,
            None,
        )
        .unwrap();
        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Who are you?".to_string(),
            None,
            None,
        )
        .unwrap();

        // Both non-streaming and streaming commands call build_request_messages + build_ai_request
        let messages = build_request_messages(&db, &conv.id).unwrap();
        let non_stream_req = build_ai_request(messages.clone(), "model-a".to_string());
        let stream_req = build_ai_request(messages, "model-b".to_string());

        for req in [&non_stream_req, &stream_req] {
            assert_eq!(req.messages.len(), 4);
            assert_eq!(req.messages[0].role, "system");
            assert!(
                req.messages[0]
                    .content
                    .contains(identity::AERA_SYSTEM_PROMPT)
            );
            assert!(req.messages[0].content.contains("User Preferences"));
            assert_eq!(
                req.messages.iter().filter(|m| m.role == "system").count(),
                1
            );
            assert_eq!(req.messages[1].role, "user");
            assert_eq!(req.messages[1].content, "Hi Aera");
            assert_eq!(req.messages[2].role, "assistant");
            assert_eq!(req.messages[2].content, "Hello! How can I help?");
            assert_eq!(req.messages[3].role, "user");
            assert_eq!(req.messages[3].content, "Who are you?");
        }

        // Verify system prompt was not persisted into SQLite
        let stored = message::list(&db, conv.id).unwrap();
        assert_eq!(stored.len(), 3);
        assert!(stored.iter().all(|m| m.role != "system"));

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan hanya memori relevan yang masuk ke context AI dan tetap terpisah dari history
    #[test]
    fn builds_request_with_relevant_memory_isolated_from_unrelated_memories() {
        let (db, path) = temp_db();
        let conv = conversation::create(&db, "Rust Help".to_string()).unwrap();

        crate::database::repositories::memory::create(
            &db,
            crate::database::repositories::memory::CreateMemoryInput {
                content: "User is building Aera in Rust".to_string(),
                category: crate::database::repositories::memory::MemoryCategory::Projects,
                importance: 4,
                confidence: 0.9,
                source_conversation_id: None,
                sources: vec![],
            },
        )
        .unwrap();

        crate::database::repositories::memory::create(
            &db,
            crate::database::repositories::memory::CreateMemoryInput {
                content: "User likes espresso in the morning".to_string(),
                category: crate::database::repositories::memory::MemoryCategory::Personal,
                importance: 3,
                confidence: 0.9,
                source_conversation_id: None,
                sources: vec![],
            },
        )
        .unwrap();

        message::create(
            &db,
            conv.id.clone(),
            "user".to_string(),
            "Help me debug Rust async code".to_string(),
            None,
            None,
        )
        .unwrap();

        // Default mode (always_recall = true): semua memori aktif ikut terbawa dengan memori relevan di urutan atas
        let always_on_messages = build_request_messages(&db, &conv.id).unwrap();
        assert_eq!(always_on_messages.len(), 2);
        assert_eq!(always_on_messages[0].role, "system");
        assert!(
            always_on_messages[0]
                .content
                .contains("Retrieved Personal Memories:")
        );
        let rust_pos = always_on_messages[0]
            .content
            .find("User is building Aera in Rust")
            .expect("relevant memory included");
        let espresso_pos = always_on_messages[0]
            .content
            .find("User likes espresso in the morning")
            .expect("core memory also recalled when always_recall is enabled");
        assert!(rust_pos < espresso_pos);

        // Saat always_recall dinonaktifkan, hanya memori yang relevan secara kata kunci yang disertakan
        crate::database::repositories::settings::set(
            &db,
            ai_memory::ALWAYS_RECALL_MEMORY_SETTING_KEY,
            "false",
        )
        .unwrap();
        let messages = build_request_messages(&db, &conv.id).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "system");
        assert!(messages[0].content.contains("Retrieved Personal Memories:"));
        assert!(
            messages[0]
                .content
                .contains("User is building Aera in Rust")
        );
        assert!(!messages[0].content.contains("espresso"));
        assert_eq!(messages[1].role, "user");

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan percakapan baru dapat mengambil nama user dari memori percakapan sebelumnya secara konsisten di jalur streaming & non-streaming
    #[test]
    fn new_conversation_retrieves_user_name_consistently_for_stream_and_non_stream() {
        let (db, path) = temp_db();
        let old_conv = conversation::create(&db, "Old Chat".to_string()).unwrap();
        let old_msg = message::create(
            &db,
            old_conv.id.clone(),
            "user".to_string(),
            "Nama saya Rasta.".to_string(),
            None,
            None,
        )
        .unwrap();
        ai_memory::extract_and_store_from_user_message(
            &db,
            &old_conv.id,
            &old_msg.id,
            "Nama saya Rasta.",
        )
        .unwrap();

        let new_conv = conversation::create(&db, "New Chat".to_string()).unwrap();
        message::create(
            &db,
            new_conv.id.clone(),
            "user".to_string(),
            "Aku siapa?".to_string(),
            None,
            None,
        )
        .unwrap();

        let messages = build_request_messages(&db, &new_conv.id).unwrap();
        let non_stream_req = build_ai_request(messages.clone(), "model-a".to_string());
        let stream_req = build_ai_request(messages, "model-a".to_string());

        assert_eq!(non_stream_req.messages.len(), stream_req.messages.len());
        assert_eq!(
            non_stream_req.messages[0].content,
            stream_req.messages[0].content
        );
        assert_eq!(
            stream_req
                .messages
                .iter()
                .filter(|m| m.role == "system")
                .count(),
            1
        );
        assert!(
            stream_req.messages[0]
                .content
                .contains("User's name is Rasta")
        );
        assert!(
            !stream_req.messages[0]
                .content
                .contains("Always mention user's name")
        );

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    // Memastikan StreamRegistry selalu dibersihkan setelah sukses, error, dan cancellation
    #[test]
    fn stream_registry_cleans_up_after_success_error_and_cancellation() {
        let registry = StreamRegistry::new();

        // Skenario sukses: guard keluar dari scope
        {
            let (_guard, token) = StreamRegistrationGuard::register(&registry, "stream-ok");
            assert!(registry.contains("stream-ok"));
            assert!(!token.is_cancelled());
        }
        assert!(!registry.contains("stream-ok"));

        // Skenario error: guard keluar dari scope saat fungsi mengembalikan Err
        let err_outcome: Result<(), &str> = (|| {
            let (_guard, _token) = StreamRegistrationGuard::register(&registry, "stream-err");
            assert!(registry.contains("stream-err"));
            Err("simulated error")
        })();
        assert!(err_outcome.is_err());
        assert!(!registry.contains("stream-err"));

        // Skenario cancellation: cancel() menandai token, lalu guard membersihkan registry
        {
            let (_guard, token) = StreamRegistrationGuard::register(&registry, "stream-cancel");
            assert!(registry.contains("stream-cancel"));
            assert!(registry.cancel("stream-cancel"));
            assert!(token.is_cancelled());
        }
        assert!(!registry.contains("stream-cancel"));
        assert!(!registry.cancel("stream-cancel"));
    }
}

#[cfg(test)]
mod multi_provider_integration_tests {
    use super::*;
    use crate::ai::preferences::{
        CommunicationStyle, LearningLevel, PreferredLanguage, ResponseDetail, UserPreferences,
    };
    use crate::ai::providers::adapters::{
        ProviderConfig, gemini::GeminiProvider, openai::OpenAIProvider,
        tokenmurah::TokenMurahProvider,
    };
    use crate::ai::providers::{
        PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
    };
    use crate::ai::routing::ModelRoute;
    use crate::database::repositories::conversation;
    use crate::security::{InMemoryCredentialStore, list_credential_statuses};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_mp_int_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    struct CapturedHttp {
        request_line: String,
        headers_lower: String,
        body: String,
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> CapturedHttp {
        let mut buf = Vec::with_capacity(4096);
        let mut temp = [0u8; 2048];
        let mut header_end = None;
        let mut content_length = 0usize;

        loop {
            let n = stream.read(&mut temp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&temp[..n]);

            if header_end.is_none() {
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let end = pos + 4;
                    header_end = Some(end);
                    let header_str = String::from_utf8_lossy(&buf[..end]);
                    for line in header_str.lines() {
                        let lower = line.to_ascii_lowercase();
                        if let Some(rest) = lower.strip_prefix("content-length:") {
                            content_length = rest.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }

            if let Some(end) = header_end {
                if buf.len() >= end + content_length {
                    break;
                }
            }
        }

        let end = header_end.unwrap_or(buf.len());
        let header_raw = String::from_utf8_lossy(&buf[..end]).to_string();
        let request_line = header_raw.lines().next().unwrap_or("").to_string();
        let body = String::from_utf8_lossy(&buf[end..]).to_string();

        CapturedHttp {
            request_line,
            headers_lower: header_raw.to_ascii_lowercase(),
            body,
        }
    }

    async fn spawn_single_mock(
        status: u16,
        content_type: &'static str,
        response_body: String,
    ) -> (
        String,
        Arc<AtomicUsize>,
        tokio::task::JoinHandle<CapturedHttp>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();

        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let captured = read_http_request(&mut socket).await;
            let raw_resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            let _ = socket.write_all(raw_resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            captured
        });

        (format!("http://{addr}"), hits, handle)
    }

    fn save_routing(db: &Database, config: &RoutingConfig) {
        let json = serde_json::to_string(config).unwrap();
        settings::set(db, ROUTING_SETTING_KEY, &json).unwrap();
    }

    // Skenario 1, 2, 3, 8, 14: Generasi penuh TokenMurah, OpenAI Direct, dan Gemini Direct pada percakapan baru
    #[test]
    fn scenario_01_02_03_08_14_all_three_providers_generate_and_stream_independently() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = StreamRegistry::new();

            let conv = conversation::create(&db, "New conversation".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Hello from integration suite".to_string(),
                None,
                None,
            )
            .unwrap();

            // 1. TokenMurah non-streaming
            let (tm_url, tm_hits, tm_req_handle) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-4o-mini","choices":[{"message":{"content":"TokenMurah reply"}}]}"#
                    .to_string(),
            )
            .await;

            // 2. OpenAI Direct SSE streaming (Quick mode: gpt-6-luna)
            let (oa_url, oa_hits, oa_req_handle) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"OpenAI \"}}]}\n\n",
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Luna stream\"}}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
            )
            .await;

            // 3. Gemini Direct SSE streaming (Conversation mode: gemini-3.8-flash, menyaring thought part)
            let (gm_url, gm_hits, gm_req_handle) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"internal reasoning\",\"thought\":true},{\"text\":\"Gemini \"}]}}]}\n\n",
                    "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Flash stream\"}]}}]}\n\n"
                )
                .to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_TOKENMURAH,
                    "TokenMurah",
                    ProviderCapabilities::full(),
                    Arc::new(TokenMurahProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{tm_url}/v1"), "tm-secret-key"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_url}/v1"), "sk-openai-secret"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_url}/v1beta"), "AIzaGeminiSecret"),
                    )),
                )
                .unwrap();

            let routing = RoutingConfig {
                quick: ModelRoute {
                    provider: PROVIDER_OPENAI.to_string(),
                    variant_id: None,
                    model: "gpt-6-luna".to_string(),
                    fallback_provider: Some(PROVIDER_GEMINI.to_string()),
                    fallback_variant_id: None,
                    fallback_model: Some("gemini-3.5-flash-lite".to_string()),
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
                conversation: ModelRoute {
                    provider: PROVIDER_GEMINI.to_string(),
                    variant_id: None,
                    model: "gemini-3.8-flash".to_string(),
                    fallback_provider: Some(PROVIDER_OPENAI.to_string()),
                    fallback_variant_id: None,
                    fallback_model: Some("gpt-6-luna".to_string()),
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
                deep: ModelRoute {
                    provider: PROVIDER_TOKENMURAH.to_string(),
                    variant_id: None,
                    model: "gpt-4o-mini".to_string(),
                    fallback_provider: None,
                    fallback_variant_id: None,
                    fallback_model: None,
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
            };
            save_routing(&db, &routing);

            // Jalankan Deep -> TokenMurah non-streaming
            let tm_resp = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv.id,
                AIResponseMode::Deep,
            )
            .await
            .unwrap();
            assert_eq!(tm_resp.content, "TokenMurah reply");
            assert_eq!(tm_resp.provider, "TokenMurah");
            assert_eq!(tm_hits.load(Ordering::SeqCst), 1);

            // Jalankan Quick -> OpenAI Direct streaming (primary sukses, Gemini fallback tidak dipanggil)
            let mut oa_events = Vec::new();
            let oa_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-oa-1",
                &conv.id,
                AIResponseMode::Quick,
                |ev| oa_events.push(ev),
            )
            .await
            .unwrap();
            assert_eq!(oa_resp.content, "OpenAI Luna stream");
            assert_eq!(oa_resp.model, "gpt-6-luna");
            assert_eq!(oa_resp.provider, "OpenAI Direct");
            assert!(!oa_resp.fallback.as_ref().unwrap().fallback_used);
            assert_eq!(oa_hits.load(Ordering::SeqCst), 1);
            assert_eq!(gm_hits.load(Ordering::SeqCst), 0); // Fallback tidak tersentuh saat primary sukses!
            assert_eq!(
                oa_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            // Jalankan Conversation -> Gemini Direct streaming
            let mut gm_events = Vec::new();
            let gm_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-gm-1",
                &conv.id,
                AIResponseMode::Conversation,
                |ev| gm_events.push(ev),
            )
            .await
            .unwrap();
            assert_eq!(gm_resp.content, "Gemini Flash stream");
            assert_eq!(gm_resp.model, "gemini-3.8-flash");
            assert_eq!(gm_resp.provider, "Google Gemini");
            assert_eq!(gm_hits.load(Ordering::SeqCst), 1);

            let tm_captured = tm_req_handle.await.unwrap();
            let oa_captured = oa_req_handle.await.unwrap();
            let gm_captured = gm_req_handle.await.unwrap();

            assert!(tm_captured.headers_lower.contains("authorization: bearer tm-secret-key"));
            assert!(oa_captured.headers_lower.contains("authorization: bearer sk-openai-secret"));
            assert!(!oa_captured.body.contains("\"max_tokens\""));
            assert!(gm_captured.headers_lower.contains("x-goog-api-key: aizageminisecret"));
            assert!(gm_captured.request_line.contains("/v1beta/models/gemini-3.8-flash:streamGenerateContent?alt=sse"));
            assert!(gm_captured.body.contains("\"systemInstruction\""));

            // Pastikan system prompt tidak pernah disimpan ke tabel messages SQLite
            let persisted = message::list(&db, conv.id).unwrap();
            assert_eq!(persisted.len(), 1);
            assert_eq!(persisted[0].role, "user");

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 4, 5, 6, 7, 19: Missing credentials, invalid 401 credentials, provider unavailable, unknown model, & redaction
    #[test]
    fn scenario_04_05_06_07_19_credentials_unavailable_unknown_model_and_error_redaction() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let conv = conversation::create(&db, "Security Test".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Test errors".to_string(),
                None,
                None,
            )
            .unwrap();

            // 4 & 6. Missing credentials / Provider unavailable
            let empty_store = InMemoryCredentialStore::new();
            let unconfigured_reg =
                gateway::build_centralized_registry(gateway.http_client(), &empty_store).unwrap();
            let missing_err = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &unconfigured_reg,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            assert!(missing_err.contains("OpenAI Direct"));
            assert!(missing_err.contains("not configured"));

            // 5 & 19. Invalid credentials (401) -> tidak memicu fallback & tidak pernah membocorkan API key
            let secret_key = "sk-SUPER-SECRET-DO-NOT-LEAK-999";
            let (oa_401_url, oa_401_hits, oa_401_handle) = spawn_single_mock(
                401,
                "application/json",
                format!(r#"{{"error":{{"message":"Incorrect API key provided: {secret_key}"}}}}"#),
            )
            .await;

            let mut reg_401 = ProviderRegistry::new();
            reg_401
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_401_url}/v1"), secret_key),
                    )),
                )
                .unwrap();
            reg_401
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new("http://127.0.0.1:9/v1beta", "AIzaUnusedFallback"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());
            let auth_err = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &reg_401,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            let _ = oa_401_handle.await;

            assert_eq!(oa_401_hits.load(Ordering::SeqCst), 1);
            assert!(auth_err.contains("Authentication failed"));
            assert!(!auth_err.contains(secret_key));
            assert_eq!(
                settings::get(&db, "security.verified.openai")
                    .unwrap()
                    .as_deref(),
                Some("false")
            );

            // 7. Unknown / custom model ID diteruskan apa adanya tanpa silent substitution, dan HTTP 404 ditangani tanpa fallback
            let custom_entry =
                catalog::resolve_and_validate_model(PROVIDER_OPENAI, "gpt-custom-2026-x", true)
                    .unwrap();
            assert!(!custom_entry.verified);
            assert_eq!(custom_entry.api_model_id, "gpt-custom-2026-x");

            let (oa_404_url, _, oa_404_handle) = spawn_single_mock(
                404,
                "application/json",
                r#"{"error":{"message":"The model `gpt-custom-2026-x` does not exist"}}"#
                    .to_string(),
            )
            .await;
            let mut reg_404 = ProviderRegistry::new();
            reg_404
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_404_url}/v1"), secret_key),
                    )),
                )
                .unwrap();
            let mut custom_routing = RoutingConfig::recommended_defaults();
            custom_routing.quick.model = "gpt-custom-2026-x".to_string();
            custom_routing.quick.fallback_provider = None;
            custom_routing.quick.fallback_model = None;
            save_routing(&db, &custom_routing);

            let err_404 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &reg_404,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            let captured_404 = oa_404_handle.await.unwrap();
            assert!(
                captured_404
                    .body
                    .contains("\"model\":\"gpt-custom-2026-x\"")
            );
            assert!(err_404.contains("HTTP 404"));
            assert!(!err_404.contains(secret_key));

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 9, 10, 11: Primary failure, cross-provider fallback (OpenAI 503 -> Gemini 200), dan both failing
    #[test]
    fn scenario_09_10_11_cross_provider_fallback_and_bounded_failure() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = StreamRegistry::new();

            let conv = conversation::create(&db, "Fallback Chat".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Explain resilient architecture".to_string(),
                None,
                None,
            )
            .unwrap();

            // 10. OpenAI 503 -> fallback ke Gemini 200 pada streaming!
            let (oa_503_url, oa_hits, oa_h) = spawn_single_mock(
                503,
                "application/json",
                r#"{"error":{"message":"Service overloaded"}}"#.to_string(),
            )
            .await;
            let (gm_200_url, gm_hits, gm_h) = spawn_single_mock(
                200,
                "text/event-stream",
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"Recovered by Gemini Flash-Lite\"}]}}]}\n\n".to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_503_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_200_url}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());

            let mut events = Vec::new();
            let fb_resp = execute_streaming_with_registry(
                &db,
                &registry,
                &stream_reg,
                "stream-fb-1",
                &conv.id,
                AIResponseMode::Quick,
                |ev| events.push(ev),
            )
            .await
            .unwrap();
            let _ = oa_h.await;
            let gm_captured = gm_h.await.unwrap();

            assert_eq!(oa_hits.load(Ordering::SeqCst), 1);
            assert_eq!(gm_hits.load(Ordering::SeqCst), 1);
            assert_eq!(fb_resp.content, "Recovered by Gemini Flash-Lite");
            assert_eq!(fb_resp.provider, "Google Gemini");
            let meta = fb_resp.fallback.as_ref().unwrap();
            assert!(meta.fallback_used);
            assert_eq!(meta.primary_model, "gpt-6-luna");
            assert_eq!(meta.fallback_model.as_deref(), Some("gemini-3.5-flash-lite"));
            assert_eq!(meta.fallback_reason.as_deref(), Some("server_error_503"));
            assert_eq!(meta.final_outcome, "fallback_succeeded");
            assert!(gm_captured.body.contains("Explain resilient architecture"));

            // 9 & 11. Both primary (503) and fallback (502) fail -> tepat 1 percobaan per provider, tepat 1 terminal Error event
            let (p_fail_url, p_fail_hits, p_h) =
                spawn_single_mock(503, "application/json", "{}".to_string()).await;
            let (f_fail_url, f_fail_hits, f_h) =
                spawn_single_mock(502, "application/json", "{}".to_string()).await;

            let mut both_fail_reg = ProviderRegistry::new();
            both_fail_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{p_fail_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            both_fail_reg
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{f_fail_url}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            let mut fail_events = Vec::new();
            let both_err = execute_streaming_with_registry(
                &db,
                &both_fail_reg,
                &stream_reg,
                "stream-both-fail",
                &conv.id,
                AIResponseMode::Quick,
                |ev| fail_events.push(ev),
            )
            .await
            .unwrap_err();
            let _ = p_h.await;
            let _ = f_h.await;

            assert_eq!(p_fail_hits.load(Ordering::SeqCst), 1);
            assert_eq!(f_fail_hits.load(Ordering::SeqCst), 1);
            assert!(both_err.contains("HTTP 502"));
            assert_eq!(fail_events.len(), 1);
            assert!(matches!(fail_events[0], StreamEvent::Error { .. }));

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 12 & 13: User cancellation saat stream berjalan & penanganan malformasi SSE tanpa fallback ganda
    #[test]
    fn scenario_12_13_user_cancellation_and_malformed_sse_handling() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();
            let stream_reg = Arc::new(StreamRegistry::new());

            let conv = conversation::create(&db, "Stream Lifecycle".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Stream test".to_string(),
                None,
                None,
            )
            .unwrap();
            save_routing(&db, &RoutingConfig::recommended_defaults());

            // 12. User membatalkan stream setelah chunk pertama -> stop seketika, StreamRegistry bersih, fallback TIDAK dipanggil
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server_task = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = read_http_request(&mut socket).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(head.as_bytes()).await;
                let first = "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"FirstChunk\"}}]}\n\n";
                let _ = socket.write_all(first.as_bytes()).await;
                let _ = socket.flush().await;
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            });

            let fb_hits = Arc::new(AtomicUsize::new(0));
            let fb_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let fb_addr = fb_listener.local_addr().unwrap();
            let fb_hits_clone = fb_hits.clone();
            tokio::spawn(async move {
                if let Ok((mut s, _)) = fb_listener.accept().await {
                    fb_hits_clone.fetch_add(1, Ordering::SeqCst);
                    let _ = s.shutdown().await;
                }
            });

            let mut reg = ProviderRegistry::new();
            reg.register_streaming(
                PROVIDER_OPENAI,
                "OpenAI Direct",
                OpenAIProvider::capabilities(),
                Arc::new(OpenAIProvider::with_client(
                    gateway.http_client().clone(),
                    ProviderConfig::new(format!("http://{addr}/v1"), "sk-test"),
                )),
            )
            .unwrap();
            reg.register_streaming(
                PROVIDER_GEMINI,
                "Google Gemini",
                GeminiProvider::capabilities(),
                Arc::new(GeminiProvider::with_client(
                    gateway.http_client().clone(),
                    ProviderConfig::new(format!("http://{fb_addr}/v1beta"), "AIzaTest"),
                )),
            )
            .unwrap();

            let sr_for_cancel = stream_reg.clone();
            let mut cancel_events = Vec::new();
            let cancel_res = execute_streaming_with_registry(
                &db,
                &reg,
                &stream_reg,
                "cancel-me",
                &conv.id,
                AIResponseMode::Quick,
                |ev| {
                    if matches!(ev, StreamEvent::Chunk { .. }) {
                        sr_for_cancel.cancel("cancel-me");
                    }
                    cancel_events.push(ev);
                },
            )
            .await;
            server_task.abort();

            assert!(cancel_res.is_err());
            assert!(cancel_res.unwrap_err().to_lowercase().contains("cancelled"));
            assert!(!stream_reg.contains("cancel-me"));
            assert_eq!(fb_hits.load(Ordering::SeqCst), 0);
            assert_eq!(
                cancel_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            // 13a. Malformed non-fatal SSE frame diabaikan dengan aman tanpa memutus frame valid berikutnya
            let (malformed_url, _, malformed_h) = spawn_single_mock(
                200,
                "text/event-stream",
                concat!(
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Partial \"}}]}\n\n",
                    "data: {CORRUPTED_JSON\n\n",
                    "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Recovered\"}}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
            )
            .await;
            let mut malformed_reg = ProviderRegistry::new();
            malformed_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{malformed_url}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            let malformed_ok = execute_streaming_with_registry(
                &db,
                &malformed_reg,
                &stream_reg,
                "malformed-sse-ok",
                &conv.id,
                AIResponseMode::Quick,
                |_| {},
            )
            .await
            .unwrap();
            let _ = malformed_h.await;
            assert_eq!(malformed_ok.content, "Partial Recovered");

            // 13b. Interupsi jaringan di tengah stream (koneksi TCP terputus sebelum Content-Length selesai sesudah chunk parsial):
            // mengembalikan error jaringan bersih, tepat 1 terminal Error event, StreamRegistry dibersihkan, dan TIDAK memicu fallback!
            let drop_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let drop_addr = drop_listener.local_addr().unwrap();
            let drop_task = tokio::spawn(async move {
                let (mut socket, _) = drop_listener.accept().await.unwrap();
                let _ = read_http_request(&mut socket).await;
                let partial_chunk = "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Partial \"}}]}\n\n";
                let truncated_resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 4096\r\nConnection: close\r\n\r\n{partial_chunk}"
                );
                let _ = socket.write_all(truncated_resp.as_bytes()).await;
                let _ = socket.flush().await;
                drop(socket);
            });

            let mut drop_reg = ProviderRegistry::new();
            drop_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("http://{drop_addr}/v1"), "sk-test"),
                    )),
                )
                .unwrap();
            drop_reg
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("http://{fb_addr}/v1beta"), "AIzaTest"),
                    )),
                )
                .unwrap();

            let mut bad_events = Vec::new();
            let bad_res = execute_streaming_with_registry(
                &db,
                &drop_reg,
                &stream_reg,
                "interrupted-sse",
                &conv.id,
                AIResponseMode::Quick,
                |ev| bad_events.push(ev),
            )
            .await;
            let _ = drop_task.await;

            assert!(bad_res.is_err());
            assert_eq!(fb_hits.load(Ordering::SeqCst), 0); // Tidak boleh fallback sesudah chunk parsial terkirim!
            assert!(!stream_reg.contains("interrupted-sse"));
            assert_eq!(
                bad_events
                    .iter()
                    .filter(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Error { .. }))
                    .count(),
                1
            );

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Skenario 15, 16, 17, 18, 20: Multi-turn conversation, Personal Memory lintas provider, UserPreferences, Title generation, & Settings/Catalog contract
    #[test]
    fn scenario_15_16_17_18_20_memory_preferences_multiturn_titles_and_catalog_across_providers() {
        runtime().block_on(async {
            let (db, db_path) = temp_db();
            let gateway = AIGateway::new();

            // 17. Simpan UserPreferences kustom
            preferences::save(
                &db,
                &UserPreferences {
                    language: PreferredLanguage::Id,
                    communication_style: CommunicationStyle::Professional,
                    response_detail: ResponseDetail::Concise,
                    learning_level: LearningLevel::Advanced,
                    step_by_step: true,
                },
            )
            .unwrap();

            // 15 & 16. Percakapan pertama di OpenAI mengekstrak Personal Memory ("Nama saya Rasta...")
            let conv_1 = conversation::create(&db, "Chat 1".to_string()).unwrap();
            message::create(
                &db,
                conv_1.id.clone(),
                "user".to_string(),
                "Nama saya Rasta. Saya sedang membangun aplikasi desktop Rust bernama Aera.".to_string(),
                None,
                None,
            )
            .unwrap();

            let (oa_url, _, oa_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-6-luna","choices":[{"message":{"content":"Salam kenal Rasta!"}}]}"#
                    .to_string(),
            )
            .await;

            // Percakapan kedua multi-turn di Google Gemini harus mewarisi Personal Memory + UserPreferences + riwayat multi-turn
            let conv_2 = conversation::create(&db, "New conversation".to_string()).unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "user".to_string(),
                "Halo Aera".to_string(),
                None,
                None,
            )
            .unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "assistant".to_string(),
                "Halo! Ada yang bisa dibantu?".to_string(),
                Some("gemini-3.8-flash".to_string()),
                Some("conversation".to_string()),
            )
            .unwrap();
            message::create(
                &db,
                conv_2.id.clone(),
                "user".to_string(),
                "Bantu optimasi kode Rust di proyek Aera saya".to_string(),
                None,
                None,
            )
            .unwrap();

            let (gm_url, _, gm_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"Siap Rasta, mari optimasi Rust di Aera."}]}}]}"#
                    .to_string(),
            )
            .await;

            // 18. Mock server ketiga untuk Conversation Title Generation via Gemini / OpenAI
            let (title_url, _, title_h) = spawn_single_mock(
                200,
                "application/json",
                r#"{"model":"gpt-6-luna","choices":[{"message":{"content":"\"Optimasi Kode Rust Aera\""}}]}"#
                    .to_string(),
            )
            .await;

            let mut registry = ProviderRegistry::new();
            registry
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{oa_url}/v1"), "sk-oa"),
                    )),
                )
                .unwrap();
            registry
                .register_streaming(
                    PROVIDER_GEMINI,
                    "Google Gemini",
                    GeminiProvider::capabilities(),
                    Arc::new(GeminiProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{gm_url}/v1beta"), "AIzaGm"),
                    )),
                )
                .unwrap();

            save_routing(&db, &RoutingConfig::recommended_defaults());

            // Turn 1 pada OpenAI (Quick)
            let resp_1 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv_1.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap();
            assert_eq!(resp_1.content, "Salam kenal Rasta!");
            let oa_cap = oa_h.await.unwrap();
            assert!(oa_cap.body.contains("Respond in Indonesian."));
            assert!(oa_cap.body.contains("professional tone"));

            // Turn 2 multi-turn pada Google Gemini (Conversation) -> memverifikasi lintas-provider Memory & Preferences!
            let resp_2 = execute_non_streaming_with_registry(
                &db,
                &gateway,
                &registry,
                &conv_2.id,
                AIResponseMode::Conversation,
            )
            .await
            .unwrap();
            assert_eq!(resp_2.content, "Siap Rasta, mari optimasi Rust di Aera.");
            let gm_cap = gm_h.await.unwrap();
            assert!(gm_cap.body.contains("User's name is Rasta"));
            assert!(gm_cap.body.contains("Respond in Indonesian."));
            assert!(gm_cap.body.contains("professional tone"));
            // Pastikan role assistant dipetakan ke "model" pada Gemini multi-turn
            assert!(gm_cap.body.contains("\"role\":\"model\""));

            // 18. Conversation Title Generation lintas provider (bukan hanya TokenMurah!)
            let mut title_reg = ProviderRegistry::new();
            title_reg
                .register_streaming(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::new(format!("{title_url}/v1"), "sk-oa"),
                    )),
                )
                .unwrap();
            let generated_title = summarize_title_with_registry(
                &db,
                &gateway,
                &title_reg,
                "Bantu optimasi kode Rust di proyek Aera saya",
                Some("Siap Rasta"),
            )
            .await;
            let _ = title_h.await;
            assert_eq!(generated_title, "Optimasi Kode Rust Aera");

            // 20. Kontrak data Provider Settings & Unified Catalog (tanpa ekspos API key)
            let cred_store = InMemoryCredentialStore::new();
            cred_store.save(PROVIDER_OPENAI, "sk-live-secret").unwrap();
            cred_store.save(PROVIDER_GEMINI, "AIzaLiveSecret").unwrap();

            let statuses = list_credential_statuses(&cred_store, |p| {
                if p == PROVIDER_OPENAI {
                    Some(true)
                } else {
                    None
                }
            })
            .unwrap();
            assert_eq!(statuses.len(), 3);
            let serialized_statuses = serde_json::to_string(&statuses).unwrap();
            assert!(!serialized_statuses.contains("sk-live-secret"));
            assert!(!serialized_statuses.contains("AIzaLiveSecret"));

            let mut dyn_map = BTreeMap::new();
            dyn_map.insert(
                PROVIDER_TOKENMURAH.to_string(),
                vec!["gpt-4o-mini".to_string()],
            );
            let unified = catalog::build_unified_catalog(
                |p| cred_store.has(p).unwrap_or(false),
                &dyn_map,
            );
            assert!(unified.iter().any(|m| m.id == "openai:gpt-6-luna" && m.available));
            assert!(unified.iter().any(|m| m.id == "gemini:gemini-3.8-flash" && m.available));
            assert!(unified.iter().any(|m| m.id == "tokenmurah:gpt-4o-mini" && !m.available));

            assert!(
                RoutingConfig::recommended_defaults()
                    .validate_with_credentials(|p| cred_store.has(p).unwrap_or(false))
                    .is_ok()
            );

            drop(db);
            let _ = std::fs::remove_file(db_path);
        });
    }

    // Tes API nyata bersifat opsional dan TIDAK PERNAH dijalankan secara otomatis kecuali diminta eksplisit.
    #[test]
    #[ignore = "Optional live API verification — run manually only with configured credentials and AERA_RUN_LIVE_API_TESTS=1"]
    fn optional_live_multi_provider_smoke_test() {
        if std::env::var("AERA_RUN_LIVE_API_TESTS").as_deref() != Ok("1") {
            return;
        }
        // Disediakan khusus untuk verifikasi manual developer bila kredensial nyata disiapkan.
    }
}

#[cfg(test)]
mod provider_variant_integration_tests {
    use super::*;
    use crate::ai::providers::adapters::{
        ProviderConfig, gemini::GeminiProvider, openai::OpenAIProvider,
        tokenmurah::TokenMurahProvider,
    };
    use crate::ai::providers::{
        PROVIDER_GEMINI, PROVIDER_OPENAI, PROVIDER_TOKENMURAH, ProviderCapabilities,
    };
    use crate::ai::routing::ModelRoute;
    use crate::commands::variant::{
        create_variant_with_store, delete_variant_with_store, inspect_variant_routing_impact,
        list_variants_with_store, set_variant_enabled_with_store, update_variant_with_store,
    };
    use crate::database::repositories::conversation;
    use crate::security::InMemoryCredentialStore;
    use std::path::PathBuf;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use uuid::Uuid;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    fn temp_db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aera_pv_int_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("failed to init test db");
        (db, path)
    }

    async fn spawn_concurrent_capturing_mock(
        expected_requests: usize,
        reply_prefix: &'static str,
    ) -> (String, tokio::task::JoinHandle<Vec<(String, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = tokio::spawn(async move {
            let mut captured = Vec::new();
            for _ in 0..expected_requests {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = Vec::with_capacity(4096);
                let mut temp = [0u8; 2048];
                let mut header_end = None;
                let mut content_length = 0usize;

                loop {
                    let n = socket.read(&mut temp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&temp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let end = pos + 4;
                            header_end = Some(end);
                            let h = String::from_utf8_lossy(&buf[..end]);
                            for line in h.lines() {
                                if let Some(rest) =
                                    line.to_ascii_lowercase().strip_prefix("content-length:")
                                {
                                    content_length = rest.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(end) = header_end {
                        if buf.len() >= end + content_length {
                            break;
                        }
                    }
                }

                let end = header_end.unwrap_or(buf.len());
                let headers = String::from_utf8_lossy(&buf[..end]).to_string();
                let auth_header = headers
                    .lines()
                    .find(|l| {
                        l.to_ascii_lowercase().starts_with("authorization:")
                            || l.to_ascii_lowercase().starts_with("x-goog-api-key:")
                    })
                    .unwrap_or("")
                    .to_string();
                let req_line = headers.lines().next().unwrap_or("").to_string();
                let is_models_req =
                    headers.contains("/models HTTP") || req_line.starts_with("GET /v1/models");
                captured.push((req_line, auth_header.clone()));

                let body = if is_models_req {
                    if auth_header.contains("key-A") {
                        r#"{"data":[{"id":"gpt-4o-mini"}]}"#.to_string()
                    } else {
                        r#"{"data":[{"id":"gpt-6.1-sol"},{"id":"gpt-4o-mini"}]}"#.to_string()
                    }
                } else {
                    format!(
                        r#"{{"choices":[{{"message":{{"content":"{reply_prefix} ({auth_header})"}}}}]}}"#
                    )
                };

                let raw = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(raw.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            captured
        });

        (format!("http://{addr}/v1"), handle)
    }

    #[test]
    fn lifecycle_crud_rename_disable_and_safe_routing_deletion_for_variants() {
        let (db, path) = temp_db();
        let store = InMemoryCredentialStore::new();

        // Buat 3 varian TokenMurah (>2 varian di bawah provider yang sama!) & 2 varian OpenAI
        let tm_cheap = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Cheap",
            Some("Budget billing key"),
            "sk-tm-cheap",
            true,
        )
        .unwrap();
        let tm_perf = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Performance",
            None,
            "sk-tm-perf",
            true,
        )
        .unwrap();
        let _tm_exp = create_variant_with_store(
            &db,
            &store,
            PROVIDER_TOKENMURAH,
            "TokenMurah Experimental",
            None,
            "sk-tm-exp",
            true,
        )
        .unwrap();
        let oa_personal = create_variant_with_store(
            &db,
            &store,
            PROVIDER_OPENAI,
            "OpenAI Personal",
            None,
            "sk-oa-personal",
            true,
        )
        .unwrap();

        // Validasi rename mempertahankan UUID & kredensial
        let renamed = update_variant_with_store(
            &db,
            &store,
            &tm_cheap.id,
            "TokenMurah Saver",
            Some("Updated description"),
            None,
        )
        .unwrap();
        assert_eq!(renamed.id, tm_cheap.id);
        assert_eq!(renamed.name, "TokenMurah Saver");
        assert_eq!(
            store.get_variant(&tm_cheap.id).unwrap().as_deref(),
            Some("sk-tm-cheap")
        );

        // Disable TIDAK boleh menghapus kredensial
        let disabled = set_variant_enabled_with_store(&db, &store, &tm_perf.id, false).unwrap();
        assert!(!disabled.enabled);
        assert!(disabled.configured);
        assert_eq!(
            store.get_variant(&tm_perf.id).unwrap().as_deref(),
            Some("sk-tm-perf")
        );
        // Re-enable kembali
        let reenabled = set_variant_enabled_with_store(&db, &store, &tm_perf.id, true).unwrap();
        assert!(reenabled.enabled);

        // Simpan routing yang merujuk ke tm_cheap (Quick primary) dan oa_personal (Deep fallback)
        let routing = RoutingConfig {
            quick: ModelRoute {
                provider: PROVIDER_TOKENMURAH.to_string(),
                variant_id: Some(tm_cheap.id.clone()),
                model: "gpt-4o-mini".to_string(),
                fallback_provider: Some(PROVIDER_OPENAI.to_string()),
                fallback_variant_id: Some(oa_personal.id.clone()),
                fallback_model: Some("gpt-6-luna".to_string()),
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            conversation: ModelRoute {
                provider: PROVIDER_TOKENMURAH.to_string(),
                variant_id: Some(tm_perf.id.clone()),
                model: "gpt-4o-mini".to_string(),
                fallback_provider: None,
                fallback_variant_id: None,
                fallback_model: None,
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
            deep: ModelRoute {
                provider: PROVIDER_OPENAI.to_string(),
                variant_id: Some(oa_personal.id.clone()),
                model: "gpt-6.1-sol".to_string(),
                fallback_provider: Some(PROVIDER_TOKENMURAH.to_string()),
                fallback_variant_id: Some(tm_cheap.id.clone()),
                fallback_model: Some("gpt-4o-mini".to_string()),
                attachment_mode: Default::default(),
                attachment_provider: None,
                attachment_variant_id: None,
                attachment_model: None,
            },
        };
        settings::set(
            &db,
            ROUTING_SETTING_KEY,
            &serde_json::to_string(&routing).unwrap(),
        )
        .unwrap();

        let impact = inspect_variant_routing_impact(&db, &tm_cheap.id).unwrap();
        assert_eq!(impact.len(), 2);

        // Hapus tanpa clear_routing_references harus DITOLAK agar tidak merusak routing!
        assert!(delete_variant_with_store(&db, &store, &tm_cheap.id, false).is_err());
        assert!(store.has_variant(&tm_cheap.id).unwrap());

        // Hapus dengan konfirmasi (clear_routing_references = true) membersihkan routing & kredensial secara atomik!
        delete_variant_with_store(&db, &store, &tm_cheap.id, true).unwrap();
        assert!(!store.has_variant(&tm_cheap.id).unwrap());
        assert!(
            !list_variants_with_store(&db, &store)
                .unwrap()
                .iter()
                .any(|v| v.id == tm_cheap.id)
        );

        let updated_routing: RoutingConfig =
            serde_json::from_str(&settings::get(&db, ROUTING_SETTING_KEY).unwrap().unwrap())
                .unwrap();
        assert_eq!(updated_routing.quick.variant_id, None);
        assert_eq!(updated_routing.quick.model, "gpt-4o-mini"); // Model ID tidak diubah diam-diam!
        assert_eq!(updated_routing.deep.fallback_variant_id, None);
        assert_eq!(updated_routing.deep.fallback_provider, None);

        drop(db);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn concurrent_requests_with_two_variants_on_single_shared_adapter_never_mix_credentials() {
        runtime().block_on(async {
            let (db, path) = temp_db();
            let store = InMemoryCredentialStore::new();
            let gateway = AIGateway::new();

            let (base_url, server_handle) = spawn_concurrent_capturing_mock(2, "OK").await;

            let v_a = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Personal",
                None,
                "sk-personal-key-A",
                true,
            )
            .unwrap();
            let v_b = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Work",
                None,
                "sk-work-key-B",
                true,
            )
            .unwrap();

            // Hanya SATU shared OpenAIProvider adapter didaftarkan untuk kedua varian!
            let mut registry = ProviderRegistry::new();
            registry
                .register_shared_adapter(
                    PROVIDER_OPENAI,
                    "OpenAI Direct",
                    OpenAIProvider::capabilities(),
                    Arc::new(OpenAIProvider::with_client(
                        gateway.http_client().clone(),
                        ProviderConfig::shared(base_url),
                    )),
                )
                .unwrap();
            for v in [&v_a, &v_b] {
                registry
                    .register_variant(crate::ai::providers::RegisteredVariant {
                        id: v.id.clone(),
                        provider_id: v.provider_id.clone(),
                        name: v.name.clone(),
                        enabled: v.enabled,
                        configured: v.configured,
                    })
                    .unwrap();
            }

            let bound_a = Arc::new(registry.resolve_variant_provider(&v_a.id, &store).unwrap());
            let bound_b = Arc::new(registry.resolve_variant_provider(&v_b.id, &store).unwrap());

            // Debug output tidak pernah membocorkan API key
            assert!(!format!("{:?}", bound_a).contains("sk-personal-key-A"));
            assert!(!format!("{:?}", bound_b).contains("sk-work-key-B"));

            let req_a = AIRequest::new(
                vec![AIMessage {
                    role: "user".to_string(),
                    content: "Hello Personal".to_string(),
                }],
                "gpt-6-luna",
            );
            let req_b = AIRequest::new(
                vec![AIMessage {
                    role: "user".to_string(),
                    content: "Hello Work".to_string(),
                }],
                "gpt-6.1-sol",
            );

            let gw_a = AIGateway::new();
            let gw_b = AIGateway::new();
            let ba = bound_a.clone();
            let bb = bound_b.clone();
            let task_a =
                tokio::spawn(async move { gw_a.generate_with_provider(ba.as_ref(), req_a).await });
            let task_b =
                tokio::spawn(async move { gw_b.generate_with_provider(bb.as_ref(), req_b).await });
            let (res_a, res_b) = (task_a.await.unwrap(), task_b.await.unwrap());
            let captured = server_handle.await.unwrap();

            let resp_a = res_a.unwrap();
            let resp_b = res_b.unwrap();
            assert_eq!(resp_a.variant_id.as_deref(), Some(v_a.id.as_str()));
            assert_eq!(resp_b.variant_id.as_deref(), Some(v_b.id.as_str()));
            assert!(resp_a.content.contains("sk-personal-key-A"));
            assert!(!resp_a.content.contains("sk-work-key-B"));
            assert!(resp_b.content.contains("sk-work-key-B"));
            assert!(!resp_b.content.contains("sk-personal-key-A"));
            assert_eq!(captured.len(), 2);

            drop(db);
            let _ = std::fs::remove_file(path);
        });
    }

    #[test]
    fn per_variant_model_listing_and_caching_are_strictly_isolated() {
        runtime().block_on(async {
            let (db, path) = temp_db();
            let store = InMemoryCredentialStore::new();
            let gateway = AIGateway::new();

            let v_a = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Free Tier",
                None,
                "key-A",
                true,
            )
            .unwrap();
            let v_b = create_variant_with_store(
                &db,
                &store,
                PROVIDER_OPENAI,
                "OpenAI Pro Tier",
                None,
                "key-B",
                true,
            )
            .unwrap();

            // Mock hanya 1 hit ke OpenAI `/v1/models` melalui build_variant_catalog langsung setelah refresh per varian
            let (base_url, server_handle) = spawn_concurrent_capturing_mock(2, "LIST").await;
            let adapter = OpenAIProvider::with_client(
                gateway.http_client().clone(),
                ProviderConfig::shared(base_url),
            );

            let models_a = adapter
                .list_models_for_key(&store.get_variant(&v_a.id).unwrap().unwrap())
                .await
                .unwrap();
            save_cached_variant_models(&db, &v_a.id, &models_a);

            let models_b = adapter
                .list_models_for_key(&store.get_variant(&v_b.id).unwrap().unwrap())
                .await
                .unwrap();
            save_cached_variant_models(&db, &v_b.id, &models_b);
            let _ = server_handle.await;

            let cat_a = catalog::build_variant_catalog(
                PROVIDER_OPENAI,
                &v_a.id,
                &load_cached_variant_models(&db, &v_a.id).unwrap(),
                true,
                true,
            )
            .unwrap();
            let cat_b = catalog::build_variant_catalog(
                PROVIDER_OPENAI,
                &v_b.id,
                &load_cached_variant_models(&db, &v_b.id).unwrap(),
                true,
                true,
            )
            .unwrap();

            // Untuk varian Free Tier (`key-A`), gpt-4o-mini terverifikasi sedangkan gpt-6.1-sol tetap ditandai UNVERIFIED!
            assert!(
                cat_a
                    .iter()
                    .find(|m| m.api_model_id == "gpt-4o-mini")
                    .unwrap()
                    .verified
            );
            assert!(
                !cat_a
                    .iter()
                    .find(|m| m.api_model_id == "gpt-6.1-sol")
                    .unwrap()
                    .verified
            );
            // Untuk varian Pro Tier (`key-B`), keduanya terverifikasi!
            assert!(
                cat_b
                    .iter()
                    .find(|m| m.api_model_id == "gpt-6.1-sol")
                    .unwrap()
                    .verified
            );

            // Tes juga non-streaming execution via execute_non_streaming_with_variants menolak varian disabled
            set_variant_enabled_with_store(&db, &store, &v_a.id, false).unwrap();
            let conv = conversation::create(&db, "Variant Disabled Test".to_string()).unwrap();
            message::create(
                &db,
                conv.id.clone(),
                "user".to_string(),
                "Test disabled variant".to_string(),
                None,
                None,
            )
            .unwrap();
            let routing = RoutingConfig {
                quick: ModelRoute {
                    provider: PROVIDER_OPENAI.to_string(),
                    variant_id: Some(v_a.id.clone()),
                    model: "gpt-4o-mini".to_string(),
                    fallback_provider: None,
                    fallback_variant_id: None,
                    fallback_model: None,
                    attachment_mode: Default::default(),
                    attachment_provider: None,
                    attachment_variant_id: None,
                    attachment_model: None,
                },
                conversation: RoutingConfig::recommended_defaults().conversation,
                deep: RoutingConfig::recommended_defaults().deep,
            };
            settings::set(
                &db,
                ROUTING_SETTING_KEY,
                &serde_json::to_string(&routing).unwrap(),
            )
            .unwrap();

            let err = execute_non_streaming_with_variants(
                &db,
                &gateway,
                &store,
                &conv.id,
                AIResponseMode::Quick,
            )
            .await
            .unwrap_err();
            assert!(err.contains("disabled"));

            // Ensure unused imports for TokenMurahProvider & GeminiProvider aren't flagged while confirming adapter symbols
            let _ = std::mem::size_of::<TokenMurahProvider>();
            let _ = std::mem::size_of::<GeminiProvider>();
            let _ = PROVIDER_TOKENMURAH;
            let _ = PROVIDER_GEMINI;
            let _ = ProviderCapabilities::full();

            drop(db);
            let _ = std::fs::remove_file(path);
        });
    }
}
