use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::database::Database;
use crate::productivity::models::{
    AIProposal, Calendar, CalendarEvent, CreateCalendarInput, CreateEventInput, CreateNoteInput,
    CreateProjectInput, CreateTaskInput, CreateTaskSessionInput, ExternalCalendarMapping,
    ExternalConnection, NoteFilter, Project, ReminderSchedule, Subtask, SyncConflict, Task,
    TaskNote, TaskSession, UpdateCalendarInput, UpdateEventInput, UpdateNoteInput,
    UpdateProjectInput, UpdateTaskInput,
};

pub fn now_utc_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

// ============================================================
// PROJECTS REPOSITORY
// ============================================================

pub fn create_project(db: &Database, input: &CreateProjectInput) -> Result<Project, String> {
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Project name cannot be empty.".to_string());
    }
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("#6b9cff");

    conn.execute(
        "INSERT INTO projects (id, name, description, color, icon, archived, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6, ?6)",
        params![
            id,
            name,
            input.description.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            color,
            input.icon.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            now,
        ],
    )
    .map_err(|e| format!("Failed to create project: {e}"))?;

    drop(conn);
    get_project(db, &id)?.ok_or_else(|| "Created project not found".to_string())
}

pub fn get_project(db: &Database, id: &str) -> Result<Option<Project>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT id, name, description, color, icon, archived, sort_order, created_at, updated_at
         FROM projects WHERE id = ?1",
        [id],
        |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                color: row.get(3)?,
                icon: row.get(4)?,
                archived: row.get::<_, i64>(5)? != 0,
                sort_order: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|e| format!("Failed to load project: {e}"))
}

pub fn list_projects(db: &Database, include_archived: bool) -> Result<Vec<Project>, String> {
    let conn = db.connection()?;
    let sql = if include_archived {
        "SELECT id, name, description, color, icon, archived, sort_order, created_at, updated_at
         FROM projects ORDER BY archived ASC, sort_order ASC, created_at ASC"
    } else {
        "SELECT id, name, description, color, icon, archived, sort_order, created_at, updated_at
         FROM projects WHERE archived = 0 ORDER BY sort_order ASC, created_at ASC"
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed to prepare projects query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                color: row.get(3)?,
                icon: row.get(4)?,
                archived: row.get::<_, i64>(5)? != 0,
                sort_order: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })
        .map_err(|e| format!("Failed to query projects: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn update_project(
    db: &Database,
    id: &str,
    input: &UpdateProjectInput,
) -> Result<Project, String> {
    let existing = get_project(db, id)?.ok_or_else(|| format!("Project '{id}' not found"))?;
    let name = match &input.name {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err("Project name cannot be empty.".to_string());
            }
            trimmed.to_string()
        }
        None => existing.name,
    };
    let description = match &input.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description,
    };
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.color);
    let icon = match &input.icon {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.icon,
    };
    let archived = input.archived.unwrap_or(existing.archived);
    let sort_order = input.sort_order.unwrap_or(existing.sort_order);
    let now = now_utc_rfc3339();

    let conn = db.connection()?;
    conn.execute(
        "UPDATE projects
         SET name = ?1, description = ?2, color = ?3, icon = ?4, archived = ?5, sort_order = ?6, updated_at = ?7
         WHERE id = ?8",
        params![
            name,
            description,
            color,
            icon,
            if archived { 1 } else { 0 },
            sort_order,
            now,
            id,
        ],
    )
    .map_err(|e| format!("Failed to update project: {e}"))?;

    drop(conn);
    get_project(db, id)?.ok_or_else(|| "Updated project not found".to_string())
}

pub fn delete_project(db: &Database, id: &str) -> Result<(), String> {
    let conn = db.connection()?;
    conn.execute("DELETE FROM projects WHERE id = ?1", [id])
        .map_err(|e| format!("Failed to delete project: {e}"))?;
    Ok(())
}

// ============================================================
// TASKS & SUBTASKS REPOSITORY
// ============================================================

fn list_subtasks_for_task_conn(
    conn: &rusqlite::Connection,
    task_id: &str,
) -> Result<Vec<Subtask>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, task_id, title, completed, sort_order, created_at, updated_at
             FROM subtasks WHERE task_id = ?1 ORDER BY sort_order ASC, created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([task_id], |row| {
            Ok(Subtask {
                id: row.get(0)?,
                task_id: row.get(1)?,
                title: row.get(2)?,
                completed: row.get::<_, i64>(3)? != 0,
                sort_order: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn map_task_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        status: row.get(4)?,
        priority: row.get(5)?,
        due_at: row.get(6)?,
        start_at: row.get(7)?,
        completed_at: row.get(8)?,
        estimated_minutes: row.get(9)?,
        actual_minutes: row.get(10)?,
        category: row.get(11)?,
        recurrence_rule: row.get(12)?,
        recurrence_timezone: row.get(13)?,
        reminder_at: row.get(14)?,
        archived: row.get::<_, i64>(15)? != 0,
        sort_order: row.get(16)?,
        created_at: row.get(17)?,
        updated_at: row.get(18)?,
        subtasks: Vec::new(),
    })
}

pub fn create_task(
    db: &Database,
    input: &CreateTaskInput,
    validated_status: &str,
    validated_priority: &str,
) -> Result<Task, String> {
    let mut conn = db.connection()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to begin transaction: {e}"))?;

    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let completed_at = if validated_status == "done" {
        Some(now.clone())
    } else {
        None
    };

    tx.execute(
        "INSERT INTO tasks (
            id, project_id, title, description, status, priority,
            due_at, start_at, completed_at, estimated_minutes, actual_minutes,
            category, recurrence_rule, recurrence_timezone, reminder_at,
            archived, sort_order, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 0, 0, ?16, ?16)",
        params![
            id,
            input.project_id.as_deref().filter(|s| !s.trim().is_empty()),
            input.title.trim(),
            input.description.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            validated_status,
            validated_priority,
            input.due_at.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.start_at.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            completed_at,
            input.estimated_minutes,
            input.actual_minutes,
            input.category.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.recurrence_rule.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.recurrence_timezone.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.reminder_at.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            now,
        ],
    )
    .map_err(|e| format!("Failed to insert task: {e}"))?;

    if let Some(subtasks) = &input.subtasks {
        for (idx, title) in subtasks.iter().enumerate() {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                continue;
            }
            let sub_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO subtasks (id, task_id, title, completed, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
                params![sub_id, id, trimmed, idx as i64, now],
            )
            .map_err(|e| format!("Failed to insert subtask: {e}"))?;
        }
    }

    tx.commit()
        .map_err(|e| format!("Failed to commit task transaction: {e}"))?;
    drop(conn);

    get_task(db, &id)?.ok_or_else(|| "Created task not found".to_string())
}

