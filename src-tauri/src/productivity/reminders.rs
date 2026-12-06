use chrono::{Duration, Utc};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::native::macos_bridge;
use crate::productivity::models::{ReminderSchedule, Task, TaskSession};
use crate::productivity::tasks::parse_rfc3339_utc;

/// Synchronizes persistent reminder schedules for a task (due, upcoming 30m before, explicit reminder_at).
pub fn sync_reminders_for_task(
    db: &Database,
    task: &Task,
) -> Result<Vec<ReminderSchedule>, String> {
    let cancelled_ids = repo::cancel_reminders_for_entity(db, &task.id)?;
    for native_id in cancelled_ids {
        let _ = macos_bridge::cancel_native_notification(&native_id);
    }

    if task.archived || matches!(task.status.as_str(), "done" | "cancelled") {
        return Ok(Vec::new());
    }

    let tz = task.recurrence_timezone.as_deref().unwrap_or("UTC");
    let mut created = Vec::new();
    let now = Utc::now();

    if let Some(rem_str) = &task.reminder_at {
        if let Ok(rem_dt) = parse_rfc3339_utc(rem_str) {
            let native_id = format!("aera-task-rem-{}-{}", task.id, rem_dt.timestamp());
            let sched = repo::upsert_reminder_schedule(
                db,
                "task_reminder",
                &task.id,
                &format!("Reminder: {}", task.title),
                task.description
                    .as_deref()
                    .unwrap_or("Scheduled task reminder from AERA."),
                &rem_dt.to_rfc3339(),
                tz,
                task.recurrence_rule.as_deref(),
                Some(&native_id),
            )?;
            schedule_if_future(&sched, rem_dt, now);
            created.push(sched);
        }
    }

    if let Some(due_str) = &task.due_at {
        if let Ok(due_dt) = parse_rfc3339_utc(due_str) {
            let upcoming_dt = due_dt - Duration::minutes(30);
            if upcoming_dt > now {
                let native_id = format!("aera-task-up-{}-{}", task.id, upcoming_dt.timestamp());
                let sched = repo::upsert_reminder_schedule(
                    db,
                    "task_upcoming",
                    &task.id,
                    &format!("Upcoming in 30m: {}", task.title),
                    "Task deadline approaching.",
                    &upcoming_dt.to_rfc3339(),
                    tz,
                    task.recurrence_rule.as_deref(),
                    Some(&native_id),
                )?;
                schedule_if_future(&sched, upcoming_dt, now);
                created.push(sched);
            }

            let due_native_id = format!("aera-task-due-{}-{}", task.id, due_dt.timestamp());
            let due_sched = repo::upsert_reminder_schedule(
                db,
                "task_due",
                &task.id,
                &format!("Due now: {}", task.title),
                "Task deadline reached.",
                &due_dt.to_rfc3339(),
                tz,
                task.recurrence_rule.as_deref(),
                Some(&due_native_id),
            )?;
            schedule_if_future(&due_sched, due_dt, now);
            created.push(due_sched);
        }
    }

    Ok(created)
}

pub fn sync_reminder_for_session(
    db: &Database,
    session: &TaskSession,
) -> Result<Option<ReminderSchedule>, String> {
    let now = Utc::now();
    let Ok(start_dt) = parse_rfc3339_utc(&session.start_at) else {
        return Ok(None);
    };
    let notify_at = start_dt - Duration::minutes(10);
    let target_dt = if notify_at > now { notify_at } else { start_dt };
    let native_id = format!("aera-session-{}-{}", session.id, target_dt.timestamp());
    let sched = repo::upsert_reminder_schedule(
        db,
        "session",
        &session.id,
        &format!("Upcoming Session: {}", session.title),
        &format!("Planned duration: {} minutes.", session.planned_minutes),
        &target_dt.to_rfc3339(),
        "UTC",
        None,
        Some(&native_id),
    )?;
    schedule_if_future(&sched, target_dt, now);
    Ok(Some(sched))
}

pub fn schedule_daily_briefing(
    db: &Database,
    scheduled_for: &str,
    timezone: &str,
) -> Result<ReminderSchedule, String> {
    let target_dt = parse_rfc3339_utc(scheduled_for)?;
    let native_id = format!("aera-daily-briefing-{}", target_dt.timestamp());
    let sched = repo::upsert_reminder_schedule(
        db,
        "daily_briefing",
        "daily-briefing",
        "AERA Daily Briefing",
        "Review today's tasks, deadlines, and scheduled focus blocks.",
        &target_dt.to_rfc3339(),
        timezone,
        Some("FREQ=DAILY;INTERVAL=1"),
        Some(&native_id),
    )?;
    schedule_if_future(&sched, target_dt, Utc::now());
    Ok(sched)
}

pub fn cancel_entity_reminders(db: &Database, entity_id: &str) -> Result<usize, String> {
    let ids = repo::cancel_reminders_for_entity(db, entity_id)?;
    let count = ids.len();
    for nid in ids {
        let _ = macos_bridge::cancel_native_notification(&nid);
    }
    Ok(count)
}

fn schedule_if_future(
    sched: &ReminderSchedule,
    target_dt: chrono::DateTime<Utc>,
    now: chrono::DateTime<Utc>,
) {
    let delay = target_dt.signed_duration_since(now).num_seconds();
    if delay > 0 && delay <= 86_400 * 7 {
        let id = sched.native_identifier.as_deref().unwrap_or(&sched.id);
        let _ =
            macos_bridge::schedule_native_notification(id, &sched.title, &sched.body, delay as f64);
    }
}

/// Recovery & delivery pass: runs on app startup and periodically in background worker (even when chat UI is closed).
/// - Re-schedules future pending reminders with macOS UserNotifications
/// - Delivers due reminders (within 24h window) and marks them delivered (prevents duplicates)
/// - Marks stale reminders older than 24h as expired
pub fn reconcile_and_deliver_due_reminders(db: &Database) -> Result<(usize, usize), String> {
    let pending = repo::list_reminder_schedules(db, Some("pending"))?;
    let now = Utc::now();
    let mut delivered = 0usize;
    let mut expired = 0usize;

    for rem in pending {
        let Ok(due_dt) = parse_rfc3339_utc(&rem.scheduled_for) else {
            let _ = repo::update_reminder_status(db, &rem.id, "expired", None);
            expired += 1;
            continue;
        };

        let age = now.signed_duration_since(due_dt);
        if age > Duration::hours(24) {
            let _ = repo::update_reminder_status(db, &rem.id, "expired", None);
            expired += 1;
        } else if age >= Duration::zero() {
            let nid = rem.native_identifier.as_deref().unwrap_or(&rem.id);
            let _ = macos_bridge::schedule_native_notification(nid, &rem.title, &rem.body, 1.0);
            let _ = repo::update_reminder_status(db, &rem.id, "delivered", Some(&now.to_rfc3339()));
            delivered += 1;
        } else {
            // Re-register future reminder after app restart
            schedule_if_future(&rem, due_dt, now);
        }
    }

    Ok((delivered, expired))
}
