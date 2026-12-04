
use tauri::State;

use crate::database::repositories::message::{
    self,
    Message,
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
