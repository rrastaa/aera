use serde::{Deserialize, Serialize};

// ============================================================
// TASK MANAGEMENT DOMAIN MODELS
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Inbox,
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "inbox" => Ok(Self::Inbox),
            "todo" => Ok(Self::Todo),
            "in_progress" => Ok(Self::InProgress),
            "done" => Ok(Self::Done),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(format!("Invalid task status: '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    Medium,
    High,
    Urgent,
}

impl TaskPriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    pub fn from_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "urgent" => Ok(Self::Urgent),
            other => Err(format!("Invalid task priority: '{other}'")),
        }
    }

    pub fn weight(&self) -> i32 {
        match self {
            Self::Urgent => 4,
            Self::High => 3,
            Self::Medium => 2,
            Self::Low => 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub color: String,
    pub icon: Option<String>,
    pub archived: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectInput {
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProjectInput {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub color: Option<String>,
    pub icon: Option<Option<String>>,
    pub archived: Option<bool>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subtask {
    pub id: String,
    pub task_id: String,
    pub title: String,
    pub completed: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub due_at: Option<String>,
    pub start_at: Option<String>,
    pub completed_at: Option<String>,
    pub estimated_minutes: Option<i64>,
    pub actual_minutes: Option<i64>,
    pub category: Option<String>,
    pub recurrence_rule: Option<String>,
    pub recurrence_timezone: Option<String>,
    pub reminder_at: Option<String>,
    pub archived: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
    pub subtasks: Vec<Subtask>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaskInput {
    pub project_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub due_at: Option<String>,
    pub start_at: Option<String>,
    pub estimated_minutes: Option<i64>,
    pub actual_minutes: Option<i64>,
    pub category: Option<String>,
    pub recurrence_rule: Option<String>,
    pub recurrence_timezone: Option<String>,
    pub reminder_at: Option<String>,
    pub subtasks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateTaskInput {
    pub project_id: Option<Option<String>>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub due_at: Option<Option<String>>,
    pub start_at: Option<Option<String>>,
    pub estimated_minutes: Option<Option<i64>>,
    pub actual_minutes: Option<Option<i64>>,
    pub category: Option<Option<String>>,
    pub recurrence_rule: Option<Option<String>>,
    pub recurrence_timezone: Option<Option<String>>,
    pub reminder_at: Option<Option<String>>,
    pub archived: Option<bool>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskFilter {
    pub view: Option<String>, // inbox | today | upcoming | all | completed | archived
    pub project_id: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub category: Option<String>,
    pub search: Option<String>,
    pub sort_by: Option<String>, // due_at | priority | created_at | updated_at | title | sort_order
    pub sort_dir: Option<String>, // asc | desc
    pub include_archived: Option<bool>,
}

// ============================================================
// CALENDAR & SCHEDULED SESSIONS DOMAIN MODELS
// ============================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CalendarSource {
    Aera,
    Apple,
    Google,
}

#[allow(dead_code)]
impl CalendarSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Aera => "aera",
            Self::Apple => "apple",
            Self::Google => "google",
        }
    }

    pub fn from_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_lowercase().as_str() {
            "aera" => Ok(Self::Aera),
            "apple" => Ok(Self::Apple),
            "google" => Ok(Self::Google),
            other => Err(format!("Invalid calendar source: '{other}'")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub color: String,
    pub source: String,
    pub timezone: String,
    pub is_default: bool,
    pub is_visible: bool,
    pub is_read_only: bool,
    pub external_connection_id: Option<String>,
    pub external_calendar_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCalendarInput {
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub timezone: Option<String>,
    pub is_visible: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateCalendarInput {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub color: Option<String>,
    pub timezone: Option<String>,
    pub is_visible: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub calendar_id: String,
    pub task_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub timezone: String,
    pub recurrence_rule: Option<String>,
    pub status: String,
    pub source: String,
    pub is_task_session: bool,
    pub session_completed: bool,
    pub external_event_id: Option<String>,
    pub external_etag: Option<String>,
    pub last_synced_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Non-empty when expanded from a recurring master event
    pub occurrence_id: Option<String>,
    pub calendar_name: Option<String>,
    pub calendar_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEventInput {
    pub calendar_id: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: Option<bool>,
    pub timezone: Option<String>,
    pub recurrence_rule: Option<String>,
    pub status: Option<String>,
    pub is_task_session: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateEventInput {
    pub calendar_id: Option<String>,
    pub task_id: Option<Option<String>>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub location: Option<Option<String>>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub all_day: Option<bool>,
    pub timezone: Option<String>,
    pub recurrence_rule: Option<Option<String>>,
    pub status: Option<String>,
    pub session_completed: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskSession {
    pub id: String,
    pub task_id: String,
    pub calendar_event_id: String,
    pub planned_minutes: i64,
    pub actual_minutes: Option<i64>,
    pub status: String,
    pub notes: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub calendar_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTaskSessionInput {
    pub task_id: String,
    pub calendar_id: Option<String>,
    pub title: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub timezone: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleConflict {
    pub event_a_id: String,
    pub event_a_title: String,
    pub event_b_id: String,
    pub event_b_title: String,
    pub overlap_start: String,
    pub overlap_end: String,
    pub overlap_minutes: i64,
}

// ============================================================
// SYNCHRONIZATION & EXTERNAL INTEGRATIONS MODELS
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalConnection {
    pub id: String,
    pub provider: String, // apple_calendar | google_calendar | apple_reminders
    pub account_label: String,
    pub account_email: Option<String>,
    pub status: String, // disconnected | connected | permission_denied | error | needs_reauth
    pub credential_ref: Option<String>,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalCalendarMapping {
    pub id: String,
    pub connection_id: String,
    pub external_calendar_id: String,
    pub external_calendar_name: String,
    pub external_color: Option<String>,
    pub local_calendar_id: Option<String>,
    pub enabled: bool,
    pub sync_direction: String, // import_only | export_only | two_way
    pub sync_token: Option<String>,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConflict {
    pub id: String,
    pub connection_id: String,
    pub entity_type: String,
    pub local_entity_id: String,
    pub external_entity_id: String,
    pub local_snapshot_json: String,
    pub external_snapshot_json: String,
    pub conflict_reason: String,
    pub resolution_status: String,
    pub resolved_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReport {
    pub connection_id: String,
    pub provider: String,
    pub imported: usize,
    pub exported: usize,
    pub updated: usize,
    pub conflicts: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub synced_at: String,
}

// ============================================================
// REMINDERS, AI PROPOSALS & INSIGHTS MODELS
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderSchedule {
    pub id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub scheduled_for: String,
    pub timezone: String,
    pub recurrence_rule: Option<String>,
    pub status: String,
    pub native_identifier: Option<String>,
    pub delivered_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkingHoursConfig {
    pub start_hour: u32,
    pub end_hour: u32,
    pub work_days: Vec<u32>, // 1 = Mon .. 7 = Sun
    pub timezone: String,
    pub buffer_minutes: i64,
}

impl Default for WorkingHoursConfig {
    fn default() -> Self {
        Self {
            start_hour: 9,
            end_hour: 18,
            work_days: vec![1, 2, 3, 4, 5],
            timezone: "UTC".to_string(),
            buffer_minutes: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIProposal {
    pub id: String,
    pub proposal_type: String,
    pub conversation_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub payload_json: String,
    pub status: String,
    pub created_at: String,
    pub reviewed_at: Option<String>,
    pub applied_at: Option<String>,
    pub result_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductivityInsights {
    pub total_tasks: i64,
    pub completed_tasks: i64,
    pub active_tasks: i64,
    pub overdue_tasks: i64,
    pub completion_rate: f64,
    pub by_priority: Vec<LabelCount>,
    pub by_project: Vec<LabelCount>,
    pub estimated_vs_actual: EstimatedVsActualSummary,
    pub weekly_trend: Vec<WeeklyTrendPoint>,
    pub scheduled_sessions_count: i64,
    pub completed_sessions_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabelCount {
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EstimatedVsActualSummary {
    pub sample_size: i64,
    pub total_estimated_minutes: i64,
    pub total_actual_minutes: i64,
    pub average_variance_minutes: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyTrendPoint {
    pub week_start: String,
    pub created_count: i64,
    pub completed_count: i64,
}

// ============================================================
// TASK NOTES
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskNote {
    pub id: String,
    pub title: String,
    pub content: String,
    pub project_id: Option<String>,
    pub accent_color: Option<String>,
    pub is_pinned: bool,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateNoteInput {
    pub title: String,
    pub content: Option<String>,
    pub project_id: Option<String>,
    pub accent_color: Option<String>,
    pub is_pinned: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateNoteInput {
    pub title: Option<String>,
    pub content: Option<String>,
    pub project_id: Option<Option<String>>,
    pub accent_color: Option<Option<String>>,
    pub is_pinned: Option<bool>,
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteFilter {
    pub search: Option<String>,
    pub project_id: Option<String>,
    pub only_pinned: Option<bool>,
    pub include_archived: Option<bool>,
}