pub fn get_task(db: &Database, id: &str) -> Result<Option<Task>, String> {
    let conn = db.connection()?;
    let task_opt = conn
        .query_row(
            "SELECT id, project_id, title, description, status, priority,
                    due_at, start_at, completed_at, estimated_minutes, actual_minutes,
                    category, recurrence_rule, recurrence_timezone, reminder_at,
                    archived, sort_order, created_at, updated_at
             FROM tasks WHERE id = ?1",
            [id],
            map_task_row,
        )
        .optional()
        .map_err(|e| format!("Failed to load task: {e}"))?;

    match task_opt {
        Some(mut task) => {
            task.subtasks = list_subtasks_for_task_conn(&conn, &task.id)?;
            Ok(Some(task))
        }
        None => Ok(None),
    }
}

pub fn list_all_tasks(db: &Database, include_archived: bool) -> Result<Vec<Task>, String> {
    let conn = db.connection()?;
    let sql = if include_archived {
        "SELECT id, project_id, title, description, status, priority,
                due_at, start_at, completed_at, estimated_minutes, actual_minutes,
                category, recurrence_rule, recurrence_timezone, reminder_at,
                archived, sort_order, created_at, updated_at
         FROM tasks ORDER BY sort_order ASC, created_at DESC"
    } else {
        "SELECT id, project_id, title, description, status, priority,
                due_at, start_at, completed_at, estimated_minutes, actual_minutes,
                category, recurrence_rule, recurrence_timezone, reminder_at,
                archived, sort_order, created_at, updated_at
         FROM tasks WHERE archived = 0 ORDER BY sort_order ASC, created_at DESC"
    };
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed to prepare tasks query: {e}"))?;
    let rows = stmt
        .query_map([], map_task_row)
        .map_err(|e| format!("Failed to query tasks: {e}"))?;

    let mut tasks = Vec::new();
    for r in rows {
        let mut task = r.map_err(|e| e.to_string())?;
        task.subtasks = list_subtasks_for_task_conn(&conn, &task.id)?;
        tasks.push(task);
    }
    Ok(tasks)
}

pub fn update_task(
    db: &Database,
    id: &str,
    input: &UpdateTaskInput,
    validated_status: Option<&str>,
    validated_priority: Option<&str>,
) -> Result<Task, String> {
    let existing = get_task(db, id)?.ok_or_else(|| format!("Task '{id}' not found"))?;
    let now = now_utc_rfc3339();

    let project_id = match &input.project_id {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.project_id,
    };
    let title = match &input.title {
        Some(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err("Task title cannot be empty.".to_string());
            }
            trimmed.to_string()
        }
        None => existing.title,
    };
    let description = match &input.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description,
    };
    let status = validated_status
        .map(str::to_string)
        .unwrap_or_else(|| existing.status.clone());
    let priority = validated_priority
        .map(str::to_string)
        .unwrap_or(existing.priority);
    let due_at = match &input.due_at {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.due_at,
    };
    let start_at = match &input.start_at {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.start_at,
    };
    let completed_at = if status == "done" {
        existing.completed_at.or_else(|| Some(now.clone()))
    } else if existing.status == "done" && status != "done" {
        None
    } else {
        existing.completed_at
    };
    let estimated_minutes = match input.estimated_minutes {
        Some(opt) => opt,
        None => existing.estimated_minutes,
    };
    let actual_minutes = match input.actual_minutes {
        Some(opt) => opt,
        None => existing.actual_minutes,
    };
    let category = match &input.category {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.category,
    };
    let recurrence_rule = match &input.recurrence_rule {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.recurrence_rule,
    };
    let recurrence_timezone = match &input.recurrence_timezone {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.recurrence_timezone,
    };
    let reminder_at = match &input.reminder_at {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.reminder_at,
    };
    let archived = input.archived.unwrap_or(existing.archived);
    let sort_order = input.sort_order.unwrap_or(existing.sort_order);

    let conn = db.connection()?;
    conn.execute(
        "UPDATE tasks SET
            project_id = ?1, title = ?2, description = ?3, status = ?4, priority = ?5,
            due_at = ?6, start_at = ?7, completed_at = ?8, estimated_minutes = ?9,
            actual_minutes = ?10, category = ?11, recurrence_rule = ?12,
            recurrence_timezone = ?13, reminder_at = ?14, archived = ?15,
            sort_order = ?16, updated_at = ?17
         WHERE id = ?18",
        params![
            project_id,
            title,
            description,
            status,
            priority,
            due_at,
            start_at,
            completed_at,
            estimated_minutes,
            actual_minutes,
            category,
            recurrence_rule,
            recurrence_timezone,
            reminder_at,
            if archived { 1 } else { 0 },
            sort_order,
            now,
            id,
        ],
    )
    .map_err(|e| format!("Failed to update task: {e}"))?;

    drop(conn);
    get_task(db, id)?.ok_or_else(|| "Updated task not found".to_string())
}

pub fn delete_task(db: &Database, id: &str) -> Result<(), String> {
    let conn = db.connection()?;
    conn.execute("DELETE FROM tasks WHERE id = ?1", [id])
        .map_err(|e| format!("Failed to delete task: {e}"))?;
    Ok(())
}

