use std::collections::BTreeSet;

use chrono::{Datelike, Duration, Local, NaiveTime, TimeZone, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ai::providers::AIMessage;
use crate::database::Database;
use crate::database::repositories::{productivity as repo, settings};
use crate::productivity::{
    calendar,
    models::{AIProposal, Task},
    tasks,
    tools::{self, ToolCallRequest, ToolExecutionResult, ToolRiskLevel},
};

pub const MAX_TOOL_CALLS_PER_TURN: usize = 4;
pub const AUTO_APPROVE_LOW_RISK_KEY: &str = "productivity.auto_approve_low_risk_tasks";
pub const CREATED_TASK_ID_PLACEHOLDER: &str = "$CREATED_TASK_ID";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductivityIntent {
    None,
    ReadTasks,
    ReadCalendar,
    ReadOverviewOrInsights,
    CreateTask,
    UpdateTask,
    CompleteTask,
    DeleteTask,
    ScheduleTaskSession,
    CompoundTaskAndSession,
    RescheduleSessionOrEvent,
    DeleteEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedToolAction {
    pub tool_name: String,
    pub arguments: Value,
    pub risk_level: ToolRiskLevel,
    pub human_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolProposalPreview {
    pub task_title: Option<String>,
    pub project_name: Option<String>,
    pub deadline: Option<String>,
    pub priority: Option<String>,
    pub calendar_name: Option<String>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub estimated_minutes: Option<i64>,
    pub task_session_relationship: Option<String>,
    pub risk_level: ToolRiskLevel,
    pub confirmation_required: bool,
    pub actions: Vec<ProposedToolAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestrationOutcome {
    pub intent: ProductivityIntent,
    pub context_prompt_block: Option<String>,
    pub executed_results: Vec<ToolExecutionResult>,
    pub created_proposal: Option<AIProposal>,
    pub clarification_needed: Option<String>,
    pub affected_domains: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposalExecutionOutcome {
    pub proposal: AIProposal,
    pub results: Vec<ToolExecutionResult>,
    pub affected_domains: Vec<String>,
    pub summary: String,
}

pub fn load_auto_approve_low_risk(db: &Database) -> bool {
    settings::get(db, AUTO_APPROVE_LOW_RISK_KEY)
        .ok()
        .flatten()
        .map(|v| v == "true")
        .unwrap_or(false)
}

/// Detects whether a natural-language chat turn (Indonesian or English) involves AERA Productivity.
pub fn detect_productivity_intent(text: &str) -> ProductivityIntent {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return ProductivityIntent::None;
    }

    let mentions_task = contains_any(
        &lower,
        &[
            "task", "tugas", "todo", "to-do", "to do", "deadline", "project", "proyek", "subtask",
        ],
    );
    let mentions_schedule = contains_any(
        &lower,
        &[
            "jadwal", "schedule", "kalender", "calendar", "event", "acara", "sesi", "session",
            "jam ", "pukul ", "at ",
        ],
    );
    let mentions_insights = contains_any(
        &lower,
        &[
            "insight",
            "statistik",
            "produktivitas",
            "productivity",
            "overview",
            "ringkasan hari",
            "working hours",
            "jam kerja",
        ],
    );

    let is_delete = contains_any(&lower, &["hapus", "delete", "remove", "buang"]);
    let is_complete = contains_any(
        &lower,
        &[
            "selesai",
            "selesaikan",
            "tandai",
            "mark as done",
            "complete",
            "done",
            "beres",
        ],
    );
    let is_reschedule = contains_any(
        &lower,
        &[
            "pindah",
            "pindahkan",
            "geser",
            "reschedule",
            "move session",
            "move event",
            "ubah jam",
            "ganti jam",
        ],
    );
    let is_update = contains_any(
        &lower,
        &[
            "ubah",
            "ganti",
            "update",
            "edit",
            "set deadline",
            "change deadline",
            "perbarui",
        ],
    );
    let is_create = contains_any(
        &lower,
        &[
            "tambah",
            "tambahkan",
            "buat",
            "buatkan",
            "bikin",
            "add task",
            "create task",
            "remind me",
            "ingatkan",
            "mau belajar",
            "ingin belajar",
        ],
    );
    let is_schedule_verb = contains_any(
        &lower,
        &[
            "jadwalkan",
            "schedule",
            "booking",
            "blok waktu",
            "time block",
        ],
    );
    let is_query = contains_any(
        &lower,
        &[
            "apa saja",
            "apa jadwal",
            "lihat",
            "tampilkan",
            "cari",
            "daftar",
            "list",
            "show",
            "what are",
            "what is my",
            "find ",
            "upcoming",
            "paling dekat",
            "minggu ini",
            "hari ini",
        ],
    );

    if is_delete && mentions_task {
        return ProductivityIntent::DeleteTask;
    }
    if is_delete && mentions_schedule {
        return ProductivityIntent::DeleteEvent;
    }
    if is_reschedule && mentions_schedule {
        return ProductivityIntent::RescheduleSessionOrEvent;
    }
    if is_complete && mentions_task {
        return ProductivityIntent::CompleteTask;
    }
    if is_update && mentions_task {
        return ProductivityIntent::UpdateTask;
    }
    if (is_create || is_schedule_verb) && mentions_schedule && has_time_hint(&lower) {
        if contains_any(
            &lower,
            &["task", "tugas", "mau belajar", "ingin belajar", "buatkan"],
        ) && !lower.starts_with("jadwalkan besok")
            && !lower.starts_with("jadwalkan hari")
            && !lower.starts_with("schedule tomorrow")
        {
            return ProductivityIntent::CompoundTaskAndSession;
        }
        return ProductivityIntent::ScheduleTaskSession;
    }
    if is_schedule_verb {
        return ProductivityIntent::ScheduleTaskSession;
    }
    if is_create && mentions_task {
        return ProductivityIntent::CreateTask;
    }
    if mentions_insights {
        return ProductivityIntent::ReadOverviewOrInsights;
    }
    if is_query && mentions_schedule && !mentions_task {
        return ProductivityIntent::ReadCalendar;
    }
    if is_query && mentions_task {
        return ProductivityIntent::ReadTasks;
    }
    if mentions_schedule && contains_any(&lower, &["minggu ini", "hari ini", "besok", "agenda"]) {
        return ProductivityIntent::ReadCalendar;
    }
    if mentions_task
        && contains_any(
            &lower,
            &["hari ini", "belum selesai", "deadline", "priorit"],
        )
    {
        return ProductivityIntent::ReadTasks;
    }

    ProductivityIntent::None
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn has_time_hint(lower: &str) -> bool {
    lower.contains("jam ")
        || lower.contains("pukul ")
        || lower.contains("at ")
        || lower.contains(":00")
        || lower.contains(":30")
}

/// Converts a local calendar date + wall-clock hour/minute on the user's Mac into a UTC DateTime.
fn local_wall_clock_to_utc(date: chrono::NaiveDate, hour: u32, min: u32) -> chrono::DateTime<Utc> {
    let naive_dt = date
        .and_hms_opt(hour.min(23), min.min(59), 0)
        .unwrap_or_else(|| date.and_time(NaiveTime::MIN));
    Local
        .from_local_datetime(&naive_dt)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&naive_dt))
}

/// Parses natural Indonesian/English relative dates ("besok", "hari ini", "Jumat", "tomorrow", "Friday")
/// using the user's local Mac date.
pub fn parse_natural_date(lower: &str) -> Option<chrono::NaiveDate> {
    let today = Local::now().date_naive();
    if contains_any(
        lower,
        &[
            "hari ini",
            "today",
            "nanti malam",
            "malam ini",
            "nanti sore",
            "sore ini",
            "nanti siang",
            "siang ini",
            "pagi ini",
            "tonight",
            "this evening",
            "this afternoon",
            "this morning",
        ],
    ) {
        return Some(today);
    }
    if lower.contains("lusa") {
        return Some(today + Duration::days(2));
    }
    if lower.contains("besok") || lower.contains("tomorrow") {
        return Some(today + Duration::days(1));
    }
    if lower.contains("minggu depan") || lower.contains("next week") {
        return Some(today + Duration::days(7));
    }

    let target_weekday = if lower.contains("senin") || lower.contains("monday") {
        Some(Weekday::Mon)
    } else if lower.contains("selasa") || lower.contains("tuesday") {
        Some(Weekday::Tue)
    } else if lower.contains("rabu") || lower.contains("wednesday") {
        Some(Weekday::Wed)
    } else if lower.contains("kamis") || lower.contains("thursday") {
        Some(Weekday::Thu)
    } else if lower.contains("jumat") || lower.contains("jum'at") || lower.contains("friday") {
        Some(Weekday::Fri)
    } else if lower.contains("sabtu") || lower.contains("saturday") {
        Some(Weekday::Sat)
    } else if lower.contains("minggu") && !lower.contains("minggu ini") || lower.contains("sunday")
    {
        Some(Weekday::Sun)
    } else {
        None
    };

    if let Some(wd) = target_weekday {
        let cur = today.weekday().num_days_from_monday() as i64;
        let tgt = wd.num_days_from_monday() as i64;
        let mut diff = (tgt - cur + 7) % 7;
        if diff == 0 {
            diff = 7;
        }
        return Some(today + Duration::days(diff));
    }

    None
}

fn parse_clock_token(token: &str) -> Option<(u32, u32)> {
    let clean = token.trim().trim_end_matches(|c: char| !c.is_ascii_digit());
    if clean.is_empty() {
        return None;
    }
    let parts: Vec<&str> = clean.split([':', '.']).collect();
    let hour = parts[0].parse::<u32>().ok()?;
    let min = parts
        .get(1)
        .and_then(|m| m.parse::<u32>().ok())
        .unwrap_or(0)
        .min(59);
    if hour < 24 { Some((hour, min)) } else { None }
}

/// Parses start time and optional range duration from phrases like:
/// - "jam 7-9", "jam 7 - 9", "jam 7 sampai 9", "pukul 19.00-21.00", "jam 9", "at 9"
/// Returns `(start_hour, start_min, Option<duration_minutes>)`.
pub fn parse_natural_time_range(lower: &str) -> Option<(u32, u32, Option<i64>)> {
    let is_evening = contains_any(lower, &["sore", "malam", "pm", "evening", "tonight"]);
    let is_afternoon = contains_any(lower, &["siang", "afternoon"]);

    for marker in ["jam ", "pukul ", "at "] {
        if let Some(pos) = lower.find(marker) {
            let tail = lower[pos + marker.len()..].trim_start();
            let start_tok: String = tail
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == ':' || *c == '.')
                .collect();
            let Some((mut sh, sm)) = parse_clock_token(&start_tok) else {
                continue;
            };
            if is_evening && sh < 12 {
                sh += 12;
            } else if is_afternoon && sh >= 1 && sh <= 5 {
                sh += 12;
            }

            let after_start = tail[start_tok.len()..].trim_start();
            let range_sep = [
                "-",
                "–",
                "—",
                "sampai jam ",
                "sampai pukul ",
                "sampai ",
                "hingga jam ",
                "hingga ",
                "s/d ",
                "sd ",
                "ke jam ",
                "ke ",
                "to ",
            ]
            .iter()
            .find(|sep| after_start.starts_with(*sep));

            let duration_opt = if let Some(sep) = range_sep {
                let end_tail = after_start[sep.len()..].trim_start();
                let end_tok: String = end_tail
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == ':' || *c == '.')
                    .collect();
                parse_clock_token(&end_tok).and_then(|(mut eh, em)| {
                    if is_evening && eh < 12 {
                        eh += 12;
                    } else if eh < sh && eh < 12 {
                        eh += 12;
                    }
                    let start_total = i64::from(sh) * 60 + i64::from(sm);
                    let end_total = i64::from(eh) * 60 + i64::from(em);
                    let diff = end_total - start_total;
                    if diff >= 15 && diff <= 720 {
                        Some(diff)
                    } else {
                        None
                    }
                })
            } else {
                None
            };

            return Some((sh, sm, duration_opt));
        }
    }
    None
}

/// Parses hour/minute from phrases like "jam 9", "jam 10:30", "pukul 14.00", "at 9".
pub fn parse_natural_hour_minute(lower: &str) -> Option<(u32, u32)> {
    parse_natural_time_range(lower).map(|(h, m, _)| (h, m))
}

pub fn parse_natural_duration_minutes(lower: &str) -> i64 {
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    for i in 0..tokens.len() {
        if let Ok(n) = tokens[i].parse::<i64>() {
            if let Some(unit) = tokens.get(i + 1) {
                if unit.starts_with("jam") || unit.starts_with("hour") || unit.starts_with("hr") {
                    return (n * 60).clamp(15, 480);
                }
                if unit.starts_with("menit") || unit.starts_with("min") {
                    return n.clamp(15, 480);
                }
            }
        }
    }
    if lower.contains("dua jam") || lower.contains("two hours") {
        return 120;
    }
    if lower.contains("satu jam") || lower.contains("sejam") || lower.contains("one hour") {
        return 60;
    }
    60
}

fn extract_clean_task_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();

    // 1. Strip trailing secondary instruction clauses (e.g. ", dan masukkan ke task juga ya")
    for tail_cut in [
        ", dan masukkan ke task",
        " dan masukkan ke task",
        ", masukkan ke task",
        " masukkan ke task",
        ", sekalian masukkan ke task",
        " sekalian buat task",
        ", dan buat task",
        " dan buat task",
        " dan buatkan task",
        ", lalu masukkan ke task",
        " juga ya",
        " ya!",
        " ya.",
    ] {
        if let Some(idx) = s.to_lowercase().find(tail_cut) {
            if idx >= 4 {
                s = s[..idx].trim().to_string();
            }
        }
    }

    // 2. If the sentence has "... jam X-Y untuk <activity>" (or "buat <activity>"), prefer the activity phrase!
    let lower_now = s.to_lowercase();
    if let Some(last_untuk) = lower_now.rfind(" untuk ") {
        let candidate = s[last_untuk + " untuk ".len()..].trim();
        let cand_lower = candidate.to_lowercase();
        let is_just_time = contains_any(
            &cand_lower,
            &[
                "nanti malam",
                "hari ini",
                "besok",
                "malam ini",
                "jam ",
                "pukul ",
            ],
        ) && candidate.split_whitespace().count() <= 4;
        if !candidate.is_empty() && !is_just_time {
            s = candidate.to_string();
        }
    }

    // 3. Strip leading command prefixes
    let prefixes = [
        "tolong tambahkan jadwal ",
        "tolong tambah jadwal ",
        "tolong buatkan jadwal ",
        "tolong jadwalkan ",
        "tambahkan jadwal ",
        "tambah jadwal ",
        "buatkan jadwal ",
        "buat jadwal ",
        "bikin jadwal ",
        "tambahkan task ",
        "tambah task ",
        "buatkan task ",
        "buat task ",
        "bikin task ",
        "add task ",
        "create task ",
        "jadwalkan ",
        "schedule ",
        "besok aku mau ",
        "hari ini aku mau ",
        "nanti malam aku mau ",
        "aku mau ",
        "remind me to ",
        "ingatkan aku untuk ",
    ];
    let lower = s.to_lowercase();
    for p in prefixes {
        if lower.starts_with(p) {
            s = s[p.len()..].trim().to_string();
            break;
        }
    }

    // 4. Strip trailing time/date qualifiers so task title stays clean
    for cut in [
        " besok",
        " hari ini",
        " nanti malam",
        " malam ini",
        " tomorrow",
        " today",
        " tonight",
        " jam ",
        " pukul ",
        " selama ",
        " at ",
        " for ",
    ] {
        if let Some(idx) = s.to_lowercase().find(cut) {
            if idx >= 4 {
                s = s[..idx].trim().to_string();
            }
        }
    }

    s = s
        .trim_matches(|c: char| c == '.' || c == '!' || c == '?' || c == ',')
        .trim()
        .to_string();
    if let Some(first) = s.chars().next() {
        let mut chars = s.chars();
        chars.next();
        format!("{}{}", first.to_uppercase(), chars.as_str())
    } else {
        "New Task".to_string()
    }
}

