use chrono::{Datelike, Duration, Local, NaiveTime, TimeZone};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::database::Database;
use crate::productivity::tools::{ToolCallRequest, ToolExecutionResult, ToolRiskLevel};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimerAlarmRecord {
    pub id: String,
    pub kind: String, // "timer" | "alarm"
    pub label: String,
    pub duration_seconds: i64,
    pub remaining_seconds: i64,
    pub target_at_ms: Option<i64>,
    pub alarm_time_hm: Option<String>, // "HH:MM"
    pub repeat_days: Option<String>,   // e.g. "Mon,Tue,Wed,Thu,Fri"
    pub status: String,                // "running" | "paused" | "ringing" | "completed" | "dismissed"
    pub sound_name: String,            // macOS sound name: Glass, Ping, Submarine, Hero, Funk
    pub created_at: String,
    pub updated_at: String,
}

fn now_epoch_ms() -> i64 {
    Local::now().timestamp_millis()
}

fn sanitize_sound_name(raw: Option<&str>) -> String {
    match raw.map(str::trim).unwrap_or("Glass") {
        "Ping" => "Ping".to_string(),
        "Submarine" => "Submarine".to_string(),
        "Hero" => "Hero".to_string(),
        "Funk" => "Funk".to_string(),
        "Basso" => "Basso".to_string(),
        "Purr" => "Purr".to_string(),
        _ => "Glass".to_string(),
    }
}

/// Plays a native macOS system alert sound asynchronously (non-blocking).
pub fn play_alarm_sound(sound_name: &str) {
    let safe = sanitize_sound_name(Some(sound_name));
    #[cfg(target_os = "macos")]
    {
        let path = format!("/System/Library/Sounds/{safe}.aiff");
        let _ = std::process::Command::new("afplay").arg(&path).spawn();
    }
}

/// Triggers a native macOS notification banner + system sound when a timer or alarm rings.
pub fn notify_timer_ringing(kind: &str, label: &str, sound_name: &str) {
    play_alarm_sound(sound_name);
    #[cfg(target_os = "macos")]
    {
        let title = if kind == "alarm" {
            "AERA Alarm"
        } else {
            "AERA Timer Selesai"
        };
        let safe_label = label.replace('"', "'").replace('\\', "");
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            safe_label, title
        );
        let _ = std::process::Command::new("osascript")
            .arg("-e")
            .arg(script)
            .spawn();
    }
}

fn weekday_token(wd: chrono::Weekday) -> &'static str {
    match wd {
        chrono::Weekday::Mon => "Mon",
        chrono::Weekday::Tue => "Tue",
        chrono::Weekday::Wed => "Wed",
        chrono::Weekday::Thu => "Thu",
        chrono::Weekday::Fri => "Fri",
        chrono::Weekday::Sat => "Sat",
        chrono::Weekday::Sun => "Sun",
    }
}

/// Computes the next future local epoch timestamp (ms) for an alarm `"HH:MM"` with optional repeat days.
pub fn compute_next_alarm_target_ms(
    alarm_time_hm: &str,
    repeat_days: Option<&str>,
) -> Result<i64, String> {
    let trimmed = alarm_time_hm.trim();
    let parsed = NaiveTime::parse_from_str(trimmed, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(trimmed, "%H.%M"))
        .map_err(|_| format!("Format waktu alarm tidak valid: '{trimmed}'. Gunakan HH:MM (contoh 06:30)."))?;

    let allowed_days: Vec<String> = repeat_days
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let now = Local::now();
    for day_offset in 0..8 {
        let candidate_date = now.date_naive() + Duration::days(day_offset);
        if !allowed_days.is_empty() {
            let tok = weekday_token(candidate_date.weekday());
            if !allowed_days.iter().any(|d| d.eq_ignore_ascii_case(tok)) {
                continue;
            }
        }
        let naive_dt = candidate_date.and_time(parsed);
        if let Some(local_dt) = Local.from_local_datetime(&naive_dt).earliest() {
            if local_dt.timestamp_millis() > now.timestamp_millis() + 1_000 {
                return Ok(local_dt.timestamp_millis());
            }
        }
    }

    Err("Gagal menghitung jadwal alarm berikutnya.".to_string())
}