pub fn create_subtask(db: &Database, task_id: &str, title: &str) -> Result<Subtask, String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err("Subtask title cannot be empty.".to_string());
    }
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let next_order: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM subtasks WHERE task_id = ?1",
            [task_id],
            |row| row.get(0),
        )
        .unwrap_or(0);

    conn.execute(
        "INSERT INTO subtasks (id, task_id, title, completed, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
        params![id, task_id, trimmed, next_order, now],
    )
    .map_err(|e| format!("Failed to create subtask: {e}"))?;

    Ok(Subtask {
        id,
        task_id: task_id.to_string(),
        title: trimmed.to_string(),
        completed: false,
        sort_order: next_order,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn update_subtask(
    db: &Database,
    subtask_id: &str,
    title: Option<&str>,
    completed: Option<bool>,
) -> Result<Subtask, String> {
    let conn = db.connection()?;
    let existing = conn
        .query_row(
            "SELECT id, task_id, title, completed, sort_order, created_at, updated_at
             FROM subtasks WHERE id = ?1",
            [subtask_id],
            |row| {
                Ok(Subtask {
                    id: row.get(0)?,
                    task_id: row.get(1)?,
                    title: row.get(2)?,
                    completed: row.get::<_, i64>(3)? != 0,
                    sort_order: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Subtask '{subtask_id}' not found"))?;

    let new_title = match title {
        Some(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err("Subtask title cannot be empty.".to_string());
            }
            trimmed.to_string()
        }
        None => existing.title,
    };
    let new_completed = completed.unwrap_or(existing.completed);
    let now = now_utc_rfc3339();

    conn.execute(
        "UPDATE subtasks SET title = ?1, completed = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            new_title,
            if new_completed { 1 } else { 0 },
            now,
            subtask_id
        ],
    )
    .map_err(|e| format!("Failed to update subtask: {e}"))?;

    Ok(Subtask {
        id: existing.id,
        task_id: existing.task_id,
        title: new_title,
        completed: new_completed,
        sort_order: existing.sort_order,
        created_at: existing.created_at,
        updated_at: now,
    })
}

pub fn delete_subtask(db: &Database, subtask_id: &str) -> Result<(), String> {
    let conn = db.connection()?;
    conn.execute("DELETE FROM subtasks WHERE id = ?1", [subtask_id])
        .map_err(|e| format!("Failed to delete subtask: {e}"))?;
    Ok(())
}

// ============================================================
// CALENDARS, EVENTS & TASK SESSIONS REPOSITORY
// ============================================================

pub fn ensure_default_calendar(db: &Database) -> Result<Calendar, String> {
    let calendars = list_calendars(db)?;
    if let Some(def) = calendars.iter().find(|c| c.is_default) {
        return Ok(def.clone());
    }
    if let Some(first_aera) = calendars.iter().find(|c| c.source == "aera") {
        return Ok(first_aera.clone());
    }
    create_calendar(
        db,
        &CreateCalendarInput {
            name: "Personal".to_string(),
            description: Some("AERA native personal calendar".to_string()),
            color: Some("#6b9cff".to_string()),
            timezone: Some("UTC".to_string()),
            is_visible: Some(true),
        },
        "aera",
        true,
        false,
        None,
        None,
    )
}

pub fn create_calendar(
    db: &Database,
    input: &CreateCalendarInput,
    source: &str,
    is_default: bool,
    is_read_only: bool,
    external_connection_id: Option<&str>,
    external_calendar_id: Option<&str>,
) -> Result<Calendar, String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Calendar name cannot be empty.".to_string());
    }
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("#6b9cff");
    let timezone = input
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC");
    let is_visible = input.is_visible.unwrap_or(true);

    conn.execute(
        "INSERT INTO calendars (
            id, name, description, color, source, timezone, is_default, is_visible,
            is_read_only, external_connection_id, external_calendar_id, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
        params![
            id,
            name,
            input
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            color,
            source,
            timezone,
            if is_default { 1 } else { 0 },
            if is_visible { 1 } else { 0 },
            if is_read_only { 1 } else { 0 },
            external_connection_id,
            external_calendar_id,
            now,
        ],
    )
    .map_err(|e| format!("Failed to create calendar: {e}"))?;

    drop(conn);
    get_calendar(db, &id)?.ok_or_else(|| "Created calendar not found".to_string())
}

pub fn get_calendar(db: &Database, id: &str) -> Result<Option<Calendar>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT id, name, description, color, source, timezone, is_default, is_visible,
                is_read_only, external_connection_id, external_calendar_id, created_at, updated_at
         FROM calendars WHERE id = ?1",
        [id],
        |row| {
            Ok(Calendar {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                color: row.get(3)?,
                source: row.get(4)?,
                timezone: row.get(5)?,
                is_default: row.get::<_, i64>(6)? != 0,
                is_visible: row.get::<_, i64>(7)? != 0,
                is_read_only: row.get::<_, i64>(8)? != 0,
                external_connection_id: row.get(9)?,
                external_calendar_id: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        },
    )
    .optional()
    .map_err(|e| format!("Failed to load calendar: {e}"))
}

pub fn list_calendars(db: &Database) -> Result<Vec<Calendar>, String> {
    let conn = db.connection()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, name, description, color, source, timezone, is_default, is_visible,
                    is_read_only, external_connection_id, external_calendar_id, created_at, updated_at
             FROM calendars ORDER BY is_default DESC, source ASC, name ASC",
        )
        .map_err(|e| format!("Failed to prepare calendars query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Calendar {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                color: row.get(3)?,
                source: row.get(4)?,
                timezone: row.get(5)?,
                is_default: row.get::<_, i64>(6)? != 0,
                is_visible: row.get::<_, i64>(7)? != 0,
                is_read_only: row.get::<_, i64>(8)? != 0,
                external_connection_id: row.get(9)?,
                external_calendar_id: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })
        .map_err(|e| format!("Failed to list calendars: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn update_calendar(
    db: &Database,
    id: &str,
    input: &UpdateCalendarInput,
) -> Result<Calendar, String> {
    let existing = get_calendar(db, id)?.ok_or_else(|| format!("Calendar '{id}' not found"))?;
    let name = match &input.name {
        Some(n) => {
            let trimmed = n.trim();
            if trimmed.is_empty() {
                return Err("Calendar name cannot be empty.".to_string());
            }
            trimmed.to_string()
        }
        None => existing.name,
    };
    let description = match &input.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description,
    };
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.color);
    let timezone = input
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.timezone);
    let is_visible = input.is_visible.unwrap_or(existing.is_visible);
    let now = now_utc_rfc3339();

    let conn = db.connection()?;
    conn.execute(
        "UPDATE calendars SET name = ?1, description = ?2, color = ?3, timezone = ?4, is_visible = ?5, updated_at = ?6
         WHERE id = ?7",
        params![
            name,
            description,
            color,
            timezone,
            if is_visible { 1 } else { 0 },
            now,
            id,
        ],
    )
    .map_err(|e| format!("Failed to update calendar: {e}"))?;

    drop(conn);
    get_calendar(db, id)?.ok_or_else(|| "Updated calendar not found".to_string())
}

pub fn delete_calendar(db: &Database, id: &str) -> Result<(), String> {
    let existing = get_calendar(db, id)?.ok_or_else(|| format!("Calendar '{id}' not found"))?;
    if existing.is_default {
        return Err("Cannot delete the default AERA calendar.".to_string());
    }
    let conn = db.connection()?;
    conn.execute("DELETE FROM calendars WHERE id = ?1", [id])
        .map_err(|e| format!("Failed to delete calendar: {e}"))?;
    Ok(())
}

fn map_event_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CalendarEvent> {
    Ok(CalendarEvent {
        id: row.get(0)?,
        calendar_id: row.get(1)?,
        task_id: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        location: row.get(5)?,
        start_at: row.get(6)?,
        end_at: row.get(7)?,
        all_day: row.get::<_, i64>(8)? != 0,
        timezone: row.get(9)?,
        recurrence_rule: row.get(10)?,
        status: row.get(11)?,
        source: row.get(12)?,
        is_task_session: row.get::<_, i64>(13)? != 0,
        session_completed: row.get::<_, i64>(14)? != 0,
        external_event_id: row.get(15)?,
        external_etag: row.get(16)?,
        last_synced_at: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        occurrence_id: None,
        calendar_name: row.get(20)?,
        calendar_color: row.get(21)?,
    })
}

pub fn create_event(
    db: &Database,
    input: &CreateEventInput,
    calendar_id: &str,
    source: &str,
    external_event_id: Option<&str>,
    external_etag: Option<&str>,
) -> Result<CalendarEvent, String> {
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let status = input
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("confirmed");
    let timezone = input
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC");

    conn.execute(
        "INSERT INTO calendar_events (
            id, calendar_id, task_id, title, description, location,
            start_at, end_at, all_day, timezone, recurrence_rule, status,
            source, is_task_session, session_completed, external_event_id,
            external_etag, last_synced_at, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 0, ?15, ?16, ?17, ?18, ?18)",
        params![
            id,
            calendar_id,
            input.task_id.as_deref().filter(|s| !s.trim().is_empty()),
            input.title.trim(),
            input.description.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.location.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            input.start_at.trim(),
            input.end_at.trim(),
            if input.all_day.unwrap_or(false) { 1 } else { 0 },
            timezone,
            input.recurrence_rule.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            status,
            source,
            if input.is_task_session.unwrap_or(false) { 1 } else { 0 },
            external_event_id,
            external_etag,
            external_event_id.map(|_| now.as_str()),
            now,
        ],
    )
    .map_err(|e| format!("Failed to create calendar event: {e}"))?;

    drop(conn);
    get_event(db, &id)?.ok_or_else(|| "Created calendar event not found".to_string())
}