/// Multi-turn contextual reference resolver:
/// 1. Checks direct match against active tasks by keywords in current user message.
/// 2. If the message uses an anaphoric/implicit reference ("jadwalkan besok jam 9", "tugas itu", "task tadi"),
///    inspects recent conversation history and recent proposals in this conversation to resolve the task!
/// Returns `(Option<Task>, Option<clarification_message>)`.
pub fn resolve_contextual_task(
    db: &Database,
    current_message: &str,
    history: &[AIMessage],
    conversation_id: Option<&str>,
) -> Result<(Option<Task>, Option<String>), String> {
    let all_tasks = repo::list_all_tasks(db, false)?;
    let lower = current_message.to_lowercase();

    // 1. Direct title match in current message
    let mut direct_matches: Vec<&Task> = all_tasks
        .iter()
        .filter(|t| {
            let tl = t.title.to_lowercase();
            tl.len() >= 3 && lower.contains(&tl)
        })
        .collect();

    if direct_matches.is_empty() {
        // Token overlap matching (e.g. "laporan" matches "Laporan Praktikum", "desain UI" matches "Desain UI Dashboard")
        let stop = [
            "task",
            "tugas",
            "ubah",
            "ganti",
            "deadline",
            "menjadi",
            "jadi",
            "tandai",
            "sebagai",
            "selesai",
            "hapus",
            "delete",
            "jadwalkan",
            "besok",
            "hari",
            "ini",
            "jam",
            "pukul",
            "selama",
            "jumat",
            "senin",
            "selasa",
            "rabu",
            "kamis",
            "sabtu",
            "minggu",
            "yang",
            "itu",
            "tadi",
            "ke",
            "di",
            "untuk",
            "aku",
            "mau",
            "tolong",
        ];
        let keywords: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2 && !stop.contains(w))
            .collect();
        if !keywords.is_empty() {
            direct_matches = all_tasks
                .iter()
                .filter(|t| {
                    let tl = t.title.to_lowercase();
                    keywords.iter().all(|kw| tl.contains(kw))
                })
                .collect();
        }
    }

    if direct_matches.len() == 1 {
        return Ok((Some(direct_matches[0].clone()), None));
    }
    if direct_matches.len() > 1 {
        let names: Vec<String> = direct_matches
            .iter()
            .take(4)
            .map(|t| format!("'{}'", t.title))
            .collect();
        return Ok((
            None,
            Some(format!(
                "Ada beberapa task yang cocok ({}). Task mana yang kamu maksud?",
                names.join(", ")
            )),
        ));
    }

    // 2. Multi-turn conversation history & recent proposals in this conversation
    if let Some(cid) = conversation_id {
        if let Ok(props) = repo::list_ai_proposals(db, None) {
            for prop in props
                .into_iter()
                .filter(|p| p.conversation_id.as_deref() == Some(cid))
                .take(5)
            {
                if let Ok(val) = serde_json::from_str::<Value>(&prop.payload_json) {
                    if let Some(title) = val.get("task_title").and_then(Value::as_str) {
                        if let Some(t) = all_tasks
                            .iter()
                            .find(|t| t.title.eq_ignore_ascii_case(title))
                        {
                            return Ok((Some(t.clone()), None));
                        }
                    }
                }
            }
        }
    }

    for msg in history.iter().rev().skip(1).take(6) {
        let ml = msg.content.to_lowercase();
        if let Some(t) = all_tasks
            .iter()
            .find(|t| t.title.len() >= 3 && ml.contains(&t.title.to_lowercase()))
        {
            return Ok((Some(t.clone()), None));
        }
    }

    // 3. Ambiguous anaphoric reference when multiple tasks exist
    if contains_any(
        &lower,
        &["itu", "tadi", "tersebut", "that task", "the task"],
    ) && all_tasks.len() > 1
    {
        let names: Vec<String> = all_tasks
            .iter()
            .take(5)
            .map(|t| format!("'{}'", t.title))
            .collect();
        return Ok((
            None,
            Some(format!(
                "Referensi task masih ambigu. Task aktif kamu saat ini: {}. Mana yang ingin kamu ubah?",
                names.join(", ")
            )),
        ));
    }

    Ok((None, None))
}