fn row_to_record(row: &rusqlite::Row<'_>) -> Result<TimerAlarmRecord, rusqlite::Error> {
    Ok(TimerAlarmRecord {
        id: row.get(0)?,
        kind: row.get(1)?,
        label: row.get(2)?,
        duration_seconds: row.get(3)?,
        remaining_seconds: row.get(4)?,
        target_at_ms: row.get(5)?,
        alarm_time_hm: row.get(6)?,
        repeat_days: row.get(7)?,
        status: row.get(8)?,
        sound_name: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

pub fn create_timer(
    db: &Database,
    label: &str,
    duration_seconds: i64,
    sound_name: Option<&str>,
) -> Result<TimerAlarmRecord, String> {
    if duration_seconds <= 0 || duration_seconds > 86_400 * 7 {
        return Err("Durasi timer harus antara 1 detik sampai 7 hari.".to_string());
    }
    let clean_label = if label.trim().is_empty() {
        "Timer".to_string()
    } else {
        label.trim().to_string()
    };
    let sound = sanitize_sound_name(sound_name);
    let id = Uuid::new_v4().to_string();
    let target_ms = now_epoch_ms() + duration_seconds * 1000;

    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    conn.execute(
        "INSERT INTO aera_timers (id, kind, label, duration_seconds, remaining_seconds, target_at_ms, status, sound_name)
         VALUES (?1, 'timer', ?2, ?3, ?3, ?4, 'running', ?5)",
        params![id, clean_label, duration_seconds, target_ms, sound],
    )
    .map_err(|e| format!("Failed creating timer: {e}"))?;

    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed loading created timer: {e}"))
}

pub fn create_alarm(
    db: &Database,
    label: &str,
    alarm_time_hm: &str,
    repeat_days: Option<&str>,
    sound_name: Option<&str>,
) -> Result<TimerAlarmRecord, String> {
    let normalized_hm = alarm_time_hm.trim().replace('.', ":");
    let target_ms = compute_next_alarm_target_ms(&normalized_hm, repeat_days)?;
    let clean_label = if label.trim().is_empty() {
        format!("Alarm {}", normalized_hm)
    } else {
        label.trim().to_string()
    };
    let clean_repeat = repeat_days
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let sound = sanitize_sound_name(sound_name);
    let id = Uuid::new_v4().to_string();
    let remaining = ((target_ms - now_epoch_ms()).max(0) + 999) / 1000;

    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    conn.execute(
        "INSERT INTO aera_timers (id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name)
         VALUES (?1, 'alarm', ?2, 0, ?3, ?4, ?5, ?6, 'running', ?7)",
        params![id, clean_label, remaining, target_ms, normalized_hm, clean_repeat, sound],
    )
    .map_err(|e| format!("Failed creating alarm: {e}"))?;

    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed loading created alarm: {e}"))
}

/// Lists all active/recent timers & alarms, automatically transitioning any due `running` items to `ringing`
/// and firing a native macOS alert sound + notification on transition.
pub fn list_timers(db: &Database, trigger_alerts: bool) -> Result<Vec<TimerAlarmRecord>, String> {
    let now_ms = now_epoch_ms();
    let mut newly_ringing: Vec<(String, String, String)> = Vec::new();

    let records = {
        let conn = db
            .connection()
            .map_err(|_| "Database lock poisoned".to_string())?;

        let mut stmt = conn
            .prepare(
                "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
                 FROM aera_timers
                 WHERE status IN ('running', 'paused', 'ringing')
                 ORDER BY
                   CASE status WHEN 'ringing' THEN 0 WHEN 'running' THEN 1 ELSE 2 END,
                   COALESCE(target_at_ms, 9999999999999) ASC",
            )
            .map_err(|e| format!("Failed querying timers: {e}"))?;

        let rows = stmt
            .query_map([], row_to_record)
            .map_err(|e| format!("Failed reading timers: {e}"))?;

        let mut list = Vec::new();
        for row in rows {
            if let Ok(mut item) = row {
                if item.status == "running" {
                    if let Some(target_ms) = item.target_at_ms {
                        if target_ms <= now_ms {
                            item.status = "ringing".to_string();
                            item.remaining_seconds = 0;
                            let _ = conn.execute(
                                "UPDATE aera_timers SET status = 'ringing', remaining_seconds = 0, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                                params![item.id],
                            );
                            newly_ringing.push((
                                item.kind.clone(),
                                item.label.clone(),
                                item.sound_name.clone(),
                            ));
                        } else {
                            item.remaining_seconds = ((target_ms - now_ms) + 999) / 1000;
                        }
                    }
                }
                list.push(item);
            }
        }
        list
    };

    if trigger_alerts {
        for (kind, label, sound) in newly_ringing {
            notify_timer_ringing(&kind, &label, &sound);
        }
    }

    Ok(records)
}

pub fn pause_timer(db: &Database, id: &str) -> Result<TimerAlarmRecord, String> {
    let now_ms = now_epoch_ms();
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    let current = conn
        .query_row(
            "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
             FROM aera_timers WHERE id = ?1",
            params![id],
            row_to_record,
        )
        .map_err(|_| "Timer/Alarm tidak ditemukan.".to_string())?;

    let remaining = if let Some(target_ms) = current.target_at_ms {
        ((target_ms - now_ms).max(0) + 999) / 1000
    } else {
        current.remaining_seconds
    };

    conn.execute(
        "UPDATE aera_timers SET status = 'paused', remaining_seconds = ?2, target_at_ms = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![id, remaining],
    )
    .map_err(|e| format!("Failed pausing timer: {e}"))?;

    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed reloading timer: {e}"))
}

pub fn resume_timer(db: &Database, id: &str) -> Result<TimerAlarmRecord, String> {
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    let current = conn
        .query_row(
            "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
             FROM aera_timers WHERE id = ?1",
            params![id],
            row_to_record,
        )
        .map_err(|_| "Timer/Alarm tidak ditemukan.".to_string())?;

    let target_ms = if current.kind == "alarm" {
        if let Some(hm) = current.alarm_time_hm.as_deref() {
            compute_next_alarm_target_ms(hm, current.repeat_days.as_deref())?
        } else {
            now_epoch_ms() + current.remaining_seconds.max(1) * 1000
        }
    } else {
        now_epoch_ms() + current.remaining_seconds.max(1) * 1000
    };
    let rem = ((target_ms - now_epoch_ms()).max(0) + 999) / 1000;

    conn.execute(
        "UPDATE aera_timers SET status = 'running', remaining_seconds = ?2, target_at_ms = ?3, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![id, rem, target_ms],
    )
    .map_err(|e| format!("Failed resuming timer: {e}"))?;

    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed reloading timer: {e}"))
}

pub fn reset_timer(db: &Database, id: &str) -> Result<TimerAlarmRecord, String> {
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    let current = conn
        .query_row(
            "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
             FROM aera_timers WHERE id = ?1",
            params![id],
            row_to_record,
        )
        .map_err(|_| "Timer/Alarm tidak ditemukan.".to_string())?;

    let target_ms = now_epoch_ms() + current.duration_seconds.max(1) * 1000;
    conn.execute(
        "UPDATE aera_timers SET status = 'running', remaining_seconds = ?2, target_at_ms = ?3, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![id, current.duration_seconds.max(1), target_ms],
    )
    .map_err(|e| format!("Failed resetting timer: {e}"))?;

    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed reloading timer: {e}"))
}

pub fn snooze_timer(db: &Database, id: &str, snooze_minutes: i64) -> Result<TimerAlarmRecord, String> {
    let mins = snooze_minutes.clamp(1, 60);
    let secs = mins * 60;
    let target_ms = now_epoch_ms() + secs * 1000;
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    let affected = conn
        .execute(
            "UPDATE aera_timers SET status = 'running', remaining_seconds = ?2, target_at_ms = ?3, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
            params![id, secs, target_ms],
        )
        .map_err(|e| format!("Failed snoozing timer: {e}"))?;
    if affected == 0 {
        return Err("Timer/Alarm tidak ditemukan.".to_string());
    }
    conn.query_row(
        "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
         FROM aera_timers WHERE id = ?1",
        params![id],
        row_to_record,
    )
    .map_err(|e| format!("Failed reloading snoozed timer: {e}"))
}

pub fn dismiss_timer(db: &Database, id: &str) -> Result<(), String> {
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    let current = conn
        .query_row(
            "SELECT id, kind, label, duration_seconds, remaining_seconds, target_at_ms, alarm_time_hm, repeat_days, status, sound_name, created_at, updated_at
             FROM aera_timers WHERE id = ?1",
            params![id],
            row_to_record,
        )
        .ok();

    if let Some(item) = current {
        // If repeating alarm, schedule next occurrence automatically!
        if item.kind == "alarm"
            && item.repeat_days.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)
        {
            if let Some(hm) = item.alarm_time_hm.as_deref() {
                if let Ok(next_ms) = compute_next_alarm_target_ms(hm, item.repeat_days.as_deref()) {
                    let rem = ((next_ms - now_epoch_ms()).max(0) + 999) / 1000;
                    conn.execute(
                        "UPDATE aera_timers SET status = 'running', remaining_seconds = ?2, target_at_ms = ?3, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                        params![id, rem, next_ms],
                    )
                    .map_err(|e| format!("Failed rescheduling repeating alarm: {e}"))?;
                    return Ok(());
                }
            }
        }
    }

    conn.execute(
        "UPDATE aera_timers SET status = 'dismissed', remaining_seconds = 0, target_at_ms = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![id],
    )
    .map_err(|e| format!("Failed dismissing timer: {e}"))?;
    Ok(())
}

pub fn delete_timer(db: &Database, id: &str) -> Result<(), String> {
    let conn = db
        .connection()
        .map_err(|_| "Database lock poisoned".to_string())?;
    conn.execute("DELETE FROM aera_timers WHERE id = ?1", params![id])
        .map_err(|e| format!("Failed deleting timer: {e}"))?;
    Ok(())
}

// --- AI Tool Integration ---

pub fn is_timer_tool_name(name: &str) -> bool {
    matches!(
        name,
        "set_timer" | "set_alarm" | "list_timers_alarms" | "cancel_timer_alarm"
    )
}

pub fn build_timer_tools_system_prompt() -> &'static str {
    "AERA BUILT-IN TIMERS & ALARMS:\n\
     You can set real macOS countdown timers and alarms (with live countdown UI and sound alert) using:\n\
     <aera_tool_call>{\"tool_name\": \"<tool_name>\", \"arguments\": {...}}</aera_tool_call>\n\
     - set_timer: {\"label\": \"Belajar / Pomodoro\", \"duration_seconds\": 1500, \"sound_name\": \"Glass\"}\n\
     - set_alarm: {\"label\": \"Bangun Pagi\", \"time\": \"06:30\", \"repeat_days\": \"Mon,Tue,Wed,Thu,Fri\", \"sound_name\": \"Glass\"}\n\
     - list_timers_alarms: {}\n\
     - cancel_timer_alarm: {\"id\": \"...\" or \"label\": \"keyword\"}\n\
     Use these tools whenever the user asks to set, check, or cancel a timer, countdown, Pomodoro, or alarm."
}

pub fn execute_timer_tool(
    db: &Database,
    call: &ToolCallRequest,
) -> (ToolExecutionResult, bool) {
    match call.tool_name.as_str() {
        "set_timer" => {
            let label = call
                .arguments
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("Timer");
            let duration_seconds = call
                .arguments
                .get("duration_seconds")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    call.arguments
                        .get("minutes")
                        .and_then(|v| v.as_i64())
                        .map(|m| m * 60)
                })
                .unwrap_or(0);
            let sound = call.arguments.get("sound_name").and_then(|v| v.as_str());
            match create_timer(db, label, duration_seconds, sound) {
                Ok(rec) => (
                    ToolExecutionResult {
                        tool_name: "set_timer".to_string(),
                        ok: true,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: format!(
                            "Timer '{}' selama {} detik berhasil dipasang.",
                            rec.label, rec.duration_seconds
                        ),
                        data: serde_json::to_value(&rec).unwrap_or_else(|_| json!({})),
                        error: None,
                        affected_domains: vec!["timers".to_string()],
                    },
                    true,
                ),
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "set_timer".to_string(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: err.clone(),
                        data: json!({}),
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        "set_alarm" => {
            let label = call
                .arguments
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("Alarm");
            let time = call
                .arguments
                .get("time")
                .or_else(|| call.arguments.get("alarm_time_hm"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let repeat = call.arguments.get("repeat_days").and_then(|v| v.as_str());
            let sound = call.arguments.get("sound_name").and_then(|v| v.as_str());
            match create_alarm(db, label, time, repeat, sound) {
                Ok(rec) => (
                    ToolExecutionResult {
                        tool_name: "set_alarm".to_string(),
                        ok: true,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: format!(
                            "Alarm '{}' pada jam {} berhasil dipasang.",
                            rec.label,
                            rec.alarm_time_hm.as_deref().unwrap_or(time)
                        ),
                        data: serde_json::to_value(&rec).unwrap_or_else(|_| json!({})),
                        error: None,
                        affected_domains: vec!["timers".to_string()],
                    },
                    true,
                ),
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "set_alarm".to_string(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: err.clone(),
                        data: json!({}),
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        "list_timers_alarms" => match list_timers(db, false) {
            Ok(items) => (
                ToolExecutionResult {
                    tool_name: "list_timers_alarms".to_string(),
                    ok: true,
                    risk_level: ToolRiskLevel::Read,
                    summary: format!("Ditemukan {} timer/alarm aktif.", items.len()),
                    data: serde_json::to_value(&items).unwrap_or_else(|_| json!([])),
                    error: None,
                    affected_domains: vec!["timers".to_string()],
                },
                false,
            ),
            Err(err) => (
                ToolExecutionResult {
                    tool_name: "list_timers_alarms".to_string(),
                    ok: false,
                    risk_level: ToolRiskLevel::Read,
                    summary: err.clone(),
                    data: json!([]),
                    error: Some(err),
                    affected_domains: Vec::new(),
                },
                false,
            ),
        },
        "cancel_timer_alarm" => {
            let id_arg = call.arguments.get("id").and_then(|v| v.as_str());
            let label_arg = call.arguments.get("label").and_then(|v| v.as_str());
            let target_id = if let Some(id) = id_arg.filter(|s| !s.trim().is_empty()) {
                Some(id.to_string())
            } else if let Some(lbl) = label_arg.filter(|s| !s.trim().is_empty()) {
                let needle = lbl.to_lowercase();
                list_timers(db, false)
                    .ok()
                    .and_then(|list| {
                        list.into_iter()
                            .find(|item| item.label.to_lowercase().contains(&needle))
                            .map(|item| item.id)
                    })
            } else {
                list_timers(db, false)
                    .ok()
                    .and_then(|list| list.into_iter().next().map(|i| i.id))
            };

            match target_id {
                Some(id) => match delete_timer(db, &id) {
                    Ok(()) => (
                        ToolExecutionResult {
                            tool_name: "cancel_timer_alarm".to_string(),
                            ok: true,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: "Timer/alarm berhasil dibatalkan.".to_string(),
                            data: json!({ "deleted_id": id }),
                            error: None,
                            affected_domains: vec!["timers".to_string()],
                        },
                        true,
                    ),
                    Err(err) => (
                        ToolExecutionResult {
                            tool_name: "cancel_timer_alarm".to_string(),
                            ok: false,
                            risk_level: ToolRiskLevel::LowRiskMutation,
                            summary: err.clone(),
                            data: json!({}),
                            error: Some(err),
                            affected_domains: Vec::new(),
                        },
                        false,
                    ),
                },
                None => (
                    ToolExecutionResult {
                        tool_name: "cancel_timer_alarm".to_string(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "Tidak ada timer/alarm aktif yang cocok untuk dibatalkan.".to_string(),
                        data: json!({}),
                        error: Some("No matching active timer/alarm".to_string()),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        _ => (
            ToolExecutionResult {
                tool_name: call.tool_name.clone(),
                ok: false,
                risk_level: ToolRiskLevel::Read,
                summary: "Unknown timer tool".to_string(),
                data: json!({}),
                error: Some("Unknown timer tool".to_string()),
                affected_domains: Vec::new(),
            },
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_lifecycle_and_ai_tool_roundtrip() {
        let path = std::env::temp_dir().join(format!("aera_timers_test_{}.db", Uuid::new_v4()));
        let db = Database::new(&path).expect("temp db");
        let t = create_timer(&db, "Belajar Rust", 1500, Some("Glass")).expect("create timer");
        assert_eq!(t.status, "running");
        assert_eq!(t.duration_seconds, 1500);

        let paused = pause_timer(&db, &t.id).expect("pause");
        assert_eq!(paused.status, "paused");

        let resumed = resume_timer(&db, &t.id).expect("resume");
        assert_eq!(resumed.status, "running");

        let snoozed = snooze_timer(&db, &t.id, 5).expect("snooze");
        assert_eq!(snoozed.remaining_seconds, 300);

        // AI tool create alarm
        let call = ToolCallRequest {
            tool_name: "set_alarm".to_string(),
            arguments: json!({ "label": "Bangun Pagi", "time": "06:30" }),
        };
        let (res, mutated) = execute_timer_tool(&db, &call);
        assert!(res.ok);
        assert!(mutated);

        let all = list_timers(&db, false).expect("list");
        assert_eq!(all.len(), 2);

        dismiss_timer(&db, &t.id).expect("dismiss");
        let after = list_timers(&db, false).expect("list after dismiss");
        assert_eq!(after.len(), 1);
    }
}
