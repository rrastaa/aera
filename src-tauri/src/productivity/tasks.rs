use chrono::{DateTime, Datelike, Duration, Months, Utc};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::productivity::models::{
    CreateProjectInput, CreateTaskInput, Project, Subtask, Task, TaskFilter, TaskPriority,
    TaskStatus, UpdateProjectInput, UpdateTaskInput,
};

pub fn parse_rfc3339_utc(raw: &str) -> Result<DateTime<Utc>, String> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| format!("Invalid RFC3339 timestamp: '{raw}'"))
}

/// Validates recurrence rules such as:
/// - `DAILY`, `WEEKLY`, `MONTHLY`, `YEARLY`
/// - `FREQ=DAILY;INTERVAL=2`, `FREQ=WEEKLY;INTERVAL=1`, `FREQ=MONTHLY;INTERVAL=1`, `FREQ=YEARLY`
pub fn validate_recurrence_rule(rule: &str) -> Result<String, String> {
    let trimmed = rule.trim().to_uppercase();
    if trimmed.is_empty() {
        return Err("Recurrence rule cannot be empty.".to_string());
    }
    let normalized = if matches!(trimmed.as_str(), "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY") {
        format!("FREQ={trimmed};INTERVAL=1")
    } else if trimmed.starts_with("FREQ=") {
        let mut has_valid_freq = false;
        for part in trimmed.split(';') {
            let mut kv = part.splitn(2, '=');
            let k = kv.next().unwrap_or("").trim();
            let v = kv.next().unwrap_or("").trim();
            match k {
                "FREQ" => {
                    if matches!(v, "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY") {
                        has_valid_freq = true;
                    } else {
                        return Err(format!("Unsupported recurrence FREQ: '{v}'"));
                    }
                }
                "INTERVAL" => {
                    let parsed: u32 = v
                        .parse()
                        .map_err(|_| format!("Invalid recurrence INTERVAL: '{v}'"))?;
                    if parsed == 0 || parsed > 365 {
                        return Err("Recurrence INTERVAL must be between 1 and 365.".to_string());
                    }
                }
                "COUNT" => {
                    let parsed: u32 = v
                        .parse()
                        .map_err(|_| format!("Invalid recurrence COUNT: '{v}'"))?;
                    if parsed == 0 || parsed > 1000 {
                        return Err("Recurrence COUNT must be between 1 and 1000.".to_string());
                    }
                }
                "UNTIL" | "BYDAY" => {}
                "" => {}
                other => return Err(format!("Unsupported recurrence parameter: '{other}'")),
            }
        }
        if !has_valid_freq {
            return Err("Recurrence rule must specify a valid FREQ.".to_string());
        }
        trimmed
    } else {
        return Err(format!(
            "Invalid recurrence rule '{rule}'. Use DAILY, WEEKLY, MONTHLY, YEARLY, or FREQ=..."
        ));
    };

    Ok(normalized)
}

pub fn advance_datetime_by_rule(base: DateTime<Utc>, rule: &str) -> Option<DateTime<Utc>> {
    let normalized = validate_recurrence_rule(rule).ok()?;
    let mut freq = "DAILY";
    let mut interval: u32 = 1;
    for part in normalized.split(';') {
        let mut kv = part.splitn(2, '=');
        match (kv.next(), kv.next()) {
            (Some("FREQ"), Some(v)) => freq = v,
            (Some("INTERVAL"), Some(v)) => {
                if let Ok(parsed) = v.parse::<u32>() {
                    interval = parsed.max(1);
                }
            }
            _ => {}
        }
    }

    match freq {
        "DAILY" => Some(base + Duration::days(i64::from(interval))),
        "WEEKLY" => Some(base + Duration::weeks(i64::from(interval))),
        "MONTHLY" => base.checked_add_months(Months::new(interval)),
        "YEARLY" => base.checked_add_months(Months::new(interval.saturating_mul(12))),
        _ => None,
    }
}

// ============================================================
// PROJECTS SERVICE
// ============================================================

pub fn create_project(db: &Database, input: CreateProjectInput) -> Result<Project, String> {
    repo::create_project(db, &input)
}