/// Orchestrates intent detection -> bounded context retrieval -> read tool execution / risk-authorized mutation proposal.
/// Integrates directly into AERA's AI Chat pipeline (`build_request_messages` + `Chat.tsx`).
pub fn orchestrate_chat_productivity_turn(
    db: &Database,
    conversation_id: &str,
    history: &[AIMessage],
) -> Result<OrchestrationOutcome, String> {
    let latest_user = history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.as_str())
        .unwrap_or("");

    let intent = detect_productivity_intent(latest_user);
    if intent == ProductivityIntent::None {
        return Ok(OrchestrationOutcome {
            intent,
            context_prompt_block: None,
            executed_results: Vec::new(),
            created_proposal: None,
            clarification_needed: None,
            affected_domains: Vec::new(),
        });
    }

    let lower = latest_user.to_lowercase();
    let mut executed_results = Vec::new();
    let mut affected = BTreeSet::new();
    let mut created_proposal: Option<AIProposal> = None;
    let mut clarification_needed: Option<String> = None;
    let auto_approve_low_risk = load_auto_approve_low_risk(db);
    let default_cal = repo::ensure_default_calendar(db)?;

    match intent {
        ProductivityIntent::ReadTasks => {
            let call = if lower.contains("paling dekat") || lower.contains("deadline") {
                ToolCallRequest {
                    tool_name: "get_upcoming_deadlines".to_string(),
                    arguments: json!({ "limit": 12 }),
                }
            } else if lower.contains("hari ini") || lower.contains("today") {
                ToolCallRequest {
                    tool_name: "list_tasks".to_string(),
                    arguments: json!({ "view": "today", "sort_by": "due_at" }),
                }
            } else if lower.contains("belum selesai") || lower.contains("cari") {
                ToolCallRequest {
                    tool_name: "search_tasks".to_string(),
                    arguments: json!({ "only_incomplete": true, "sort_by": "due_at" }),
                }
            } else {
                ToolCallRequest {
                    tool_name: "list_tasks".to_string(),
                    arguments: json!({ "view": "all", "sort_by": "due_at" }),
                }
            };
            executed_results.push(tools::execute_tool(db, &call));
        }
        ProductivityIntent::ReadCalendar => {
            let call = if lower.contains("minggu") || lower.contains("week") {
                ToolCallRequest {
                    tool_name: "get_weekly_schedule".to_string(),
                    arguments: json!({}),
                }
            } else {
                let target_date = parse_natural_date(&lower).map(|d| {
                    Utc.from_utc_datetime(&d.and_time(NaiveTime::MIN))
                        .to_rfc3339()
                });
                ToolCallRequest {
                    tool_name: "get_daily_schedule".to_string(),
                    arguments: json!({ "date": target_date }),
                }
            };
            executed_results.push(tools::execute_tool(db, &call));
        }
        ProductivityIntent::ReadOverviewOrInsights => {
            executed_results.push(tools::execute_tool(
                db,
                &ToolCallRequest {
                    tool_name: "get_daily_overview".to_string(),
                    arguments: json!({}),
                },
            ));
            executed_results.push(tools::execute_tool(
                db,
                &ToolCallRequest {
                    tool_name: "get_productivity_insights".to_string(),
                    arguments: json!({}),
                },
            ));
        }
        ProductivityIntent::CreateTask => {
            let title = extract_clean_task_title(latest_user);
            let due_at =
                parse_natural_date(&lower).map(|d| local_wall_clock_to_utc(d, 17, 0).to_rfc3339());
            let priority = if lower.contains("urgent") || lower.contains("penting banget") {
                "urgent"
            } else if lower.contains("high") || lower.contains("penting") {
                "high"
            } else {
                "medium"
            };
            let est = if lower.contains("jam") || lower.contains("menit") || lower.contains("hour")
            {
                Some(parse_natural_duration_minutes(&lower))
            } else {
                None
            };

            let action = ProposedToolAction {
                tool_name: "create_task".to_string(),
                arguments: json!({
                    "title": title,
                    "priority": priority,
                    "due_at": due_at,
                    "estimated_minutes": est,
                }),
                risk_level: ToolRiskLevel::LowRiskMutation,
                human_label: format!("Create task '{title}'"),
            };

            if auto_approve_low_risk {
                let res = tools::execute_tool(
                    db,
                    &ToolCallRequest {
                        tool_name: action.tool_name,
                        arguments: action.arguments,
                    },
                );
                for d in &res.affected_domains {
                    affected.insert(d.clone());
                }
                executed_results.push(res);
            } else {
                let preview = ToolProposalPreview {
                    task_title: Some(title.clone()),
                    project_name: None,
                    deadline: due_at,
                    priority: Some(priority.to_string()),
                    calendar_name: None,
                    start_at: None,
                    end_at: None,
                    estimated_minutes: est,
                    task_session_relationship: None,
                    risk_level: ToolRiskLevel::LowRiskMutation,
                    confirmation_required: true,
                    actions: vec![action],
                };
                created_proposal = Some(repo::create_ai_proposal(
                    db,
                    "task_creation",
                    Some(conversation_id),
                    &format!("Buat task: {title}"),
                    "Review detail task sebelum disimpan ke AERA Tasks.",
                    &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                )?);
            }
        }
        ProductivityIntent::UpdateTask => {
            let (resolved, clar) =
                resolve_contextual_task(db, latest_user, history, Some(conversation_id))?;
            if let Some(q) = clar {
                clarification_needed = Some(q);
            } else if let Some(task) = resolved {
                let new_due = parse_natural_date(&lower)
                    .map(|d| local_wall_clock_to_utc(d, 17, 0).to_rfc3339());
                let new_priority = if lower.contains("urgent") {
                    Some("urgent")
                } else if lower.contains("high") || lower.contains("tinggi") {
                    Some("high")
                } else if lower.contains("low") || lower.contains("rendah") {
                    Some("low")
                } else {
                    None
                };
                let action = ProposedToolAction {
                    tool_name: "update_task".to_string(),
                    arguments: json!({
                        "task_id": task.id,
                        "due_at": new_due,
                        "priority": new_priority,
                    }),
                    risk_level: ToolRiskLevel::LowRiskMutation,
                    human_label: format!("Update task '{}'", task.title),
                };
                if auto_approve_low_risk {
                    let res = tools::execute_tool(
                        db,
                        &ToolCallRequest {
                            tool_name: action.tool_name,
                            arguments: action.arguments,
                        },
                    );
                    for d in &res.affected_domains {
                        affected.insert(d.clone());
                    }
                    executed_results.push(res);
                } else {
                    let preview = ToolProposalPreview {
                        task_title: Some(task.title.clone()),
                        project_name: None,
                        deadline: new_due.or(task.due_at),
                        priority: new_priority.map(str::to_string).or(Some(task.priority)),
                        calendar_name: None,
                        start_at: None,
                        end_at: None,
                        estimated_minutes: task.estimated_minutes,
                        task_session_relationship: None,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        confirmation_required: true,
                        actions: vec![action],
                    };
                    created_proposal = Some(repo::create_ai_proposal(
                        db,
                        "task_creation",
                        Some(conversation_id),
                        &format!("Perbarui task: {}", task.title),
                        "Review perubahan task sebelum diterapkan.",
                        &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                    )?);
                }
            } else {
                clarification_needed = Some(
                    "Aku tidak menemukan task yang cocok dengan permintaanmu. Sebutkan judul task yang ingin diubah."
                        .to_string(),
                );
            }
        }
        ProductivityIntent::CompleteTask => {
            let (resolved, clar) =
                resolve_contextual_task(db, latest_user, history, Some(conversation_id))?;
            if let Some(q) = clar {
                clarification_needed = Some(q);
            } else if let Some(task) = resolved {
                let action = ProposedToolAction {
                    tool_name: "complete_task".to_string(),
                    arguments: json!({ "task_id": task.id }),
                    risk_level: ToolRiskLevel::LowRiskMutation,
                    human_label: format!("Mark '{}' as done", task.title),
                };
                if auto_approve_low_risk {
                    let res = tools::execute_tool(
                        db,
                        &ToolCallRequest {
                            tool_name: action.tool_name,
                            arguments: action.arguments,
                        },
                    );
                    for d in &res.affected_domains {
                        affected.insert(d.clone());
                    }
                    executed_results.push(res);
                } else {
                    let preview = ToolProposalPreview {
                        task_title: Some(task.title.clone()),
                        project_name: None,
                        deadline: task.due_at,
                        priority: Some(task.priority),
                        calendar_name: None,
                        start_at: None,
                        end_at: None,
                        estimated_minutes: task.estimated_minutes,
                        task_session_relationship: None,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        confirmation_required: true,
                        actions: vec![action],
                    };
                    created_proposal = Some(repo::create_ai_proposal(
                        db,
                        "task_creation",
                        Some(conversation_id),
                        &format!("Tandai selesai: {}", task.title),
                        "Konfirmasi untuk menandai task ini sebagai Done.",
                        &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                    )?);
                }
            } else {
                clarification_needed = Some(
                    "Task mana yang ingin kamu tandai selesai? Sebutkan judul task-nya."
                        .to_string(),
                );
            }
        }
        ProductivityIntent::DeleteTask => {
            // HIGH-RISK: ALWAYS requires explicit user confirmation!
            let (resolved, clar) =
                resolve_contextual_task(db, latest_user, history, Some(conversation_id))?;
            if let Some(q) = clar {
                clarification_needed = Some(q);
            } else if let Some(task) = resolved {
                let action = ProposedToolAction {
                    tool_name: "delete_task".to_string(),
                    arguments: json!({ "task_id": task.id }),
                    risk_level: ToolRiskLevel::HighRiskDestructive,
                    human_label: format!("Permanently delete task '{}'", task.title),
                };
                let preview = ToolProposalPreview {
                    task_title: Some(task.title.clone()),
                    project_name: None,
                    deadline: task.due_at,
                    priority: Some(task.priority),
                    calendar_name: None,
                    start_at: None,
                    end_at: None,
                    estimated_minutes: task.estimated_minutes,
                    task_session_relationship: None,
                    risk_level: ToolRiskLevel::HighRiskDestructive,
                    confirmation_required: true,
                    actions: vec![action],
                };
                created_proposal = Some(repo::create_ai_proposal(
                    db,
                    "task_creation",
                    Some(conversation_id),
                    &format!("Konfirmasi hapus task: {}", task.title),
                    "Tindakan destruktif: menghapus task ini beserta subtasks-nya secara permanen.",
                    &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                )?);
            } else {
                clarification_needed = Some(
                    "Aku perlu memastikan task mana yang akan dihapus. Sebutkan judul task secara spesifik."
                        .to_string(),
                );
            }
        }
        ProductivityIntent::ScheduleTaskSession | ProductivityIntent::CompoundTaskAndSession => {
            // CALENDAR MUTATION: ALWAYS proposes and requires explicit approval!
            let (resolved, clar) =
                resolve_contextual_task(db, latest_user, history, Some(conversation_id))?;
            if let Some(q) = clar {
                clarification_needed = Some(q);
            } else {
                let target_date = parse_natural_date(&lower)
                    .unwrap_or_else(|| Local::now().date_naive() + Duration::days(1));
                let (hour, min, range_duration) =
                    parse_natural_time_range(&lower).unwrap_or((9, 0, None));
                let duration_mins =
                    range_duration.unwrap_or_else(|| parse_natural_duration_minutes(&lower));
                let start_dt = local_wall_clock_to_utc(target_date, hour, min);
                let end_dt = start_dt + Duration::minutes(duration_mins);

                if let Some(existing_task) = resolved {
                    // Contextual multi-turn match: schedule session linked to existing task (no duplicate task!)
                    let action = ProposedToolAction {
                        tool_name: "create_task_session".to_string(),
                        arguments: json!({
                            "task_id": existing_task.id,
                            "calendar_id": default_cal.id,
                            "title": format!("Work on: {}", existing_task.title),
                            "start_at": start_dt.to_rfc3339(),
                            "end_at": end_dt.to_rfc3339(),
                            "timezone": "UTC",
                        }),
                        risk_level: ToolRiskLevel::CalendarMutation,
                        human_label: format!("Schedule session for '{}'", existing_task.title),
                    };
                    let preview = ToolProposalPreview {
                        task_title: Some(existing_task.title.clone()),
                        project_name: None,
                        deadline: existing_task.due_at,
                        priority: Some(existing_task.priority),
                        calendar_name: Some(default_cal.name.clone()),
                        start_at: Some(start_dt.to_rfc3339()),
                        end_at: Some(end_dt.to_rfc3339()),
                        estimated_minutes: Some(duration_mins),
                        task_session_relationship: Some(format!(
                            "Linked to existing task '{}' (completing session does not auto-complete task)",
                            existing_task.title
                        )),
                        risk_level: ToolRiskLevel::CalendarMutation,
                        confirmation_required: true,
                        actions: vec![action],
                    };
                    created_proposal = Some(repo::create_ai_proposal(
                        db,
                        "schedule_plan",
                        Some(conversation_id),
                        &format!("Jadwalkan sesi: {}", existing_task.title),
                        &format!(
                            "Jadwalkan sesi belajar/kerja {} menit di kalender {}.",
                            duration_mins, default_cal.name
                        ),
                        &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                    )?);
                } else {
                    // Compound: create new task + schedule work session linked to it
                    let title = extract_clean_task_title(latest_user);
                    let create_action = ProposedToolAction {
                        tool_name: "create_task".to_string(),
                        arguments: json!({
                            "title": title,
                            "priority": "medium",
                            "due_at": end_dt.to_rfc3339(),
                            "estimated_minutes": duration_mins,
                        }),
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        human_label: format!("Create task '{title}'"),
                    };
                    let session_action = ProposedToolAction {
                        tool_name: "create_task_session".to_string(),
                        arguments: json!({
                            "task_id": CREATED_TASK_ID_PLACEHOLDER,
                            "calendar_id": default_cal.id,
                            "title": format!("Work on: {title}"),
                            "start_at": start_dt.to_rfc3339(),
                            "end_at": end_dt.to_rfc3339(),
                            "timezone": "UTC",
                        }),
                        risk_level: ToolRiskLevel::CalendarMutation,
                        human_label: format!("Schedule {duration_mins}m calendar session"),
                    };
                    let preview = ToolProposalPreview {
                        task_title: Some(title.clone()),
                        project_name: None,
                        deadline: Some(end_dt.to_rfc3339()),
                        priority: Some("medium".to_string()),
                        calendar_name: Some(default_cal.name.clone()),
                        start_at: Some(start_dt.to_rfc3339()),
                        end_at: Some(end_dt.to_rfc3339()),
                        estimated_minutes: Some(duration_mins),
                        task_session_relationship: Some(
                            "Creates task + linked calendar work session".to_string(),
                        ),
                        risk_level: ToolRiskLevel::CalendarMutation,
                        confirmation_required: true,
                        actions: vec![create_action, session_action],
                    };
                    created_proposal = Some(repo::create_ai_proposal(
                        db,
                        "schedule_plan",
                        Some(conversation_id),
                        &format!("Buat task & jadwalkan: {title}"),
                        &format!(
                            "Membuat task '{title}' dan menjadwalkan sesi {duration_mins} menit di kalender {}.",
                            default_cal.name
                        ),
                        &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                    )?);
                }
            }
        }
        ProductivityIntent::RescheduleSessionOrEvent => {
            let sessions = calendar::list_task_sessions(db, None)?;
            let matched = sessions.into_iter().find(|s| {
                lower.contains(&s.title.to_lowercase())
                    || s.title
                        .to_lowercase()
                        .split_whitespace()
                        .any(|w| w.len() >= 4 && lower.contains(w))
            });
            if let Some(sess) = matched {
                let orig_start =
                    tasks::parse_rfc3339_utc(&sess.start_at).unwrap_or_else(|_| Utc::now());
                let target_date = parse_natural_date(&lower)
                    .unwrap_or_else(|| orig_start.with_timezone(&Local).date_naive());
                let (hour, min) = parse_natural_hour_minute(&lower).unwrap_or((10, 0));
                let new_start = local_wall_clock_to_utc(target_date, hour, min);
                let new_end = new_start + Duration::minutes(sess.planned_minutes);
                let action = ProposedToolAction {
                    tool_name: "update_task_session".to_string(),
                    arguments: json!({
                        "session_id": sess.id,
                        "start_at": new_start.to_rfc3339(),
                        "end_at": new_end.to_rfc3339(),
                    }),
                    risk_level: ToolRiskLevel::CalendarMutation,
                    human_label: format!("Reschedule session '{}'", sess.title),
                };
                let preview = ToolProposalPreview {
                    task_title: Some(sess.title.clone()),
                    project_name: None,
                    deadline: None,
                    priority: None,
                    calendar_name: Some(default_cal.name.clone()),
                    start_at: Some(new_start.to_rfc3339()),
                    end_at: Some(new_end.to_rfc3339()),
                    estimated_minutes: Some(sess.planned_minutes),
                    task_session_relationship: Some(
                        "Reschedules calendar session only (parent task status unchanged)"
                            .to_string(),
                    ),
                    risk_level: ToolRiskLevel::CalendarMutation,
                    confirmation_required: true,
                    actions: vec![action],
                };
                created_proposal = Some(repo::create_ai_proposal(
                    db,
                    "reschedule",
                    Some(conversation_id),
                    &format!("Pindahkan sesi: {}", sess.title),
                    "Konfirmasi pemindahan jadwal sesi di kalender.",
                    &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                )?);
            } else {
                clarification_needed = Some(
                    "Sesi atau event mana yang ingin kamu pindahkan? Sebutkan nama sesinya."
                        .to_string(),
                );
            }
        }
        ProductivityIntent::DeleteEvent => {
            let events = repo::list_raw_events(db, None, false)?;
            let matched = events
                .into_iter()
                .find(|e| lower.contains(&e.title.to_lowercase()));
            if let Some(ev) = matched {
                let action = ProposedToolAction {
                    tool_name: "delete_calendar_event".to_string(),
                    arguments: json!({ "event_id": ev.id }),
                    risk_level: ToolRiskLevel::HighRiskDestructive,
                    human_label: format!("Permanently delete event '{}'", ev.title),
                };
                let preview = ToolProposalPreview {
                    task_title: Some(ev.title.clone()),
                    project_name: None,
                    deadline: None,
                    priority: None,
                    calendar_name: ev.calendar_name,
                    start_at: Some(ev.start_at),
                    end_at: Some(ev.end_at),
                    estimated_minutes: None,
                    task_session_relationship: None,
                    risk_level: ToolRiskLevel::HighRiskDestructive,
                    confirmation_required: true,
                    actions: vec![action],
                };
                created_proposal = Some(repo::create_ai_proposal(
                    db,
                    "reschedule",
                    Some(conversation_id),
                    &format!("Konfirmasi hapus event: {}", ev.title),
                    "Tindakan destruktif: menghapus event kalender secara permanen.",
                    &serde_json::to_string(&preview).map_err(|e| e.to_string())?,
                )?);
            } else {
                clarification_needed = Some(
                    "Event kalender mana yang ingin dihapus? Sebutkan judul event-nya.".to_string(),
                );
            }
        }
        ProductivityIntent::None => {}
    }

    // Enforce bounded tool call limit
    executed_results.truncate(MAX_TOOL_CALLS_PER_TURN);

    // Build concise, factual, token-budgeted context block for the AI model
    let mut block = String::from(
        "AERA Productivity Tool Context (VERIFIED FROM LOCAL SQLITE — NEVER FABRICATE TASKS OR EVENTS):\n",
    );
    block.push_str(&format!(
        "Current Local time: {} | UTC time: {}\n",
        Local::now().to_rfc3339(),
        Utc::now().to_rfc3339()
    ));

    if !executed_results.is_empty() {
        block.push_str("Executed Read/Verified Tool Results:\n");
        for res in &executed_results {
            let compact = truncate_json_for_prompt(&res.data, 2400);
            block.push_str(&format!(
                "- Tool `{}` (ok={}): {} | data={}\n",
                res.tool_name, res.ok, res.summary, compact
            ));
        }
        block.push_str(
            "Present these verified facts clearly using clean Markdown lists or tables (never long walls of text). If the list is empty, state honestly that there are currently no matching items.\n",
        );
    }

    if let Some(prop) = &created_proposal {
        block.push_str(&format!(
            "Pending User Approval Proposal Created (NOT YET APPLIED): id={}, title=\"{}\", summary=\"{}\", payload={}\n",
            prop.id,
            prop.title,
            prop.summary,
            truncate_str(&prop.payload_json, 1200)
        ));
        block.push_str(
            "CRITICAL: Do NOT claim the change is already applied! Clearly tell the user what you propose to do and invite them to click Approve or Reject on the proposal card shown in chat.\n",
        );
    }

    if let Some(clar) = &clarification_needed {
        block.push_str(&format!(
            "Clarification Required (NO ACTION TAKEN): {clar}\nAsk the user politely to clarify.\n"
        ));
    }

    Ok(OrchestrationOutcome {
        intent,
        context_prompt_block: Some(block),
        executed_results,
        created_proposal,
        clarification_needed,
        affected_domains: affected.into_iter().collect(),
    })
}

