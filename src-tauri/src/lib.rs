mod ai;
mod commands;
mod database;
mod security;
mod state;

use std::fs;

use state::AppState;
use tauri::{
    Emitter, Listener, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

use ai::gateway::AIGateway;
use std::sync::Arc;

const SIDEBAR_WIDTH: f64 = 248.0;
const SIDEBAR_PROTRUSION: f64 = 18.0;
const SIDEBAR_TOP_INSET: f64 = 44.0;
const SIDEBAR_BOTTOM_INSET: f64 = 22.0;
const SIDEBAR_FULLSCREEN_PADDING: f64 = 12.0;

#[derive(Clone, serde::Serialize)]
struct SidebarCursorPayload {
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
mod macos_hover {
    use super::SidebarCursorPayload;
    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tauri::{AppHandle, Emitter, Manager};

    static POINTING_ACTIVE: AtomicBool = AtomicBool::new(false);

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct NSPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct NSSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct NSRect {
        origin: NSPoint,
        size: NSSize,
    }

    unsafe impl Encode for NSPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    unsafe impl Encode for NSSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    unsafe impl Encode for NSRect {
        const ENCODING: Encoding =
            Encoding::Struct("CGRect", &[NSPoint::ENCODING, NSSize::ENCODING]);
    }

    pub fn apply_cursor(pointing: bool) {
        POINTING_ACTIVE.store(pointing, Ordering::Relaxed);
        unsafe {
            let cursor: *mut AnyObject = if pointing {
                msg_send![class!(NSCursor), pointingHandCursor]
            } else {
                msg_send![class!(NSCursor), arrowCursor]
            };
            if !cursor.is_null() {
                let _: () = msg_send![cursor, set];
            }
        }
    }

    pub fn start_tracker(app_handle: AppHandle) {
        std::thread::spawn(move || {
            let mut last_x: f64 = -1.0;
            let mut last_y: f64 = -1.0;
            let mut was_inside = false;

            loop {
                std::thread::sleep(Duration::from_millis(20));

                let Some(sidebar_win) = app_handle.get_webview_window("sidebar") else {
                    break;
                };
                if !sidebar_win.is_visible().unwrap_or(false) {
                    if was_inside {
                        was_inside = false;
                        last_x = -1.0;
                        last_y = -1.0;
                        let _ = sidebar_win
                            .emit("aera:sidebar-cursor", SidebarCursorPayload { x: -1.0, y: -1.0 });
                    }
                    std::thread::sleep(Duration::from_millis(120));
                    continue;
                }

                let (tx, rx) = std::sync::mpsc::sync_channel::<Option<(f64, f64)>>(1);
                let sb_clone = sidebar_win.clone();
                if app_handle
                    .run_on_main_thread(move || {
                        let result = unsafe {
                            let Ok(ns_ptr) = sb_clone.ns_window() else {
                                let _ = tx.send(None);
                                return;
                            };
                            let ns_win = ns_ptr as *mut AnyObject;
                            if ns_win.is_null() {
                                let _ = tx.send(None);
                                return;
                            }

                            let screen_pt: NSPoint = msg_send![class!(NSEvent), mouseLocation];
                            let top_win: isize = msg_send![
                                class!(NSWindow),
                                windowNumberAtPoint: screen_pt,
                                belowWindowWithWindowNumber: 0isize
                            ];
                            let sb_num: isize = msg_send![ns_win, windowNumber];

                            if top_win == sb_num {
                                let local: NSPoint =
                                    msg_send![ns_win, mouseLocationOutsideOfEventStream];
                                let frame: NSRect = msg_send![ns_win, frame];
                                let x = local.x;
                                let y = frame.size.height - local.y;
                                if x >= 0.0
                                    && x <= frame.size.width
                                    && y >= 0.0
                                    && y <= frame.size.height
                                {
                                    Some((x, y))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        };

                        if result.is_none() && POINTING_ACTIVE.swap(false, Ordering::Relaxed) {
                            apply_cursor(false);
                        }
                        let _ = tx.send(result);
                    })
                    .is_err()
                {
                    break;
                }

                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(Some((x, y))) => {
                        if !was_inside || (x - last_x).abs() >= 0.5 || (y - last_y).abs() >= 0.5 {
                            was_inside = true;
                            last_x = x;
                            last_y = y;
                            let _ = sidebar_win
                                .emit("aera:sidebar-cursor", SidebarCursorPayload { x, y });
                        }
                        // Jaga kursor pointer tetap aktif selama berada di atas item sidebar
                        if POINTING_ACTIVE.load(Ordering::Relaxed) {
                            let _ = app_handle.run_on_main_thread(|| apply_cursor(true));
                        }
                    }
                    Ok(None) => {
                        if was_inside {
                            was_inside = false;
                            last_x = -1.0;
                            last_y = -1.0;
                            let _ = sidebar_win.emit(
                                "aera:sidebar-cursor",
                                SidebarCursorPayload { x: -1.0, y: -1.0 },
                            );
                        }
                    }
                    Err(_) => {}
                }
            }
        });
    }
}

#[tauri::command]
fn set_sidebar_cursor_pointer(pointing: bool, app: tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || {
            macos_hover::apply_cursor(pointing);
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pointing, app);
    }
}

// Menyelaraskan posisi, ukuran, dan visibilitas floating sidebar terhadap main window
fn sync_sidebar_to_main(app_handle: &tauri::AppHandle) {
    let Some(main_win) = app_handle.get_webview_window("main") else {
        return;
    };
    let Some(sidebar_win) = app_handle.get_webview_window("sidebar") else {
        return;
    };

    let minimized = main_win.is_minimized().unwrap_or(false);
    let visible = main_win.is_visible().unwrap_or(true);
    if minimized || !visible {
        let _ = sidebar_win.hide();
        return;
    }

    let is_fullscreen = main_win.is_fullscreen().unwrap_or(false);
    let _ = main_win.emit("aera:fullscreen-changed", is_fullscreen);

    let scale = main_win.scale_factor().unwrap_or(1.0);
    if let (Ok(pos), Ok(size)) = (main_win.outer_position(), main_win.inner_size()) {
        let logical_pos = pos.to_logical::<f64>(scale);
        let logical_size = size.to_logical::<f64>(scale);

        let (sb_x, sb_y, sb_h) = if is_fullscreen {
            (
                logical_pos.x + SIDEBAR_FULLSCREEN_PADDING,
                logical_pos.y + SIDEBAR_FULLSCREEN_PADDING,
                (logical_size.height - SIDEBAR_FULLSCREEN_PADDING * 2.0).max(300.0),
            )
        } else {
            (
                logical_pos.x - SIDEBAR_PROTRUSION,
                logical_pos.y + SIDEBAR_TOP_INSET,
                (logical_size.height - (SIDEBAR_TOP_INSET + SIDEBAR_BOTTOM_INSET)).max(300.0),
            )
        };

        let _ = sidebar_win.set_position(LogicalPosition::new(sb_x, sb_y));
        let _ = sidebar_win.set_size(LogicalSize::new(SIDEBAR_WIDTH, sb_h));
        if !sidebar_win.is_visible().unwrap_or(true) {
            let _ = sidebar_win.show();
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;

            fs::create_dir_all(&app_data_dir)?;

            let database_path = app_data_dir.join("aera.db");

            let database = database::Database::new(&database_path)?;

            app.manage(AppState::new(database, app_data_dir.clone()));

            let ai_gateway = Arc::new(AIGateway::new());
            app.manage(ai_gateway);

            let stream_registry = Arc::new(commands::ai::StreamRegistry::new());
            app.manage(stream_registry);

            // Buat floating sidebar window yang menonjol keluar di kiri dan terikat ke main window
            if let Some(main_win) = app.get_webview_window("main") {
                let scale = main_win.scale_factor().unwrap_or(1.0);
                let (sb_x, sb_y, sb_h) = match (main_win.outer_position(), main_win.inner_size()) {
                    (Ok(pos), Ok(size)) => {
                        let logical_pos = pos.to_logical::<f64>(scale);
                        let logical_size = size.to_logical::<f64>(scale);
                        (
                            logical_pos.x - SIDEBAR_PROTRUSION,
                            logical_pos.y + SIDEBAR_TOP_INSET,
                            (logical_size.height - (SIDEBAR_TOP_INSET + SIDEBAR_BOTTOM_INSET))
                                .max(300.0),
                        )
                    }
                    _ => (82.0, 144.0, 684.0),
                };

                let _ = WebviewWindowBuilder::new(
                    app,
                    "sidebar",
                    WebviewUrl::App("index.html?window=sidebar".into()),
                )
                .title("Aera Sidebar")
                .decorations(false)
                .transparent(true)
                .shadow(true)
                .resizable(false)
                .skip_taskbar(true)
                .focusable(false)
                .focused(false)
                .accept_first_mouse(true)
                .parent(&main_win)?
                .inner_size(SIDEBAR_WIDTH, sb_h)
                .position(sb_x, sb_y)
                .build();

                // Jika Aera sedang di belakang aplikasi lain lalu user klik Sidebar, naikkan Main Window ke depan
                let app_handle = app.handle().clone();
                app.listen("aera:sidebar-interacted", move |_| {
                    if let Some(main) = app_handle.get_webview_window("main") {
                        if !main.is_focused().unwrap_or(false) {
                            let _ = main.set_focus();
                        }
                    }
                });

                #[cfg(target_os = "macos")]
                macos_hover::start_tracker(app.handle().clone());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                match event {
                    WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                        sync_sidebar_to_main(window.app_handle());
                    }
                    WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                        if let Some(sidebar_win) = window.app_handle().get_webview_window("sidebar")
                        {
                            let _ = sidebar_win.close();
                        }
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::system::get_app_status,
            set_sidebar_cursor_pointer,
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
            commands::ai::generate_conversation_title,
            commands::ai::summarize_existing_conversation_titles,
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
