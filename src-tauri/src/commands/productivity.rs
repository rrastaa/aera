use std::sync::Arc;
use tauri::State;

use crate::ai::gateway::AIGateway;
use crate::database::repositories::productivity as repo;
use crate::native::macos_bridge;
use crate::productivity::{
    ai_assistant, calendar,
    chat_orchestrator::{self, ProposalExecutionOutcome},
    google_calendar, insights,
    models::{
        AIProposal, Calendar, CalendarEvent, CreateCalendarInput, CreateEventInput,
        CreateProjectInput, CreateTaskInput, CreateTaskSessionInput, ExternalCalendarMapping,
        ExternalConnection, ProductivityInsights, Project, ReminderSchedule, ScheduleConflict,
        Subtask, SyncConflict, SyncReport, Task, TaskFilter, TaskSession, UpdateCalendarInput,
        UpdateEventInput, UpdateProjectInput, UpdateTaskInput, WorkingHoursConfig,
    },
    reminders, sync, tasks,
    tools::{self, ToolCallRequest, ToolDefinition, ToolExecutionResult},
};
use crate::security::EncryptedVaultStore;
use crate::state::AppState;

// ============================================================
// STEP 67: TASK & PROJECT COMMANDS
// ============================================================

#[tauri::command]
pub fn create_project(
    input: CreateProjectInput,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    tasks::create_project(&state.database, input)
}

