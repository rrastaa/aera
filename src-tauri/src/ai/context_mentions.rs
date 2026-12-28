use chrono::{Duration, Local};
use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::database::repositories::{
    conversation as conversation_repo,
    files::{self as file_repo, FileFilter},
    memory as memory_repo, message as message_repo,
    productivity as prod_repo,
    quiz as quiz_repo,
};
use crate::productivity::{
    calendar,
    models::{NoteFilter, TaskFilter},
    tasks,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextRef {
    pub kind: String, // "task" | "note" | "file" | "schedule" | "conversation" | "quiz" | "memory" | "smart"
    pub id: String,
    #[serde(default)]
    pub filter: Option<String>,
    pub label: String,
    #[serde(default)]
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextMentionSuggestion {
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub filter: Option<String>,
    pub label: String,
    pub subtitle: String,
    pub badge: String,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= max_chars {
            out.push_str("…");
            break;
        }
        out.push(ch);
    }
    out
}

fn matches_query(haystack: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&q)
}

fn smart_filter_suggestions(kind_filter: Option<&str>, query: &str) -> Vec<ContextMentionSuggestion> {
    let all_smart = [
        ContextMentionSuggestion {
            kind: "smart".to_string(),
            id: "daily".to_string(),
            filter: Some("daily".to_string()),
            label: "Daily Briefing".to_string(),
            subtitle: "Today's tasks, schedule & recent notes".to_string(),
            badge: "/daily".to_string(),
        },
        ContextMentionSuggestion {
            kind: "task".to_string(),
            id: "smart:today".to_string(),
            filter: Some("today".to_string()),
            label: "Today's Tasks".to_string(),
            subtitle: "Active & due-today tasks".to_string(),
            badge: "/t-today".to_string(),
        },
        ContextMentionSuggestion {
            kind: "task".to_string(),
            id: "smart:overdue".to_string(),
            filter: Some("overdue".to_string()),
            label: "Overdue Tasks".to_string(),
            subtitle: "Tasks past due date".to_string(),
            badge: "/t-overdue".to_string(),
        },
        ContextMentionSuggestion {
            kind: "task".to_string(),
            id: "smart:active".to_string(),
            filter: Some("active".to_string()),
            label: "All Active Tasks".to_string(),
            subtitle: "Up to 20 active tasks".to_string(),
            badge: "/t-active".to_string(),
        },
        ContextMentionSuggestion {
            kind: "note".to_string(),
            id: "smart:recent".to_string(),
            filter: Some("recent".to_string()),
            label: "Recent Notes".to_string(),
            subtitle: "Latest 8 updated notes".to_string(),
            badge: "/n-recent".to_string(),
        },
        ContextMentionSuggestion {
            kind: "note".to_string(),
            id: "smart:pinned".to_string(),
            filter: Some("pinned".to_string()),
            label: "Pinned Notes".to_string(),
            subtitle: "All pinned notes".to_string(),
            badge: "/n-pinned".to_string(),
        },
        ContextMentionSuggestion {
            kind: "schedule".to_string(),
            id: "smart:today".to_string(),
            filter: Some("today".to_string()),
            label: "Today's Schedule".to_string(),
            subtitle: "Calendar events for today".to_string(),
            badge: "/s-today".to_string(),
        },
        ContextMentionSuggestion {
            kind: "schedule".to_string(),
            id: "smart:week".to_string(),
            filter: Some("week".to_string()),
            label: "This Week's Schedule".to_string(),
            subtitle: "Events for the next 7 days".to_string(),
            badge: "/s-week".to_string(),
        },
    ];

    all_smart
        .into_iter()
        .filter(|item| {
            if let Some(kf) = kind_filter {
                if item.kind != kf && !(kf == "smart" && item.kind == "smart") {
                    return false;
                }
            }
            matches_query(&format!("{} {} {}", item.label, item.subtitle, item.badge), query)
        })
        .collect()
}

