use tauri::State;

use crate::database::repositories::memory::{
    self, CreateMemoryInput, MemoryCategory, PersonalMemory, UpdateMemoryInput,
};
use crate::state::AppState;

fn parse_optional_category(raw: Option<String>) -> Result<Option<MemoryCategory>, String> {
    match raw {
        Some(value) if !value.trim().is_empty() && value.trim().to_lowercase() != "all" => {
            Ok(Some(MemoryCategory::from_str(&value)?))
        }
        _ => Ok(None),
    }
}

#[tauri::command]
pub fn list_memories(
    category: Option<String>,
    query: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<PersonalMemory>, String> {
    let parsed_category = parse_optional_category(category)?;
    match query {
        Some(q) if !q.trim().is_empty() => {
            memory::search(&state.database, &q, parsed_category, Some(200))
        }
        _ => memory::list(&state.database, parsed_category, Some(200)),
    }
}

#[tauri::command]
pub fn get_memory(
    id: String,
    state: State<'_, AppState>,
) -> Result<Option<PersonalMemory>, String> {
    memory::get_by_id(&state.database, &id)
}

#[tauri::command]
pub fn create_memory(
    content: String,
    category: String,
    importance: i64,
    confidence: f64,
    state: State<'_, AppState>,
) -> Result<PersonalMemory, String> {
    let parsed_category = MemoryCategory::from_str(&category)?;
    memory::create(
        &state.database,
        CreateMemoryInput {
            content,
            category: parsed_category,
            importance,
            confidence,
            source_conversation_id: None,
            sources: Vec::new(),
        },
    )
}

#[tauri::command]
pub fn update_memory(
    id: String,
    content: String,
    category: String,
    importance: i64,
    confidence: f64,
    state: State<'_, AppState>,
) -> Result<PersonalMemory, String> {
    let parsed_category = MemoryCategory::from_str(&category)?;
    memory::update(
        &state.database,
        &id,
        UpdateMemoryInput {
            content,
            category: parsed_category,
            importance,
            confidence,
        },
    )
}

#[tauri::command]
pub fn delete_memory(id: String, state: State<'_, AppState>) -> Result<(), String> {
    memory::delete(&state.database, &id)
}
