use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use chrono::{Duration, Utc};
use ring::digest::{SHA256, digest};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;
use crate::database::repositories::{productivity as repo, settings};
use crate::native::macos_bridge;
use crate::productivity::google_calendar;
use crate::productivity::models::{
    CalendarEvent, CreateCalendarInput, CreateEventInput, CreateTaskInput, ExternalCalendarMapping,
    ExternalConnection, SyncConflict, SyncReport, Task, UpdateEventInput, UpdateTaskInput,
};
use crate::security::CredentialStore;

pub const APPLE_REMINDERS_CONFIG_KEY: &str = "productivity.apple_reminders_config";
pub const AUTO_SYNC_CONFIG_KEY: &str = "productivity.auto_sync_config";
const MIN_AUTO_SYNC_INTERVAL_SECS: u64 = 30;
const MAX_AUTO_SYNC_INTERVAL_SECS: u64 = 3600;
const NON_FORCE_COOLDOWN_SECS: u64 = 15;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSyncConfig {
    pub enabled: bool,
    pub interval_seconds: u64,
    pub sync_on_focus: bool,
}

impl Default for AutoSyncConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_seconds: 120,
            sync_on_focus: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSyncSummary {
    pub ran: bool,
    pub reason: String,
    pub skipped_reason: Option<String>,
    pub connections_synced: usize,
    pub imported: usize,
    pub updated: usize,
    pub exported: usize,
    pub conflicts: usize,
    pub errors: Vec<String>,
    pub domains: Vec<String>,
    pub synced_at: String,
}

pub fn load_auto_sync_config(db: &Database) -> AutoSyncConfig {
    let mut cfg = settings::get(db, AUTO_SYNC_CONFIG_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<AutoSyncConfig>(&raw).ok())
        .unwrap_or_default();
    cfg.interval_seconds = cfg
        .interval_seconds
        .clamp(MIN_AUTO_SYNC_INTERVAL_SECS, MAX_AUTO_SYNC_INTERVAL_SECS);
    cfg
}

pub fn save_auto_sync_config(
    db: &Database,
    cfg: &AutoSyncConfig,
) -> Result<AutoSyncConfig, String> {
    let normalized = AutoSyncConfig {
        enabled: cfg.enabled,
        interval_seconds: cfg
            .interval_seconds
            .clamp(MIN_AUTO_SYNC_INTERVAL_SECS, MAX_AUTO_SYNC_INTERVAL_SECS),
        sync_on_focus: cfg.sync_on_focus,
    };
    let encoded = serde_json::to_string(&normalized).map_err(|e| e.to_string())?;
    settings::set(db, AUTO_SYNC_CONFIG_KEY, &encoded)?;
    Ok(normalized)
}

/// Guards background, focus-triggered, EventKit-triggered, and manual "Sync All" runs
/// so concurrent syncs never overlap or spam external APIs.
pub struct AutoSyncCoordinator {
    in_flight: AtomicBool,
    last_completed: Mutex<Option<Instant>>,
}

impl Default for AutoSyncCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

struct SyncFlightGuard<'a>(&'a AtomicBool);
impl Drop for SyncFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl AutoSyncCoordinator {
    pub fn new() -> Self {
        Self {
            in_flight: AtomicBool::new(false),
            last_completed: Mutex::new(None),
        }
    }

    pub async fn sync_all_connected(
        &self,
        db: &Database,
        client: &reqwest::Client,
        store: &dyn CredentialStore,
        reason: &str,
        force: bool,
        only_apple: bool,
    ) -> Result<AutoSyncSummary, String> {
        let synced_at = repo::now_utc_rfc3339();
        let cfg = load_auto_sync_config(db);

        if !force {
            if !cfg.enabled {
                return Ok(AutoSyncSummary {
                    ran: false,
                    reason: reason.to_string(),
                    skipped_reason: Some("auto_sync_disabled".to_string()),
                    connections_synced: 0,
                    imported: 0,
                    updated: 0,
                    exported: 0,
                    conflicts: 0,
                    errors: Vec::new(),
                    domains: Vec::new(),
                    synced_at,
                });
            }
            if reason == "focus" && !cfg.sync_on_focus {
                return Ok(AutoSyncSummary {
                    ran: false,
                    reason: reason.to_string(),
                    skipped_reason: Some("sync_on_focus_disabled".to_string()),
                    connections_synced: 0,
                    imported: 0,
                    updated: 0,
                    exported: 0,
                    conflicts: 0,
                    errors: Vec::new(),
                    domains: Vec::new(),
                    synced_at,
                });
            }
            // Apply short cooldown on focus events so switching windows rapidly stays lightweight
            if reason == "focus" {
                if let Ok(guard) = self.last_completed.lock() {
                    if let Some(prev) = *guard {
                        if prev.elapsed().as_secs() < NON_FORCE_COOLDOWN_SECS {
                            return Ok(AutoSyncSummary {
                                ran: false,
                                reason: reason.to_string(),
                                skipped_reason: Some("cooldown".to_string()),
                                connections_synced: 0,
                                imported: 0,
                                updated: 0,
                                exported: 0,
                                conflicts: 0,
                                errors: Vec::new(),
                                domains: Vec::new(),
                                synced_at,
                            });
                        }
                    }
                }
            }
        }

        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(AutoSyncSummary {
                ran: false,
                reason: reason.to_string(),
                skipped_reason: Some("already_syncing".to_string()),
                connections_synced: 0,
                imported: 0,
                updated: 0,
                exported: 0,
                conflicts: 0,
                errors: Vec::new(),
                domains: Vec::new(),
                synced_at,
            });
        }
        let _guard = SyncFlightGuard(&self.in_flight);

        let conns = repo::list_external_connections(db)?;
        let eligible: Vec<ExternalConnection> = conns
            .into_iter()
            .filter(|c| {
                let status_ok = c.status == "connected" || c.status == "error";
                let provider_ok = if only_apple {
                    c.provider == "apple_calendar" || c.provider == "apple_reminders"
                } else {
                    matches!(
                        c.provider.as_str(),
                        "apple_calendar" | "apple_reminders" | "google_calendar"
                    )
                };
                status_ok && provider_ok
            })
            .collect();