pub fn search_mentions(
    db: &Database,
    query: &str,
    kind_filter: Option<&str>,
) -> Result<Vec<ContextMentionSuggestion>, String> {
    let kf = kind_filter.map(str::trim).filter(|s| !s.is_empty());
    let mut results = smart_filter_suggestions(kf, query);

    let include = |k: &str| kf.is_none() || kf == Some(k);
    let per_cat_limit = if kf.is_some() { 15 } else { 5 };

    if include("task") {
        if let Ok(all_tasks) = tasks::list_tasks(db, TaskFilter::default()) {
            let mut count = 0usize;
            for t in all_tasks {
                if t.archived {
                    continue;
                }
                if matches_query(&format!("{} {}", t.title, t.description.as_deref().unwrap_or("")), query) {
                    let due = t.due_at.as_deref().map(|d| format!(" · due {d}")).unwrap_or_default();
                    results.push(ContextMentionSuggestion {
                        kind: "task".to_string(),
                        id: t.id,
                        filter: None,
                        label: t.title,
                        subtitle: format!("{} · {}{}", t.status, t.priority, due),
                        badge: "Task".to_string(),
                    });
                    count += 1;
                    if count >= per_cat_limit {
                        break;
                    }
                }
            }
        }
    }

    if include("note") {
        if let Ok(notes) = prod_repo::list_notes(
            db,
            &NoteFilter {
                search: if query.trim().is_empty() {
                    None
                } else {
                    Some(query.trim().to_string())
                },
                project_id: None,
                only_pinned: None,
                include_archived: Some(false),
            },
        ) {
            for n in notes.into_iter().take(per_cat_limit) {
                let preview = truncate_chars(n.content.replace('\n', " ").trim(), 64);
                results.push(ContextMentionSuggestion {
                    kind: "note".to_string(),
                    id: n.id,
                    filter: None,
                    label: n.title,
                    subtitle: if preview.is_empty() {
                        "Empty note".to_string()
                    } else {
                        preview
                    },
                    badge: if n.is_pinned { "Pinned Note" } else { "Note" }.to_string(),
                });
            }
        }
    }

    if include("file") {
        if let Ok(files) = file_repo::list_files(
            db,
            &FileFilter {
                search: if query.trim().is_empty() {
                    None
                } else {
                    Some(query.trim().to_string())
                },
                ..Default::default()
            },
        ) {
            for f in files.into_iter().take(per_cat_limit) {
                results.push(ContextMentionSuggestion {
                    kind: "file".to_string(),
                    id: f.id,
                    filter: None,
                    label: f.display_name,
                    subtitle: format!("{} · {} bytes", f.extension.to_uppercase(), f.size_bytes),
                    badge: "File".to_string(),
                });
            }
        }
    }

    if include("schedule") {
        let now = Local::now();
        let start = (now - Duration::days(1)).format("%Y-%m-%dT00:00:00").to_string();
        let end = (now + Duration::days(14)).format("%Y-%m-%dT23:59:59").to_string();
        if let Ok(events) = calendar::list_events_in_range(db, &start, &end, None, None, false) {
            let mut count = 0usize;
            for ev in events {
                if matches_query(&format!("{} {}", ev.title, ev.location.as_deref().unwrap_or("")), query) {
                    results.push(ContextMentionSuggestion {
                        kind: "schedule".to_string(),
                        id: ev.id,
                        filter: None,
                        label: ev.title,
                        subtitle: format!("{} → {}", ev.start_at, ev.end_at),
                        badge: "Event".to_string(),
                    });
                    count += 1;
                    if count >= per_cat_limit {
                        break;
                    }
                }
            }
        }
    }

    if include("conversation") {
        if let Ok(convs) = conversation_repo::list(db) {
            let mut count = 0usize;
            for c in convs {
                if matches_query(&c.title, query) {
                    results.push(ContextMentionSuggestion {
                        kind: "conversation".to_string(),
                        id: c.id,
                        filter: None,
                        label: c.title,
                        subtitle: format!("Updated {}", c.updated_at),
                        badge: "Chat".to_string(),
                    });
                    count += 1;
                    if count >= per_cat_limit {
                        break;
                    }
                }
            }
        }
    }

    if include("quiz") {
        if let Ok(quizzes) = quiz_repo::list_quiz_sets(db) {
            let mut count = 0usize;
            for q in quizzes {
                if matches_query(&format!("{} {}", q.title, q.source_summary), query) {
                    let score_info = if q.play_count > 0 {
                        format!("Best: {:.0}%", q.best_accuracy)
                    } else {
                        "Not played yet".to_string()
                    };
                    results.push(ContextMentionSuggestion {
                        kind: "quiz".to_string(),
                        id: q.id,
                        filter: None,
                        label: q.title,
                        subtitle: format!("{} · {}", q.difficulty, score_info),
                        badge: "Quiz".to_string(),
                    });
                    count += 1;
                    if count >= per_cat_limit {
                        break;
                    }
                }
            }
        }
    }

    if include("memory") {
        if let Ok(memories) = memory_repo::list(db, None, Some(100)) {
            let mut count = 0usize;
            for m in memories {
                if matches_query(&format!("{} {}", m.content, m.category.as_str()), query) {
                    results.push(ContextMentionSuggestion {
                        kind: "memory".to_string(),
                        id: m.id,
                        filter: None,
                        label: truncate_chars(&m.content, 52),
                        subtitle: format!("Category: {}", m.category.as_str()),
                        badge: "Memory".to_string(),
                    });
                    count += 1;
                    if count >= per_cat_limit {
                        break;
                    }
                }
            }
        }
    }

    Ok(results)
}

