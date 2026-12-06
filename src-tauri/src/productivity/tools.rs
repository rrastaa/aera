use chrono::{Duration, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::productivity::{
    ai_assistant, calendar, insights,
    models::{
        CreateEventInput, CreateProjectInput, CreateTaskInput, CreateTaskSessionInput, TaskFilter,
        UpdateEventInput, UpdateTaskInput,
    },
    tasks,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolRiskLevel {
    Read,
    LowRiskMutation,
    CalendarMutation,
    HighRiskDestructive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub risk_level: ToolRiskLevel,
    pub parameters_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub tool_name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionResult {
    pub tool_name: String,
    pub ok: bool,
    pub risk_level: ToolRiskLevel,
    pub summary: String,
    pub data: Value,
    pub error: Option<String>,
    pub affected_domains: Vec<String>, // "tasks" | "calendar" | "insights"
}

/// Returns all 24 typed productivity tool definitions backed by AERA's Rust Productivity Engine.
pub fn productivity_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        // ---- TASK TOOLS (9) ----
        ToolDefinition {
            name: "list_tasks",
            description: "List tasks filtered by view (inbox, today, upcoming, all, completed), status, priority, project_id, or sort order.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["inbox", "today", "upcoming", "all", "completed", "archived"] },
                    "status": { "type": "string", "enum": ["inbox", "todo", "in_progress", "done", "cancelled"] },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
                    "project_id": { "type": "string" },
                    "sort_by": { "type": "string", "enum": ["due_at", "priority", "created_at", "title"] }
                }
            }),
        },
        ToolDefinition {
            name: "get_task_details",
            description: "Get full details of a task by task_id or exact/partial title, including subtasks and scheduled sessions.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "task_id": { "type": "string" },
                    "title": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "create_task",
            description: "Create a new native AERA task with optional project, priority, due_at, estimated_minutes, and subtasks.",
            risk_level: ToolRiskLevel::LowRiskMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "project_id": { "type": "string" },
                    "status": { "type": "string", "enum": ["inbox", "todo", "in_progress", "done", "cancelled"] },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
                    "due_at": { "type": "string" },
                    "estimated_minutes": { "type": "integer" },
                    "category": { "type": "string" },
                    "subtasks": { "type": "array", "items": { "type": "string" } }
                }
            }),
        },
        ToolDefinition {
            name: "update_task",
            description: "Update an existing task's title, deadline (due_at), priority, status, project, or estimated duration.",
            risk_level: ToolRiskLevel::LowRiskMutation,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "task_id": { "type": "string" },
                    "title_query": { "type": "string" },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "status": { "type": "string", "enum": ["inbox", "todo", "in_progress", "done", "cancelled"] },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
                    "due_at": { "type": "string" },
                    "estimated_minutes": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "complete_task",
            description: "Mark an existing task as done by task_id or title.",
            risk_level: ToolRiskLevel::LowRiskMutation,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "task_id": { "type": "string" },
                    "title_query": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "delete_task",
            description: "Permanently delete a task. Destructive action — always requires explicit user confirmation.",
            risk_level: ToolRiskLevel::HighRiskDestructive,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "task_id": { "type": "string" },
                    "title_query": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "search_tasks",
            description: "Search tasks and subtasks by keyword, optionally filtering to incomplete tasks sorted by nearest deadline.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "only_incomplete": { "type": "boolean" },
                    "sort_by": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "list_projects",
            description: "List all active projects in AERA Task Manager.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "create_project",
            description: "Create a new project in AERA Task Manager.",
            risk_level: ToolRiskLevel::LowRiskMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "color": { "type": "string" }
                }
            }),
        },
        // ---- CALENDAR TOOLS (7) ----
        ToolDefinition {
            name: "list_calendar_events",
            description: "List unified calendar events (AERA, Apple, Google) within an RFC3339 start/end range.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "required": ["range_start", "range_end"],
                "properties": {
                    "range_start": { "type": "string" },
                    "range_end": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "get_calendar_event",
            description: "Get a single calendar event by event_id.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "required": ["event_id"],
                "properties": { "event_id": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "create_calendar_event",
            description: "Create a calendar event. Calendar mutation — requires user proposal approval.",
            risk_level: ToolRiskLevel::CalendarMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["title", "start_at", "end_at"],
                "properties": {
                    "calendar_id": { "type": "string" },
                    "task_id": { "type": "string" },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "location": { "type": "string" },
                    "start_at": { "type": "string" },
                    "end_at": { "type": "string" },
                    "all_day": { "type": "boolean" },
                    "timezone": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "update_calendar_event",
            description: "Update/reschedule an existing calendar event. Calendar mutation — requires user approval.",
            risk_level: ToolRiskLevel::CalendarMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["event_id"],
                "properties": {
                    "event_id": { "type": "string" },
                    "title": { "type": "string" },
                    "start_at": { "type": "string" },
                    "end_at": { "type": "string" },
                    "location": { "type": "string" },
                    "description": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "delete_calendar_event",
            description: "Delete a calendar event. High-risk destructive action — always requires explicit confirmation.",
            risk_level: ToolRiskLevel::HighRiskDestructive,
            parameters_schema: json!({
                "type": "object",
                "required": ["event_id"],
                "properties": { "event_id": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "get_daily_schedule",
            description: "Get all calendar events, task sessions, and conflicts for a specific day (defaults to today).",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": { "date": { "type": "string" } }
            }),
        },
        ToolDefinition {
            name: "get_weekly_schedule",
            description: "Get all calendar events, task sessions, and conflicts for the 7-day week starting from date (defaults to today).",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": { "start_date": { "type": "string" } }
            }),
        },
        // ---- TASK SESSION TOOLS (4) ----
        ToolDefinition {
            name: "create_task_session",
            description: "Schedule a calendar work session linked to an existing task. Requires approval.",
            risk_level: ToolRiskLevel::CalendarMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["task_id", "start_at", "end_at"],
                "properties": {
                    "task_id": { "type": "string" },
                    "calendar_id": { "type": "string" },
                    "title": { "type": "string" },
                    "start_at": { "type": "string" },
                    "end_at": { "type": "string" },
                    "timezone": { "type": "string" },
                    "notes": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "update_task_session",
            description: "Reschedule an existing task session's time window without changing parent task status. Requires approval.",
            risk_level: ToolRiskLevel::CalendarMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["session_id", "start_at", "end_at"],
                "properties": {
                    "session_id": { "type": "string" },
                    "start_at": { "type": "string" },
                    "end_at": { "type": "string" },
                    "title": { "type": "string" }
                }
            }),
        },
        ToolDefinition {
            name: "complete_task_session",
            description: "Mark a scheduled task session as completed and log actual minutes (never auto-completes the parent task).",
            risk_level: ToolRiskLevel::LowRiskMutation,
            parameters_schema: json!({
                "type": "object",
                "required": ["session_id"],
                "properties": {
                    "session_id": { "type": "string" },
                    "actual_minutes": { "type": "integer" }
                }
            }),
        },
        ToolDefinition {
            name: "list_task_sessions",
            description: "List scheduled work sessions, optionally filtered by task_id.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": { "task_id": { "type": "string" } }
            }),
        },
        // ---- PRODUCTIVITY TOOLS (4) ----
        ToolDefinition {
            name: "get_working_hours",
            description: "Get the user's configured working hours and scheduling buffer.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "get_daily_overview",
            description: "Get a combined daily overview: today's tasks, overdue tasks, today's events, conflicts, and working hours.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDefinition {
            name: "get_upcoming_deadlines",
            description: "Get incomplete tasks that have upcoming deadlines sorted by nearest due date.",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({
                "type": "object",
                "properties": { "limit": { "type": "integer" } }
            }),
        },
        ToolDefinition {
            name: "get_productivity_insights",
            description: "Get real calculated productivity insights (completed tasks, overdue, completion rate, estimated vs actual, weekly trend).",
            risk_level: ToolRiskLevel::Read,
            parameters_schema: json!({ "type": "object", "properties": {} }),
        },
    ]
}