pub fn list_projects(db: &Database, include_archived: bool) -> Result<Vec<Project>, String> {
    repo::list_projects(db, include_archived)
}

pub fn update_project(
    db: &Database,
    id: &str,
    input: UpdateProjectInput,
) -> Result<Project, String> {
    repo::update_project(db, id, &input)
}

pub fn delete_project(db: &Database, id: &str) -> Result<(), String> {
    repo::delete_project(db, id)
}

// ============================================================
// TASKS SERVICE
// ============================================================

pub fn create_task(db: &Database, mut input: CreateTaskInput) -> Result<Task, String> {
    if input.title.trim().is_empty() {
        return Err("Task title cannot be empty.".to_string());
    }
    let status = match input.status.as_deref() {
        Some(raw) if !raw.trim().is_empty() => TaskStatus::from_str(raw)?,
        _ => TaskStatus::Inbox,
    };
    let priority = match input.priority.as_deref() {
        Some(raw) if !raw.trim().is_empty() => TaskPriority::from_str(raw)?,
        _ => TaskPriority::Medium,
    };
    if let Some(due) = &input.due_at {
        if !due.trim().is_empty() {
            let parsed = parse_rfc3339_utc(due)?;
            input.due_at = Some(parsed.to_rfc3339());
        }
    }
    if let Some(start) = &input.start_at {
        if !start.trim().is_empty() {
            let parsed = parse_rfc3339_utc(start)?;
            input.start_at = Some(parsed.to_rfc3339());
        }
    }
    if let Some(rem) = &input.reminder_at {
        if !rem.trim().is_empty() {
            let parsed = parse_rfc3339_utc(rem)?;
            input.reminder_at = Some(parsed.to_rfc3339());
        }
    }
    if let Some(rule) = &input.recurrence_rule {
        if !rule.trim().is_empty() {
            input.recurrence_rule = Some(validate_recurrence_rule(rule)?);
        }
    }
    if let Some(est) = input.estimated_minutes {
        if est < 0 {
            return Err("Estimated duration cannot be negative.".to_string());
        }
    }
    if let Some(act) = input.actual_minutes {
        if act < 0 {
            return Err("Actual duration cannot be negative.".to_string());
        }
    }

    let task = repo::create_task(db, &input, status.as_str(), priority.as_str())?;
    let _ = crate::productivity::reminders::sync_reminders_for_task(db, &task);
    let _ = crate::productivity::sync::auto_upload_task_to_apple_reminders(db, &task);
    Ok(task)
}

pub fn get_task(db: &Database, id: &str) -> Result<Option<Task>, String> {
    repo::get_task(db, id)
}