/// Executes a pending `ToolProposalPreview` stored in `ai_proposals` ONLY after explicit user approval.
/// Chains `$CREATED_TASK_ID` cleanly for compound task + session proposals and verifies every tool result.
pub fn approve_and_execute_tool_proposal(
    db: &Database,
    proposal_id: &str,
) -> Result<ProposalExecutionOutcome, String> {
    let proposal = repo::get_ai_proposal(db, proposal_id)?
        .ok_or_else(|| format!("Proposal '{proposal_id}' not found."))?;
    if proposal.status != "pending" {
        return Err(format!(
            "Proposal '{proposal_id}' is already '{}'.",
            proposal.status
        ));
    }

    let preview: ToolProposalPreview = serde_json::from_str(&proposal.payload_json)
        .map_err(|e| format!("Proposal is not a structured tool action payload: {e}"))?;

    if preview.actions.len() > MAX_TOOL_CALLS_PER_TURN {
        return Err("Proposal exceeds maximum allowed tool calls per approval.".to_string());
    }

    let mut results = Vec::new();
    let mut domains = BTreeSet::new();
    let mut last_created_task_id: Option<String> = None;

    for action in &preview.actions {
        let mut args = action.arguments.clone();
        if let Some(obj) = args.as_object_mut() {
            if obj.get("task_id").and_then(Value::as_str) == Some(CREATED_TASK_ID_PLACEHOLDER) {
                if let Some(tid) = &last_created_task_id {
                    obj.insert("task_id".to_string(), Value::String(tid.clone()));
                }
            }
        }

        let res = tools::execute_tool(
            db,
            &ToolCallRequest {
                tool_name: action.tool_name.clone(),
                arguments: args,
            },
        );

        if res.ok && res.tool_name == "create_task" {
            if let Some(tid) = res
                .data
                .get("task")
                .and_then(|t| t.get("id"))
                .and_then(Value::as_str)
            {
                last_created_task_id = Some(tid.to_string());
            }
        }
        for d in &res.affected_domains {
            domains.insert(d.clone());
        }
        let failed = !res.ok;
        results.push(res);
        if failed {
            let result_json = serde_json::to_string(&results).unwrap_or_default();
            let updated =
                repo::update_ai_proposal(db, proposal_id, "failed", None, Some(&result_json))?;
            return Ok(ProposalExecutionOutcome {
                proposal: updated,
                summary: results
                    .last()
                    .map(|r| r.summary.clone())
                    .unwrap_or_else(|| "Execution failed.".to_string()),
                results,
                affected_domains: domains.into_iter().collect(),
            });
        }
    }

    let summary = results
        .iter()
        .map(|r| r.summary.clone())
        .collect::<Vec<_>>()
        .join(" ");
    let result_json = serde_json::to_string(&results).unwrap_or_default();
    let updated = repo::update_ai_proposal(db, proposal_id, "applied", None, Some(&result_json))?;

    Ok(ProposalExecutionOutcome {
        proposal: updated,
        results,
        affected_domains: domains.into_iter().collect(),
        summary,
    })
}

fn truncate_json_for_prompt(val: &Value, max_chars: usize) -> String {
    let raw = serde_json::to_string(val).unwrap_or_else(|_| "null".to_string());
    truncate_str(&raw, max_chars)
}

fn truncate_str(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        raw.to_string()
    } else {
        let clipped: String = raw.chars().take(max_chars).collect();
        format!("{clipped}...(truncated)")
    }
}