/// Provider-compatible OpenAI / TokenMurah tool definitions JSON array.
#[allow(dead_code)]
pub fn openai_compatible_tools_json() -> Value {
    let items: Vec<Value> = productivity_tool_definitions()
        .into_iter()
        .map(|d| {
            json!({
                "type": "function",
                "function": {
                    "name": d.name,
                    "description": d.description,
                    "parameters": d.parameters_schema,
                }
            })
        })
        .collect();
    Value::Array(items)
}

/// Provider-compatible Google Gemini `functionDeclarations` JSON array.
#[allow(dead_code)]
pub fn gemini_compatible_tools_json() -> Value {
    let items: Vec<Value> = productivity_tool_definitions()
        .into_iter()
        .map(|d| {
            json!({
                "name": d.name,
                "description": d.description,
                "parameters": d.parameters_schema,
            })
        })
        .collect();
    json!([{ "functionDeclarations": items }])
}

pub fn tool_risk_level(tool_name: &str) -> Option<ToolRiskLevel> {
    productivity_tool_definitions()
        .into_iter()
        .find(|d| d.name == tool_name)
        .map(|d| d.risk_level)
}

fn resolve_task_id_from_args(db: &Database, args: &Value) -> Result<String, String> {
    if let Some(id) = args
        .get("task_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return Ok(id.trim().to_string());
    }
    if let Some(query) = args
        .get("title_query")
        .or_else(|| args.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        let needle = query.trim().to_lowercase();
        let all = repo::list_all_tasks(db, false)?;
        let exact: Vec<_> = all
            .iter()
            .filter(|t| t.title.to_lowercase() == needle)
            .collect();
        if exact.len() == 1 {
            return Ok(exact[0].id.clone());
        }
        let partial: Vec<_> = all
            .iter()
            .filter(|t| t.title.to_lowercase().contains(&needle))
            .collect();
        if partial.len() == 1 {
            return Ok(partial[0].id.clone());
        }
        if partial.len() > 1 {
            return Err(format!(
                "Ambiguous task reference '{}': matched {} tasks.",
                query,
                partial.len()
            ));
        }
        return Err(format!("Task matching '{}' was not found.", query));
    }
    Err("Missing required 'task_id' or 'title_query' parameter.".to_string())
}

