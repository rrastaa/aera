
use tauri::State;

use crate::database::repositories::message::{
    self,
    Message,
    RegenerateTarget,
};
use crate::state::AppState;

#[tauri::command]
pub fn create_message(
    conversation_id: String,
    role: String,
    content: String,
    model: Option<String>,
    mode: Option<String>,
    state: State<'_, AppState>,
) -> Result<Message, String> {
    message::create(
        &state.database,
        conversation_id,
        role,
        content,
        model,
        mode,
    )
}

#[tauri::command]
pub fn list_messages(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<Message>, String> {
    message::list(&state.database, conversation_id)
}

#[tauri::command]
pub fn edit_user_message(
    conversation_id: String,
    message_id: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<Message, String> {
    message::update_and_truncate_after(
        &state.database,
        conversation_id,
        message_id,
        content,
    )
}

#[tauri::command]
pub fn prepare_regenerate_assistant_message(
    conversation_id: String,
    assistant_message_id: String,
    state: State<'_, AppState>,
) -> Result<RegenerateTarget, String> {
    message::prepare_regenerate(
        &state.database,
        conversation_id,
        assistant_message_id,
    )
}
