mod ai;
mod commands;
mod database;
mod files;
mod native;
mod productivity;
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

#[derive(Clone, serde::Serialize)]
struct MainWindowBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    is_fullscreen: bool,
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

    static SIDEBAR_HOVER_ACTIVE: AtomicBool = AtomicBool::new(false);
    static CUSTOM_CURSOR_ACTIVE: AtomicBool = AtomicBool::new(false);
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

    pub fn apply_cursor_kind(kind: &str) {
        // Jangan pernah menimpa kursor main window ketika pointer sudah berada di luar sidebar
        if !SIDEBAR_HOVER_ACTIVE.load(Ordering::Relaxed) && kind != "force-reset" {
            return;
        }
        let is_custom = matches!(kind, "pointer" | "ew-resize" | "ns-resize");
        POINTING_ACTIVE.store(kind == "pointer", Ordering::Relaxed);
        CUSTOM_CURSOR_ACTIVE.store(is_custom, Ordering::Relaxed);
        unsafe {
            let cursor: *mut AnyObject = match kind {
                "pointer" => msg_send![class!(NSCursor), pointingHandCursor],
                "ew-resize" => msg_send![class!(NSCursor), resizeLeftRightCursor],
                "ns-resize" => msg_send![class!(NSCursor), resizeUpDownCursor],
                _ => msg_send![class!(NSCursor), arrowCursor],
            };
            if !cursor.is_null() {
                let _: () = msg_send![cursor, set];
            }
        }
    }

    pub fn enable_main_window_mouse_tracking(main_win: &tauri::WebviewWindow) {
        unsafe {
            if let Ok(ns_ptr) = main_win.ns_window() {
                let ns_win = ns_ptr as *mut AnyObject;
                if !ns_win.is_null() {
                    let _: () = msg_send![ns_win, setAcceptsMouseMovedEvents: true];
                }
            }
        }
    }

    pub fn apply_cursor(pointing: bool) {
        apply_cursor_kind(if pointing { "pointer" } else { "default" });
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
                        let _ = sidebar_win.emit(
                            "aera:sidebar-cursor",
                            SidebarCursorPayload { x: -1.0, y: -1.0 },
                        );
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

                        let inside = result.is_some();
                        SIDEBAR_HOVER_ACTIVE.store(inside, Ordering::Relaxed);
                        if !inside && CUSTOM_CURSOR_ACTIVE.swap(false, Ordering::Relaxed) {
                            POINTING_ACTIVE.store(false, Ordering::Relaxed);
                            apply_cursor_kind("force-reset");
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
                        // Jaga kursor pointer tetap aktif HANYA selama pointer masih benar-benar di atas sidebar
                        if SIDEBAR_HOVER_ACTIVE.load(Ordering::Relaxed)
                            && POINTING_ACTIVE.load(Ordering::Relaxed)
                        {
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

#[tauri::command]
fn set_sidebar_cursor_kind(kind: String, app: tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || {
            macos_hover::apply_cursor_kind(&kind);
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (kind, app);
    }
}

#[tauri::command]
fn get_main_window_bounds(app: tauri::AppHandle) -> Result<MainWindowBounds, String> {
    let main_win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;
    let scale = main_win.scale_factor().unwrap_or(1.0);
    let pos = main_win
        .outer_position()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let size = main_win
        .inner_size()
        .map_err(|e| e.to_string())?
        .to_logical::<f64>(scale);
    let is_fullscreen = main_win.is_fullscreen().unwrap_or(false);
    Ok(MainWindowBounds {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        is_fullscreen,
    })
}

#[tauri::command]
fn set_main_window_bounds(
    x: f64,
    y: f64,
    width: Option<f64>,
    height: Option<f64>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let main_win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;
    if main_win.is_fullscreen().unwrap_or(false) {
        return Ok(());
    }
    let _ = main_win.set_position(LogicalPosition::new(x, y));
    if let (Some(w), Some(h)) = (width, height) {
        let clamped_w = w.max(760.0);
        let clamped_h = h.max(580.0);
        let _ = main_win.set_size(LogicalSize::new(clamped_w, clamped_h));
    }
    sync_sidebar_to_main(&app);
    Ok(())
}

#[tauri::command]
fn set_window_zoom(zoom: f64, app: tauri::AppHandle) -> Result<f64, String> {
    let clamped = zoom.clamp(0.75, 1.5);
    let main_win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?;
    main_win
        .set_zoom(clamped)
        .map_err(|e| format!("Failed to set window zoom: {e}"))?;
    Ok(clamped)
}

// --- Floating Bar (Text Mode Option+A, Voice Mode Option+Cmd+A, Minimized Mini Widget) ---

#[cfg(not(target_os = "macos"))]
fn position_floating_bar_window(win: &tauri::WebviewWindow, anchor: &str, width: f64, height: f64) {
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());

    let (mon_x, mon_y, mon_w, mon_h) = if let Some(m) = monitor {
        let sf = m.scale_factor();
        let pos = m.position().to_logical::<f64>(sf);
        let size = m.size().to_logical::<f64>(sf);
        (pos.x, pos.y, size.width, size.height)
    } else {
        (0.0, 0.0, 1440.0, 900.0)
    };

    let w = width.clamp(280.0, (mon_w - 40.0).max(320.0));
    let h = height.clamp(76.0, (mon_h - 110.0).max(200.0));

    let (x, y) = if anchor == "minimized" {
        let right_margin = 20.0;
        let bottom_margin = 24.0;
        (
            mon_x + mon_w - w - right_margin,
            mon_y + mon_h - h - bottom_margin,
        )
    } else {
        // Bottom-Center Dock Style (tepat di atas macOS Dock, tumbuh ke atas)
        let bottom_margin = 78.0;
        (mon_x + (mon_w - w) / 2.0, mon_y + mon_h - h - bottom_margin)
    };

    let _ = win.set_size(LogicalSize::new(w, h));
    let _ = win.set_position(LogicalPosition::new(x, y));
}

fn trigger_floating_bar(app: &tauri::AppHandle, mode: &str, mini_view: Option<&str>) {
    let Some(win) = app.get_webview_window("floating-bar") else {
        return;
    };

    let (w, h) = match mode {
        "voice" => (420.0, 320.0),
        "notes" => (560.0, 440.0),
        "minimized" => {
            if mini_view == Some("notes") {
                (380.0, 320.0)
            } else {
                (380.0, 200.0)
            }
        }
        _ => (640.0, 136.0),
    };
    #[cfg(target_os = "macos")]
    if let Ok(ns_win) = win.ns_window() {
        let _ = native::macos_bridge::show_floating_window(ns_win, mode, w, h, true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        position_floating_bar_window(&win, mode, w, h);
        let _ = win.show();
    }
    let _ = win.set_focus();
    let _ = win.emit(
        "aera:floating-bar-activate",
        serde_json::json!({ "mode": mode, "miniView": mini_view }),
    );
}

#[tauri::command]
fn floating_bar_set_layout(
    mode: String,
    width: f64,
    height: f64,
    focus: bool,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let Some(win) = app.get_webview_window("floating-bar") else {
        return Err("Floating Bar window not initialized.".to_string());
    };
    #[cfg(target_os = "macos")]
    if let Ok(ns_win) = win.ns_window() {
        let _ = native::macos_bridge::show_floating_window(ns_win, &mode, width, height, focus);
        if focus {
            let _ = win.set_focus();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        position_floating_bar_window(&win, &mode, width, height);
        if !win.is_visible().unwrap_or(false) {
            let _ = win.show();
        }
        if focus {
            let _ = win.set_focus();
        }
    }
    Ok(())
}

#[tauri::command]
fn floating_bar_hide(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = native::macos_bridge::hide_floating_window();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(win) = app.get_webview_window("floating-bar") {
        let _ = win.hide();
    }
    let _ = app;
    Ok(())
}

#[tauri::command]
fn floating_bar_start_drag(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = native::macos_bridge::start_floating_window_drag();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(win) = app.get_webview_window("floating-bar") {
        let _ = win.start_dragging();
    }
    let _ = app;
    Ok(())
}

#[tauri::command]
fn floating_bar_reset_positions() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = native::macos_bridge::reset_floating_window_positions();
    }
    Ok(())
}

#[tauri::command]
fn clipboard_get_file_paths() -> Vec<String> {
    native::macos_bridge::clipboard_file_paths()
}

#[tauri::command]
fn floating_bar_open_in_main(conversation_id: String, app: tauri::AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.unminimize();
        let _ = main_win.set_focus();
        let _ = main_win.emit("aera:open-conversation", conversation_id);
    }
    Ok(())
}

#[tauri::command]
fn voice_get_permissions() -> Result<native::macos_bridge::NativeVoicePermissions, String> {
    native::macos_bridge::voice_permissions_status()
}

#[tauri::command]
async fn voice_request_permissions() -> Result<native::macos_bridge::NativeVoicePermissions, String>
{
    tauri::async_runtime::spawn_blocking(native::macos_bridge::voice_request_permissions)
        .await
        .map_err(|e| format!("Voice permission task failed: {e}"))?
}

#[tauri::command]
async fn voice_start_listening(
    locale: Option<String>,
    auto_finalize: Option<bool>,
    silence_timeout: Option<f64>,
) -> Result<String, String> {
    let loc = locale.unwrap_or_else(|| "id-ID".to_string());
    let auto_fin = auto_finalize.unwrap_or(true);
    let silence_sec = silence_timeout.unwrap_or(0.80).clamp(0.5, 3.0);
    tauri::async_runtime::spawn_blocking(move || {
        native::macos_bridge::voice_start_listening(&loc, auto_fin, silence_sec)
    })
    .await
    .map_err(|e| format!("Voice start task failed: {e}"))?
}

#[tauri::command]
fn voice_pause_listening() -> Result<String, String> {
    native::macos_bridge::voice_pause_listening()
}

#[tauri::command]
fn voice_stop_session() -> Result<(), String> {
    native::macos_bridge::voice_stop_session()
}

#[tauri::command]
fn voice_poll_state() -> Result<native::macos_bridge::NativeVoiceState, String> {
    native::macos_bridge::voice_poll_state()
}

#[tauri::command]
fn voice_speak_text(
    text: String,
    locale: Option<String>,
    rate: Option<f64>,
    enqueue: Option<bool>,
) -> Result<(), String> {
    native::macos_bridge::voice_speak_text(
        &text,
        locale.as_deref().unwrap_or("id-ID"),
        rate.unwrap_or(1.03).clamp(0.75, 1.45),
        enqueue.unwrap_or(false),
    )
}

#[tauri::command]
fn voice_stop_speaking() -> Result<(), String> {
    native::macos_bridge::voice_stop_speaking()
}

#[tauri::command]
fn voice_finish_utterance() -> Result<bool, String> {
    native::macos_bridge::voice_finish_utterance()
}

#[tauri::command]
fn voice_flush_chunk() -> Result<native::macos_bridge::NativeVoiceChunk, String> {
    native::macos_bridge::voice_flush_chunk()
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
    let _ = sidebar_win.emit("aera:fullscreen-changed", is_fullscreen);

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
static SCREEN_VISION_SHORTCUT: std::sync::Mutex<Option<String>> =
    std::sync::Mutex::new(None);

#[tauri::command]
fn update_screen_vision_shortcut(
    app: tauri::AppHandle,
    shortcut_str: Option<String>,
) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
    let mut guard = SCREEN_VISION_SHORTCUT
        .lock()
        .map_err(|_| "Shortcut lock poisoned".to_string())?;

    if let Some(prev) = guard.take() {
        if let Ok(parsed_prev) = prev.parse::<Shortcut>() {
            let _ = app.global_shortcut().unregister(parsed_prev);
        }
    }

    if let Some(raw) = shortcut_str.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let parsed: Shortcut = raw
            .parse()
            .map_err(|e| format!("Shortcut tidak valid '{raw}': {e}"))?;
        app.global_shortcut()
            .register(parsed)
            .map_err(|e| format!("Gagal mendaftarkan shortcut '{raw}': {e}"))?;
        *guard = Some(raw.to_string());
    }
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let mods = shortcut.mods;
                    if shortcut.key == Code::KeyA {
                        if mods.contains(Modifiers::ALT) && mods.contains(Modifiers::SUPER) {
                            trigger_floating_bar(app, "voice", None);
                            return;
                        } else if mods.contains(Modifiers::ALT) && mods.contains(Modifiers::SHIFT) {
                            trigger_floating_bar(app, "minimized", Some("chat"));
                            return;
                        } else if mods.contains(Modifiers::ALT) {
                            trigger_floating_bar(app, "text", None);
                            return;
                        }
                    } else if shortcut.key == Code::KeyN {
                        if mods.contains(Modifiers::ALT) && mods.contains(Modifiers::SHIFT) {
                            trigger_floating_bar(app, "minimized", Some("notes"));
                            return;
                        } else if mods.contains(Modifiers::ALT) {
                            trigger_floating_bar(app, "notes", None);
                            return;
                        }
                    }
                    // Check if pressed shortcut matches the active Screen Vision global shortcut
                    let is_sv = SCREEN_VISION_SHORTCUT
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .and_then(|s| s.parse::<Shortcut>().ok())
                        .map(|sv| sv == *shortcut)
                        .unwrap_or(false);
                    if is_sv {
                        if let Some(win) = app.get_webview_window("floating-bar") {
                            let _ = win.emit("aera:screen-vision-trigger", ());
                        }
                    }
                })
                .build(),
        )
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;

            fs::create_dir_all(&app_data_dir)?;

            let database_path = app_data_dir.join("aera.db");

            let database = database::Database::new(&database_path)?;

            // Inisialisasi kunci enkripsi percakapan lokal & enkripsi pesan plaintext lama secara idempoten
            let _ = security::conversation_crypto::init_app_data_dir(&app_data_dir);
            let _ = security::conversation_crypto::encrypt_plaintext_messages_at_rest(&database);

            // Jalankan migrasi kredensial provider-level lama ke provider_variants secara aman & idempoten
            let credential_store = security::EncryptedVaultStore::new(&app_data_dir);
            let _ = ai::variant_migration::migrate_legacy_provider_credentials(
                &database,
                &credential_store,
            );

            // Pulihkan & sinkronkan jadwal reminder yang tertunda setelah restart aplikasi
            let _ = productivity::reminders::reconcile_and_deliver_due_reminders(&database);

            app.manage(AppState::new(database, app_data_dir.clone()));

            // Background worker ringan untuk mengeksekusi reminder meskipun tampilan chat ditutup
            let reminder_handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    let state = reminder_handle.state::<AppState>();
                    let _ = productivity::reminders::reconcile_and_deliver_due_reminders(
                        &state.database,
                    );
                }
            });

            let ai_gateway = Arc::new(AIGateway::new());
            app.manage(ai_gateway.clone());

            let auto_sync_coordinator = Arc::new(productivity::sync::AutoSyncCoordinator::new());
            app.manage(auto_sync_coordinator.clone());

            let google_oauth_manager =
                Arc::new(productivity::google_calendar::GoogleOAuthFlowManager::new());
            app.manage(google_oauth_manager);

            // Aktifkan listener EventKit real-time (macOS) & jalankan background auto-sync worker
            let _ = native::macos_bridge::start_eventkit_change_observer();
            let sync_handle = app.handle().clone();
            let sync_gateway = ai_gateway.clone();
            let sync_coordinator = auto_sync_coordinator.clone();
            tauri::async_runtime::spawn(async move {
                // Tunggu sebentar setelah startup agar window tampil mulus terlebih dahulu
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;

                let mut last_ek_gen = native::macos_bridge::eventkit_change_generation();
                let mut last_periodic_run = std::time::Instant::now();

                // Initial sync saat aplikasi baru dibuka
                {
                    let state = sync_handle.state::<AppState>();
                    let vault = security::EncryptedVaultStore::new(&state.app_data_dir);
                    if let Ok(summary) = sync_coordinator
                        .sync_all_connected(
                            &state.database,
                            sync_gateway.http_client(),
                            &vault,
                            "startup",
                            false,
                            false,
                        )
                        .await
                    {
                        last_ek_gen = native::macos_bridge::eventkit_change_generation();
                        if summary.ran && !summary.domains.is_empty() {
                            let _ = sync_handle.emit("aera:productivity-synced", &summary);
                        }
                    }
                }

                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;

                    let state = sync_handle.state::<AppState>();
                    let cfg = productivity::sync::load_auto_sync_config(&state.database);
                    if !cfg.enabled {
                        last_ek_gen = native::macos_bridge::eventkit_change_generation();
                        continue;
                    }

                    let current_ek_gen = native::macos_bridge::eventkit_change_generation();
                    let ek_changed = current_ek_gen != last_ek_gen;
                    let periodic_due =
                        last_periodic_run.elapsed().as_secs() >= cfg.interval_seconds;

                    if !ek_changed && !periodic_due {
                        continue;
                    }

                    // Debounce singkat saat EventKit berubah (mis. batch iCloud sync dari iPhone)
                    if ek_changed && !periodic_due {
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    }

                    let vault = security::EncryptedVaultStore::new(&state.app_data_dir);
                    let only_apple = ek_changed && !periodic_due;
                    let reason = if periodic_due {
                        "periodic"
                    } else {
                        "eventkit_change"
                    };

                    if let Ok(summary) = sync_coordinator
                        .sync_all_connected(
                            &state.database,
                            sync_gateway.http_client(),
                            &vault,
                            reason,
                            false,
                            only_apple,
                        )
                        .await
                    {
                        if periodic_due {
                            last_periodic_run = std::time::Instant::now();
                        }
                        // Rekam generasi terbaru agar perubahan lokal dari AERA tidak memicu loop ulang
                        last_ek_gen = native::macos_bridge::eventkit_change_generation();

                        if summary.ran && !summary.domains.is_empty() {
                            let _ = sync_handle.emit("aera:productivity-synced", &summary);
                        }
                    } else if periodic_due {
                        last_periodic_run = std::time::Instant::now();
                    }
                }
            });

            let stream_registry = Arc::new(commands::ai::StreamRegistry::new());
            app.manage(stream_registry);

            // Buat floating sidebar window yang menonjol keluar di kiri dan terikat ke main window
            if let Some(main_win) = app.get_webview_window("main") {
                #[cfg(target_os = "macos")]
                macos_hover::enable_main_window_mouse_tracking(&main_win);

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

            // Buat Floating Bar window (Text Mode Option+A, Voice Mode Option+Cmd+A, Minimized Mini Widget)
            if let Ok(fb_win) = WebviewWindowBuilder::new(
                app,
                "floating-bar",
                WebviewUrl::App("index.html?window=floating-bar".into()),
            )
            .title("Aera Floating Bar")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .accept_first_mouse(true)
            .inner_size(640.0, 136.0)
            .build()
            {
                #[cfg(target_os = "macos")]
                if let Ok(ns_win) = fb_win.ns_window() {
                    let _ = native::macos_bridge::configure_floating_window(ns_win);
                }

                // Pantau resign-key & Escape (cancelOperation) NSPanel agar blur auto-minimize & Esc menutup panel
                #[cfg(target_os = "macos")]
                {
                    let blur_handle = app.handle().clone();
                    std::thread::spawn(move || {
                        let mut last_gen = native::macos_bridge::floating_panel_blur_generation();
                        let mut last_esc = native::macos_bridge::floating_panel_escape_generation();
                        loop {
                            std::thread::sleep(std::time::Duration::from_millis(80));
                            let cur = native::macos_bridge::floating_panel_blur_generation();
                            if cur != last_gen {
                                last_gen = cur;
                                if let Some(win) = blur_handle.get_webview_window("floating-bar") {
                                    let _ = win.emit("aera:floating-bar-blur", ());
                                }
                            }
                            let cur_esc = native::macos_bridge::floating_panel_escape_generation();
                            if cur_esc != last_esc {
                                last_esc = cur_esc;
                                if let Some(win) = blur_handle.get_webview_window("floating-bar") {
                                    let _ = win.emit("aera:floating-bar-escape", ());
                                }
                            }
                        }
                    });
                }
            }

            // Daftarkan global shortcut:
            // - Option + A (Floating Chat), Option + Command + A (Voice Mode)
            // - Option + N (Floating Notes), Option + Shift + A (Minimized Chat), Option + Shift + N (Minimized Notes)
            // - Option + Shift + S (Screen Vision)
            {
                use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};
                let text_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyA);
                let voice_shortcut =
                    Shortcut::new(Some(Modifiers::ALT | Modifiers::SUPER), Code::KeyA);
                let notes_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyN);
                let mini_chat_shortcut =
                    Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyA);
                let mini_notes_shortcut =
                    Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyN);
                let _ = app.global_shortcut().register(text_shortcut);
                let _ = app.global_shortcut().register(voice_shortcut);
                let _ = app.global_shortcut().register(notes_shortcut);
                let _ = app.global_shortcut().register(mini_chat_shortcut);
                let _ = app.global_shortcut().register(mini_notes_shortcut);
                let default_sv = "Alt+Shift+KeyS";
                if let Ok(sv_shortcut) = default_sv.parse::<Shortcut>() {
                    if app.global_shortcut().register(sv_shortcut).is_ok() {
                        if let Ok(mut guard) = SCREEN_VISION_SHORTCUT.lock() {
                            *guard = Some(default_sv.to_string());
                        }
                    }
                }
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
                        let _ = native::macos_bridge::voice_stop_session();
                        if let Some(sidebar_win) = window.app_handle().get_webview_window("sidebar")
                        {
                            let _ = sidebar_win.close();
                        }
                        if let Some(fb_win) = window.app_handle().get_webview_window("floating-bar")
                        {
                            let _ = fb_win.close();
                        }
                    }
                    _ => {}
                }
            } else if window.label() == "floating-bar" {
                if let WindowEvent::Focused(false) = event {
                    let _ = window.emit("aera:floating-bar-blur", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::system::get_app_status,
            set_sidebar_cursor_pointer,
            set_sidebar_cursor_kind,
            get_main_window_bounds,
            set_main_window_bounds,
            set_window_zoom,
            floating_bar_set_layout,
            floating_bar_hide,
            floating_bar_start_drag,
            floating_bar_reset_positions,
            clipboard_get_file_paths,
            floating_bar_open_in_main,
            voice_get_permissions,
            voice_request_permissions,
            voice_start_listening,
            voice_pause_listening,
            voice_stop_session,
            voice_poll_state,
            voice_speak_text,
            voice_stop_speaking,
            voice_finish_utterance,
            voice_flush_chunk,
            commands::ai::voice_transcribe_audio,
            commands::ai::save_elevenlabs_api_key,
            commands::ai::delete_elevenlabs_api_key,
            commands::ai::has_elevenlabs_api_key,
            commands::ai::elevenlabs_list_voices,
            commands::ai::elevenlabs_get_subscription,
            commands::ai::voice_speak_elevenlabs,
            commands::database::get_database_status,
            commands::conversation::create_conversation,
            commands::conversation::list_conversations,
            commands::conversation::delete_conversation,
            commands::conversation::update_conversation_title,
            commands::conversation::search_conversations,
            commands::conversation::archive_conversation,
            commands::conversation::restore_conversation,
            commands::conversation::list_archived_conversations,
            commands::conversation::lock_conversation,
            commands::conversation::unlock_conversation,
            commands::conversation::relock_conversation,
            commands::conversation::remove_conversation_lock,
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
            commands::security::list_provider_credential_statuses,
            commands::security::get_credential_storage_security_info,
            commands::variant::list_provider_variants,
            commands::variant::create_provider_variant,
            commands::variant::update_provider_variant,
            commands::variant::set_provider_variant_enabled,
            commands::variant::inspect_provider_variant_impact,
            commands::variant::delete_provider_variant,
            commands::variant::save_provider_variant_credential,
            commands::variant::delete_provider_variant_credential,
            commands::variant::list_provider_variant_statuses,
            commands::ai::list_providers_metadata,
            commands::ai::search_context_mentions,
            commands::ai::preview_context_ref,
            commands::ai::get_routing_config,
            commands::ai::save_routing_config,
            commands::ai::list_provider_models,
            commands::ai::list_unified_model_catalog,
            commands::ai::list_tokenmurah_models,
            commands::ai::get_web_search_config,
            commands::ai::save_web_search_config,
            commands::settings::set_app_setting,
            commands::settings::get_app_setting,
            commands::settings::get_user_preferences,
            commands::settings::update_user_preferences,
            commands::memory::list_memories,
            commands::memory::get_memory,
            commands::memory::create_memory,
            commands::memory::update_memory,
            commands::memory::delete_memory,
            commands::productivity::create_project,
            commands::productivity::list_projects,
            commands::productivity::update_project,
            commands::productivity::delete_project,
            commands::productivity::create_task,
            commands::productivity::get_task,
            commands::productivity::list_tasks,
            commands::productivity::update_task,
            commands::productivity::transition_task_status,
            commands::productivity::archive_task,
            commands::productivity::delete_task,
            commands::productivity::create_subtask,
            commands::productivity::update_subtask,
            commands::productivity::delete_subtask,
            commands::productivity::list_notes,
            commands::productivity::create_note,
            commands::productivity::update_note,
            commands::productivity::delete_note,
            commands::productivity::convert_note_to_task,
            commands::productivity::list_calendars,
            commands::productivity::create_calendar,
            commands::productivity::update_calendar,
            commands::productivity::delete_calendar,
            commands::productivity::list_calendar_events,
            commands::productivity::create_calendar_event,
            commands::productivity::update_calendar_event,
            commands::productivity::delete_calendar_event,
            commands::productivity::detect_calendar_conflicts,
            commands::productivity::schedule_task_session,
            commands::productivity::list_task_sessions,
            commands::productivity::update_task_session_status,
            commands::productivity::list_external_connections,
            commands::productivity::get_native_permissions_status,
            commands::productivity::connect_apple_calendar,
            commands::productivity::connect_apple_reminders,
            commands::productivity::list_apple_reminder_lists,
            commands::productivity::get_apple_reminders_sync_config,
            commands::productivity::save_apple_reminders_sync_config,
            commands::productivity::get_auto_sync_config,
            commands::productivity::save_auto_sync_config,
            commands::productivity::sync_all_connected_providers,
            commands::productivity::get_google_oauth_client_status,
            commands::productivity::save_google_oauth_client_config,
            commands::productivity::clear_google_oauth_client_config,
            commands::productivity::start_google_calendar_oauth,
            commands::productivity::start_google_loopback_oauth,
            commands::productivity::cancel_google_calendar_oauth,
            commands::productivity::complete_google_calendar_oauth,
            commands::productivity::disconnect_external_connection,
            commands::productivity::list_external_calendar_mappings,
            commands::productivity::configure_external_calendar_mapping,
            commands::productivity::trigger_external_sync,
            commands::productivity::list_sync_conflicts,
            commands::productivity::resolve_sync_conflict,
            commands::productivity::dismiss_all_sync_conflicts,
            commands::productivity::request_notification_permission,
            commands::productivity::list_reminder_schedules,
            commands::productivity::schedule_daily_briefing_reminder,
            commands::productivity::get_working_hours_config,
            commands::productivity::save_working_hours_config,
            commands::productivity::propose_tasks_from_text,
            commands::productivity::generate_ai_schedule_proposal,
            commands::productivity::list_ai_proposals,
            commands::productivity::approve_ai_proposal,
            commands::productivity::reject_ai_proposal,
            commands::productivity::get_productivity_insights,
            commands::productivity::list_productivity_tools,
            commands::productivity::execute_productivity_tool,
            commands::productivity::list_conversation_pending_proposals,
            commands::productivity::approve_chat_tool_proposal,
            commands::files::upload_file_attachment,
            commands::files::upload_file_from_path,
            commands::files::link_files_to_message,
            commands::files::list_files,
            commands::files::list_conversation_files,
            commands::files::get_file_preview,
            commands::files::rename_stored_file,
            commands::files::delete_stored_file,
            commands::files::export_stored_file,
            commands::files::open_stored_file,
            commands::files::list_file_tools,
            commands::files::execute_file_tool_command,
            commands::files::generate_image_file,
            commands::files::list_report_templates,
            commands::files::save_report_template,
            commands::files::delete_report_template,
            commands::files::inspect_report_template_command,
            commands::files::check_screen_vision_permission,
            commands::files::request_screen_vision_permission,
            commands::files::open_screen_vision_settings,
            commands::files::capture_screen_vision,
            update_screen_vision_shortcut,
            commands::productivity::list_timers_alarms,
            commands::productivity::create_timer_command,
            commands::productivity::create_alarm_command,
            commands::productivity::pause_timer_command,
            commands::productivity::resume_timer_command,
            commands::productivity::reset_timer_command,
            commands::productivity::snooze_timer_command,
            commands::productivity::dismiss_timer_command,
            commands::productivity::delete_timer_command,
            commands::productivity::play_alarm_sound_command,
            commands::quiz::plan_quiz_blueprint,
            commands::quiz::generate_quiz_set,
            commands::quiz::list_quiz_sets,
            commands::quiz::get_quiz_set,
            commands::quiz::delete_quiz_set,
            commands::quiz::record_quiz_attempt,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aera");
}
