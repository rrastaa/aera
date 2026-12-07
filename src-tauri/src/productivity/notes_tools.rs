use serde_json::{Value, json};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::productivity::models::{
    CreateNoteInput, CreateTaskInput, NoteFilter, Task, UpdateNoteInput,
};
use crate::productivity::tasks;
use crate::productivity::tools::{ToolCallRequest, ToolExecutionResult, ToolRiskLevel};

pub fn is_note_tool_name(name: &str) -> bool {
    matches!(
        name,
        "list_notes" | "create_note" | "update_note" | "delete_note"
    )
}

/// Converts a saved note into a real AERA Task (preserving title, content, and linked project).
pub fn convert_note_to_task(
    db: &Database,
    note_id: &str,
    priority: Option<String>,
) -> Result<Task, String> {
    let note =
        repo::get_note(db, note_id)?.ok_or_else(|| format!("Note '{note_id}' not found."))?;
    let desc = note.content.trim().to_string();
    tasks::create_task(
        db,
        CreateTaskInput {
            title: note.title,
            description: (!desc.is_empty()).then_some(desc),
            status: Some("todo".to_string()),
            priority: Some(priority.unwrap_or_else(|| "medium".to_string())),
            project_id: note.project_id,
            due_at: None,
            start_at: None,
            estimated_minutes: None,
            actual_minutes: None,
            category: Some("note".to_string()),
            reminder_at: None,
            recurrence_rule: None,
            recurrence_timezone: None,
            subtasks: None,
        },
    )
}