        if eligible.is_empty() {
            return Ok(AutoSyncSummary {
                ran: false,
                reason: reason.to_string(),
                skipped_reason: Some("no_active_connections".to_string()),
                connections_synced: 0,
                imported: 0,
                updated: 0,
                exported: 0,
                conflicts: 0,
                errors: Vec::new(),
                domains: Vec::new(),
                synced_at,
            });
        }

        let mut summary = AutoSyncSummary {
            ran: true,
            reason: reason.to_string(),
            skipped_reason: None,
            connections_synced: 0,
            imported: 0,
            updated: 0,
            exported: 0,
            conflicts: 0,
            errors: Vec::new(),
            domains: Vec::new(),
            synced_at: repo::now_utc_rfc3339(),
        };

        let mut touched_tasks = false;
        let mut touched_calendar = false;

        for conn in eligible {
            let res = match conn.provider.as_str() {
                "apple_calendar" => sync_apple_calendar(db, &conn.id),
                "apple_reminders" => sync_apple_reminders(db, &conn.id, false),
                "google_calendar" => sync_google_calendar(db, client, store, &conn.id).await,
                _ => continue,
            };

            summary.connections_synced += 1;
            match res {
                Ok(rep) => {
                    summary.imported += rep.imported;
                    summary.updated += rep.updated;
                    summary.exported += rep.exported;
                    summary.conflicts += rep.conflicts;
                    summary.errors.extend(rep.errors);
                    let changed = rep.imported + rep.updated + rep.exported + rep.conflicts > 0;
                    if changed {
                        if conn.provider == "apple_reminders" {
                            touched_tasks = true;
                        } else {
                            touched_calendar = true;
                        }
                    }
                }
                Err(err) => {
                    summary.errors.push(format!("{}: {}", conn.provider, err));
                }
            }
        }

        if touched_tasks {
            summary.domains.push("tasks".to_string());
        }
        if touched_calendar {
            summary.domains.push("calendar".to_string());
        }
        if touched_tasks || touched_calendar {
            summary.domains.push("insights".to_string());
        }
        summary.synced_at = repo::now_utc_rfc3339();

        if let Ok(mut guard) = self.last_completed.lock() {
            *guard = Some(Instant::now());
        }

        Ok(summary)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppleRemindersSyncConfig {
    pub enabled: bool,
    pub sync_direction: String, // import_only | export_only | two_way
    pub target_list_id: Option<String>,
    pub target_list_name: Option<String>,
    pub auto_upload: bool,
}

impl Default for AppleRemindersSyncConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            sync_direction: "two_way".to_string(),
            target_list_id: None,
            target_list_name: None,
            auto_upload: true,
        }
    }
}

pub fn load_apple_reminders_config(db: &Database) -> AppleRemindersSyncConfig {
    settings::get(db, APPLE_REMINDERS_CONFIG_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<AppleRemindersSyncConfig>(&raw).ok())
        .unwrap_or_default()
}

pub fn save_apple_reminders_config(
    db: &Database,
    cfg: &AppleRemindersSyncConfig,
) -> Result<AppleRemindersSyncConfig, String> {
    if !matches!(
        cfg.sync_direction.as_str(),
        "import_only" | "export_only" | "two_way"
    ) {
        return Err(format!(
            "Invalid Apple Reminders sync direction: '{}'",
            cfg.sync_direction
        ));
    }
    let encoded = serde_json::to_string(cfg).map_err(|e| e.to_string())?;
    settings::set(db, APPLE_REMINDERS_CONFIG_KEY, &encoded)?;
    Ok(cfg.clone())
}

/// Sanitize untrusted external text (strip control characters except newline/tab, bound length)
pub fn sanitize_external_text(raw: &str, max_len: usize) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(max_len)
        .collect();
    cleaned.trim().to_string()
}

