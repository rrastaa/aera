use chrono::{DateTime, Duration, Utc};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::productivity::models::{
    Calendar, CalendarEvent, CreateCalendarInput, CreateEventInput, CreateTaskSessionInput,
    ScheduleConflict, TaskSession, UpdateCalendarInput, UpdateEventInput,
};
use crate::productivity::tasks::{
    advance_datetime_by_rule, parse_rfc3339_utc, validate_recurrence_rule,
};

const MAX_RECURRENCE_OCCURRENCES: usize = 365;

pub fn list_calendars(db: &Database) -> Result<Vec<Calendar>, String> {
    let _ = repo::ensure_default_calendar(db)?;
    repo::list_calendars(db)
}

pub fn create_calendar(db: &Database, input: CreateCalendarInput) -> Result<Calendar, String> {
    repo::create_calendar(db, &input, "aera", false, false, None, None)
}

pub fn update_calendar(
    db: &Database,
    id: &str,
    input: UpdateCalendarInput,
) -> Result<Calendar, String> {
    repo::update_calendar(db, id, &input)
}

pub fn delete_calendar(db: &Database, id: &str) -> Result<(), String> {
    repo::delete_calendar(db, id)
}

pub fn create_event(db: &Database, mut input: CreateEventInput) -> Result<CalendarEvent, String> {
    if input.title.trim().is_empty() {
        return Err("Event title cannot be empty.".to_string());
    }
    let start_dt = parse_rfc3339_utc(&input.start_at)?;
    let end_dt = parse_rfc3339_utc(&input.end_at)?;
    if end_dt <= start_dt && !input.all_day.unwrap_or(false) {
        return Err("Event end time must be after start time.".to_string());
    }
    input.start_at = start_dt.to_rfc3339();
    input.end_at = if end_dt <= start_dt {
        (start_dt + Duration::hours(24)).to_rfc3339()
    } else {
        end_dt.to_rfc3339()
    };

    if let Some(rule) = &input.recurrence_rule {
        if !rule.trim().is_empty() {
            input.recurrence_rule = Some(validate_recurrence_rule(rule)?);
        }
    }

    let calendar = match input
        .calendar_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(cid) => {
            repo::get_calendar(db, cid)?.ok_or_else(|| format!("Calendar '{cid}' not found"))?
        }
        None => repo::ensure_default_calendar(db)?,
    };

    if calendar.is_read_only {
        return Err(format!("Calendar '{}' is read-only.", calendar.name));
    }

    let created = repo::create_event(db, &input, &calendar.id, &calendar.source, None, None)?;
    if created.source == "aera" {
        let _ = crate::productivity::sync::auto_upload_event_to_apple_calendars(db, &created);
    }
    Ok(created)
}

pub fn update_event(
    db: &Database,
    id: &str,
    mut input: UpdateEventInput,
) -> Result<CalendarEvent, String> {
    let existing = repo::get_event(db, id)?.ok_or_else(|| format!("Event '{id}' not found"))?;
    let start_str = input.start_at.as_deref().unwrap_or(&existing.start_at);
    let end_str = input.end_at.as_deref().unwrap_or(&existing.end_at);
    let start_dt = parse_rfc3339_utc(start_str)?;
    let end_dt = parse_rfc3339_utc(end_str)?;
    let all_day = input.all_day.unwrap_or(existing.all_day);
    if end_dt <= start_dt && !all_day {
        return Err("Event end time must be after start time.".to_string());
    }

    if input.start_at.is_some() {
        input.start_at = Some(start_dt.to_rfc3339());
    }
    if input.end_at.is_some() {
        input.end_at = Some(end_dt.to_rfc3339());
    }
    if let Some(Some(rule)) = &input.recurrence_rule {
        if !rule.trim().is_empty() {
            input.recurrence_rule = Some(Some(validate_recurrence_rule(rule)?));
        }
    }

    let updated = repo::update_event(db, id, &input)?;
    if updated.source == "aera" {
        let _ = crate::productivity::sync::auto_upload_event_to_apple_calendars(db, &updated);
    }
    Ok(updated)
}

pub fn delete_event(db: &Database, id: &str) -> Result<(), String> {
    let _ = crate::productivity::reminders::cancel_entity_reminders(db, id);
    repo::delete_event(db, id)
}