pub fn update_task(db: &Database, id: &str, mut input: UpdateTaskInput) -> Result<Task, String> {
    let existing = repo::get_task(db, id)?.ok_or_else(|| format!("Task '{id}' not found"))?;

    let validated_status = match &input.status {
        Some(raw) => Some(TaskStatus::from_str(raw)?.as_str().to_string()),
        None => None,
    };
    let validated_priority = match &input.priority {
        Some(raw) => Some(TaskPriority::from_str(raw)?.as_str().to_string()),
        None => None,
    };

    if let Some(Some(due)) = &input.due_at {
        if !due.trim().is_empty() {
            let parsed = parse_rfc3339_utc(due)?;
            input.due_at = Some(Some(parsed.to_rfc3339()));
        }
    }
    if let Some(Some(start)) = &input.start_at {
        if !start.trim().is_empty() {
            let parsed = parse_rfc3339_utc(start)?;
            input.start_at = Some(Some(parsed.to_rfc3339()));
        }
    }
    if let Some(Some(rem)) = &input.reminder_at {
        if !rem.trim().is_empty() {
            let parsed = parse_rfc3339_utc(rem)?;
            input.reminder_at = Some(Some(parsed.to_rfc3339()));
        }
    }
    if let Some(Some(rule)) = &input.recurrence_rule {
        if !rule.trim().is_empty() {
            input.recurrence_rule = Some(Some(validate_recurrence_rule(rule)?));
        }
    }

    let updated = repo::update_task(
        db,
        id,
        &input,
        validated_status.as_deref(),
        validated_priority.as_deref(),
    )?;

    // Recurrence handling: when a recurring task transitions into `done`, spawn the next occurrence
    // without generating infinite rows.
    let became_done = existing.status != "done" && updated.status == "done";
    if became_done {
        if let Some(rule) = &updated.recurrence_rule {
            let base_due = updated
                .due_at
                .as_deref()
                .and_then(|s| parse_rfc3339_utc(s).ok())
                .unwrap_or_else(Utc::now);
            if let Some(next_due) = advance_datetime_by_rule(base_due, rule) {
                let next_start = updated
                    .start_at
                    .as_deref()
                    .and_then(|s| parse_rfc3339_utc(s).ok())
                    .and_then(|st| advance_datetime_by_rule(st, rule))
                    .map(|dt| dt.to_rfc3339());
                let next_reminder = updated
                    .reminder_at
                    .as_deref()
                    .and_then(|s| parse_rfc3339_utc(s).ok())
                    .and_then(|rm| advance_datetime_by_rule(rm, rule))
                    .map(|dt| dt.to_rfc3339());

                let next_input = CreateTaskInput {
                    project_id: updated.project_id.clone(),
                    title: updated.title.clone(),
                    description: updated.description.clone(),
                    status: Some("todo".to_string()),
                    priority: Some(updated.priority.clone()),
                    due_at: Some(next_due.to_rfc3339()),
                    start_at: next_start,
                    estimated_minutes: updated.estimated_minutes,
                    actual_minutes: None,
                    category: updated.category.clone(),
                    recurrence_rule: Some(rule.clone()),
                    recurrence_timezone: updated.recurrence_timezone.clone(),
                    reminder_at: next_reminder,
                    subtasks: if updated.subtasks.is_empty() {
                        None
                    } else {
                        Some(updated.subtasks.iter().map(|s| s.title.clone()).collect())
                    },
                };
                let _ = create_task(db, next_input);
            }
        }
    }

    let _ = crate::productivity::reminders::sync_reminders_for_task(db, &updated);
    let _ = crate::productivity::sync::auto_upload_task_to_apple_reminders(db, &updated);
    Ok(updated)
}

pub fn transition_task_status(db: &Database, id: &str, status: &str) -> Result<Task, String> {
    let parsed = TaskStatus::from_str(status)?;
    update_task(
        db,
        id,
        UpdateTaskInput {
            status: Some(parsed.as_str().to_string()),
            ..Default::default()
        },
    )
}

pub fn archive_task(db: &Database, id: &str, archived: bool) -> Result<Task, String> {
    let updated = update_task(
        db,
        id,
        UpdateTaskInput {
            archived: Some(archived),
            ..Default::default()
        },
    )?;
    if archived {
        let _ = crate::productivity::reminders::cancel_entity_reminders(db, id);
    }
    Ok(updated)
}

pub fn delete_task(db: &Database, id: &str) -> Result<(), String> {
    let _ = crate::productivity::reminders::cancel_entity_reminders(db, id);
    repo::delete_task(db, id)
}

pub fn create_subtask(db: &Database, task_id: &str, title: &str) -> Result<Subtask, String> {
    repo::create_subtask(db, task_id, title)
}

pub fn update_subtask(
    db: &Database,
    subtask_id: &str,
    title: Option<&str>,
    completed: Option<bool>,
) -> Result<Subtask, String> {
    repo::update_subtask(db, subtask_id, title, completed)
}

pub fn delete_subtask(db: &Database, subtask_id: &str) -> Result<(), String> {
    repo::delete_subtask(db, subtask_id)
}