/// Executes a single validated productivity tool directly against AERA's Rust services & SQLite.
/// Enforces duplicate prevention for create operations and verifies every mutation result.
pub fn execute_tool(db: &Database, call: &ToolCallRequest) -> ToolExecutionResult {
    let risk = tool_risk_level(&call.tool_name).unwrap_or(ToolRiskLevel::Read);
    match execute_tool_inner(db, &call.tool_name, &call.arguments, risk) {
        Ok(res) => res,
        Err(err) => ToolExecutionResult {
            tool_name: call.tool_name.clone(),
            ok: false,
            risk_level: risk,
            summary: format!("Tool '{}' failed: {err}", call.tool_name),
            data: Value::Null,
            error: Some(err),
            affected_domains: Vec::new(),
        },
    }
}

fn execute_tool_inner(
    db: &Database,
    name: &str,
    args: &Value,
    risk: ToolRiskLevel,
) -> Result<ToolExecutionResult, String> {
    match name {
        "list_tasks" => {
            let filter = TaskFilter {
                view: args.get("view").and_then(Value::as_str).map(str::to_string),
                project_id: args
                    .get("project_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                status: args
                    .get("status")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                priority: args
                    .get("priority")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                category: args
                    .get("category")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                search: args
                    .get("search")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                sort_by: args
                    .get("sort_by")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                sort_dir: args
                    .get("sort_dir")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                include_archived: args.get("include_archived").and_then(Value::as_bool),
            };
            let list = tasks::list_tasks(db, filter)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Found {} task(s).", list.len()),
                data: serde_json::to_value(&list).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_task_details" => {
            let tid = resolve_task_id_from_args(db, args)?;
            let task =
                tasks::get_task(db, &tid)?.ok_or_else(|| format!("Task '{tid}' not found."))?;
            let sessions = calendar::list_task_sessions(db, Some(&tid))?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Loaded task '{}' with {} session(s).",
                    task.title,
                    sessions.len()
                ),
                data: json!({ "task": task, "sessions": sessions }),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "create_task" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Task title is required.".to_string())?;
            let due_at = args
                .get("due_at")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            // Duplicate prevention: return existing matching active task if same title & due_at
            let existing = repo::list_all_tasks(db, false)?;
            if let Some(dup) = existing.into_iter().find(|t| {
                !matches!(t.status.as_str(), "done" | "cancelled")
                    && t.title.eq_ignore_ascii_case(title)
                    && t.due_at == due_at
            }) {
                return Ok(ToolExecutionResult {
                    tool_name: name.to_string(),
                    ok: true,
                    risk_level: risk,
                    summary: format!("Task '{}' already exists (duplicate prevented).", dup.title),
                    data: json!({ "task": dup, "deduplicated": true }),
                    error: None,
                    affected_domains: vec!["tasks".to_string()],
                });
            }

            let subtasks: Option<Vec<String>> =
                args.get("subtasks").and_then(Value::as_array).map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                });

            let created = tasks::create_task(
                db,
                CreateTaskInput {
                    project_id: args
                        .get("project_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    title: title.to_string(),
                    description: args
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    status: args
                        .get("status")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| Some("todo".to_string())),
                    priority: args
                        .get("priority")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    due_at,
                    start_at: args
                        .get("start_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    estimated_minutes: args.get("estimated_minutes").and_then(Value::as_i64),
                    actual_minutes: None,
                    category: args
                        .get("category")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    recurrence_rule: args
                        .get("recurrence_rule")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    recurrence_timezone: None,
                    reminder_at: args
                        .get("reminder_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    subtasks,
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Created task '{}'.", created.title),
                data: json!({ "task": created, "deduplicated": false }),
                error: None,
                affected_domains: vec!["tasks".to_string(), "insights".to_string()],
            })
        }
        "update_task" => {
            let tid = resolve_task_id_from_args(db, args)?;
            let updated = tasks::update_task(
                db,
                &tid,
                UpdateTaskInput {
                    project_id: args
                        .get("project_id")
                        .map(|v| v.as_str().map(str::to_string)),
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    description: args
                        .get("description")
                        .map(|v| v.as_str().map(str::to_string)),
                    status: args
                        .get("status")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    priority: args
                        .get("priority")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    due_at: args.get("due_at").map(|v| v.as_str().map(str::to_string)),
                    estimated_minutes: args.get("estimated_minutes").map(|v| v.as_i64()),
                    ..Default::default()
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Updated task '{}'.", updated.title),
                data: serde_json::to_value(&updated).unwrap_or(Value::Null),
                error: None,
                affected_domains: vec!["tasks".to_string(), "insights".to_string()],
            })
        }
        "complete_task" => {
            let tid = resolve_task_id_from_args(db, args)?;
            let done = tasks::transition_task_status(db, &tid, "done")?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Marked task '{}' as done.", done.title),
                data: serde_json::to_value(&done).unwrap_or(Value::Null),
                error: None,
                affected_domains: vec!["tasks".to_string(), "insights".to_string()],
            })
        }
        "delete_task" => {
            let tid = resolve_task_id_from_args(db, args)?;
            let existing =
                tasks::get_task(db, &tid)?.ok_or_else(|| format!("Task '{tid}' not found."))?;
            tasks::delete_task(db, &tid)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Deleted task '{}'.", existing.title),
                data: json!({ "deleted_task_id": tid, "title": existing.title }),
                error: None,
                affected_domains: vec![
                    "tasks".to_string(),
                    "calendar".to_string(),
                    "insights".to_string(),
                ],
            })
        }
        "search_tasks" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .map(str::to_string);
            let only_incomplete = args
                .get("only_incomplete")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut list = tasks::list_tasks(
                db,
                TaskFilter {
                    search: query,
                    sort_by: args
                        .get("sort_by")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| Some("due_at".to_string())),
                    ..Default::default()
                },
            )?;
            if only_incomplete {
                list.retain(|t| !matches!(t.status.as_str(), "done" | "cancelled"));
            }
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Search returned {} task(s).", list.len()),
                data: serde_json::to_value(&list).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "list_projects" => {
            let list = tasks::list_projects(db, false)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Found {} project(s).", list.len()),
                data: serde_json::to_value(&list).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "create_project" => {
            let pname = args
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Project name is required.".to_string())?;
            if let Some(dup) = tasks::list_projects(db, false)?
                .into_iter()
                .find(|p| p.name.eq_ignore_ascii_case(pname))
            {
                return Ok(ToolExecutionResult {
                    tool_name: name.to_string(),
                    ok: true,
                    risk_level: risk,
                    summary: format!("Project '{}' already exists.", dup.name),
                    data: json!({ "project": dup, "deduplicated": true }),
                    error: None,
                    affected_domains: vec!["tasks".to_string()],
                });
            }
            let created = tasks::create_project(
                db,
                CreateProjectInput {
                    name: pname.to_string(),
                    description: args
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    color: args
                        .get("color")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    icon: None,
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Created project '{}'.", created.name),
                data: json!({ "project": created, "deduplicated": false }),
                error: None,
                affected_domains: vec!["tasks".to_string()],
            })
        }
        "list_calendar_events" => {
            let start = args
                .get("range_start")
                .and_then(Value::as_str)
                .ok_or_else(|| "range_start is required.".to_string())?;
            let end = args
                .get("range_end")
                .and_then(Value::as_str)
                .ok_or_else(|| "range_end is required.".to_string())?;
            let events = calendar::list_events_in_range(db, start, end, None, None, false)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Found {} calendar event(s).", events.len()),
                data: serde_json::to_value(&events).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_calendar_event" => {
            let eid = args
                .get("event_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "event_id is required.".to_string())?;
            let ev = repo::get_event(db, eid)?
                .ok_or_else(|| format!("Calendar event '{eid}' not found."))?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Loaded calendar event '{}'.", ev.title),
                data: serde_json::to_value(&ev).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "create_calendar_event" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Event title is required.".to_string())?;
            let start_at = args
                .get("start_at")
                .and_then(Value::as_str)
                .ok_or_else(|| "start_at is required.".to_string())?;
            let end_at = args
                .get("end_at")
                .and_then(Value::as_str)
                .ok_or_else(|| "end_at is required.".to_string())?;

            // Duplicate prevention for identical title + start/end
            let existing = repo::list_raw_events(db, None, true)?;
            if let Some(dup) = existing.into_iter().find(|e| {
                e.title.eq_ignore_ascii_case(title) && e.start_at == start_at && e.end_at == end_at
            }) {
                return Ok(ToolExecutionResult {
                    tool_name: name.to_string(),
                    ok: true,
                    risk_level: risk,
                    summary: format!(
                        "Event '{}' already exists at that time (duplicate prevented).",
                        dup.title
                    ),
                    data: json!({ "event": dup, "deduplicated": true }),
                    error: None,
                    affected_domains: vec!["calendar".to_string()],
                });
            }

            let created = calendar::create_event(
                db,
                CreateEventInput {
                    calendar_id: args
                        .get("calendar_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    task_id: args
                        .get("task_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    title: title.to_string(),
                    description: args
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    location: args
                        .get("location")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    start_at: start_at.to_string(),
                    end_at: end_at.to_string(),
                    all_day: args.get("all_day").and_then(Value::as_bool),
                    timezone: args
                        .get("timezone")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    recurrence_rule: args
                        .get("recurrence_rule")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    status: None,
                    is_task_session: Some(false),
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Created calendar event '{}'.", created.title),
                data: json!({ "event": created, "deduplicated": false }),
                error: None,
                affected_domains: vec!["calendar".to_string()],
            })
        }
        "update_calendar_event" => {
            let eid = args
                .get("event_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "event_id is required.".to_string())?;
            let updated = calendar::update_event(
                db,
                eid,
                UpdateEventInput {
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    description: args
                        .get("description")
                        .map(|v| v.as_str().map(str::to_string)),
                    location: args.get("location").map(|v| v.as_str().map(str::to_string)),
                    start_at: args
                        .get("start_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    end_at: args
                        .get("end_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    ..Default::default()
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Updated calendar event '{}'.", updated.title),
                data: serde_json::to_value(&updated).unwrap_or(Value::Null),
                error: None,
                affected_domains: vec!["calendar".to_string()],
            })
        }
        "delete_calendar_event" => {
            let eid = args
                .get("event_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "event_id is required.".to_string())?;
            let existing = repo::get_event(db, eid)?
                .ok_or_else(|| format!("Calendar event '{eid}' not found."))?;
            calendar::delete_event(db, eid)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Deleted calendar event '{}'.", existing.title),
                data: json!({ "deleted_event_id": eid, "title": existing.title }),
                error: None,
                affected_domains: vec!["calendar".to_string(), "insights".to_string()],
            })
        }
        "get_daily_schedule" => {
            let anchor = args
                .get("date")
                .and_then(Value::as_str)
                .and_then(|s| tasks::parse_rfc3339_utc(s).ok())
                .unwrap_or_else(Utc::now);
            let start = Utc.from_utc_datetime(&anchor.date_naive().and_time(NaiveTime::MIN));
            let end = start + Duration::days(1);
            let events = calendar::list_events_in_range(
                db,
                &start.to_rfc3339(),
                &end.to_rfc3339(),
                None,
                None,
                false,
            )?;
            let conflicts = calendar::detect_conflicts_from_events(&events);
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Daily schedule: {} event(s), {} conflict(s).",
                    events.len(),
                    conflicts.len()
                ),
                data: json!({
                    "range_start": start.to_rfc3339(),
                    "range_end": end.to_rfc3339(),
                    "events": events,
                    "conflicts": conflicts,
                }),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_weekly_schedule" => {
            let anchor = args
                .get("start_date")
                .and_then(Value::as_str)
                .and_then(|s| tasks::parse_rfc3339_utc(s).ok())
                .unwrap_or_else(Utc::now);
            let start = Utc.from_utc_datetime(&anchor.date_naive().and_time(NaiveTime::MIN));
            let end = start + Duration::days(7);
            let events = calendar::list_events_in_range(
                db,
                &start.to_rfc3339(),
                &end.to_rfc3339(),
                None,
                None,
                false,
            )?;
            let conflicts = calendar::detect_conflicts_from_events(&events);
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Weekly schedule: {} event(s), {} conflict(s).",
                    events.len(),
                    conflicts.len()
                ),
                data: json!({
                    "range_start": start.to_rfc3339(),
                    "range_end": end.to_rfc3339(),
                    "events": events,
                    "conflicts": conflicts,
                }),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "create_task_session" => {
            let task_id = resolve_task_id_from_args(db, args)?;
            let start_at = args
                .get("start_at")
                .and_then(Value::as_str)
                .ok_or_else(|| "start_at is required.".to_string())?;
            let end_at = args
                .get("end_at")
                .and_then(Value::as_str)
                .ok_or_else(|| "end_at is required.".to_string())?;

            // Duplicate prevention for same task + start/end
            let existing = calendar::list_task_sessions(db, Some(&task_id))?;
            if let Some(dup) = existing
                .into_iter()
                .find(|s| s.start_at == start_at && s.end_at == end_at)
            {
                return Ok(ToolExecutionResult {
                    tool_name: name.to_string(),
                    ok: true,
                    risk_level: risk,
                    summary: format!(
                        "Task session '{}' already scheduled for that slot (duplicate prevented).",
                        dup.title
                    ),
                    data: json!({ "session": dup, "deduplicated": true }),
                    error: None,
                    affected_domains: vec!["calendar".to_string(), "tasks".to_string()],
                });
            }

            let session = calendar::schedule_task_session(
                db,
                CreateTaskSessionInput {
                    task_id,
                    calendar_id: args
                        .get("calendar_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    start_at: start_at.to_string(),
                    end_at: end_at.to_string(),
                    timezone: args
                        .get("timezone")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    notes: args
                        .get("notes")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Scheduled task session '{}'.", session.title),
                data: json!({ "session": session, "deduplicated": false }),
                error: None,
                affected_domains: vec![
                    "calendar".to_string(),
                    "tasks".to_string(),
                    "insights".to_string(),
                ],
            })
        }
        "update_task_session" => {
            let sid = args
                .get("session_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "session_id is required.".to_string())?;
            let session = calendar::list_task_sessions(db, None)?
                .into_iter()
                .find(|s| s.id == sid)
                .ok_or_else(|| format!("Task session '{sid}' not found."))?;
            let updated_ev = calendar::update_event(
                db,
                &session.calendar_event_id,
                UpdateEventInput {
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    start_at: args
                        .get("start_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    end_at: args
                        .get("end_at")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    ..Default::default()
                },
            )?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Rescheduled task session '{}' (parent task status unchanged).",
                    updated_ev.title
                ),
                data: json!({ "session_id": sid, "event": updated_ev }),
                error: None,
                affected_domains: vec!["calendar".to_string(), "tasks".to_string()],
            })
        }
        "complete_task_session" => {
            let sid = args
                .get("session_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "session_id is required.".to_string())?;
            let actual = args.get("actual_minutes").and_then(Value::as_i64);
            let completed = calendar::complete_task_session(db, sid, "completed", actual)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Completed session '{}' (parent task remains separate).",
                    completed.title
                ),
                data: serde_json::to_value(&completed).unwrap_or(Value::Null),
                error: None,
                affected_domains: vec![
                    "calendar".to_string(),
                    "tasks".to_string(),
                    "insights".to_string(),
                ],
            })
        }
        "list_task_sessions" => {
            let tid = args.get("task_id").and_then(Value::as_str);
            let sessions = calendar::list_task_sessions(db, tid)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Found {} scheduled task session(s).", sessions.len()),
                data: serde_json::to_value(&sessions).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_working_hours" => {
            let wh = ai_assistant::load_working_hours(db)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Working hours: {:02}:00–{:02}:00.",
                    wh.start_hour, wh.end_hour
                ),
                data: serde_json::to_value(&wh).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_daily_overview" => {
            let now = Utc::now();
            let start = Utc.from_utc_datetime(&now.date_naive().and_time(NaiveTime::MIN));
            let end = start + Duration::days(1);
            let today_tasks = tasks::list_tasks(
                db,
                TaskFilter {
                    view: Some("today".to_string()),
                    ..Default::default()
                },
            )?;
            let events = calendar::list_events_in_range(
                db,
                &start.to_rfc3339(),
                &end.to_rfc3339(),
                None,
                None,
                false,
            )?;
            let conflicts = calendar::detect_conflicts_from_events(&events);
            let wh = ai_assistant::load_working_hours(db)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Today: {} task(s), {} event(s), {} conflict(s).",
                    today_tasks.len(),
                    events.len(),
                    conflicts.len()
                ),
                data: json!({
                    "today_tasks": today_tasks,
                    "today_events": events,
                    "conflicts": conflicts,
                    "working_hours": wh,
                }),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_upcoming_deadlines" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .min(25) as usize;
            let mut list = tasks::list_tasks(
                db,
                TaskFilter {
                    sort_by: Some("due_at".to_string()),
                    ..Default::default()
                },
            )?;
            list.retain(|t| {
                !matches!(t.status.as_str(), "done" | "cancelled") && t.due_at.is_some()
            });
            list.truncate(limit);
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!("Found {} upcoming deadline(s).", list.len()),
                data: serde_json::to_value(&list).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        "get_productivity_insights" => {
            let report = insights::compute_productivity_insights(db)?;
            Ok(ToolExecutionResult {
                tool_name: name.to_string(),
                ok: true,
                risk_level: risk,
                summary: format!(
                    "Insights: {}/{} tasks done ({}%), {} overdue.",
                    report.completed_tasks,
                    report.total_tasks,
                    report.completion_rate,
                    report.overdue_tasks
                ),
                data: serde_json::to_value(&report).unwrap_or(Value::Null),
                error: None,
                affected_domains: Vec::new(),
            })
        }
        other => Err(format!(
            "Unknown or unsupported productivity tool: '{other}'"
        )),
    }
}
