mod ai;
mod commands;
mod database;
mod security;
mod state;

use std::fs;

use state::AppState;
use tauri::Manager;

use ai::gateway::AIGateway;
use std::sync::Arc;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;

            fs::create_dir_all(&app_data_dir)?;

            let database_path = app_data_dir.join("aera.db");

            let database = database::Database::new(&database_path)?;

            app.manage(AppState::new(database));

            let ai_gateway = Arc::new(AIGateway::new());
            app.manage(ai_gateway);

            let stream_registry = Arc::new(commands::ai::StreamRegistry::new());
            app.manage(stream_registry);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system::get_app_status,
            commands::database::get_database_status,
            commands::conversation::create_conversation,
            commands::conversation::list_conversations,
            commands::conversation::delete_conversation,
            commands::conversation::update_conversation_title,
            commands::conversation::search_conversations,
            commands::conversation::archive_conversation,
            commands::conversation::restore_conversation,
            commands::conversation::list_archived_conversations,
            commands::message::create_message,
            commands::message::list_messages,
            commands::message::edit_user_message,
            commands::message::prepare_regenerate_assistant_message,
            commands::ai::generate_ai_response,
            commands::ai::generate_ai_response_stream,
            commands::ai::cancel_ai_stream,
            commands::ai::generate_mock_ai_response,
            commands::security::save_api_key,
            commands::security::has_api_key,
            commands::security::delete_api_key,
            commands::ai::list_tokenmurah_models,
            commands::settings::set_app_setting,
            commands::settings::get_app_setting,
            commands::settings::get_user_preferences,
            commands::settings::update_user_preferences,
            commands::memory::list_memories,
            commands::memory::get_memory,
            commands::memory::create_memory,
            commands::memory::update_memory,
            commands::memory::delete_memory,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aera");
}