pub fn compute_sync_hash(parts: &[&str]) -> String {
    let joined = parts.join("\x1f");
    let d = digest(&SHA256, joined.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in d.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalEventPayload {
    pub external_event_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub timezone: String,
    pub status: String,
    pub etag: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalReminderPayload {
    pub external_task_id: String,
    pub list_id: String,
    pub list_name: String,
    pub title: String,
    pub description: Option<String>,
    pub completed: bool,
    pub priority: i64,
    pub due_at: Option<String>,
    pub updated_at: Option<String>,
}

pub fn map_apple_priority_to_aera(apple_priority: i64) -> &'static str {
    match apple_priority {
        1..=3 => "urgent",
        4..=5 => "high",
        6..=7 => "medium",
        8..=9 => "low",
        _ => "medium",
    }
}

pub fn map_aera_priority_to_apple(priority: &str) -> i64 {
    match priority {
        "urgent" => 1,
        "high" => 4,
        "low" => 9,
        _ => 5,
    }
}

/// Core idempotent event reconciliation engine (used by Apple Calendar, Google Calendar, and unit tests).
/// Enforces:
/// - Duplicate prevention via `external_event_mappings`
/// - Conflict detection when BOTH local & external changed since `last_synced_at` (never blindly overwrites!)
/// - Respects per-calendar `sync_direction` (`import_only`, `export_only`, `two_way`)
pub fn reconcile_imported_event(
    db: &Database,
    connection_id: &str,
    mapping: &ExternalCalendarMapping,
    local_calendar_id: &str,
    source: &str,
    ext: &ExternalEventPayload,
) -> Result<&'static str, String> {
    if mapping.sync_direction == "export_only" {
        return Ok("skipped");
    }

    let safe_title = sanitize_external_text(&ext.title, 300);
    let safe_title = if safe_title.is_empty() {
        "Untitled Event".to_string()
    } else {
        safe_title
    };
    let safe_desc = ext
        .description
        .as_deref()
        .map(|s| sanitize_external_text(s, 8000))
        .filter(|s| !s.is_empty());
    let safe_loc = ext
        .location
        .as_deref()
        .map(|s| sanitize_external_text(s, 500))
        .filter(|s| !s.is_empty());

    let ext_hash = compute_sync_hash(&[
        &safe_title,
        safe_desc.as_deref().unwrap_or(""),
        safe_loc.as_deref().unwrap_or(""),
        &ext.start_at,
        &ext.end_at,
        if ext.all_day { "1" } else { "0" },
        &ext.status,
    ]);

    let existing_map: Option<(String, String, String, String)> = {
        let conn = db.connection()?;
        conn.query_row(
            "SELECT id, local_event_id, last_synced_at, sync_hash
             FROM external_event_mappings
             WHERE connection_id = ?1 AND external_event_id = ?2",
            params![connection_id, ext.external_event_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    let now = repo::now_utc_rfc3339();

    if let Some((map_row_id, local_event_id, last_synced_at, prev_hash)) = existing_map {
        // Already mapped: handle cancelled/deleted externally
        if ext.status == "cancelled" {
            let _ = repo::delete_event(db, &local_event_id);
            return Ok("updated");
        }

        if prev_hash == ext_hash {
            return Ok("skipped");
        }

        // Check if local event was ALSO modified since last_synced_at -> Conflict!
        if let Some(local_ev) = repo::get_event(db, &local_event_id)? {
            let local_changed = local_ev.updated_at > last_synced_at;
            if local_changed && mapping.sync_direction == "two_way" {
                let local_snap = serde_json::to_string(&local_ev).unwrap_or_default();
                let ext_snap = serde_json::to_string(ext).unwrap_or_default();
                let _ = repo::create_sync_conflict(
                    db,
                    connection_id,
                    "event",
                    &local_event_id,
                    &ext.external_event_id,
                    &local_snap,
                    &ext_snap,
                    "Both local AERA event and external calendar event were modified since last sync.",
                )?;
                return Ok("conflict");
            }

            // Safe update from external -> local
            let _ = repo::update_event(
                db,
                &local_event_id,
                &UpdateEventInput {
                    title: Some(safe_title),
                    description: Some(safe_desc),
                    location: Some(safe_loc),
                    start_at: Some(ext.start_at.clone()),
                    end_at: Some(ext.end_at.clone()),
                    all_day: Some(ext.all_day),
                    timezone: Some(ext.timezone.clone()),
                    status: Some(ext.status.clone()),
                    ..Default::default()
                },
            )?;

            let conn = db.connection()?;
            conn.execute(
                "UPDATE external_event_mappings
                 SET external_etag = ?1, external_updated_at = ?2, local_updated_at = ?3,
                     last_synced_at = ?3, sync_hash = ?4
                 WHERE id = ?5",
                params![ext.etag, ext.updated_at, now, ext_hash, map_row_id],
            )
            .map_err(|e| e.to_string())?;
            return Ok("updated");
        }
    }

    if ext.status == "cancelled" {
        return Ok("skipped");
    }

    // New external event -> import into local calendar and record idempotent mapping
    let created = repo::create_event(
        db,
        &CreateEventInput {
            calendar_id: Some(local_calendar_id.to_string()),
            task_id: None,
            title: safe_title,
            description: safe_desc,
            location: safe_loc,
            start_at: ext.start_at.clone(),
            end_at: ext.end_at.clone(),
            all_day: Some(ext.all_day),
            timezone: Some(ext.timezone.clone()),
            recurrence_rule: None,
            status: Some(ext.status.clone()),
            is_task_session: Some(false),
        },
        local_calendar_id,
        source,
        Some(&ext.external_event_id),
        ext.etag.as_deref(),
    )?;

    let conn = db.connection()?;
    conn.execute(
        "INSERT OR IGNORE INTO external_event_mappings (
            id, connection_id, mapping_id, local_event_id, external_event_id,
            external_etag, local_updated_at, external_updated_at, last_synced_at, sync_hash
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, ?9)",
        params![
            Uuid::new_v4().to_string(),
            connection_id,
            mapping.id,
            created.id,
            ext.external_event_id,
            ext.etag,
            now,
            ext.updated_at,
            ext_hash,
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok("imported")
}

/// Core idempotent Apple Reminders reconciliation (import + completion-state mapping + duplicate prevention).
pub fn reconcile_imported_reminder(
    db: &Database,
    connection_id: &str,
    ext: &ExternalReminderPayload,
) -> Result<&'static str, String> {
    let safe_title = sanitize_external_text(&ext.title, 300);
    let safe_title = if safe_title.is_empty() {
        "Untitled Reminder".to_string()
    } else {
        safe_title
    };
    let safe_desc = ext
        .description
        .as_deref()
        .map(|s| sanitize_external_text(s, 4000))
        .filter(|s| !s.is_empty());
    let mapped_status = if ext.completed { "done" } else { "todo" };
    let mapped_priority = map_apple_priority_to_aera(ext.priority);

    let ext_hash = compute_sync_hash(&[
        &safe_title,
        safe_desc.as_deref().unwrap_or(""),
        mapped_status,
        mapped_priority,
        ext.due_at.as_deref().unwrap_or(""),
    ]);

    let existing_map: Option<(String, String, String, String)> = {
        let conn = db.connection()?;
        conn.query_row(
            "SELECT id, local_task_id, last_synced_at, sync_hash
             FROM external_task_mappings
             WHERE connection_id = ?1 AND external_task_id = ?2",
            params![connection_id, ext.external_task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    let now = repo::now_utc_rfc3339();

    if let Some((map_id, local_task_id, _last_synced, prev_hash)) = existing_map {
        if prev_hash == ext_hash {
            return Ok("skipped");
        }
        if repo::get_task(db, &local_task_id)?.is_some() {
            let _ = repo::update_task(
                db,
                &local_task_id,
                &UpdateTaskInput {
                    title: Some(safe_title),
                    description: Some(safe_desc),
                    due_at: Some(ext.due_at.clone()),
                    ..Default::default()
                },
                Some(mapped_status),
                Some(mapped_priority),
            )?;
            let conn = db.connection()?;
            conn.execute(
                "UPDATE external_task_mappings
                 SET last_synced_at = ?1, external_updated_at = ?2, sync_hash = ?3
                 WHERE id = ?4",
                params![now, ext.updated_at, ext_hash, map_id],
            )
            .map_err(|e| e.to_string())?;
            return Ok("updated");
        }
    }

    let created = repo::create_task(
        db,
        &CreateTaskInput {
            project_id: None,
            title: safe_title,
            description: safe_desc,
            status: Some(mapped_status.to_string()),
            priority: Some(mapped_priority.to_string()),
            due_at: ext.due_at.clone(),
            start_at: None,
            estimated_minutes: None,
            actual_minutes: None,
            category: Some(format!("Reminders: {}", ext.list_name)),
            recurrence_rule: None,
            recurrence_timezone: None,
            reminder_at: None,
            subtasks: None,
        },
        mapped_status,
        mapped_priority,
    )?;

    let conn = db.connection()?;
    conn.execute(
        "INSERT OR IGNORE INTO external_task_mappings (
            id, connection_id, external_list_id, external_list_name, external_task_id,
            local_task_id, sync_direction, last_synced_at, external_updated_at, sync_hash
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'two_way', ?7, ?8, ?9)",
        params![
            Uuid::new_v4().to_string(),
            connection_id,
            ext.list_id,
            ext.list_name,
            ext.external_task_id,
            created.id,
            now,
            ext.updated_at,
            ext_hash,
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok("imported")
}

/// Safe disconnect: NEVER deletes events or reminders on external providers.
pub fn disconnect_external_connection(
    db: &Database,
    store: &dyn CredentialStore,
    connection_id: &str,
) -> Result<ExternalConnection, String> {
    let existing = repo::get_external_connection(db, connection_id)?
        .ok_or_else(|| format!("External connection '{connection_id}' not found"))?;

    if existing.provider == "google_calendar" {
        let _ = store.delete_secret(&google_calendar::token_secret_ref(connection_id));
    }

    repo::upsert_external_connection(
        db,
        Some(connection_id),
        &existing.provider,
        &existing.account_label,
        existing.account_email.as_deref(),
        "disconnected",
        existing.credential_ref.as_deref(),
        None,
    )
}

pub fn connect_apple_calendar(db: &Database) -> Result<ExternalConnection, String> {
    let (granted, status) = macos_bridge::request_apple_calendar_access()?;
    let existing = repo::list_external_connections(db)?
        .into_iter()
        .find(|c| c.provider == "apple_calendar");

    let conn_status = if granted || status == "authorized" {
        "connected"
    } else if status == "denied" || status == "restricted" {
        "permission_denied"
    } else {
        "disconnected"
    };
    let err_msg = if conn_status != "connected" {
        Some(format!(
            "Apple Calendar access status: {status}. Enable access in macOS System Settings -> Privacy & Security -> Calendars."
        ))
    } else {
        None
    };

    let connection = repo::upsert_external_connection(
        db,
        existing.as_ref().map(|c| c.id.as_str()),
        "apple_calendar",
        "Apple Calendar (EventKit)",
        None,
        conn_status,
        None,
        err_msg.as_deref(),
    )?;

    if conn_status == "connected" {
        if let Ok(cals) = macos_bridge::list_apple_calendars() {
            for cal in cals {
                let local_cal_id = ensure_local_mirror_calendar(
                    db,
                    &connection.id,
                    "apple",
                    &cal.id,
                    &cal.title,
                    cal.color.as_deref(),
                    !cal.allows_modifications,
                )?;
                let _ = repo::upsert_external_calendar_mapping(
                    db,
                    &connection.id,
                    &cal.id,
                    &cal.title,
                    cal.color.as_deref(),
                    Some(&local_cal_id),
                    false, // Selective sync: user explicitly enables calendars
                    "import_only",
                )?;
            }
        }
    }

    Ok(connection)
}

pub fn connect_apple_reminders(db: &Database) -> Result<ExternalConnection, String> {
    let (granted, status) = macos_bridge::request_apple_reminders_access()?;
    let existing = repo::list_external_connections(db)?
        .into_iter()
        .find(|c| c.provider == "apple_reminders");

    let conn_status = if granted || status == "authorized" {
        "connected"
    } else if status == "denied" || status == "restricted" {
        "permission_denied"
    } else {
        "disconnected"
    };
    let err_msg = if conn_status != "connected" {
        Some(format!(
            "Apple Reminders access status: {status}. Enable access in macOS System Settings -> Privacy & Security -> Reminders."
        ))
    } else {
        None
    };

    repo::upsert_external_connection(
        db,
        existing.as_ref().map(|c| c.id.as_str()),
        "apple_reminders",
        "Apple Reminders (EventKit)",
        None,
        conn_status,
        None,
        err_msg.as_deref(),
    )
}

fn ensure_local_mirror_calendar(
    db: &Database,
    connection_id: &str,
    source: &str,
    external_calendar_id: &str,
    name: &str,
    color: Option<&str>,
    read_only: bool,
) -> Result<String, String> {
    let existing = repo::list_calendars(db)?.into_iter().find(|c| {
        c.external_connection_id.as_deref() == Some(connection_id)
            && c.external_calendar_id.as_deref() == Some(external_calendar_id)
    });
    if let Some(cal) = existing {
        return Ok(cal.id);
    }

    let created = repo::create_calendar(
        db,
        &CreateCalendarInput {
            name: name.to_string(),
            description: Some(format!("Synchronized from {source}")),
            color: color.map(str::to_string).or_else(|| {
                Some(if source == "apple" {
                    "#ff7d8d".to_string()
                } else {
                    "#65d6a4".to_string()
                })
            }),
            timezone: Some("UTC".to_string()),
            is_visible: Some(true),
        },
        source,
        false,
        read_only,
        Some(connection_id),
        Some(external_calendar_id),
    )?;
    Ok(created.id)
}

pub fn sync_apple_calendar(db: &Database, connection_id: &str) -> Result<SyncReport, String> {
    let mut report = SyncReport {
        connection_id: connection_id.to_string(),
        provider: "apple_calendar".to_string(),
        imported: 0,
        exported: 0,
        updated: 0,
        conflicts: 0,
        skipped: 0,
        errors: Vec::new(),
        synced_at: repo::now_utc_rfc3339(),
    };

    let status = macos_bridge::apple_calendar_auth_status();
    if status != "authorized" {
        let msg = format!("Apple Calendar permission is '{status}'. Please authorize first.");
        let _ = repo::mark_connection_synced(db, connection_id, "permission_denied", Some(&msg));
        report.errors.push(msg);
        return Ok(report);
    }

    // Refresh calendar discovery
    if let Ok(cals) = macos_bridge::list_apple_calendars() {
        for cal in cals {
            let local_cal_id = ensure_local_mirror_calendar(
                db,
                connection_id,
                "apple",
                &cal.id,
                &cal.title,
                cal.color.as_deref(),
                !cal.allows_modifications,
            )?;
            let _ = repo::upsert_external_calendar_mapping(
                db,
                connection_id,
                &cal.id,
                &cal.title,
                cal.color.as_deref(),
                Some(&local_cal_id),
                false,
                "import_only",
            )?;
        }
    }

    let mappings = repo::list_external_calendar_mappings(db, connection_id)?;
    let now = Utc::now();
    let range_start = (now - Duration::days(30)).to_rfc3339();
    let range_end = (now + Duration::days(180)).to_rfc3339();

    for mapping in mappings.into_iter().filter(|m| m.enabled) {
        let Some(local_cal_id) = mapping.local_calendar_id.clone() else {
            continue;
        };

        // Import phase
        if mapping.sync_direction == "import_only" || mapping.sync_direction == "two_way" {
            match macos_bridge::fetch_apple_events(
                &range_start,
                &range_end,
                std::slice::from_ref(&mapping.external_calendar_id),
            ) {
                Ok(ext_events) => {
                    for ev in ext_events {
                        let payload = ExternalEventPayload {
                            external_event_id: ev.id,
                            title: ev.title,
                            description: ev.description,
                            location: ev.location,
                            start_at: ev.start_at,
                            end_at: ev.end_at,
                            all_day: ev.all_day,
                            timezone: ev.timezone,
                            status: "confirmed".to_string(),
                            etag: None,
                            updated_at: ev.updated_at,
                        };
                        match reconcile_imported_event(
                            db,
                            connection_id,
                            &mapping,
                            &local_cal_id,
                            "apple",
                            &payload,
                        ) {
                            Ok("imported") => report.imported += 1,
                            Ok("updated") => report.updated += 1,
                            Ok("conflict") => report.conflicts += 1,
                            Ok(_) => report.skipped += 1,
                            Err(e) => report.errors.push(e),
                        }
                    }
                }
                Err(e) => report.errors.push(e),
            }
        }

        // Export phase (export/update native AERA events & mirror calendar events)
        if mapping.sync_direction == "export_only" || mapping.sync_direction == "two_way" {
            let local_events = repo::list_raw_events(db, None, true)?;
            for ev in local_events {
                if ev.calendar_id != local_cal_id && ev.source != "aera" {
                    continue;
                }
                match upload_single_event_to_apple(db, connection_id, &mapping, &ev) {
                    Ok(true) => report.exported += 1,
                    Ok(false) => {}
                    Err(e) => report.errors.push(e),
                }
            }
        }
    }

    let final_status = if report.errors.is_empty() {
        "connected"
    } else {
        "error"
    };
    let err_summary = if report.errors.is_empty() {
        None
    } else {
        Some(report.errors.join("; "))
    };
    let _ = repo::mark_connection_synced(db, connection_id, final_status, err_summary.as_deref());
    Ok(report)
}

pub async fn sync_google_calendar(
    db: &Database,
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    connection_id: &str,
) -> Result<SyncReport, String> {
    let mut report = SyncReport {
        connection_id: connection_id.to_string(),
        provider: "google_calendar".to_string(),
        imported: 0,
        exported: 0,
        updated: 0,
        conflicts: 0,
        skipped: 0,
        errors: Vec::new(),
        synced_at: repo::now_utc_rfc3339(),
    };

    let access_token =
        match google_calendar::get_valid_access_token(client, store, connection_id).await {
            Ok(tok) => tok,
            Err(e) => {
                let _ = repo::mark_connection_synced(db, connection_id, "needs_reauth", Some(&e));
                report.errors.push(e);
                return Ok(report);
            }
        };

    // Discover remote calendars
    if let Ok(cals) = google_calendar::discover_calendars(client, &access_token).await {
        for cal in cals {
            let read_only = cal.access_role == "reader" || cal.access_role == "freeBusyReader";
            let local_cal_id = ensure_local_mirror_calendar(
                db,
                connection_id,
                "google",
                &cal.id,
                &cal.summary,
                cal.background_color.as_deref(),
                read_only,
            )?;
            let _ = repo::upsert_external_calendar_mapping(
                db,
                connection_id,
                &cal.id,
                &cal.summary,
                cal.background_color.as_deref(),
                Some(&local_cal_id),
                cal.primary,
                if read_only { "import_only" } else { "two_way" },
            )?;
        }
    }

    let mappings = repo::list_external_calendar_mappings(db, connection_id)?;
    let now = Utc::now();
    let time_min = (now - Duration::days(30)).to_rfc3339();
    let time_max = (now + Duration::days(180)).to_rfc3339();

    for mapping in mappings.into_iter().filter(|m| m.enabled) {
        let Some(local_cal_id) = mapping.local_calendar_id.clone() else {
            continue;
        };

        if mapping.sync_direction == "import_only" || mapping.sync_direction == "two_way" {
            let mut page = google_calendar::fetch_events_incremental(
                client,
                &access_token,
                &mapping.external_calendar_id,
                mapping.sync_token.as_deref(),
                &time_min,
                &time_max,
            )
            .await;

            // Handle 410 Gone (expired sync token) with clean full resync
            if let Ok(ref p) = page {
                if p.full_resync_required {
                    page = google_calendar::fetch_events_incremental(
                        client,
                        &access_token,
                        &mapping.external_calendar_id,
                        None,
                        &time_min,
                        &time_max,
                    )
                    .await;
                }
            }

            match page {
                Ok(p) => {
                    for ev in p.events {
                        let payload = ExternalEventPayload {
                            external_event_id: ev.id,
                            title: ev.summary,
                            description: ev.description,
                            location: ev.location,
                            start_at: ev.start_at,
                            end_at: ev.end_at,
                            all_day: ev.all_day,
                            timezone: ev.timezone,
                            status: ev.status,
                            etag: ev.etag,
                            updated_at: ev.updated_at,
                        };
                        match reconcile_imported_event(
                            db,
                            connection_id,
                            &mapping,
                            &local_cal_id,
                            "google",
                            &payload,
                        ) {
                            Ok("imported") => report.imported += 1,
                            Ok("updated") => report.updated += 1,
                            Ok("conflict") => report.conflicts += 1,
                            Ok(_) => report.skipped += 1,
                            Err(e) => report.errors.push(e),
                        }
                    }

                    if let Some(next_tok) = p.next_sync_token {
                        let conn = db.connection()?;
                        let _ = conn.execute(
                            "UPDATE external_calendar_mappings SET sync_token = ?1, last_synced_at = ?2, last_error = NULL WHERE id = ?3",
                            params![next_tok, report.synced_at, mapping.id],
                        );
                    }
                }
                Err(e) => report.errors.push(e),
            }
        }

        if mapping.sync_direction == "export_only" || mapping.sync_direction == "two_way" {
            let local_events = repo::list_raw_events(db, None, true)?;
            for ev in local_events {
                if ev.calendar_id != local_cal_id && ev.source != "aera" {
                    continue;
                }
                match upload_single_event_to_google(
                    db,
                    client,
                    &access_token,
                    connection_id,
                    &mapping,
                    &ev,
                )
                .await
                {
                    Ok(true) => report.exported += 1,
                    Ok(false) => {}
                    Err(e) => report.errors.push(e),
                }
            }
        }
    }

    let final_status = if report.errors.is_empty() {
        "connected"
    } else {
        "error"
    };
    let err_summary = if report.errors.is_empty() {
        None
    } else {
        Some(report.errors.join("; "))
    };
    let _ = repo::mark_connection_synced(db, connection_id, final_status, err_summary.as_deref());
    Ok(report)
}

pub fn sync_apple_reminders(
    db: &Database,
    connection_id: &str,
    export_local_tasks: bool,
) -> Result<SyncReport, String> {
    let mut report = SyncReport {
        connection_id: connection_id.to_string(),
        provider: "apple_reminders".to_string(),
        imported: 0,
        exported: 0,
        updated: 0,
        conflicts: 0,
        skipped: 0,
        errors: Vec::new(),
        synced_at: repo::now_utc_rfc3339(),
    };

    let status = macos_bridge::apple_reminders_auth_status();
    if status != "authorized" {
        let msg = format!("Apple Reminders permission is '{status}'. Please authorize first.");
        let _ = repo::mark_connection_synced(db, connection_id, "permission_denied", Some(&msg));
        report.errors.push(msg);
        return Ok(report);
    }

    let cfg = load_apple_reminders_config(db);
    let do_import = cfg.sync_direction == "import_only" || cfg.sync_direction == "two_way";
    let do_export = export_local_tasks
        || cfg.sync_direction == "export_only"
        || cfg.sync_direction == "two_way";

    if do_import {
        let filter_lists: Vec<String> = cfg
            .target_list_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| vec![s.to_string()])
            .unwrap_or_default();
        match macos_bridge::fetch_apple_reminders(&filter_lists) {
            Ok(items) => {
                for rem in items {
                    let payload = ExternalReminderPayload {
                        external_task_id: rem.id,
                        list_id: rem.list_id,
                        list_name: rem.list_name.unwrap_or_else(|| "Reminders".to_string()),
                        title: rem.title,
                        description: rem.description,
                        completed: rem.completed,
                        priority: rem.priority,
                        due_at: rem.due_at,
                        updated_at: rem.updated_at,
                    };
                    match reconcile_imported_reminder(db, connection_id, &payload) {
                        Ok("imported") => report.imported += 1,
                        Ok("updated") => report.updated += 1,
                        Ok(_) => report.skipped += 1,
                        Err(e) => report.errors.push(e),
                    }
                }
            }
            Err(e) => report.errors.push(e),
        }
    }

    if do_export {
        let tasks = repo::list_all_tasks(db, false)?;
        for task in tasks {
            match upload_single_task_to_apple_reminders(db, connection_id, &cfg, &task) {
                Ok(true) => report.exported += 1,
                Ok(false) => {}
                Err(e) => report.errors.push(e),
            }
        }
    }

    let final_status = if report.errors.is_empty() {
        "connected"
    } else {
        "error"
    };
    let err_summary = if report.errors.is_empty() {
        None
    } else {
        Some(report.errors.join("; "))
    };
    let _ = repo::mark_connection_synced(db, connection_id, final_status, err_summary.as_deref());
    Ok(report)
}

pub fn resolve_sync_conflict(
    db: &Database,
    conflict_id: &str,
    resolution: &str, // keep_local | keep_external | dismiss
) -> Result<SyncConflict, String> {
    let conflicts = repo::list_sync_conflicts(db, false)?;
    let conflict = conflicts
        .into_iter()
        .find(|c| c.id == conflict_id)
        .ok_or_else(|| format!("Sync conflict '{conflict_id}' not found"))?;

    match resolution {
        "keep_local" => {
            repo::mark_sync_conflict_resolved(db, conflict_id, "kept_local")?;
        }
        "keep_external" => {
            if conflict.entity_type == "event" {
                if let Ok(ext) =
                    serde_json::from_str::<ExternalEventPayload>(&conflict.external_snapshot_json)
                {
                    let _ = repo::update_event(
                        db,
                        &conflict.local_entity_id,
                        &UpdateEventInput {
                            title: Some(sanitize_external_text(&ext.title, 300)),
                            description: Some(
                                ext.description
                                    .as_deref()
                                    .map(|s| sanitize_external_text(s, 8000)),
                            ),
                            location: Some(
                                ext.location
                                    .as_deref()
                                    .map(|s| sanitize_external_text(s, 500)),
                            ),
                            start_at: Some(ext.start_at),
                            end_at: Some(ext.end_at),
                            all_day: Some(ext.all_day),
                            timezone: Some(ext.timezone),
                            status: Some(ext.status),
                            ..Default::default()
                        },
                    )?;
                }
            }
            repo::mark_sync_conflict_resolved(db, conflict_id, "kept_external")?;
        }
        "dismiss" => {
            repo::mark_sync_conflict_resolved(db, conflict_id, "dismissed")?;
        }
        other => return Err(format!("Unsupported conflict resolution: '{other}'")),
    }

    repo::list_sync_conflicts(db, false)?
        .into_iter()
        .find(|c| c.id == conflict_id)
        .ok_or_else(|| "Resolved conflict not found".to_string())
}

/// Bounded retry backoff helper for sync queue entries
#[allow(dead_code)]
pub fn enqueue_sync_retry(
    db: &Database,
    connection_id: &str,
    entity_type: &str,
    entity_id: &str,
    operation: &str,
    payload_json: &str,
    last_error: Option<&str>,
) -> Result<String, String> {
    let conn = db.connection()?;
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let next_attempt = (now + Duration::seconds(30)).to_rfc3339();
    conn.execute(
        "INSERT INTO sync_queue (
            id, connection_id, entity_type, entity_id, operation, payload_json,
            attempts, max_attempts, next_attempt_at, status, last_error, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 5, ?7, 'pending', ?8, ?9, ?9)",
        params![
            id,
            connection_id,
            entity_type,
            entity_id,
            operation,
            payload_json,
            next_attempt,
            last_error,
            now.to_rfc3339(),
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(id)
}

fn upload_single_event_to_apple(
    db: &Database,
    connection_id: &str,
    mapping: &ExternalCalendarMapping,
    ev: &CalendarEvent,
) -> Result<bool, String> {
    let hash = compute_sync_hash(&[
        &ev.title,
        ev.description.as_deref().unwrap_or(""),
        ev.location.as_deref().unwrap_or(""),
        &ev.start_at,
        &ev.end_at,
        if ev.all_day { "1" } else { "0" },
        &ev.status,
    ]);

    let existing: Option<(String, String, String)> = {
        let conn = db.connection()?;
        conn.query_row(
            "SELECT id, external_event_id, sync_hash FROM external_event_mappings
             WHERE connection_id = ?1 AND local_event_id = ?2",
            params![connection_id, ev.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    if let Some((_, _, ref prev_hash)) = existing {
        if prev_hash == &hash {
            return Ok(false);
        }
    }

    let existing_ext_id = existing.as_ref().map(|(_, eid, _)| eid.as_str());
    let payload = serde_json::json!({
        "calendar_id": mapping.external_calendar_id,
        "external_event_id": existing_ext_id,
        "title": ev.title,
        "description": ev.description,
        "location": ev.location,
        "start_at": ev.start_at,
        "end_at": ev.end_at,
        "all_day": ev.all_day,
        "timezone": ev.timezone,
    });

    let (ext_id, ext_updated) = macos_bridge::upsert_apple_event(&payload)?;
    if ext_id.is_empty() {
        return Ok(false);
    }
    let now = repo::now_utc_rfc3339();
    let conn = db.connection()?;
    let _ = conn.execute(
        "UPDATE calendar_events SET external_event_id = COALESCE(external_event_id, ?1), last_synced_at = ?2 WHERE id = ?3",
        params![ext_id, now, ev.id],
    );
    if let Some((map_row_id, _, _)) = existing {
        let _ = conn.execute(
            "UPDATE external_event_mappings
             SET external_event_id = ?1, local_updated_at = ?2, external_updated_at = ?3, last_synced_at = ?2, sync_hash = ?4
             WHERE id = ?5",
            params![ext_id, now, ext_updated, hash, map_row_id],
        );
    } else {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO external_event_mappings (
                id, connection_id, mapping_id, local_event_id, external_event_id,
                local_updated_at, external_updated_at, last_synced_at, sync_hash
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?8)",
            params![
                Uuid::new_v4().to_string(),
                connection_id,
                mapping.id,
                ev.id,
                ext_id,
                now,
                ext_updated,
                hash,
            ],
        );
    }
    Ok(true)
}

async fn upload_single_event_to_google(
    db: &Database,
    client: &reqwest::Client,
    access_token: &str,
    connection_id: &str,
    mapping: &ExternalCalendarMapping,
    ev: &CalendarEvent,
) -> Result<bool, String> {
    let hash = compute_sync_hash(&[
        &ev.title,
        ev.description.as_deref().unwrap_or(""),
        ev.location.as_deref().unwrap_or(""),
        &ev.start_at,
        &ev.end_at,
        if ev.all_day { "1" } else { "0" },
        &ev.status,
    ]);

    let existing: Option<(String, String, String)> = {
        let conn = db.connection()?;
        conn.query_row(
            "SELECT id, external_event_id, sync_hash FROM external_event_mappings
             WHERE connection_id = ?1 AND local_event_id = ?2",
            params![connection_id, ev.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    if let Some((_, _, ref prev_hash)) = existing {
        if prev_hash == &hash {
            return Ok(false);
        }
    }

    let existing_ext_id = existing.as_ref().map(|(_, eid, _)| eid.as_str());
    let (ext_id, etag, ext_updated) = google_calendar::upsert_google_event(
        client,
        access_token,
        &mapping.external_calendar_id,
        existing_ext_id,
        &ev.title,
        ev.description.as_deref(),
        ev.location.as_deref(),
        &ev.start_at,
        &ev.end_at,
        ev.all_day,
        &ev.timezone,
    )
    .await?;

    let now = repo::now_utc_rfc3339();
    let conn = db.connection()?;
    let _ = conn.execute(
        "UPDATE calendar_events SET external_event_id = COALESCE(external_event_id, ?1), external_etag = ?2, last_synced_at = ?3 WHERE id = ?4",
        params![ext_id, etag, now, ev.id],
    );
    if let Some((map_row_id, _, _)) = existing {
        let _ = conn.execute(
            "UPDATE external_event_mappings
             SET external_event_id = ?1, external_etag = ?2, local_updated_at = ?3, external_updated_at = ?4, last_synced_at = ?3, sync_hash = ?5
             WHERE id = ?6",
            params![ext_id, etag, now, ext_updated, hash, map_row_id],
        );
    } else {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO external_event_mappings (
                id, connection_id, mapping_id, local_event_id, external_event_id,
                external_etag, local_updated_at, external_updated_at, last_synced_at, sync_hash
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, ?9)",
            params![
                Uuid::new_v4().to_string(),
                connection_id,
                mapping.id,
                ev.id,
                ext_id,
                etag,
                now,
                ext_updated,
                hash,
            ],
        );
    }
    Ok(true)
}

fn upload_single_task_to_apple_reminders(
    db: &Database,
    connection_id: &str,
    cfg: &AppleRemindersSyncConfig,
    task: &Task,
) -> Result<bool, String> {
    let hash = compute_sync_hash(&[
        &task.title,
        task.description.as_deref().unwrap_or(""),
        &task.status,
        &task.priority,
        task.due_at.as_deref().unwrap_or(""),
    ]);

    let existing: Option<(String, String, String)> = {
        let conn = db.connection()?;
        conn.query_row(
            "SELECT id, external_task_id, sync_hash FROM external_task_mappings
             WHERE connection_id = ?1 AND local_task_id = ?2",
            params![connection_id, task.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    if let Some((_, _, ref prev_hash)) = existing {
        if prev_hash == &hash {
            return Ok(false);
        }
    }

    let existing_ext_id = existing.as_ref().map(|(_, eid, _)| eid.as_str());
    let payload = serde_json::json!({
        "list_id": cfg.target_list_id,
        "external_task_id": existing_ext_id,
        "title": task.title,
        "description": task.description,
        "completed": task.status == "done",
        "priority": map_aera_priority_to_apple(&task.priority),
        "due_at": task.due_at,
    });

    let (ext_id, ext_updated) = macos_bridge::upsert_apple_reminder(&payload)?;
    if ext_id.is_empty() {
        return Ok(false);
    }

    let now = repo::now_utc_rfc3339();
    let list_id = cfg.target_list_id.as_deref().unwrap_or("default");
    let list_name = cfg.target_list_name.as_deref().unwrap_or("Reminders");
    let conn = db.connection()?;
    if let Some((map_row_id, _, _)) = existing {
        let _ = conn.execute(
            "UPDATE external_task_mappings
             SET external_task_id = ?1, last_synced_at = ?2, external_updated_at = ?3, sync_hash = ?4
             WHERE id = ?5",
            params![ext_id, now, ext_updated, hash, map_row_id],
        );
    } else {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO external_task_mappings (
                id, connection_id, external_list_id, external_list_name, external_task_id,
                local_task_id, sync_direction, last_synced_at, external_updated_at, sync_hash
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                Uuid::new_v4().to_string(),
                connection_id,
                list_id,
                list_name,
                ext_id,
                task.id,
                cfg.sync_direction,
                now,
                ext_updated,
                hash,
            ],
        );
    }
    Ok(true)
}

/// Automatically uploads/updates a native AERA event to all connected & enabled Apple Calendars
/// configured with `export_only` or `two_way` sync direction. Never fails the local save.
pub fn auto_upload_event_to_apple_calendars(db: &Database, ev: &CalendarEvent) -> usize {
    if macos_bridge::apple_calendar_auth_status() != "authorized" {
        return 0;
    }
    let Ok(conns) = repo::list_external_connections(db) else {
        return 0;
    };
    let mut uploaded = 0usize;
    for conn in conns
        .into_iter()
        .filter(|c| c.provider == "apple_calendar" && c.status == "connected")
    {
        if let Ok(mappings) = repo::list_external_calendar_mappings(db, &conn.id) {
            for m in mappings.into_iter().filter(|m| {
                m.enabled && (m.sync_direction == "export_only" || m.sync_direction == "two_way")
            }) {
                if let Ok(true) = upload_single_event_to_apple(db, &conn.id, &m, ev) {
                    uploaded += 1;
                }
            }
        }
    }
    uploaded
}

/// Automatically uploads/updates a native AERA event to all connected & enabled Google Calendars
/// configured with `export_only` or `two_way` sync direction. Never fails the local save.
pub async fn auto_upload_event_to_google_calendars(
    db: &Database,
    client: &reqwest::Client,
    store: &dyn CredentialStore,
    ev: &CalendarEvent,
) -> usize {
    let Ok(conns) = repo::list_external_connections(db) else {
        return 0;
    };
    let mut uploaded = 0usize;
    for conn in conns
        .into_iter()
        .filter(|c| c.provider == "google_calendar" && c.status == "connected")
    {
        let Ok(token) = google_calendar::get_valid_access_token(client, store, &conn.id).await
        else {
            continue;
        };
        if let Ok(mappings) = repo::list_external_calendar_mappings(db, &conn.id) {
            for m in mappings.into_iter().filter(|m| {
                m.enabled && (m.sync_direction == "export_only" || m.sync_direction == "two_way")
            }) {
                if let Ok(true) =
                    upload_single_event_to_google(db, client, &token, &conn.id, &m, ev).await
                {
                    uploaded += 1;
                }
            }
        }
    }
    uploaded
}

/// Automatically uploads/updates an AERA task to Apple Reminders when connected, enabled,
/// `auto_upload` is true, and `sync_direction` is `export_only` or `two_way`. Never fails local save.
pub fn auto_upload_task_to_apple_reminders(db: &Database, task: &Task) -> bool {
    if macos_bridge::apple_reminders_auth_status() != "authorized" {
        return false;
    }
    let cfg = load_apple_reminders_config(db);
    if !cfg.enabled
        || !cfg.auto_upload
        || !(cfg.sync_direction == "export_only" || cfg.sync_direction == "two_way")
    {
        return false;
    }
    let Ok(conns) = repo::list_external_connections(db) else {
        return false;
    };
    for conn in conns
        .into_iter()
        .filter(|c| c.provider == "apple_reminders" && c.status == "connected")
    {
        if let Ok(true) = upload_single_task_to_apple_reminders(db, &conn.id, &cfg, task) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod auto_sync_tests {
    use super::*;

    #[test]
    fn auto_sync_config_persists_and_clamps_interval() {
        let dir = std::env::temp_dir().join(format!("aera_autosync_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let db = Database::new(&dir.join("aera.db")).expect("test db");
        let defaults = load_auto_sync_config(&db);
        assert!(defaults.enabled);
        assert_eq!(defaults.interval_seconds, 120);
        assert!(defaults.sync_on_focus);

        let saved = save_auto_sync_config(
            &db,
            &AutoSyncConfig {
                enabled: false,
                interval_seconds: 5, // below min 30s -> clamped
                sync_on_focus: false,
            },
        )
        .expect("save auto sync config");
        assert!(!saved.enabled);
        assert_eq!(saved.interval_seconds, 30);
        assert!(!saved.sync_on_focus);

        let reloaded = load_auto_sync_config(&db);
        assert!(!reloaded.enabled);
        assert_eq!(reloaded.interval_seconds, 30);
        assert!(!reloaded.sync_on_focus);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