/// Lists events in `[range_start, range_end]`, expanding recurring rules on the fly
/// without ever storing infinite rows in SQLite.
pub fn list_events_in_range(
    db: &Database,
    range_start: &str,
    range_end: &str,
    sources: Option<&[String]>,
    calendar_ids: Option<&[String]>,
    include_hidden_calendars: bool,
) -> Result<Vec<CalendarEvent>, String> {
    let start_bound = parse_rfc3339_utc(range_start)?;
    let end_bound = parse_rfc3339_utc(range_end)?;
    if end_bound <= start_bound {
        return Err("Query range_end must be after range_start.".to_string());
    }

    let raw_events = repo::list_raw_events(db, calendar_ids, include_hidden_calendars)?;
    let mut expanded = Vec::new();

    for ev in raw_events {
        if let Some(allowed_sources) = sources {
            if !allowed_sources.is_empty() && !allowed_sources.iter().any(|s| s == &ev.source) {
                continue;
            }
        }

        let Ok(ev_start) = parse_rfc3339_utc(&ev.start_at) else {
            continue;
        };
        let Ok(ev_end) = parse_rfc3339_utc(&ev.end_at) else {
            continue;
        };
        let duration = ev_end.signed_duration_since(ev_start);

        if let Some(rule) = &ev.recurrence_rule {
            let mut cur_start = ev_start;
            let mut count = 0usize;
            while cur_start <= end_bound && count < MAX_RECURRENCE_OCCURRENCES {
                let cur_end = cur_start + duration;
                if cur_end > start_bound && cur_start < end_bound {
                    let mut occ = ev.clone();
                    occ.start_at = cur_start.to_rfc3339();
                    occ.end_at = cur_end.to_rfc3339();
                    occ.occurrence_id = Some(format!("{}::{}", ev.id, cur_start.timestamp()));
                    expanded.push(occ);
                }
                match advance_datetime_by_rule(cur_start, rule) {
                    Some(next) if next > cur_start => cur_start = next,
                    _ => break,
                }
                count += 1;
            }
        } else if ev_end > start_bound && ev_start < end_bound {
            expanded.push(ev);
        }
    }

    expanded.sort_by(|a, b| a.start_at.cmp(&b.start_at));
    Ok(expanded)
}

/// Detects overlapping non-all-day confirmed/tentative events in a given time range.
pub fn detect_conflicts(
    db: &Database,
    range_start: &str,
    range_end: &str,
) -> Result<Vec<ScheduleConflict>, String> {
    let events = list_events_in_range(db, range_start, range_end, None, None, false)?;
    Ok(detect_conflicts_from_events(&events))
}

pub fn detect_conflicts_from_events(events: &[CalendarEvent]) -> Vec<ScheduleConflict> {
    let timed: Vec<(&CalendarEvent, DateTime<Utc>, DateTime<Utc>)> = events
        .iter()
        .filter(|e| !e.all_day && e.status != "cancelled")
        .filter_map(|e| {
            let s = parse_rfc3339_utc(&e.start_at).ok()?;
            let en = parse_rfc3339_utc(&e.end_at).ok()?;
            if en > s { Some((e, s, en)) } else { None }
        })
        .collect();

    let mut conflicts = Vec::new();
    for i in 0..timed.len() {
        for j in (i + 1)..timed.len() {
            let (ea, sa, ea_end) = timed[i];
            let (eb, sb, eb_end) = timed[j];
            if sb >= ea_end {
                break;
            }
            let overlap_start = sa.max(sb);
            let overlap_end = ea_end.min(eb_end);
            if overlap_end > overlap_start {
                let mins = overlap_end
                    .signed_duration_since(overlap_start)
                    .num_minutes();
                if mins > 0 {
                    conflicts.push(ScheduleConflict {
                        event_a_id: ea.id.clone(),
                        event_a_title: ea.title.clone(),
                        event_b_id: eb.id.clone(),
                        event_b_title: eb.title.clone(),
                        overlap_start: overlap_start.to_rfc3339(),
                        overlap_end: overlap_end.to_rfc3339(),
                        overlap_minutes: mins,
                    });
                }
            }
        }
    }
    conflicts
}

/// Schedules a time-block session for an existing task.
/// A task may have multiple sessions, and completing a session never completes the task.
pub fn schedule_task_session(
    db: &Database,
    mut input: CreateTaskSessionInput,
) -> Result<TaskSession, String> {
    let task = repo::get_task(db, &input.task_id)?
        .ok_or_else(|| format!("Task '{}' not found", input.task_id))?;
    let start_dt = parse_rfc3339_utc(&input.start_at)?;
    let end_dt = parse_rfc3339_utc(&input.end_at)?;
    if end_dt <= start_dt {
        return Err("Session end time must be after start time.".to_string());
    }
    let planned_minutes = end_dt.signed_duration_since(start_dt).num_minutes().max(1);
    input.start_at = start_dt.to_rfc3339();
    input.end_at = end_dt.to_rfc3339();

    let calendar = match input
        .calendar_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(cid) => {
            repo::get_calendar(db, cid)?.ok_or_else(|| format!("Calendar '{cid}' not found"))?
        }
        None => repo::ensure_default_calendar(db)?,
    };

    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Work on: {}", task.title));

    let session = repo::create_task_session(db, &input, &calendar.id, &title, planned_minutes)?;
    let _ = crate::productivity::reminders::sync_reminder_for_session(db, &session);
    if let Ok(Some(ev)) = repo::get_event(db, &session.calendar_event_id) {
        let _ = crate::productivity::sync::auto_upload_event_to_apple_calendars(db, &ev);
    }
    Ok(session)
}

pub fn list_task_sessions(
    db: &Database,
    task_id: Option<&str>,
) -> Result<Vec<TaskSession>, String> {
    repo::list_task_sessions(db, task_id)
}

pub fn complete_task_session(
    db: &Database,
    session_id: &str,
    status: &str,
    actual_minutes: Option<i64>,
) -> Result<TaskSession, String> {
    repo::update_task_session_status(db, session_id, status, actual_minutes)
}