fn format_task_block(t: &crate::productivity::models::Task) -> String {
    let mut out = format!(
        "- Task [id: {}]: **{}** | status: {} | priority: {}",
        t.id, t.title, t.status, t.priority
    );
    if let Some(due) = t.due_at.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!(" | due: {due}"));
    }
    if let Some(desc) = t.description.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("\n  Description: {}", truncate_chars(desc.trim(), 1200)));
    }
    if !t.subtasks.is_empty() {
        out.push_str("\n  Subtasks:");
        for st in t.subtasks.iter().take(20) {
            let mark = if st.completed { "x" } else { " " };
            out.push_str(&format!("\n    [{mark}] {}", st.title));
        }
    }
    out
}

fn resolve_single_ref(db: &Database, r: &ContextRef, extra_file_ids: &mut Vec<String>) -> String {
    let today_str = Local::now().format("%Y-%m-%d").to_string();

    match (r.kind.as_str(), r.filter.as_deref()) {
        ("smart", Some("daily")) => {
            let mut parts = vec![format!("### Daily Briefing ({today_str})")];
            if let Ok(all_tasks) = tasks::list_tasks(db, TaskFilter::default()) {
                let active: Vec<_> = all_tasks
                    .into_iter()
                    .filter(|t| !t.archived && t.status != "done" && t.status != "completed")
                    .take(15)
                    .collect();
                parts.push(format!("#### Active Tasks ({}):", active.len()));
                for t in active {
                    parts.push(format_task_block(&t));
                }
            }
            let start = format!("{today_str}T00:00:00");
            let end = format!("{today_str}T23:59:59");
            if let Ok(events) = calendar::list_events_in_range(db, &start, &end, None, None, false) {
                parts.push(format!("#### Today's Schedule ({}):", events.len()));
                for ev in events.into_iter().take(15) {
                    parts.push(format!("- {} ({} → {})", ev.title, ev.start_at, ev.end_at));
                }
            }
            if let Ok(notes) = prod_repo::list_notes(db, &NoteFilter { include_archived: Some(false), ..Default::default() }) {
                parts.push("#### Recent Notes:".to_string());
                for n in notes.into_iter().take(5) {
                    parts.push(format!("- Note [id: {}] **{}**: {}", n.id, n.title, truncate_chars(&n.content, 400)));
                }
            }
            parts.join("\n")
        }
        ("task", Some(filter_name)) => {
            let all_tasks = tasks::list_tasks(db, TaskFilter::default()).unwrap_or_default();
            let filtered: Vec<_> = all_tasks
                .into_iter()
                .filter(|t| {
                    if t.archived || t.status == "done" || t.status == "completed" {
                        return false;
                    }
                    match filter_name {
                        "today" => t.due_at.as_deref().is_some_and(|d| d.starts_with(&today_str)) || t.status == "in_progress",
                        "overdue" => t.due_at.as_deref().is_some_and(|d| d < today_str.as_str()),
                        _ => true,
                    }
                })
                .take(20)
                .collect();
            if filtered.is_empty() {
                format!("### Tasks ({filter_name}): None found.")
            } else {
                let mut lines = vec![format!("### Tasks ({filter_name}, {} items):", filtered.len())];
                for t in filtered {
                    lines.push(format_task_block(&t));
                }
                lines.join("\n")
            }
        }
        ("task", None) => match tasks::get_task(db, &r.id) {
            Ok(Some(t)) => format_task_block(&t),
            _ => format!("- Task [id: {}] ({}) was not found.", r.id, r.label),
        },
        ("note", Some(filter_name)) => {
            let notes = prod_repo::list_notes(
                db,
                &NoteFilter {
                    only_pinned: if filter_name == "pinned" { Some(true) } else { None },
                    include_archived: Some(false),
                    ..Default::default()
                },
            )
            .unwrap_or_default();
            let mut lines = vec![format!("### Notes ({filter_name}):")];
            for n in notes.into_iter().take(8) {
                lines.push(format!(
                    "- Note [id: {}] **{}** (pinned: {}):\n{}",
                    n.id,
                    n.title,
                    n.is_pinned,
                    truncate_chars(&n.content, 1500)
                ));
            }
            lines.join("\n")
        }
        ("note", None) => {
            let notes = prod_repo::list_notes(
                db,
                &NoteFilter {
                    include_archived: Some(true),
                    ..Default::default()
                },
            )
            .unwrap_or_default();
            if let Some(n) = notes.into_iter().find(|n| n.id == r.id) {
                format!(
                    "### Note [id: {}]: **{}**\n{}",
                    n.id,
                    n.title,
                    truncate_chars(&n.content, 8000)
                )
            } else {
                format!("- Note [id: {}] ({}) was not found.", r.id, r.label)
            }
        }
        ("file", _) => {
            if !extra_file_ids.iter().any(|id| id == &r.id) {
                extra_file_ids.push(r.id.clone());
            }
            format!("- File [id: {}]: **{}** (attached to this request)", r.id, r.label)
        }
        ("schedule", Some(filter_name)) => {
            let now = Local::now();
            let start = now.format("%Y-%m-%dT00:00:00").to_string();
            let days = if filter_name == "week" { 7 } else { 0 };
            let end = (now + Duration::days(days)).format("%Y-%m-%dT23:59:59").to_string();
            let events = calendar::list_events_in_range(db, &start, &end, None, None, false).unwrap_or_default();
            if events.is_empty() {
                format!("### Schedule ({filter_name}): No events scheduled.")
            } else {
                let mut lines = vec![format!("### Schedule ({filter_name}, {} events):", events.len())];
                for ev in events.into_iter().take(25) {
                    let loc = ev.location.as_deref().filter(|s| !s.is_empty()).map(|l| format!(" @ {l}")).unwrap_or_default();
                    lines.push(format!("- **{}** ({} → {}){loc}", ev.title, ev.start_at, ev.end_at));
                }
                lines.join("\n")
            }
        }
        ("schedule", None) => {
            let now = Local::now();
            let start = (now - Duration::days(30)).format("%Y-%m-%dT00:00:00").to_string();
            let end = (now + Duration::days(90)).format("%Y-%m-%dT23:59:59").to_string();
            let events = calendar::list_events_in_range(db, &start, &end, None, None, false).unwrap_or_default();
            if let Some(ev) = events.into_iter().find(|e| e.id == r.id) {
                format!(
                    "- Event [id: {}]: **{}** | {} → {} | location: {}",
                    ev.id,
                    ev.title,
                    ev.start_at,
                    ev.end_at,
                    ev.location.as_deref().unwrap_or("none")
                )
            } else {
                format!("- Event [id: {}] ({}) was not found.", r.id, r.label)
            }
        }
        ("conversation", _) => {
            if let Ok(msgs) = message_repo::list(db, r.id.clone()) {
                let total = msgs.len();
                let tail: Vec<_> = msgs.into_iter().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
                let mut lines = vec![format!("### Referenced Conversation '{}' ({total} messages, showing last {}):", r.label, tail.len())];
                for m in tail {
                    lines.push(format!("[{}]: {}", m.role, truncate_chars(&m.content, 600)));
                }
                lines.join("\n")
            } else {
                format!("- Conversation [id: {}] ({}) could not be loaded (possibly locked).", r.id, r.label)
            }
        }
        ("quiz", _) => {
            if let Ok(Some(q)) = quiz_repo::get_quiz_set(db, &r.id) {
                let mut lines = vec![format!(
                    "### Quiz Set [id: {}]: **{}** (difficulty: {}, best_accuracy: {:.0}%, plays: {})\nSummary: {}",
                    q.id, q.title, q.difficulty, q.best_accuracy, q.play_count, q.source_summary
                )];
                for (idx, item) in q.questions.iter().take(15).enumerate() {
                    lines.push(format!(
                        "{}. {} (Options: {} | Answer index: {} | Explanation: {})",
                        idx + 1,
                        item.question,
                        item.options.join(" / "),
                        item.correct_index,
                        truncate_chars(&item.explanation, 240)
                    ));
                }
                lines.join("\n")
            } else {
                format!("- Quiz [id: {}] ({}) was not found.", r.id, r.label)
            }
        }
        ("memory", _) => {
            let memories = memory_repo::list(db, None, Some(200)).unwrap_or_default();
            if let Some(m) = memories.into_iter().find(|m| m.id == r.id) {
                format!("- Memory [category: {}]: {}", m.category.as_str(), m.content)
            } else {
                format!("- Memory [id: {}] ({}) was not found.", r.id, r.label)
            }
        }
        _ => format!("- Reference ({}): {}", r.kind, r.label),
    }
}

pub fn preview_context_ref(db: &Database, r: &ContextRef) -> Result<String, String> {
    let mut ignored_files = Vec::new();
    Ok(truncate_chars(&resolve_single_ref(db, r, &mut ignored_files), 1400))
}

pub fn resolve_context_refs_for_prompt(
    db: &Database,
    refs: &[ContextRef],
) -> (String, Vec<String>) {
    if refs.is_empty() {
        return (String::new(), Vec::new());
    }
    let mut extra_file_ids = Vec::new();
    let mut sections = Vec::with_capacity(refs.len());
    for r in refs {
        sections.push(resolve_single_ref(db, r, &mut extra_file_ids));
    }
    let block = format!(
        "<context_references>\nThe user explicitly attached the following workspace references for you to read and use:\n\n{}\n</context_references>",
        sections.join("\n\n")
    );
    (block, extra_file_ids)
}