pub fn list_tasks(db: &Database, filter: TaskFilter) -> Result<Vec<Task>, String> {
    let include_archived =
        filter.include_archived.unwrap_or(false) || filter.view.as_deref() == Some("archived");
    let mut tasks = repo::list_all_tasks(db, include_archived)?;
    let now = Utc::now();
    let today_date = now.date_naive();

    if let Some(view) = filter.view.as_deref() {
        match view {
            "inbox" => {
                tasks.retain(|t| !t.archived && t.status == "inbox");
            }
            "today" => {
                tasks.retain(|t| {
                    if t.archived || t.status == "done" || t.status == "cancelled" {
                        return false;
                    }
                    if let Some(due) = t.due_at.as_deref().and_then(|s| parse_rfc3339_utc(s).ok()) {
                        return due.date_naive() <= today_date;
                    }
                    if let Some(st) = t
                        .start_at
                        .as_deref()
                        .and_then(|s| parse_rfc3339_utc(s).ok())
                    {
                        return st.date_naive() <= today_date;
                    }
                    false
                });
            }
            "upcoming" => {
                tasks.retain(|t| {
                    if t.archived || t.status == "done" || t.status == "cancelled" {
                        return false;
                    }
                    t.due_at
                        .as_deref()
                        .and_then(|s| parse_rfc3339_utc(s).ok())
                        .map(|due| due.date_naive() > today_date)
                        .unwrap_or(false)
                });
            }
            "completed" => {
                tasks.retain(|t| !t.archived && t.status == "done");
            }
            "archived" => {
                tasks.retain(|t| t.archived);
            }
            "all" | "" => {
                tasks.retain(|t| !t.archived);
            }
            _ => {}
        }
    }

    if let Some(pid) = filter
        .project_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        tasks.retain(|t| t.project_id.as_deref() == Some(pid));
    }
    if let Some(st) = filter.status.as_deref().filter(|s| !s.trim().is_empty()) {
        tasks.retain(|t| t.status == st);
    }
    if let Some(pr) = filter.priority.as_deref().filter(|s| !s.trim().is_empty()) {
        tasks.retain(|t| t.priority == pr);
    }
    if let Some(cat) = filter.category.as_deref().filter(|s| !s.trim().is_empty()) {
        let target = cat.trim().to_lowercase();
        tasks.retain(|t| {
            t.category
                .as_deref()
                .map(|c| c.to_lowercase() == target)
                .unwrap_or(false)
        });
    }
    if let Some(q) = filter.search.as_deref().filter(|s| !s.trim().is_empty()) {
        let needle = q.trim().to_lowercase();
        tasks.retain(|t| {
            t.title.to_lowercase().contains(&needle)
                || t.description
                    .as_deref()
                    .map(|d| d.to_lowercase().contains(&needle))
                    .unwrap_or(false)
                || t.category
                    .as_deref()
                    .map(|c| c.to_lowercase().contains(&needle))
                    .unwrap_or(false)
                || t.subtasks
                    .iter()
                    .any(|s| s.title.to_lowercase().contains(&needle))
        });
    }

    let sort_by = filter.sort_by.as_deref().unwrap_or("due_at");
    let desc = filter.sort_dir.as_deref() == Some("desc");

    tasks.sort_by(|a, b| {
        let ord = match sort_by {
            "priority" => {
                let wa = TaskPriority::from_str(&a.priority)
                    .map(|p| p.weight())
                    .unwrap_or(0);
                let wb = TaskPriority::from_str(&b.priority)
                    .map(|p| p.weight())
                    .unwrap_or(0);
                wb.cmp(&wa)
            }
            "title" => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            "created_at" => b.created_at.cmp(&a.created_at),
            "updated_at" => b.updated_at.cmp(&a.updated_at),
            "sort_order" => a.sort_order.cmp(&b.sort_order),
            _ => {
                // due_at: tasks with due_at first, sorted chronologically, then priority
                match (&a.due_at, &b.due_at) {
                    (Some(da), Some(db)) => da.cmp(db),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => {
                        let wa = TaskPriority::from_str(&a.priority)
                            .map(|p| p.weight())
                            .unwrap_or(0);
                        let wb = TaskPriority::from_str(&b.priority)
                            .map(|p| p.weight())
                            .unwrap_or(0);
                        wb.cmp(&wa).then_with(|| b.created_at.cmp(&a.created_at))
                    }
                }
            }
        };
        if desc { ord.reverse() } else { ord }
    });

    let _ = today_date.year();
    Ok(tasks)
}