/// Executes an AI-directed Notes tool (`list_notes`, `create_note`, `update_note`, `delete_note`).
/// Returns `(result, mutated_notes)`.
pub fn execute_note_tool(db: &Database, call: &ToolCallRequest) -> (ToolExecutionResult, bool) {
    match call.tool_name.as_str() {
        "list_notes" => {
            let filter = NoteFilter {
                search: call
                    .arguments
                    .get("search")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                project_id: call
                    .arguments
                    .get("project_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                only_pinned: call.arguments.get("only_pinned").and_then(Value::as_bool),
                include_archived: call
                    .arguments
                    .get("include_archived")
                    .and_then(Value::as_bool),
            };
            match repo::list_notes(db, &filter) {
                Ok(notes) => {
                    let count = notes.len();
                    (
                        ToolExecutionResult {
                            tool_name: "list_notes".into(),
                            ok: true,
                            risk_level: ToolRiskLevel::Read,
                            summary: format!("Found {count} note(s)."),
                            data: json!({ "notes": notes }),
                            error: None,
                            affected_domains: vec!["notes".into()],
                        },
                        false,
                    )
                }
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "list_notes".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::Read,
                        summary: "list_notes failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        "create_note" => {
            let title = call
                .arguments
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let content = call
                .arguments
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_string);
            let project_id = call
                .arguments
                .get("project_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            let accent_color = call
                .arguments
                .get("accent_color")
                .and_then(Value::as_str)
                .map(str::to_string);
            let is_pinned = call.arguments.get("is_pinned").and_then(Value::as_bool);

            match repo::create_note(
                db,
                CreateNoteInput {
                    title,
                    content,
                    project_id,
                    accent_color,
                    is_pinned,
                },
            ) {
                Ok(note) => (
                    ToolExecutionResult {
                        tool_name: "create_note".into(),
                        ok: true,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: format!("Created note '{}'.", note.title),
                        data: json!({ "note": note }),
                        error: None,
                        affected_domains: vec!["notes".into()],
                    },
                    true,
                ),
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "create_note".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "create_note failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        "update_note" => {
            let Some(note_id) = call.arguments.get("note_id").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "update_note".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_note failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'note_id' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    false,
                );
            };
            let input = UpdateNoteInput {
                title: call
                    .arguments
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                content: call
                    .arguments
                    .get("content")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                project_id: call
                    .arguments
                    .get("project_id")
                    .map(|v| v.as_str().map(str::to_string)),
                accent_color: call
                    .arguments
                    .get("accent_color")
                    .map(|v| v.as_str().map(str::to_string)),
                is_pinned: call.arguments.get("is_pinned").and_then(Value::as_bool),
                archived: call.arguments.get("archived").and_then(Value::as_bool),
            };
            match repo::update_note(db, note_id, input) {
                Ok(note) => (
                    ToolExecutionResult {
                        tool_name: "update_note".into(),
                        ok: true,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: format!("Updated note '{}'.", note.title),
                        data: json!({ "note": note }),
                        error: None,
                        affected_domains: vec!["notes".into()],
                    },
                    true,
                ),
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "update_note".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "update_note failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        "delete_note" => {
            let Some(note_id) = call.arguments.get("note_id").and_then(Value::as_str) else {
                return (
                    ToolExecutionResult {
                        tool_name: "delete_note".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "delete_note failed".into(),
                        data: Value::Null,
                        error: Some("Missing 'note_id' argument.".into()),
                        affected_domains: Vec::new(),
                    },
                    false,
                );
            };
            match repo::delete_note(db, note_id) {
                Ok(_) => (
                    ToolExecutionResult {
                        tool_name: "delete_note".into(),
                        ok: true,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: format!("Deleted note '{note_id}'."),
                        data: json!({ "deleted": true, "note_id": note_id }),
                        error: None,
                        affected_domains: vec!["notes".into()],
                    },
                    true,
                ),
                Err(err) => (
                    ToolExecutionResult {
                        tool_name: "delete_note".into(),
                        ok: false,
                        risk_level: ToolRiskLevel::LowRiskMutation,
                        summary: "delete_note failed".into(),
                        data: Value::Null,
                        error: Some(err),
                        affected_domains: Vec::new(),
                    },
                    false,
                ),
            }
        }
        other => (
            ToolExecutionResult {
                tool_name: other.into(),
                ok: false,
                risk_level: ToolRiskLevel::Read,
                summary: format!("Unknown note tool '{other}'"),
                data: Value::Null,
                error: Some(format!("Unknown note tool '{other}'.")),
                affected_domains: Vec::new(),
            },
            false,
        ),
    }
}

pub fn build_notes_tools_system_prompt() -> String {
    "AERA Workspace Notes Tools (Tasks → Notes):\n\
     When the user asks to read, search, create, write, update, pin, or delete notes in their Tasks → Notes tab, invoke:\n\
     <aera_tool_call>{\"tool_name\": \"<tool_name>\", \"arguments\": {...}}</aera_tool_call>\n\
     Available notes tools:\n\
     - list_notes: {\"search\": \"optional keyword\", \"only_pinned\": false}\n\
     - create_note: {\"title\": \"Note title\", \"content\": \"Markdown body\", \"is_pinned\": false}\n\
     - update_note: {\"note_id\": \"...\", \"title\": \"...\", \"content\": \"...\", \"is_pinned\": true}\n\
     - delete_note: {\"note_id\": \"...\"}\n\
     Rules: Use create_note/update_note/list_notes when the user explicitly asks about notes/catatan (separate from Personal Memory). Never delete a note unless explicitly asked."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::productivity::models::CreateProjectInput;
    use uuid::Uuid;

    fn fresh_db() -> (Database, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("aera_notes_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Database::new(&dir.join("aera.db")).unwrap();
        (db, dir)
    }

    #[test]
    fn notes_crud_search_pinning_project_cascade_and_convert_to_task() {
        let (db, dir) = fresh_db();
        let project = repo::create_project(
            &db,
            &CreateProjectInput {
                name: "Skripsi".into(),
                description: None,
                color: Some("#6b9cff".into()),
                icon: None,
            },
        )
        .unwrap();

        let n1 = repo::create_note(
            &db,
            CreateNoteInput {
                title: "Ide Bab 1".into(),
                content: Some("- Analisis flight delay\n- Dataset Kaggle".into()),
                project_id: Some(project.id.clone()),
                accent_color: Some("#6b9cff".into()),
                is_pinned: Some(false),
            },
        )
        .unwrap();

        let n2 = repo::create_note(
            &db,
            CreateNoteInput {
                title: "Daftar Belanja".into(),
                content: Some("Bunga mawar & kopi".into()),
                project_id: None,
                accent_color: None,
                is_pinned: Some(true),
            },
        )
        .unwrap();

        // Pinned note should come first
        let all = repo::list_notes(&db, &NoteFilter::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, n2.id);
        assert_eq!(all[1].id, n1.id);

        // Search filter matches content
        let hits = repo::list_notes(
            &db,
            &NoteFilter {
                search: Some("kaggle".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, n1.id);

        // Convert note to task preserves title, content, and project link
        let task = convert_note_to_task(&db, &n1.id, Some("high".into())).unwrap();
        assert_eq!(task.title, "Ide Bab 1");
        assert!(task.description.unwrap().contains("Kaggle"));
        assert_eq!(task.project_id.as_deref(), Some(project.id.as_str()));
        assert_eq!(task.priority, "high");

        // Deleting project sets note.project_id to NULL rather than deleting the note
        repo::delete_project(&db, &project.id).unwrap();
        let after_del = repo::get_note(&db, &n1.id).unwrap().unwrap();
        assert!(after_del.project_id.is_none());

        // AI chat notes tools create, list, update, and delete cleanly
        let (create_res, mutated) = execute_note_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_note".into(),
                arguments: json!({
                    "title": "Meeting Notes",
                    "content": "Discuss Q2 roadmap",
                    "is_pinned": true
                }),
            },
        );
        assert!(create_res.ok && mutated);
        let created_id = create_res.data["note"]["id"].as_str().unwrap().to_string();

        let (list_res, list_mut) = execute_note_tool(
            &db,
            &ToolCallRequest {
                tool_name: "list_notes".into(),
                arguments: json!({ "search": "roadmap" }),
            },
        );
        assert!(list_res.ok && !list_mut);
        assert_eq!(list_res.data["notes"].as_array().unwrap().len(), 1);

        let (upd_res, upd_mut) = execute_note_tool(
            &db,
            &ToolCallRequest {
                tool_name: "update_note".into(),
                arguments: json!({
                    "note_id": created_id,
                    "title": "Updated Meeting Notes"
                }),
            },
        );
        assert!(upd_res.ok && upd_mut);
        assert_eq!(upd_res.data["note"]["title"], "Updated Meeting Notes");

        let (del_res, del_mut) = execute_note_tool(
            &db,
            &ToolCallRequest {
                tool_name: "delete_note".into(),
                arguments: json!({ "note_id": created_id }),
            },
        );
        assert!(del_res.ok && del_mut);
        assert!(repo::get_note(&db, &created_id).unwrap().is_none());

        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