pub fn get_event(db: &Database, id: &str) -> Result<Option<CalendarEvent>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT e.id, e.calendar_id, e.task_id, e.title, e.description, e.location,
                e.start_at, e.end_at, e.all_day, e.timezone, e.recurrence_rule, e.status,
                e.source, e.is_task_session, e.session_completed, e.external_event_id,
                e.external_etag, e.last_synced_at, e.created_at, e.updated_at,
                c.name, c.color
         FROM calendar_events e
         JOIN calendars c ON c.id = e.calendar_id
         WHERE e.id = ?1",
        [id],
        map_event_row,
    )
    .optional()
    .map_err(|e| format!("Failed to load calendar event: {e}"))
}

pub fn list_raw_events(
    db: &Database,
    calendar_ids: Option<&[String]>,
    include_hidden_calendars: bool,
) -> Result<Vec<CalendarEvent>, String> {
    let conn = db.connection()?;
    let sql = if include_hidden_calendars {
        "SELECT e.id, e.calendar_id, e.task_id, e.title, e.description, e.location,
                e.start_at, e.end_at, e.all_day, e.timezone, e.recurrence_rule, e.status,
                e.source, e.is_task_session, e.session_completed, e.external_event_id,
                e.external_etag, e.last_synced_at, e.created_at, e.updated_at,
                c.name, c.color
         FROM calendar_events e
         JOIN calendars c ON c.id = e.calendar_id
         WHERE e.status != 'cancelled'
         ORDER BY e.start_at ASC"
    } else {
        "SELECT e.id, e.calendar_id, e.task_id, e.title, e.description, e.location,
                e.start_at, e.end_at, e.all_day, e.timezone, e.recurrence_rule, e.status,
                e.source, e.is_task_session, e.session_completed, e.external_event_id,
                e.external_etag, e.last_synced_at, e.created_at, e.updated_at,
                c.name, c.color
         FROM calendar_events e
         JOIN calendars c ON c.id = e.calendar_id
         WHERE e.status != 'cancelled' AND c.is_visible = 1
         ORDER BY e.start_at ASC"
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("Failed to prepare events query: {e}"))?;
    let rows = stmt
        .query_map([], map_event_row)
        .map_err(|e| format!("Failed to query events: {e}"))?;

    let mut out = Vec::new();
    for r in rows {
        let ev = r.map_err(|e| e.to_string())?;
        if let Some(filter_ids) = calendar_ids {
            if !filter_ids.iter().any(|cid| cid == &ev.calendar_id) {
                continue;
            }
        }
        out.push(ev);
    }
    Ok(out)
}

pub fn update_event(
    db: &Database,
    id: &str,
    input: &UpdateEventInput,
) -> Result<CalendarEvent, String> {
    let existing = get_event(db, id)?.ok_or_else(|| format!("Event '{id}' not found"))?;
    let calendar_id = input
        .calendar_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.calendar_id);
    let task_id = match &input.task_id {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.task_id,
    };
    let title = match &input.title {
        Some(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return Err("Event title cannot be empty.".to_string());
            }
            trimmed.to_string()
        }
        None => existing.title,
    };
    let description = match &input.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description,
    };
    let location = match &input.location {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.location,
    };
    let start_at = input
        .start_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.start_at);
    let end_at = input
        .end_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.end_at);
    let all_day = input.all_day.unwrap_or(existing.all_day);
    let timezone = input
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.timezone);
    let recurrence_rule = match &input.recurrence_rule {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.recurrence_rule,
    };
    let status = input
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(existing.status);
    let session_completed = input
        .session_completed
        .unwrap_or(existing.session_completed);
    let now = now_utc_rfc3339();

    let conn = db.connection()?;
    conn.execute(
        "UPDATE calendar_events SET
            calendar_id = ?1, task_id = ?2, title = ?3, description = ?4, location = ?5,
            start_at = ?6, end_at = ?7, all_day = ?8, timezone = ?9, recurrence_rule = ?10,
            status = ?11, session_completed = ?12, updated_at = ?13
         WHERE id = ?14",
        params![
            calendar_id,
            task_id,
            title,
            description,
            location,
            start_at,
            end_at,
            if all_day { 1 } else { 0 },
            timezone,
            recurrence_rule,
            status,
            if session_completed { 1 } else { 0 },
            now,
            id,
        ],
    )
    .map_err(|e| format!("Failed to update event: {e}"))?;

    drop(conn);
    get_event(db, id)?.ok_or_else(|| "Updated event not found".to_string())
}

pub fn delete_event(db: &Database, id: &str) -> Result<(), String> {
    let conn = db.connection()?;
    conn.execute("DELETE FROM calendar_events WHERE id = ?1", [id])
        .map_err(|e| format!("Failed to delete event: {e}"))?;
    Ok(())
}