#[tauri::command]
pub fn list_projects(
    include_archived: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<Project>, String> {
    tasks::list_projects(&state.database, include_archived.unwrap_or(false))
}

#[tauri::command]
pub fn update_project(
    id: String,
    input: UpdateProjectInput,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    tasks::update_project(&state.database, &id, input)
}

#[tauri::command]
pub fn delete_project(id: String, state: State<'_, AppState>) -> Result<(), String> {
    tasks::delete_project(&state.database, &id)
}

#[tauri::command]
pub fn create_task(input: CreateTaskInput, state: State<'_, AppState>) -> Result<Task, String> {
    tasks::create_task(&state.database, input)
}

#[tauri::command]
pub fn get_task(id: String, state: State<'_, AppState>) -> Result<Option<Task>, String> {
    tasks::get_task(&state.database, &id)
}

#[tauri::command]
pub fn list_tasks(
    filter: Option<TaskFilter>,
    state: State<'_, AppState>,
) -> Result<Vec<Task>, String> {
    tasks::list_tasks(&state.database, filter.unwrap_or_default())
}

#[tauri::command]
pub fn update_task(
    id: String,
    input: UpdateTaskInput,
    state: State<'_, AppState>,
) -> Result<Task, String> {
    tasks::update_task(&state.database, &id, input)
}

#[tauri::command]
pub fn transition_task_status(
    id: String,
    status: String,
    state: State<'_, AppState>,
) -> Result<Task, String> {
    tasks::transition_task_status(&state.database, &id, &status)
}

#[tauri::command]
pub fn archive_task(
    id: String,
    archived: bool,
    state: State<'_, AppState>,
) -> Result<Task, String> {
    tasks::archive_task(&state.database, &id, archived)
}

#[tauri::command]
pub fn delete_task(id: String, state: State<'_, AppState>) -> Result<(), String> {
    tasks::delete_task(&state.database, &id)
}

#[tauri::command]
pub fn create_subtask(
    task_id: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<Subtask, String> {
    tasks::create_subtask(&state.database, &task_id, &title)
}

#[tauri::command]
pub fn update_subtask(
    subtask_id: String,
    title: Option<String>,
    completed: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Subtask, String> {
    tasks::update_subtask(&state.database, &subtask_id, title.as_deref(), completed)
}

#[tauri::command]
pub fn delete_subtask(subtask_id: String, state: State<'_, AppState>) -> Result<(), String> {
    tasks::delete_subtask(&state.database, &subtask_id)
}

// ============================================================
// STEP 68: CALENDAR & TASK SESSIONS COMMANDS
// ============================================================

#[tauri::command]
pub fn list_calendars(state: State<'_, AppState>) -> Result<Vec<Calendar>, String> {
    calendar::list_calendars(&state.database)
}

#[tauri::command]
pub fn create_calendar(
    input: CreateCalendarInput,
    state: State<'_, AppState>,
) -> Result<Calendar, String> {
    calendar::create_calendar(&state.database, input)
}

#[tauri::command]
pub fn update_calendar(
    id: String,
    input: UpdateCalendarInput,
    state: State<'_, AppState>,
) -> Result<Calendar, String> {
    calendar::update_calendar(&state.database, &id, input)
}

#[tauri::command]
pub fn delete_calendar(id: String, state: State<'_, AppState>) -> Result<(), String> {
    calendar::delete_calendar(&state.database, &id)
}

#[tauri::command]
pub fn list_calendar_events(
    range_start: String,
    range_end: String,
    sources: Option<Vec<String>>,
    calendar_ids: Option<Vec<String>>,
    include_hidden: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<CalendarEvent>, String> {
    calendar::list_events_in_range(
        &state.database,
        &range_start,
        &range_end,
        sources.as_deref(),
        calendar_ids.as_deref(),
        include_hidden.unwrap_or(false),
    )
}

#[tauri::command]
pub async fn create_calendar_event(
    input: CreateEventInput,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<CalendarEvent, String> {
    let created = calendar::create_event(&state.database, input)?;
    if created.source == "aera" {
        let vault = EncryptedVaultStore::new(&state.app_data_dir);
        let _ = sync::auto_upload_event_to_google_calendars(
            &state.database,
            ai_gateway.http_client(),
            &vault,
            &created,
        )
        .await;
    }
    Ok(created)
}

#[tauri::command]
pub async fn update_calendar_event(
    id: String,
    input: UpdateEventInput,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<CalendarEvent, String> {
    let updated = calendar::update_event(&state.database, &id, input)?;
    if updated.source == "aera" {
        let vault = EncryptedVaultStore::new(&state.app_data_dir);
        let _ = sync::auto_upload_event_to_google_calendars(
            &state.database,
            ai_gateway.http_client(),
            &vault,
            &updated,
        )
        .await;
    }
    Ok(updated)
}

#[tauri::command]
pub fn delete_calendar_event(id: String, state: State<'_, AppState>) -> Result<(), String> {
    calendar::delete_event(&state.database, &id)
}

#[tauri::command]
pub fn detect_calendar_conflicts(
    range_start: String,
    range_end: String,
    state: State<'_, AppState>,
) -> Result<Vec<ScheduleConflict>, String> {
    calendar::detect_conflicts(&state.database, &range_start, &range_end)
}

#[tauri::command]
pub async fn schedule_task_session(
    input: CreateTaskSessionInput,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<TaskSession, String> {
    let session = calendar::schedule_task_session(&state.database, input)?;
    if let Ok(Some(ev)) = repo::get_event(&state.database, &session.calendar_event_id) {
        let vault = EncryptedVaultStore::new(&state.app_data_dir);
        let _ = sync::auto_upload_event_to_google_calendars(
            &state.database,
            ai_gateway.http_client(),
            &vault,
            &ev,
        )
        .await;
    }
    Ok(session)
}

#[tauri::command]
pub fn list_task_sessions(
    task_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<TaskSession>, String> {
    calendar::list_task_sessions(&state.database, task_id.as_deref())
}

#[tauri::command]
pub fn update_task_session_status(
    session_id: String,
    status: String,
    actual_minutes: Option<i64>,
    state: State<'_, AppState>,
) -> Result<TaskSession, String> {
    calendar::complete_task_session(&state.database, &session_id, &status, actual_minutes)
}

// ============================================================
// STEPS 69–70: SYNC & EXTERNAL INTEGRATIONS COMMANDS
// ============================================================

#[tauri::command]
pub fn list_external_connections(
    state: State<'_, AppState>,
) -> Result<Vec<ExternalConnection>, String> {
    repo::list_external_connections(&state.database)
}

#[tauri::command]
pub fn get_native_permissions_status() -> serde_json::Value {
    serde_json::json!({
        "apple_calendar": macos_bridge::apple_calendar_auth_status(),
        "apple_reminders": macos_bridge::apple_reminders_auth_status(),
        "notifications": macos_bridge::notification_auth_status(),
    })
}

#[tauri::command]
pub fn connect_apple_calendar(state: State<'_, AppState>) -> Result<ExternalConnection, String> {
    sync::connect_apple_calendar(&state.database)
}

#[tauri::command]
pub fn connect_apple_reminders(state: State<'_, AppState>) -> Result<ExternalConnection, String> {
    sync::connect_apple_reminders(&state.database)
}

#[tauri::command]
pub fn list_apple_reminder_lists() -> Result<Vec<macos_bridge::NativeReminderList>, String> {
    macos_bridge::list_apple_reminder_lists()
}

#[tauri::command]
pub fn get_apple_reminders_sync_config(
    state: State<'_, AppState>,
) -> sync::AppleRemindersSyncConfig {
    sync::load_apple_reminders_config(&state.database)
}

#[tauri::command]
pub fn save_apple_reminders_sync_config(
    config: sync::AppleRemindersSyncConfig,
    state: State<'_, AppState>,
) -> Result<sync::AppleRemindersSyncConfig, String> {
    sync::save_apple_reminders_config(&state.database, &config)
}

#[tauri::command]
pub fn get_auto_sync_config(state: State<'_, AppState>) -> sync::AutoSyncConfig {
    sync::load_auto_sync_config(&state.database)
}

#[tauri::command]
pub fn save_auto_sync_config(
    config: sync::AutoSyncConfig,
    state: State<'_, AppState>,
) -> Result<sync::AutoSyncConfig, String> {
    sync::save_auto_sync_config(&state.database, &config)
}

#[tauri::command]
pub async fn sync_all_connected_providers(
    reason: Option<String>,
    force: Option<bool>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
    coordinator: State<'_, Arc<sync::AutoSyncCoordinator>>,
) -> Result<sync::AutoSyncSummary, String> {
    use tauri::Emitter;
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    let summary = coordinator
        .sync_all_connected(
            &state.database,
            ai_gateway.http_client(),
            &vault,
            reason.as_deref().unwrap_or("manual"),
            force.unwrap_or(false),
            false,
        )
        .await?;
    if summary.ran && (!summary.domains.is_empty() || force.unwrap_or(false)) {
        let _ = app.emit("aera:productivity-synced", &summary);
    }
    Ok(summary)
}

#[tauri::command]
pub fn get_google_oauth_client_status(
    state: State<'_, AppState>,
) -> Result<google_calendar::GoogleOAuthClientStatus, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    google_calendar::get_client_status(&vault)
}

#[tauri::command]
pub fn save_google_oauth_client_config(
    client_id: String,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    state: State<'_, AppState>,
) -> Result<google_calendar::GoogleOAuthClientStatus, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    google_calendar::save_client_config(
        &vault,
        &client_id,
        client_secret.as_deref(),
        redirect_uri.as_deref(),
    )
}

#[tauri::command]
pub fn start_google_calendar_oauth(
    state: State<'_, AppState>,
) -> Result<google_calendar::GoogleAuthSession, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    google_calendar::build_pkce_auth_session(&vault)
}

#[tauri::command]
pub async fn complete_google_calendar_oauth(
    code: String,
    code_verifier: String,
    account_label: Option<String>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<ExternalConnection, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    let existing = repo::list_external_connections(&state.database)?
        .into_iter()
        .find(|c| c.provider == "google_calendar");
    let label = account_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Google Calendar");

    let conn = repo::upsert_external_connection(
        &state.database,
        existing.as_ref().map(|c| c.id.as_str()),
        "google_calendar",
        label,
        None,
        "disconnected",
        None,
        None,
    )?;

    let _bundle = google_calendar::exchange_auth_code(
        ai_gateway.http_client(),
        &vault,
        &conn.id,
        &code,
        &code_verifier,
    )
    .await?;

    let token_ref = google_calendar::token_secret_ref(&conn.id);
    repo::upsert_external_connection(
        &state.database,
        Some(&conn.id),
        "google_calendar",
        label,
        None,
        "connected",
        Some(&token_ref),
        None,
    )
}

#[tauri::command]
pub fn disconnect_external_connection(
    connection_id: String,
    state: State<'_, AppState>,
) -> Result<ExternalConnection, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    sync::disconnect_external_connection(&state.database, &vault, &connection_id)
}

#[tauri::command]
pub fn list_external_calendar_mappings(
    connection_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<ExternalCalendarMapping>, String> {
    repo::list_external_calendar_mappings(&state.database, &connection_id)
}

#[tauri::command]
pub fn configure_external_calendar_mapping(
    mapping_id: String,
    enabled: bool,
    sync_direction: String,
    local_calendar_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<ExternalCalendarMapping, String> {
    repo::configure_external_calendar_mapping(
        &state.database,
        &mapping_id,
        enabled,
        &sync_direction,
        local_calendar_id.as_deref(),
    )
}

#[tauri::command]
pub async fn trigger_external_sync(
    connection_id: String,
    export_local_tasks: Option<bool>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<SyncReport, String> {
    let conn = repo::get_external_connection(&state.database, &connection_id)?
        .ok_or_else(|| format!("Connection '{connection_id}' not found"))?;
    match conn.provider.as_str() {
        "apple_calendar" => sync::sync_apple_calendar(&state.database, &connection_id),
        "google_calendar" => {
            let vault = EncryptedVaultStore::new(&state.app_data_dir);
            sync::sync_google_calendar(
                &state.database,
                ai_gateway.http_client(),
                &vault,
                &connection_id,
            )
            .await
        }
        "apple_reminders" => sync::sync_apple_reminders(
            &state.database,
            &connection_id,
            export_local_tasks.unwrap_or(false),
        ),
        other => Err(format!("Unsupported sync provider: '{other}'")),
    }
}

#[tauri::command]
pub fn list_sync_conflicts(
    only_pending: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<SyncConflict>, String> {
    repo::list_sync_conflicts(&state.database, only_pending.unwrap_or(true))
}

#[tauri::command]
pub fn resolve_sync_conflict(
    conflict_id: String,
    resolution: String,
    state: State<'_, AppState>,
) -> Result<SyncConflict, String> {
    sync::resolve_sync_conflict(&state.database, &conflict_id, &resolution)
}

#[tauri::command]
pub fn dismiss_all_sync_conflicts(state: State<'_, AppState>) -> Result<usize, String> {
    repo::dismiss_all_pending_sync_conflicts(&state.database)
}

// ============================================================
// STEP 71: REMINDERS & NOTIFICATIONS COMMANDS
// ============================================================

#[tauri::command]
pub fn request_notification_permission() -> Result<bool, String> {
    macos_bridge::request_notification_auth()
}

#[tauri::command]
pub fn list_reminder_schedules(
    status: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<ReminderSchedule>, String> {
    repo::list_reminder_schedules(&state.database, status.as_deref())
}

#[tauri::command]
pub fn schedule_daily_briefing_reminder(
    scheduled_for: String,
    timezone: Option<String>,
    state: State<'_, AppState>,
) -> Result<ReminderSchedule, String> {
    reminders::schedule_daily_briefing(
        &state.database,
        &scheduled_for,
        timezone.as_deref().unwrap_or("UTC"),
    )
}

// ============================================================
// STEPS 72–74: AI PROPOSALS, PLANNER & INSIGHTS COMMANDS
// ============================================================

#[tauri::command]
pub fn get_working_hours_config(state: State<'_, AppState>) -> Result<WorkingHoursConfig, String> {
    ai_assistant::load_working_hours(&state.database)
}

#[tauri::command]
pub fn save_working_hours_config(
    config: WorkingHoursConfig,
    state: State<'_, AppState>,
) -> Result<WorkingHoursConfig, String> {
    ai_assistant::save_working_hours(&state.database, &config)
}

#[tauri::command]
pub async fn propose_tasks_from_text(
    instruction: String,
    conversation_id: Option<String>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIProposal, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    ai_assistant::propose_tasks_from_instruction(
        &state.database,
        ai_gateway.as_ref(),
        &vault,
        &instruction,
        conversation_id.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn generate_ai_schedule_proposal(
    horizon: String,
    start_date: Option<String>,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<AIProposal, String> {
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    ai_assistant::generate_scheduling_proposal(
        &state.database,
        ai_gateway.as_ref(),
        &vault,
        &horizon,
        start_date.as_deref(),
    )
    .await
}

#[tauri::command]
pub fn list_ai_proposals(
    status: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<AIProposal>, String> {
    repo::list_ai_proposals(&state.database, status.as_deref())
}

#[tauri::command]
pub fn approve_ai_proposal(
    proposal_id: String,
    edited_payload_json: Option<String>,
    state: State<'_, AppState>,
) -> Result<AIProposal, String> {
    ai_assistant::approve_and_apply_proposal(
        &state.database,
        &proposal_id,
        edited_payload_json.as_deref(),
    )
}

#[tauri::command]
pub fn reject_ai_proposal(
    proposal_id: String,
    state: State<'_, AppState>,
) -> Result<AIProposal, String> {
    ai_assistant::reject_proposal(&state.database, &proposal_id)
}

#[tauri::command]
pub fn get_productivity_insights(
    state: State<'_, AppState>,
) -> Result<ProductivityInsights, String> {
    insights::compute_productivity_insights(&state.database)
}

// ============================================================
// AI CHAT × PRODUCTIVITY TOOL SYSTEM COMMANDS
// ============================================================

#[tauri::command]
pub fn list_productivity_tools() -> Vec<ToolDefinition> {
    tools::productivity_tool_definitions()
}

#[tauri::command]
pub fn execute_productivity_tool(
    call: ToolCallRequest,
    state: State<'_, AppState>,
) -> Result<ToolExecutionResult, String> {
    Ok(tools::execute_tool(&state.database, &call))
}

#[tauri::command]
pub fn list_conversation_pending_proposals(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<AIProposal>, String> {
    let all = repo::list_ai_proposals(&state.database, Some("pending"))?;
    Ok(all
        .into_iter()
        .filter(|p| p.conversation_id.as_deref() == Some(conversation_id.as_str()))
        .collect())
}

#[tauri::command]
pub async fn approve_chat_tool_proposal(
    proposal_id: String,
    state: State<'_, AppState>,
    ai_gateway: State<'_, Arc<AIGateway>>,
) -> Result<ProposalExecutionOutcome, String> {
    // Try structured ToolProposalPreview first; fall back cleanly to legacy AIProposal approval
    let outcome =
        match chat_orchestrator::approve_and_execute_tool_proposal(&state.database, &proposal_id) {
            Ok(outcome) => outcome,
            Err(err) if err.contains("not a structured tool action payload") => {
                let applied =
                    ai_assistant::approve_and_apply_proposal(&state.database, &proposal_id, None)?;
                ProposalExecutionOutcome {
                    summary: format!("Approved and applied: {}", applied.title),
                    proposal: applied,
                    results: Vec::new(),
                    affected_domains: vec![
                        "tasks".to_string(),
                        "calendar".to_string(),
                        "insights".to_string(),
                    ],
                }
            }
            Err(other) => return Err(other),
        };

    // Auto-upload any newly scheduled calendar events/sessions to connected Google Calendars
    let vault = EncryptedVaultStore::new(&state.app_data_dir);
    for res in &outcome.results {
        if !res.ok {
            continue;
        }
        let event_id = res
            .data
            .get("event")
            .and_then(|e| e.get("id"))
            .and_then(|v| v.as_str())
            .or_else(|| {
                res.data
                    .get("session")
                    .and_then(|s| s.get("calendar_event_id"))
                    .and_then(|v| v.as_str())
            });
        if let Some(eid) = event_id {
            if let Ok(Some(ev)) = repo::get_event(&state.database, eid) {
                let _ = sync::auto_upload_event_to_google_calendars(
                    &state.database,
                    ai_gateway.http_client(),
                    &vault,
                    &ev,
                )
                .await;
            }
        }
    }

    Ok(outcome)
}
