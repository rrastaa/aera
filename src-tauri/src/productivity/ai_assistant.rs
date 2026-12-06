use chrono::{DateTime, Datelike, Duration, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::ai::gateway::{AIGateway, build_centralized_registry_with_variants};
use crate::ai::providers::{AIMessage, AIRequest, AIResponseMode};
use crate::commands::ai::load_effective_routing_config;
use crate::database::Database;
use crate::database::repositories::{productivity as repo, provider_variant, settings};
use crate::productivity::calendar as cal_service;
use crate::productivity::models::{
    AIProposal, CreateTaskInput, CreateTaskSessionInput, Task, TaskPriority, WorkingHoursConfig,
};
use crate::productivity::tasks::{self as task_service, parse_rfc3339_utc};
use crate::security::CredentialStore;

pub const WORKING_HOURS_SETTING_KEY: &str = "productivity.working_hours";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedTaskItem {
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub due_at: Option<String>,
    pub estimated_minutes: Option<i64>,
    pub category: Option<String>,
    pub subtasks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskProposalPayload {
    pub tasks: Vec<ProposedTaskItem>,
    pub clarification_questions: Vec<String>,
    pub reasoning: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedTimeBlock {
    pub task_id: String,
    pub task_title: String,
    pub start_at: String,
    pub end_at: String,
    pub planned_minutes: i64,
    pub priority: String,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleProposalPayload {
    pub horizon: String, // daily | weekly
    pub range_start: String,
    pub range_end: String,
    pub blocks: Vec<ProposedTimeBlock>,
    pub warnings: Vec<String>,
    pub unscheduled_task_ids: Vec<String>,
    pub summary: String,
}

pub fn load_working_hours(db: &Database) -> Result<WorkingHoursConfig, String> {
    if let Some(raw) = settings::get(db, WORKING_HOURS_SETTING_KEY)? {
        if let Ok(cfg) = serde_json::from_str::<WorkingHoursConfig>(&raw) {
            return Ok(cfg);
        }
    }
    Ok(WorkingHoursConfig::default())
}

pub fn save_working_hours(
    db: &Database,
    cfg: &WorkingHoursConfig,
) -> Result<WorkingHoursConfig, String> {
    if cfg.start_hour >= 24 || cfg.end_hour > 24 || cfg.end_hour <= cfg.start_hour {
        return Err("Working hours end_hour must be greater than start_hour (0..24).".to_string());
    }
    let encoded = serde_json::to_string(cfg).map_err(|e| e.to_string())?;
    settings::set(db, WORKING_HOURS_SETTING_KEY, &encoded)?;
    Ok(cfg.clone())
}

/// Calls AERA's existing AIGateway + RoutingConfig + ProviderRegistry (no second AI provider system).
async fn try_gateway_structured_completion(
    db: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    system_prompt: &str,
    user_prompt: &str,
    mode: AIResponseMode,
) -> Option<String> {
    let variants = provider_variant::list(db).ok()?;
    let registry =
        build_centralized_registry_with_variants(gateway.http_client(), &variants, credentials)
            .ok()?;
    let routing = load_effective_routing_config(db).ok()?;
    let target = match mode {
        AIResponseMode::Quick => &routing.quick,
        AIResponseMode::Conversation => &routing.conversation,
        AIResponseMode::Deep => &routing.deep,
    };

    let chosen_variant_id = target
        .variant_id
        .as_deref()
        .filter(|vid| registry.is_variant_available(vid))
        .map(str::to_string)
        .or_else(|| {
            variants
                .iter()
                .find(|v| v.provider_id == target.provider && registry.is_variant_available(&v.id))
                .map(|v| v.id.clone())
        })
        .or_else(|| {
            variants
                .iter()
                .find(|v| registry.is_variant_available(&v.id))
                .map(|v| v.id.clone())
        })?;

    let bound = registry
        .resolve_variant_provider(&chosen_variant_id, credentials)
        .ok()?;

    let model = if target.model.trim().is_empty() {
        "gpt-4o-mini".to_string()
    } else {
        target.model.clone()
    };

    let request = AIRequest::new(
        vec![
            AIMessage {
                role: "system".to_string(),
                content: system_prompt.to_string(),
            },
            AIMessage {
                role: "user".to_string(),
                content: user_prompt.to_string(),
            },
        ],
        model,
    );

    gateway
        .generate_with_provider(&bound, request)
        .await
        .ok()
        .map(|resp| resp.content)
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end > start {
        Some(&raw[start..=end])
    } else {
        None
    }
}

/// Deterministic fallback parser when AI provider is offline or returns non-JSON,
/// ensuring structured task proposals remain reliable and testable.
pub fn parse_natural_language_task_fallback(instruction: &str) -> TaskProposalPayload {
    let trimmed = instruction.trim();
    let lower = trimmed.to_lowercase();
    let now = Utc::now();

    let priority = if lower.contains("urgent") || lower.contains("asap") || lower.contains("segera")
    {
        "urgent"
    } else if lower.contains("high") || lower.contains("important") || lower.contains("penting") {
        "high"
    } else if lower.contains("low") || lower.contains("santai") {
        "low"
    } else {
        "medium"
    };

    let due_at = if lower.contains("tomorrow") || lower.contains("besok") {
        Some(
            (now + Duration::days(1))
                .format("%Y-%m-%dT17:00:00Z")
                .to_string(),
        )
    } else if lower.contains("today") || lower.contains("hari ini") {
        Some(now.format("%Y-%m-%dT18:00:00Z").to_string())
    } else if lower.contains("next week") || lower.contains("minggu depan") {
        Some(
            (now + Duration::days(7))
                .format("%Y-%m-%dT17:00:00Z")
                .to_string(),
        )
    } else if lower.contains("this week") || lower.contains("minggu ini") {
        Some(
            (now + Duration::days(3))
                .format("%Y-%m-%dT17:00:00Z")
                .to_string(),
        )
    } else {
        None
    };

    let estimated_minutes =
        if lower.contains("2 hours") || lower.contains("two hours") || lower.contains("2 jam") {
            Some(120)
        } else if lower.contains("1 hour") || lower.contains("one hour") || lower.contains("1 jam")
        {
            Some(60)
        } else if lower.contains("30 min") || lower.contains("30 menit") {
            Some(30)
        } else {
            Some(45)
        };

    let is_breakdown =
        lower.contains("break") || lower.contains("pecah") || lower.contains("subtask");
    let clean_title = trimmed
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .take(120)
        .collect::<String>();

    let subtasks = if is_breakdown {
        vec![
            "Define scope and requirements".to_string(),
            "Complete core implementation / draft".to_string(),
            "Review and finalize deliverables".to_string(),
        ]
    } else {
        Vec::new()
    };

    let mut clarification_questions = Vec::new();
    if due_at.is_none() {
        clarification_questions.push("Do you have a target deadline for this task?".to_string());
    }

    TaskProposalPayload {
        tasks: vec![ProposedTaskItem {
            title: if clean_title.is_empty() {
                "New Task".to_string()
            } else {
                clean_title
            },
            description: Some(format!("Extracted from instruction: {trimmed}")),
            priority: priority.to_string(),
            due_at,
            estimated_minutes,
            category: None,
            subtasks,
        }],
        clarification_questions,
        reasoning: "Structured proposal prepared for review before saving to AERA Tasks."
            .to_string(),
    }
}

/// Step 72: Generates a reviewable task creation / breakdown proposal via AERA's AI Gateway.
/// NEVER silently inserts tasks — persists as `pending` in `ai_proposals`.
pub async fn propose_tasks_from_instruction(
    db: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    instruction: &str,
    conversation_id: Option<&str>,
) -> Result<AIProposal, String> {
    let trimmed = instruction.trim();
    if trimmed.is_empty() {
        return Err("Instruction cannot be empty.".to_string());
    }

    let now_str = Utc::now().to_rfc3339();
    let system_prompt = format!(
        "You are AERA's Task Planning Assistant. Current UTC time is {now_str}.
Extract structured task proposals from the user's request. Respond ONLY with valid JSON matching:
{{
  \"tasks\": [
    {{
      \"title\": \"string\",
      \"description\": \"string or null\",
      \"priority\": \"low|medium|high|urgent\",
      \"due_at\": \"RFC3339 UTC timestamp or null\",
      \"estimated_minutes\": 30,
      \"category\": \"string or null\",
      \"subtasks\": [\"string\"]
    }}
  ],
  \"clarification_questions\": [\"string\"],
  \"reasoning\": \"short explanation\"
}}
Never include markdown fences or arbitrary commands."
    );

    let payload = if let Some(ai_raw) = try_gateway_structured_completion(
        db,
        gateway,
        credentials,
        &system_prompt,
        trimmed,
        AIResponseMode::Quick,
    )
    .await
    {
        extract_json_object(&ai_raw)
            .and_then(|json_str| serde_json::from_str::<TaskProposalPayload>(json_str).ok())
            .filter(|p| !p.tasks.is_empty())
            .unwrap_or_else(|| parse_natural_language_task_fallback(trimmed))
    } else {
        parse_natural_language_task_fallback(trimmed)
    };

    let proposal_type = if payload.tasks.iter().any(|t| !t.subtasks.is_empty()) {
        "task_breakdown"
    } else {
        "task_creation"
    };
    let title = if payload.tasks.len() == 1 {
        format!("Create task: {}", payload.tasks[0].title)
    } else {
        format!("Create {} proposed tasks", payload.tasks.len())
    };
    let summary = payload.reasoning.clone();
    let payload_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

    repo::create_ai_proposal(
        db,
        proposal_type,
        conversation_id,
        &title,
        &summary,
        &payload_json,
    )
}

/// Step 73: Analyzes tasks, priorities, deadlines, durations, calendar events, and working hours
/// to generate a conflict-free Daily or Weekly scheduling proposal.
/// NEVER silently modifies calendar events or assumes unavailable calendar data is free time.
pub async fn generate_scheduling_proposal(
    db: &Database,
    gateway: &AIGateway,
    credentials: &dyn CredentialStore,
    horizon: &str, // "daily" | "weekly"
    start_date_rfc3339: Option<&str>,
) -> Result<AIProposal, String> {
    let norm_horizon = if horizon.eq_ignore_ascii_case("weekly") {
        "weekly"
    } else {
        "daily"
    };
    let days = if norm_horizon == "weekly" { 7 } else { 1 };
    let working_hours = load_working_hours(db)?;

    let anchor = start_date_rfc3339
        .and_then(|s| parse_rfc3339_utc(s).ok())
        .unwrap_or_else(Utc::now);
    let start_day = anchor.date_naive();
    let range_start = Utc.from_utc_datetime(&start_day.and_time(NaiveTime::MIN));
    let range_end = range_start + Duration::days(days);

    // Check external connections: never assume unavailable/errored calendars are free time!
    let connections = repo::list_external_connections(db)?;
    let mut warnings = Vec::new();
    for conn in &connections {
        if matches!(
            conn.status.as_str(),
            "error" | "needs_reauth" | "permission_denied"
        ) {
            warnings.push(format!(
                "External calendar '{}' is currently '{}' — free-time availability may be incomplete. Verify before approving.",
                conn.account_label, conn.status
            ));
        }
    }

    let events = cal_service::list_events_in_range(
        db,
        &range_start.to_rfc3339(),
        &range_end.to_rfc3339(),
        None,
        None,
        false,
    )?;

    let existing_conflicts = cal_service::detect_conflicts_from_events(&events);
    if !existing_conflicts.is_empty() {
        warnings.push(format!(
            "Detected {} existing calendar conflict(s) in this period. Existing events will NOT be moved automatically.",
            existing_conflicts.len()
        ));
    }

    let mut candidate_tasks: Vec<Task> = repo::list_all_tasks(db, false)?
        .into_iter()
        .filter(|t| !matches!(t.status.as_str(), "done" | "cancelled"))
        .collect();

    // Prioritize by deadline proximity + priority weight
    candidate_tasks.sort_by(|a, b| {
        let pa = TaskPriority::from_str(&a.priority)
            .map(|p| p.weight())
            .unwrap_or(2);
        let pb = TaskPriority::from_str(&b.priority)
            .map(|p| p.weight())
            .unwrap_or(2);
        match (&a.due_at, &b.due_at) {
            (Some(da), Some(db)) => da.cmp(db).then_with(|| pb.cmp(&pa)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => pb.cmp(&pa),
        }
    });

    // Collect busy intervals from existing events
    let mut busy_intervals: Vec<(DateTime<Utc>, DateTime<Utc>)> = events
        .iter()
        .filter(|e| !e.all_day && e.status != "cancelled")
        .filter_map(|e| {
            let s = parse_rfc3339_utc(&e.start_at).ok()?;
            let en = parse_rfc3339_utc(&e.end_at).ok()?;
            if en > s { Some((s, en)) } else { None }
        })
        .collect();
    busy_intervals.sort_by_key(|(s, _)| *s);

    let mut proposed_blocks = Vec::new();
    let mut unscheduled_task_ids = Vec::new();
    let now = Utc::now();

    for task in candidate_tasks.iter().take(12) {
        let duration_mins = task.estimated_minutes.unwrap_or(45).clamp(15, 180);
        if let Some((slot_start, slot_end)) = find_next_free_slot(
            start_day,
            days,
            now,
            duration_mins,
            &working_hours,
            &busy_intervals,
        ) {
            busy_intervals.push((slot_start, slot_end));
            busy_intervals.sort_by_key(|(s, _)| *s);
            let rationale = if let Some(due) = &task.due_at {
                format!(
                    "Prioritized ({}) with deadline {due} in available working-hours slot.",
                    task.priority
                )
            } else {
                format!(
                    "Scheduled ({} priority) in open focus block without conflicting with existing events.",
                    task.priority
                )
            };
            proposed_blocks.push(ProposedTimeBlock {
                task_id: task.id.clone(),
                task_title: task.title.clone(),
                start_at: slot_start.to_rfc3339(),
                end_at: slot_end.to_rfc3339(),
                planned_minutes: duration_mins,
                priority: task.priority.clone(),
                rationale,
            });
        } else {
            unscheduled_task_ids.push(task.id.clone());
        }
    }

    // Optionally ask existing AI Gateway for a concise natural-language planning summary
    let mut summary = format!(
        "Proposed {} focus block(s) for {} planning ({} unscheduled).",
        proposed_blocks.len(),
        norm_horizon,
        unscheduled_task_ids.len()
    );
    if !proposed_blocks.is_empty() {
        let prompt = format!(
            "Summarize this {} schedule plan in 2 concise sentences for the user: {} blocks, {} warnings, {} unscheduled tasks.",
            norm_horizon,
            proposed_blocks.len(),
            warnings.len(),
            unscheduled_task_ids.len()
        );
        if let Some(ai_summary) = try_gateway_structured_completion(
            db,
            gateway,
            credentials,
            "You are AERA's scheduling assistant. Return a concise 2-sentence plain text summary.",
            &prompt,
            AIResponseMode::Quick,
        )
        .await
        {
            let clean = ai_summary.trim();
            if !clean.is_empty() && clean.len() < 400 {
                summary = clean.to_string();
            }
        }
    }

    let payload = ScheduleProposalPayload {
        horizon: norm_horizon.to_string(),
        range_start: range_start.to_rfc3339(),
        range_end: range_end.to_rfc3339(),
        blocks: proposed_blocks,
        warnings,
        unscheduled_task_ids,
        summary: summary.clone(),
    };
    let payload_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let title = if norm_horizon == "weekly" {
        "AI Weekly Schedule Proposal".to_string()
    } else {
        "AI Daily Schedule Proposal".to_string()
    };

    repo::create_ai_proposal(db, "schedule_plan", None, &title, &summary, &payload_json)
}

fn find_next_free_slot(
    start_day: chrono::NaiveDate,
    days: i64,
    now: DateTime<Utc>,
    duration_mins: i64,
    working_hours: &WorkingHoursConfig,
    busy: &[(DateTime<Utc>, DateTime<Utc>)],
) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let buffer = Duration::minutes(working_hours.buffer_minutes.max(0));
    let needed = Duration::minutes(duration_mins);

    for offset in 0..days {
        let day = start_day + Duration::days(offset);
        let weekday_num = day.weekday().number_from_monday();
        if !working_hours.work_days.is_empty() && !working_hours.work_days.contains(&weekday_num) {
            continue;
        }
        let work_start =
            Utc.from_utc_datetime(&day.and_hms_opt(working_hours.start_hour.min(23), 0, 0)?);
        let work_end = if working_hours.end_hour >= 24 {
            Utc.from_utc_datetime(&day.and_hms_opt(23, 59, 0)?)
        } else {
            Utc.from_utc_datetime(&day.and_hms_opt(working_hours.end_hour, 0, 0)?)
        };

        let mut cursor = work_start.max(now);
        // Round cursor up to next 15-minute boundary
        let rem_secs = cursor.timestamp() % 900;
        if rem_secs != 0 {
            cursor += Duration::seconds(900 - rem_secs);
        }

        while cursor + needed <= work_end {
            let candidate_end = cursor + needed;
            let conflict = busy
                .iter()
                .find(|(bs, be)| *be > cursor && *bs < candidate_end);
            match conflict {
                None => return Some((cursor, candidate_end)),
                Some((_, busy_end)) => {
                    cursor = (*busy_end + buffer).max(cursor + Duration::minutes(15));
                }
            }
        }
    }
    None
}

/// Applies an AI proposal ONLY after explicit user approval.
/// Validates every item and records the verified result in `ai_proposals`.
pub fn approve_and_apply_proposal(
    db: &Database,
    proposal_id: &str,
    edited_payload_json: Option<&str>,
) -> Result<AIProposal, String> {
    let proposal = repo::get_ai_proposal(db, proposal_id)?
        .ok_or_else(|| format!("AI proposal '{proposal_id}' not found"))?;
    if proposal.status != "pending" {
        return Err(format!(
            "Proposal '{proposal_id}' cannot be approved because its status is '{}'.",
            proposal.status
        ));
    }

    let effective_payload = edited_payload_json.unwrap_or(&proposal.payload_json);

    let result_value = match proposal.proposal_type.as_str() {
        "task_creation" | "task_breakdown" => {
            let parsed: TaskProposalPayload = serde_json::from_str(effective_payload)
                .map_err(|e| format!("Invalid task proposal payload: {e}"))?;
            let mut created_ids = Vec::new();
            for item in parsed.tasks {
                let task = task_service::create_task(
                    db,
                    CreateTaskInput {
                        project_id: None,
                        title: item.title,
                        description: item.description,
                        status: Some("todo".to_string()),
                        priority: Some(item.priority),
                        due_at: item.due_at,
                        start_at: None,
                        estimated_minutes: item.estimated_minutes,
                        actual_minutes: None,
                        category: item.category,
                        recurrence_rule: None,
                        recurrence_timezone: None,
                        reminder_at: None,
                        subtasks: if item.subtasks.is_empty() {
                            None
                        } else {
                            Some(item.subtasks)
                        },
                    },
                )?;
                created_ids.push(task.id);
            }
            serde_json::json!({ "created_task_ids": created_ids })
        }
        "schedule_plan" | "reschedule" => {
            let parsed: ScheduleProposalPayload = serde_json::from_str(effective_payload)
                .map_err(|e| format!("Invalid schedule proposal payload: {e}"))?;
            let mut created_session_ids = Vec::new();
            for block in parsed.blocks {
                let session = cal_service::schedule_task_session(
                    db,
                    CreateTaskSessionInput {
                        task_id: block.task_id,
                        calendar_id: None,
                        title: Some(block.task_title),
                        start_at: block.start_at,
                        end_at: block.end_at,
                        timezone: Some("UTC".to_string()),
                        notes: Some(block.rationale),
                    },
                )?;
                created_session_ids.push(session.id);
            }
            serde_json::json!({ "created_session_ids": created_session_ids })
        }
        other => return Err(format!("Unsupported proposal type: '{other}'")),
    };

    let result_json = serde_json::to_string(&result_value).map_err(|e| e.to_string())?;
    repo::update_ai_proposal(
        db,
        proposal_id,
        "applied",
        edited_payload_json,
        Some(&result_json),
    )
}

pub fn reject_proposal(db: &Database, proposal_id: &str) -> Result<AIProposal, String> {
    let proposal = repo::get_ai_proposal(db, proposal_id)?
        .ok_or_else(|| format!("AI proposal '{proposal_id}' not found"))?;
    if proposal.status != "pending" {
        return Err(format!(
            "Proposal '{proposal_id}' is already '{}'.",
            proposal.status
        ));
    }
    repo::update_ai_proposal(db, proposal_id, "rejected", None, None)
}