pub fn create_task_session(
    db: &Database,
    input: &CreateTaskSessionInput,
    calendar_id: &str,
    title: &str,
    planned_minutes: i64,
) -> Result<TaskSession, String> {
    let mut conn = db.connection()?;
    let tx = conn
        .transaction()
        .map_err(|e| format!("Failed to start session transaction: {e}"))?;

    let event_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    let tz = input
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC");

    tx.execute(
        "INSERT INTO calendar_events (
            id, calendar_id, task_id, title, description, start_at, end_at,
            all_day, timezone, status, source, is_task_session, session_completed,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, 'confirmed', 'aera', 1, 0, ?9, ?9)",
        params![
            event_id,
            calendar_id,
            input.task_id,
            title,
            input
                .notes
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            input.start_at.trim(),
            input.end_at.trim(),
            tz,
            now,
        ],
    )
    .map_err(|e| format!("Failed to insert session event: {e}"))?;

    tx.execute(
        "INSERT INTO task_sessions (
            id, task_id, calendar_event_id, planned_minutes, status, notes, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, 'scheduled', ?5, ?6, ?6)",
        params![
            session_id,
            input.task_id,
            event_id,
            planned_minutes,
            input
                .notes
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            now,
        ],
    )
    .map_err(|e| format!("Failed to insert task session: {e}"))?;

    tx.commit()
        .map_err(|e| format!("Failed to commit session transaction: {e}"))?;

    Ok(TaskSession {
        id: session_id,
        task_id: input.task_id.clone(),
        calendar_event_id: event_id,
        planned_minutes,
        actual_minutes: None,
        status: "scheduled".to_string(),
        notes: input.notes.clone(),
        start_at: input.start_at.clone(),
        end_at: input.end_at.clone(),
        calendar_id: calendar_id.to_string(),
        title: title.to_string(),
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn list_task_sessions(
    db: &Database,
    task_id: Option<&str>,
) -> Result<Vec<TaskSession>, String> {
    let conn = db.connection()?;
    let (sql, param_val): (&str, Option<&str>) = if let Some(tid) = task_id {
        (
            "SELECT s.id, s.task_id, s.calendar_event_id, s.planned_minutes, s.actual_minutes,
                    s.status, s.notes, e.start_at, e.end_at, e.calendar_id, e.title,
                    s.created_at, s.updated_at
             FROM task_sessions s
             JOIN calendar_events e ON e.id = s.calendar_event_id
             WHERE s.task_id = ?1
             ORDER BY e.start_at ASC",
            Some(tid),
        )
    } else {
        (
            "SELECT s.id, s.task_id, s.calendar_event_id, s.planned_minutes, s.actual_minutes,
                    s.status, s.notes, e.start_at, e.end_at, e.calendar_id, e.title,
                    s.created_at, s.updated_at
             FROM task_sessions s
             JOIN calendar_events e ON e.id = s.calendar_event_id
             ORDER BY e.start_at ASC",
            None,
        )
    };

    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let map_fn = |row: &rusqlite::Row<'_>| {
        Ok(TaskSession {
            id: row.get(0)?,
            task_id: row.get(1)?,
            calendar_event_id: row.get(2)?,
            planned_minutes: row.get(3)?,
            actual_minutes: row.get(4)?,
            status: row.get(5)?,
            notes: row.get(6)?,
            start_at: row.get(7)?,
            end_at: row.get(8)?,
            calendar_id: row.get(9)?,
            title: row.get(10)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        })
    };

    let mut out = Vec::new();
    if let Some(tid) = param_val {
        let rows = stmt.query_map([tid], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    } else {
        let rows = stmt.query_map([], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

/// Completing a scheduled session NEVER automatically completes the parent task.
pub fn update_task_session_status(
    db: &Database,
    session_id: &str,
    status: &str,
    actual_minutes: Option<i64>,
) -> Result<TaskSession, String> {
    if !matches!(
        status,
        "scheduled" | "in_progress" | "completed" | "skipped"
    ) {
        return Err(format!("Invalid session status: '{status}'"));
    }
    let now = now_utc_rfc3339();
    let mut conn = db.connection()?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let (task_id, event_id): (String, String) = tx
        .query_row(
            "SELECT task_id, calendar_event_id FROM task_sessions WHERE id = ?1",
            [session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Task session '{session_id}' not found"))?;

    tx.execute(
        "UPDATE task_sessions
         SET status = ?1, actual_minutes = COALESCE(?2, actual_minutes), updated_at = ?3
         WHERE id = ?4",
        params![status, actual_minutes, now, session_id],
    )
    .map_err(|e| e.to_string())?;

    tx.execute(
        "UPDATE calendar_events SET session_completed = ?1, updated_at = ?2 WHERE id = ?3",
        params![if status == "completed" { 1 } else { 0 }, now, event_id],
    )
    .map_err(|e| e.to_string())?;

    // If actual_minutes recorded on session, accumulate onto task actual_minutes (without changing task status!)
    if let Some(mins) = actual_minutes {
        if mins > 0 {
            tx.execute(
                "UPDATE tasks SET actual_minutes = COALESCE(actual_minutes, 0) + ?1, updated_at = ?2 WHERE id = ?3",
                params![mins, now, task_id],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    drop(conn);

    list_task_sessions(db, Some(&task_id))?
        .into_iter()
        .find(|s| s.id == session_id)
        .ok_or_else(|| "Updated session not found".to_string())
}

// ============================================================
// EXTERNAL CONNECTIONS, MAPPINGS & CONFLICTS REPOSITORY
// ============================================================

pub fn upsert_external_connection(
    db: &Database,
    id: Option<&str>,
    provider: &str,
    account_label: &str,
    account_email: Option<&str>,
    status: &str,
    credential_ref: Option<&str>,
    last_error: Option<&str>,
) -> Result<ExternalConnection, String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    let conn_id = id
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    conn.execute(
        "INSERT INTO external_connections (
            id, provider, account_label, account_email, status, credential_ref, last_error, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
        ON CONFLICT(id) DO UPDATE SET
            account_label = excluded.account_label,
            account_email = COALESCE(excluded.account_email, external_connections.account_email),
            status = excluded.status,
            credential_ref = COALESCE(excluded.credential_ref, external_connections.credential_ref),
            last_error = excluded.last_error,
            updated_at = excluded.updated_at",
        params![
            conn_id,
            provider,
            account_label.trim(),
            account_email,
            status,
            credential_ref,
            last_error,
            now,
        ],
    )
    .map_err(|e| format!("Failed to save external connection: {e}"))?;

    drop(conn);
    get_external_connection(db, &conn_id)?
        .ok_or_else(|| "Saved external connection not found".to_string())
}

pub fn get_external_connection(
    db: &Database,
    id: &str,
) -> Result<Option<ExternalConnection>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT id, provider, account_label, account_email, status, credential_ref,
                last_synced_at, last_error, created_at, updated_at
         FROM external_connections WHERE id = ?1",
        [id],
        |row| {
            Ok(ExternalConnection {
                id: row.get(0)?,
                provider: row.get(1)?,
                account_label: row.get(2)?,
                account_email: row.get(3)?,
                status: row.get(4)?,
                credential_ref: row.get(5)?,
                last_synced_at: row.get(6)?,
                last_error: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn list_external_connections(db: &Database) -> Result<Vec<ExternalConnection>, String> {
    let conn = db.connection()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, provider, account_label, account_email, status, credential_ref,
                    last_synced_at, last_error, created_at, updated_at
             FROM external_connections ORDER BY provider ASC, created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ExternalConnection {
                id: row.get(0)?,
                provider: row.get(1)?,
                account_label: row.get(2)?,
                account_email: row.get(3)?,
                status: row.get(4)?,
                credential_ref: row.get(5)?,
                last_synced_at: row.get(6)?,
                last_error: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn mark_connection_synced(
    db: &Database,
    id: &str,
    status: &str,
    last_error: Option<&str>,
) -> Result<(), String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    conn.execute(
        "UPDATE external_connections
         SET status = ?1, last_synced_at = ?2, last_error = ?3, updated_at = ?2
         WHERE id = ?4",
        params![status, now, last_error, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list_external_calendar_mappings(
    db: &Database,
    connection_id: &str,
) -> Result<Vec<ExternalCalendarMapping>, String> {
    let conn = db.connection()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, connection_id, external_calendar_id, external_calendar_name,
                    external_color, local_calendar_id, enabled, sync_direction,
                    sync_token, last_synced_at, last_error, created_at, updated_at
             FROM external_calendar_mappings
             WHERE connection_id = ?1
             ORDER BY external_calendar_name ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([connection_id], |row| {
            Ok(ExternalCalendarMapping {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                external_calendar_id: row.get(2)?,
                external_calendar_name: row.get(3)?,
                external_color: row.get(4)?,
                local_calendar_id: row.get(5)?,
                enabled: row.get::<_, i64>(6)? != 0,
                sync_direction: row.get(7)?,
                sync_token: row.get(8)?,
                last_synced_at: row.get(9)?,
                last_error: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn upsert_external_calendar_mapping(
    db: &Database,
    connection_id: &str,
    external_calendar_id: &str,
    external_calendar_name: &str,
    external_color: Option<&str>,
    local_calendar_id: Option<&str>,
    default_enabled: bool,
    default_direction: &str,
) -> Result<ExternalCalendarMapping, String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    let id = Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO external_calendar_mappings (
            id, connection_id, external_calendar_id, external_calendar_name,
            external_color, local_calendar_id, enabled, sync_direction, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
        ON CONFLICT(connection_id, external_calendar_id) DO UPDATE SET
            external_calendar_name = excluded.external_calendar_name,
            external_color = COALESCE(excluded.external_color, external_calendar_mappings.external_color),
            local_calendar_id = COALESCE(external_calendar_mappings.local_calendar_id, excluded.local_calendar_id),
            updated_at = excluded.updated_at",
        params![
            id,
            connection_id,
            external_calendar_id,
            external_calendar_name,
            external_color,
            local_calendar_id,
            if default_enabled { 1 } else { 0 },
            default_direction,
            now,
        ],
    )
    .map_err(|e| format!("Failed to upsert external calendar mapping: {e}"))?;

    drop(conn);
    list_external_calendar_mappings(db, connection_id)?
        .into_iter()
        .find(|m| m.external_calendar_id == external_calendar_id)
        .ok_or_else(|| "Upserted calendar mapping not found".to_string())
}

pub fn configure_external_calendar_mapping(
    db: &Database,
    mapping_id: &str,
    enabled: bool,
    sync_direction: &str,
    local_calendar_id: Option<&str>,
) -> Result<ExternalCalendarMapping, String> {
    if !matches!(sync_direction, "import_only" | "export_only" | "two_way") {
        return Err(format!("Invalid sync direction: '{sync_direction}'"));
    }
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    conn.execute(
        "UPDATE external_calendar_mappings
         SET enabled = ?1, sync_direction = ?2, local_calendar_id = COALESCE(?3, local_calendar_id), updated_at = ?4
         WHERE id = ?5",
        params![
            if enabled { 1 } else { 0 },
            sync_direction,
            local_calendar_id,
            now,
            mapping_id,
        ],
    )
    .map_err(|e| e.to_string())?;

    let connection_id: String = conn
        .query_row(
            "SELECT connection_id FROM external_calendar_mappings WHERE id = ?1",
            [mapping_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    drop(conn);

    list_external_calendar_mappings(db, &connection_id)?
        .into_iter()
        .find(|m| m.id == mapping_id)
        .ok_or_else(|| "Updated calendar mapping not found".to_string())
}

pub fn list_sync_conflicts(db: &Database, only_pending: bool) -> Result<Vec<SyncConflict>, String> {
    let conn = db.connection()?;
    let sql = if only_pending {
        "SELECT id, connection_id, entity_type, local_entity_id, external_entity_id,
                local_snapshot_json, external_snapshot_json, conflict_reason,
                resolution_status, resolved_at, created_at
         FROM sync_conflicts WHERE resolution_status = 'pending' ORDER BY created_at DESC"
    } else {
        "SELECT id, connection_id, entity_type, local_entity_id, external_entity_id,
                local_snapshot_json, external_snapshot_json, conflict_reason,
                resolution_status, resolved_at, created_at
         FROM sync_conflicts ORDER BY created_at DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SyncConflict {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                entity_type: row.get(2)?,
                local_entity_id: row.get(3)?,
                external_entity_id: row.get(4)?,
                local_snapshot_json: row.get(5)?,
                external_snapshot_json: row.get(6)?,
                conflict_reason: row.get(7)?,
                resolution_status: row.get(8)?,
                resolved_at: row.get(9)?,
                created_at: row.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn create_sync_conflict(
    db: &Database,
    connection_id: &str,
    entity_type: &str,
    local_entity_id: &str,
    external_entity_id: &str,
    local_snapshot_json: &str,
    external_snapshot_json: &str,
    conflict_reason: &str,
) -> Result<SyncConflict, String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();

    // Deduplicate: if a pending conflict already exists for this exact entity, update it instead of creating duplicates
    let existing_id: Option<String> = conn
        .query_row(
            "SELECT id FROM sync_conflicts
             WHERE connection_id = ?1 AND entity_type = ?2 AND local_entity_id = ?3 AND resolution_status = 'pending'
             LIMIT 1",
            params![connection_id, entity_type, local_entity_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some(eid) = existing_id {
        conn.execute(
            "UPDATE sync_conflicts
             SET external_entity_id = ?1, local_snapshot_json = ?2, external_snapshot_json = ?3, conflict_reason = ?4
             WHERE id = ?5",
            params![
                external_entity_id,
                local_snapshot_json,
                external_snapshot_json,
                conflict_reason,
                eid,
            ],
        )
        .map_err(|e| e.to_string())?;
        return Ok(SyncConflict {
            id: eid,
            connection_id: connection_id.to_string(),
            entity_type: entity_type.to_string(),
            local_entity_id: local_entity_id.to_string(),
            external_entity_id: external_entity_id.to_string(),
            local_snapshot_json: local_snapshot_json.to_string(),
            external_snapshot_json: external_snapshot_json.to_string(),
            conflict_reason: conflict_reason.to_string(),
            resolution_status: "pending".to_string(),
            resolved_at: None,
            created_at: now,
        });
    }

    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO sync_conflicts (
            id, connection_id, entity_type, local_entity_id, external_entity_id,
            local_snapshot_json, external_snapshot_json, conflict_reason,
            resolution_status, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9)",
        params![
            id,
            connection_id,
            entity_type,
            local_entity_id,
            external_entity_id,
            local_snapshot_json,
            external_snapshot_json,
            conflict_reason,
            now,
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(SyncConflict {
        id,
        connection_id: connection_id.to_string(),
        entity_type: entity_type.to_string(),
        local_entity_id: local_entity_id.to_string(),
        external_entity_id: external_entity_id.to_string(),
        local_snapshot_json: local_snapshot_json.to_string(),
        external_snapshot_json: external_snapshot_json.to_string(),
        conflict_reason: conflict_reason.to_string(),
        resolution_status: "pending".to_string(),
        resolved_at: None,
        created_at: now,
    })
}

pub fn dismiss_all_pending_sync_conflicts(db: &Database) -> Result<usize, String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    let count = conn
        .execute(
            "UPDATE sync_conflicts SET resolution_status = 'dismissed', resolved_at = ?1
             WHERE resolution_status = 'pending'",
            params![now],
        )
        .map_err(|e| e.to_string())?;
    Ok(count)
}

pub fn mark_sync_conflict_resolved(
    db: &Database,
    conflict_id: &str,
    resolution_status: &str,
) -> Result<(), String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    conn.execute(
        "UPDATE sync_conflicts SET resolution_status = ?1, resolved_at = ?2 WHERE id = ?3",
        params![resolution_status, now, conflict_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ============================================================
// REMINDER SCHEDULES REPOSITORY
// ============================================================

pub fn upsert_reminder_schedule(
    db: &Database,
    entity_type: &str,
    entity_id: &str,
    title: &str,
    body: &str,
    scheduled_for: &str,
    timezone: &str,
    recurrence_rule: Option<&str>,
    native_identifier: Option<&str>,
) -> Result<ReminderSchedule, String> {
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();

    conn.execute(
        "INSERT INTO reminder_schedules (
            id, entity_type, entity_id, title, body, scheduled_for, timezone,
            recurrence_rule, status, native_identifier, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9, ?10, ?10)
        ON CONFLICT(entity_type, entity_id, scheduled_for) DO UPDATE SET
            title = excluded.title,
            body = excluded.body,
            timezone = excluded.timezone,
            recurrence_rule = excluded.recurrence_rule,
            native_identifier = COALESCE(excluded.native_identifier, reminder_schedules.native_identifier),
            updated_at = excluded.updated_at",
        params![
            id,
            entity_type,
            entity_id,
            title,
            body,
            scheduled_for,
            timezone,
            recurrence_rule,
            native_identifier,
            now,
        ],
    )
    .map_err(|e| format!("Failed to upsert reminder schedule: {e}"))?;

    conn.query_row(
        "SELECT id, entity_type, entity_id, title, body, scheduled_for, timezone,
                recurrence_rule, status, native_identifier, delivered_at, created_at, updated_at
         FROM reminder_schedules
         WHERE entity_type = ?1 AND entity_id = ?2 AND scheduled_for = ?3",
        params![entity_type, entity_id, scheduled_for],
        |row| {
            Ok(ReminderSchedule {
                id: row.get(0)?,
                entity_type: row.get(1)?,
                entity_id: row.get(2)?,
                title: row.get(3)?,
                body: row.get(4)?,
                scheduled_for: row.get(5)?,
                timezone: row.get(6)?,
                recurrence_rule: row.get(7)?,
                status: row.get(8)?,
                native_identifier: row.get(9)?,
                delivered_at: row.get(10)?,
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub fn list_reminder_schedules(
    db: &Database,
    status_filter: Option<&str>,
) -> Result<Vec<ReminderSchedule>, String> {
    let conn = db.connection()?;
    let (sql, filter): (&str, Option<&str>) = if let Some(st) = status_filter {
        (
            "SELECT id, entity_type, entity_id, title, body, scheduled_for, timezone,
                    recurrence_rule, status, native_identifier, delivered_at, created_at, updated_at
             FROM reminder_schedules WHERE status = ?1 ORDER BY scheduled_for ASC",
            Some(st),
        )
    } else {
        (
            "SELECT id, entity_type, entity_id, title, body, scheduled_for, timezone,
                    recurrence_rule, status, native_identifier, delivered_at, created_at, updated_at
             FROM reminder_schedules ORDER BY scheduled_for ASC",
            None,
        )
    };

    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let map_fn = |row: &rusqlite::Row<'_>| {
        Ok(ReminderSchedule {
            id: row.get(0)?,
            entity_type: row.get(1)?,
            entity_id: row.get(2)?,
            title: row.get(3)?,
            body: row.get(4)?,
            scheduled_for: row.get(5)?,
            timezone: row.get(6)?,
            recurrence_rule: row.get(7)?,
            status: row.get(8)?,
            native_identifier: row.get(9)?,
            delivered_at: row.get(10)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
        })
    };

    let mut out = Vec::new();
    if let Some(st) = filter {
        let rows = stmt.query_map([st], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    } else {
        let rows = stmt.query_map([], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

pub fn update_reminder_status(
    db: &Database,
    id: &str,
    status: &str,
    delivered_at: Option<&str>,
) -> Result<(), String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    conn.execute(
        "UPDATE reminder_schedules
         SET status = ?1, delivered_at = COALESCE(?2, delivered_at), updated_at = ?3
         WHERE id = ?4",
        params![status, delivered_at, now, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn cancel_reminders_for_entity(db: &Database, entity_id: &str) -> Result<Vec<String>, String> {
    let conn = db.connection()?;
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(native_identifier, id) FROM reminder_schedules
             WHERE entity_id = ?1 AND status = 'pending'",
        )
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = stmt
        .query_map([entity_id], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    let now = now_utc_rfc3339();
    conn.execute(
        "UPDATE reminder_schedules SET status = 'cancelled', updated_at = ?1
         WHERE entity_id = ?2 AND status = 'pending'",
        params![now, entity_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(ids)
}

// ============================================================
// AI PROPOSALS REPOSITORY
// ============================================================

pub fn create_ai_proposal(
    db: &Database,
    proposal_type: &str,
    conversation_id: Option<&str>,
    title: &str,
    summary: &str,
    payload_json: &str,
) -> Result<AIProposal, String> {
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc_rfc3339();
    conn.execute(
        "INSERT INTO ai_proposals (
            id, proposal_type, conversation_id, title, summary, payload_json, status, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
        params![
            id,
            proposal_type,
            conversation_id,
            title,
            summary,
            payload_json,
            now
        ],
    )
    .map_err(|e| format!("Failed to create AI proposal: {e}"))?;

    Ok(AIProposal {
        id,
        proposal_type: proposal_type.to_string(),
        conversation_id: conversation_id.map(str::to_string),
        title: title.to_string(),
        summary: summary.to_string(),
        payload_json: payload_json.to_string(),
        status: "pending".to_string(),
        created_at: now,
        reviewed_at: None,
        applied_at: None,
        result_json: None,
    })
}

pub fn get_ai_proposal(db: &Database, id: &str) -> Result<Option<AIProposal>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT id, proposal_type, conversation_id, title, summary, payload_json,
                status, created_at, reviewed_at, applied_at, result_json
         FROM ai_proposals WHERE id = ?1",
        [id],
        |row| {
            Ok(AIProposal {
                id: row.get(0)?,
                proposal_type: row.get(1)?,
                conversation_id: row.get(2)?,
                title: row.get(3)?,
                summary: row.get(4)?,
                payload_json: row.get(5)?,
                status: row.get(6)?,
                created_at: row.get(7)?,
                reviewed_at: row.get(8)?,
                applied_at: row.get(9)?,
                result_json: row.get(10)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn list_ai_proposals(
    db: &Database,
    status_filter: Option<&str>,
) -> Result<Vec<AIProposal>, String> {
    let conn = db.connection()?;
    let (sql, filter): (&str, Option<&str>) = if let Some(st) = status_filter {
        (
            "SELECT id, proposal_type, conversation_id, title, summary, payload_json,
                    status, created_at, reviewed_at, applied_at, result_json
             FROM ai_proposals WHERE status = ?1 ORDER BY created_at DESC",
            Some(st),
        )
    } else {
        (
            "SELECT id, proposal_type, conversation_id, title, summary, payload_json,
                    status, created_at, reviewed_at, applied_at, result_json
             FROM ai_proposals ORDER BY created_at DESC LIMIT 100",
            None,
        )
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let map_fn = |row: &rusqlite::Row<'_>| {
        Ok(AIProposal {
            id: row.get(0)?,
            proposal_type: row.get(1)?,
            conversation_id: row.get(2)?,
            title: row.get(3)?,
            summary: row.get(4)?,
            payload_json: row.get(5)?,
            status: row.get(6)?,
            created_at: row.get(7)?,
            reviewed_at: row.get(8)?,
            applied_at: row.get(9)?,
            result_json: row.get(10)?,
        })
    };

    let mut out = Vec::new();
    if let Some(st) = filter {
        let rows = stmt.query_map([st], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    } else {
        let rows = stmt.query_map([], map_fn).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

pub fn update_ai_proposal(
    db: &Database,
    id: &str,
    status: &str,
    payload_json: Option<&str>,
    result_json: Option<&str>,
) -> Result<AIProposal, String> {
    let conn = db.connection()?;
    let now = now_utc_rfc3339();
    let applied_at = if status == "applied" {
        Some(now.as_str())
    } else {
        None
    };
    conn.execute(
        "UPDATE ai_proposals
         SET status = ?1,
             payload_json = COALESCE(?2, payload_json),
             reviewed_at = COALESCE(reviewed_at, ?3),
             applied_at = COALESCE(?4, applied_at),
             result_json = COALESCE(?5, result_json)
         WHERE id = ?6",
        params![status, payload_json, now, applied_at, result_json, id],
    )
    .map_err(|e| e.to_string())?;
    drop(conn);
    get_ai_proposal(db, id)?.ok_or_else(|| "Updated AI proposal not found".to_string())
}

// ============================================================
// TASK NOTES REPOSITORY
// ============================================================

fn map_note_row(row: &rusqlite::Row<'_>) -> Result<TaskNote, rusqlite::Error> {
    Ok(TaskNote {
        id: row.get(0)?,
        title: row.get(1)?,
        content: row.get(2)?,
        project_id: row.get(3)?,
        accent_color: row.get(4)?,
        is_pinned: row.get::<_, i64>(5)? != 0,
        archived: row.get::<_, i64>(6)? != 0,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn create_note(db: &Database, input: CreateNoteInput) -> Result<TaskNote, String> {
    let title = input.title.trim().to_string();
    let content = input.content.unwrap_or_default();
    if title.is_empty() && content.trim().is_empty() {
        return Err("Note title or content cannot both be empty.".to_string());
    }
    let resolved_title = if title.is_empty() {
        content
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| {
                l.trim()
                    .trim_start_matches('#')
                    .trim()
                    .chars()
                    .take(60)
                    .collect()
            })
            .unwrap_or_else(|| "Untitled Note".to_string())
    } else {
        title
    };

    let project_id = input
        .project_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let accent_color = input
        .accent_color
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let is_pinned = input.is_pinned.unwrap_or(false);
    let now = now_utc_rfc3339();
    let id = Uuid::new_v4().to_string();

    let conn = db.connection()?;
    conn.execute(
        "INSERT INTO task_notes (
            id, title, content, project_id, accent_color, is_pinned, archived, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
        params![
            id,
            resolved_title,
            content,
            project_id,
            accent_color,
            if is_pinned { 1 } else { 0 },
            now,
        ],
    )
    .map_err(|e| format!("Failed to create note: {e}"))?;

    drop(conn);
    get_note(db, &id)?.ok_or_else(|| "Created note not found".to_string())
}

pub fn get_note(db: &Database, id: &str) -> Result<Option<TaskNote>, String> {
    let conn = db.connection()?;
    conn.query_row(
        "SELECT id, title, content, project_id, accent_color, is_pinned, archived, created_at, updated_at
         FROM task_notes WHERE id = ?1",
        params![id],
        map_note_row,
    )
    .optional()
    .map_err(|e| format!("Failed to fetch note: {e}"))
}

pub fn list_notes(db: &Database, filter: &NoteFilter) -> Result<Vec<TaskNote>, String> {
    let conn = db.connection()?;
    let include_archived = filter.include_archived.unwrap_or(false);
    let mut stmt = conn
        .prepare(
            "SELECT id, title, content, project_id, accent_color, is_pinned, archived, created_at, updated_at
             FROM task_notes
             WHERE (?1 = 1 OR archived = 0)
             ORDER BY is_pinned DESC, updated_at DESC",
        )
        .map_err(|e| format!("Failed to query notes: {e}"))?;

    let rows = stmt
        .query_map(params![if include_archived { 1 } else { 0 }], map_note_row)
        .map_err(|e| format!("Failed to read notes: {e}"))?;

    let search_lower = filter
        .search
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let project_filter = filter
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let only_pinned = filter.only_pinned.unwrap_or(false);

    let mut out = Vec::new();
    for row in rows {
        let note = row.map_err(|e| e.to_string())?;
        if only_pinned && !note.is_pinned {
            continue;
        }
        if let Some(pid) = project_filter {
            if note.project_id.as_deref() != Some(pid) {
                continue;
            }
        }
        if let Some(q) = &search_lower {
            let hay = format!("{} {}", note.title, note.content).to_lowercase();
            if !hay.contains(q) {
                continue;
            }
        }
        out.push(note);
    }

    Ok(out)
}

pub fn update_note(db: &Database, id: &str, input: UpdateNoteInput) -> Result<TaskNote, String> {
    let existing = get_note(db, id)?.ok_or_else(|| format!("Note '{id}' not found."))?;

    let next_title = match input.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                "Untitled Note".to_string()
            } else {
                trimmed
            }
        }
        None => existing.title,
    };
    let next_content = input.content.unwrap_or(existing.content);
    let next_project_id = match input.project_id {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.project_id,
    };
    let next_accent = match input.accent_color {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => existing.accent_color,
    };
    let next_pinned = input.is_pinned.unwrap_or(existing.is_pinned);
    let next_archived = input.archived.unwrap_or(existing.archived);
    let now = now_utc_rfc3339();

    let conn = db.connection()?;
    conn.execute(
        "UPDATE task_notes
         SET title = ?1, content = ?2, project_id = ?3, accent_color = ?4,
             is_pinned = ?5, archived = ?6, updated_at = ?7
         WHERE id = ?8",
        params![
            next_title,
            next_content,
            next_project_id,
            next_accent,
            if next_pinned { 1 } else { 0 },
            if next_archived { 1 } else { 0 },
            now,
            id,
        ],
    )
    .map_err(|e| format!("Failed to update note: {e}"))?;

    drop(conn);
    get_note(db, id)?.ok_or_else(|| "Updated note not found".to_string())
}

pub fn delete_note(db: &Database, id: &str) -> Result<(), String> {
    let conn = db.connection()?;
    conn.execute("DELETE FROM task_notes WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed to delete note: {e}"))?;
    Ok(())
}
