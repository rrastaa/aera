use tauri::State;

use crate::database::repositories::conversation::{self, Conversation, ConversationSearchResult};
use crate::state::AppState;

#[tauri::command]
pub fn create_conversation(
    title: String,
    state: State<'_, AppState>,
) -> Result<Conversation, String> {
    conversation::create(&state.database, title)
}

#[tauri::command]
pub fn list_conversations(state: State<'_, AppState>) -> Result<Vec<Conversation>, String> {
    conversation::list(&state.database)
}

// Command untuk menghapus percakapan dari SQLite
#[tauri::command]
pub fn delete_conversation(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    // Memanggil fungsi delete dari repository
    conversation::delete(&state.database, conversation_id)
}

// Command untuk memperbarui judul percakapan
#[tauri::command]
pub fn update_conversation_title(
    conversation_id: String,
    title: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    // Meneruskan permintaan ke repository SQLite
    conversation::update_title(&state.database, conversation_id, title)
}

// Command untuk mencari percakapan berdasarkan judul dan isi pesan
#[tauri::command]
pub fn search_conversations(
    query: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<ConversationSearchResult>, String> {
    conversation::search(&state.database, query, limit)
}

// Command untuk mengarsipkan percakapan
#[tauri::command]
pub fn archive_conversation(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    conversation::archive(&state.database, conversation_id)
}

// Command untuk memulihkan percakapan yang diarsipkan
#[tauri::command]
pub fn restore_conversation(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    conversation::restore(&state.database, conversation_id)
}

// Command untuk mengambil daftar percakapan yang diarsipkan
#[tauri::command]
pub fn list_archived_conversations(
    state: State<'_, AppState>,
) -> Result<Vec<Conversation>, String> {
    conversation::list_archived(&state.database)
}

#[tauri::command]
pub fn lock_conversation(
    conversation_id: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::security::conversation_crypto::lock_conversation(
        &state.database,
        &conversation_id,
        &password,
    )
}

#[tauri::command]
pub fn unlock_conversation(
    conversation_id: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::security::conversation_crypto::unlock_conversation(
        &state.database,
        &conversation_id,
        &password,
    )
}

#[tauri::command]
pub fn relock_conversation(conversation_id: String) -> Result<(), String> {
    crate::security::conversation_crypto::relock_conversation(&conversation_id);
    Ok(())
}

#[tauri::command]
pub fn remove_conversation_lock(
    conversation_id: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::security::conversation_crypto::remove_conversation_lock(
        &state.database,
        &conversation_id,
        &password,
    )
}
