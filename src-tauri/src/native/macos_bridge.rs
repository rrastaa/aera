#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeExternalCalendar {
    pub id: String,
    pub title: String,
    pub color: Option<String>,
    pub allows_modifications: bool,
    pub source_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeExternalEvent {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub timezone: String,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeReminderList {
    pub id: String,
    pub title: String,
    pub color: Option<String>,
    pub allows_modifications: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeReminderItem {
    pub id: String,
    pub list_id: String,
    pub list_name: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub completed: bool,
    pub priority: i64,
    pub due_at: Option<String>,
    pub completed_at: Option<String>,
    pub updated_at: Option<String>,
}

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_char;

    unsafe extern "C" {
        fn aera_native_free_string(ptr: *mut c_char);
        fn aera_ek_calendar_auth_status() -> *mut c_char;
        fn aera_ek_request_calendar_access() -> *mut c_char;
        fn aera_ek_list_calendars() -> *mut c_char;
        fn aera_ek_fetch_events(payload: *const c_char) -> *mut c_char;
        fn aera_ek_upsert_event(payload: *const c_char) -> *mut c_char;
        fn aera_ek_delete_event(event_id: *const c_char) -> *mut c_char;
        fn aera_ek_reminders_auth_status() -> *mut c_char;
        fn aera_ek_request_reminders_access() -> *mut c_char;
        fn aera_ek_list_reminder_lists() -> *mut c_char;
        fn aera_ek_fetch_reminders(payload: *const c_char) -> *mut c_char;
        fn aera_ek_upsert_reminder(payload: *const c_char) -> *mut c_char;
        fn aera_un_auth_status() -> *mut c_char;
        fn aera_un_request_auth() -> *mut c_char;
        fn aera_un_schedule_notification(payload: *const c_char) -> *mut c_char;
        fn aera_un_cancel_notification(id: *const c_char) -> *mut c_char;
        fn aera_ek_start_change_observer() -> bool;
        fn aera_ek_change_generation() -> u64;
        fn aera_pdf_inspect_and_render(payload: *const c_char) -> *mut c_char;
        fn aera_configure_floating_window(ns_window_ptr: *mut std::ffi::c_void) -> bool;
        fn aera_show_floating_window(
            ns_window_ptr: *mut std::ffi::c_void,
            anchor: *const c_char,
            width: f64,
            height: f64,
            should_focus: bool,
        ) -> bool;
        fn aera_hide_floating_window() -> bool;
        fn aera_floating_panel_blur_generation() -> u64;
        fn aera_floating_panel_escape_generation() -> u64;
        fn aera_start_floating_window_drag() -> bool;
        fn aera_reset_floating_window_positions() -> bool;
        fn aera_clipboard_file_paths() -> *mut c_char;
        fn aera_voice_permissions_status() -> *mut c_char;
        fn aera_voice_request_permissions() -> *mut c_char;
        fn aera_voice_start_listening(
            locale: *const c_char,
            auto_finalize: bool,
            silence_timeout: f64,
        ) -> *mut c_char;
        fn aera_voice_pause_listening() -> *mut c_char;
        fn aera_voice_stop_session() -> *mut c_char;
        fn aera_voice_poll_state() -> *mut c_char;
        fn aera_voice_speak_text(payload: *const c_char) -> *mut c_char;
        fn aera_voice_stop_speaking() -> *mut c_char;
        fn aera_voice_finish_utterance() -> *mut c_char;
        fn aera_voice_flush_chunk() -> *mut c_char;
        fn aera_voice_play_audio_base64(payload: *const c_char) -> *mut c_char;
        fn aera_screen_capture_permission_status() -> bool;
        fn aera_request_screen_capture_permission() -> bool;
    }

    pub fn pdf_inspect_and_render(payload: &str) -> Result<serde_json::Value, String> {
        let c = CString::new(payload).map_err(|e| e.to_string())?;
        take_json(unsafe { aera_pdf_inspect_and_render(c.as_ptr()) })
    }

    pub fn ek_start_change_observer() -> bool {
        unsafe { aera_ek_start_change_observer() }
    }

    pub fn ek_change_generation() -> u64 {
        unsafe { aera_ek_change_generation() }
    }

    pub fn screen_capture_permission_status() -> bool {
        unsafe { aera_screen_capture_permission_status() }
    }

    pub fn request_screen_capture_permission() -> bool {
        unsafe { aera_request_screen_capture_permission() }
    }

    fn take_json(ptr: *mut c_char) -> Result<serde_json::Value, String> {
        if ptr.is_null() {
            return Err("Native macOS bridge returned null response".to_string());
        }
        let s = unsafe {
            let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            aera_native_free_string(ptr);
            text
        };
        serde_json::from_str(&s).map_err(|e| format!("Invalid native bridge JSON: {e}"))
    }

    pub fn call_no_arg(
        f: unsafe extern "C" fn() -> *mut c_char,
    ) -> Result<serde_json::Value, String> {
        take_json(unsafe { f() })
    }

    pub fn call_with_str(
        f: unsafe extern "C" fn(*const c_char) -> *mut c_char,
        arg: &str,
    ) -> Result<serde_json::Value, String> {
        let cstr = CString::new(arg).map_err(|_| "Invalid C string argument".to_string())?;
        take_json(unsafe { f(cstr.as_ptr()) })
    }

    pub fn ek_calendar_auth_status() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_calendar_auth_status)
    }
    pub fn ek_request_calendar_access() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_request_calendar_access)
    }
    pub fn ek_list_calendars() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_list_calendars)
    }
    pub fn ek_fetch_events(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_ek_fetch_events, payload)
    }
    pub fn ek_upsert_event(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_ek_upsert_event, payload)
    }
    pub fn ek_delete_event(event_id: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_ek_delete_event, event_id)
    }
    pub fn ek_reminders_auth_status() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_reminders_auth_status)
    }
    pub fn ek_request_reminders_access() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_request_reminders_access)
    }
    pub fn ek_list_reminder_lists() -> Result<serde_json::Value, String> {
        call_no_arg(aera_ek_list_reminder_lists)
    }
    pub fn ek_fetch_reminders(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_ek_fetch_reminders, payload)
    }
    pub fn ek_upsert_reminder(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_ek_upsert_reminder, payload)
    }
    pub fn un_auth_status() -> Result<serde_json::Value, String> {
        call_no_arg(aera_un_auth_status)
    }
    pub fn un_request_auth() -> Result<serde_json::Value, String> {
        call_no_arg(aera_un_request_auth)
    }
    pub fn un_schedule_notification(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_un_schedule_notification, payload)
    }
    pub fn un_cancel_notification(id: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_un_cancel_notification, id)
    }
    pub fn configure_floating_window(ns_window_ptr: *mut std::ffi::c_void) -> bool {
        unsafe { aera_configure_floating_window(ns_window_ptr) }
    }
    pub fn show_floating_window(
        ns_window_ptr: *mut std::ffi::c_void,
        anchor: &str,
        width: f64,
        height: f64,
        should_focus: bool,
    ) -> bool {
        let Ok(c_anchor) = CString::new(anchor) else {
            return false;
        };
        unsafe {
            aera_show_floating_window(
                ns_window_ptr,
                c_anchor.as_ptr(),
                width,
                height,
                should_focus,
            )
        }
    }
    pub fn hide_floating_window() -> bool {
        unsafe { aera_hide_floating_window() }
    }
    pub fn floating_panel_blur_generation() -> u64 {
        unsafe { aera_floating_panel_blur_generation() }
    }
    pub fn floating_panel_escape_generation() -> u64 {
        unsafe { aera_floating_panel_escape_generation() }
    }
    pub fn start_floating_window_drag() -> bool {
        unsafe { aera_start_floating_window_drag() }
    }
    pub fn reset_floating_window_positions() -> bool {
        unsafe { aera_reset_floating_window_positions() }
    }
    pub fn clipboard_file_paths() -> Result<serde_json::Value, String> {
        call_no_arg(aera_clipboard_file_paths)
    }
    pub fn voice_permissions_status() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_permissions_status)
    }
    pub fn voice_request_permissions() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_request_permissions)
    }
    pub fn voice_start_listening(
        locale: &str,
        auto_finalize: bool,
        silence_timeout: f64,
    ) -> Result<serde_json::Value, String> {
        let cstr = CString::new(locale).map_err(|_| "Invalid C string argument".to_string())?;
        take_json(unsafe { aera_voice_start_listening(cstr.as_ptr(), auto_finalize, silence_timeout) })
    }
    pub fn voice_pause_listening() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_pause_listening)
    }
    pub fn voice_stop_session() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_stop_session)
    }
    pub fn voice_poll_state() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_poll_state)
    }
    pub fn voice_speak_text(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_voice_speak_text, payload)
    }
    pub fn voice_stop_speaking() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_stop_speaking)
    }
    pub fn voice_finish_utterance() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_finish_utterance)
    }
    pub fn voice_flush_chunk() -> Result<serde_json::Value, String> {
        call_no_arg(aera_voice_flush_chunk)
    }
    pub fn voice_play_audio_base64(payload: &str) -> Result<serde_json::Value, String> {
        call_with_str(aera_voice_play_audio_base64, payload)
    }
}

pub fn apple_calendar_auth_status() -> String {
    #[cfg(target_os = "macos")]
    {
        ffi::ek_calendar_auth_status()
            .ok()
            .and_then(|v| v.get("status").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        "unsupported".to_string()
    }
}

pub fn request_apple_calendar_access() -> Result<(bool, String), String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_request_calendar_access()?;
        let granted = val.get("granted").and_then(Value::as_bool).unwrap_or(false);
        let status = val
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        Ok((granted, status))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Apple Calendar integration requires macOS.".to_string())
    }
}

pub fn list_apple_calendars() -> Result<Vec<NativeExternalCalendar>, String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_list_calendars()?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to list Apple Calendars")
                .to_string());
        }
        serde_json::from_value(
            val.get("calendars")
                .cloned()
                .unwrap_or(Value::Array(vec![])),
        )
        .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Apple Calendar integration requires macOS.".to_string())
    }
}

pub fn fetch_apple_events(
    start_at: &str,
    end_at: &str,
    calendar_ids: &[String],
) -> Result<Vec<NativeExternalEvent>, String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({
            "start_at": start_at,
            "end_at": end_at,
            "calendar_ids": calendar_ids,
        })
        .to_string();
        let val = ffi::ek_fetch_events(&payload)?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to fetch Apple Calendar events")
                .to_string());
        }
        serde_json::from_value(val.get("events").cloned().unwrap_or(Value::Array(vec![])))
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (start_at, end_at, calendar_ids);
        Err("Apple Calendar integration requires macOS.".to_string())
    }
}

pub fn upsert_apple_event(payload: &Value) -> Result<(String, String), String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_upsert_event(&payload.to_string())?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to upsert Apple Calendar event")
                .to_string());
        }
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let updated_at = val
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok((id, updated_at))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = payload;
        Err("Apple Calendar integration requires macOS.".to_string())
    }
}

pub fn delete_apple_event(external_event_id: &str) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_delete_event(external_event_id)?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to delete Apple Calendar event")
                .to_string());
        }
        Ok(val.get("deleted").and_then(Value::as_bool).unwrap_or(false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = external_event_id;
        Err("Apple Calendar integration requires macOS.".to_string())
    }
}

pub fn apple_reminders_auth_status() -> String {
    #[cfg(target_os = "macos")]
    {
        ffi::ek_reminders_auth_status()
            .ok()
            .and_then(|v| v.get("status").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        "unsupported".to_string()
    }
}

pub fn request_apple_reminders_access() -> Result<(bool, String), String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_request_reminders_access()?;
        let granted = val.get("granted").and_then(Value::as_bool).unwrap_or(false);
        let status = val
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        Ok((granted, status))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Apple Reminders integration requires macOS.".to_string())
    }
}

pub fn list_apple_reminder_lists() -> Result<Vec<NativeReminderList>, String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_list_reminder_lists()?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to list Apple Reminder lists")
                .to_string());
        }
        serde_json::from_value(val.get("lists").cloned().unwrap_or(Value::Array(vec![])))
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Apple Reminders integration requires macOS.".to_string())
    }
}

pub fn fetch_apple_reminders(list_ids: &[String]) -> Result<Vec<NativeReminderItem>, String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({ "list_ids": list_ids }).to_string();
        let val = ffi::ek_fetch_reminders(&payload)?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to fetch Apple Reminders")
                .to_string());
        }
        serde_json::from_value(
            val.get("reminders")
                .cloned()
                .unwrap_or(Value::Array(vec![])),
        )
        .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = list_ids;
        Err("Apple Reminders integration requires macOS.".to_string())
    }
}

pub fn upsert_apple_reminder(payload: &Value) -> Result<(String, String), String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::ek_upsert_reminder(&payload.to_string())?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed to upsert Apple Reminder")
                .to_string());
        }
        let id = val
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let updated_at = val
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok((id, updated_at))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = payload;
        Err("Apple Reminders integration requires macOS.".to_string())
    }
}

pub fn notification_auth_status() -> String {
    #[cfg(target_os = "macos")]
    {
        ffi::un_auth_status()
            .ok()
            .and_then(|v| v.get("status").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        "unsupported".to_string()
    }
}

pub fn request_notification_auth() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let val = ffi::un_request_auth()?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Notification authorization unavailable")
                .to_string());
        }
        Ok(val.get("granted").and_then(Value::as_bool).unwrap_or(false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Native macOS notifications require macOS.".to_string())
    }
}

pub fn schedule_native_notification(
    identifier: &str,
    title: &str,
    body: &str,
    delay_seconds: f64,
) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({
            "identifier": identifier,
            "title": title,
            "body": body,
            "delay_seconds": delay_seconds.max(1.0),
        })
        .to_string();
        let val = ffi::un_schedule_notification(&payload)?;
        Ok(val.get("ok").and_then(Value::as_bool).unwrap_or(false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (identifier, title, body, delay_seconds);
        Ok(false)
    }
}

pub fn cancel_native_notification(identifier: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = ffi::un_cancel_notification(identifier);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = identifier;
        Ok(())
    }
}

pub fn start_eventkit_change_observer() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::ek_start_change_observer()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderedPdfPageVisual {
    pub page_number: usize,
    pub width: usize,
    pub height: usize,
    pub dominant_bg_hex: String,
    pub is_light_background: bool,
    pub accent_colors: Vec<String>,
    pub png_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfVisualInspection {
    pub page_count: usize,
    pub rendered_pages: Vec<RenderedPdfPageVisual>,
}

pub fn inspect_and_render_pdf(
    pdf_path: Option<&str>,
    pdf_base64: Option<&str>,
    pages: &[usize],
    max_dimension: usize,
    include_png: bool,
) -> Result<PdfVisualInspection, String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({
            "pdf_path": pdf_path,
            "pdf_base64": pdf_base64,
            "pages": pages,
            "max_dimension": max_dimension,
            "include_png": include_png,
        })
        .to_string();
        let val = ffi::pdf_inspect_and_render(&payload)?;
        if !val.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("PDFKit render failed")
                .to_string());
        }
        let page_count = val.get("page_count").and_then(Value::as_u64).unwrap_or(0) as usize;
        let rendered_pages: Vec<RenderedPdfPageVisual> = val
            .get("rendered_pages")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        Ok(PdfVisualInspection {
            page_count,
            rendered_pages,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pdf_path, pdf_base64, pages, max_dimension, include_png);
        Err("PDFKit visual rendering requires macOS.".to_string())
    }
}

pub fn eventkit_change_generation() -> u64 {
    #[cfg(target_os = "macos")]
    {
        ffi::ek_change_generation()
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}

pub fn configure_floating_window(ns_window_ptr: *mut std::ffi::c_void) -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::configure_floating_window(ns_window_ptr)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ns_window_ptr;
        false
    }
}

pub fn show_floating_window(
    ns_window_ptr: *mut std::ffi::c_void,
    anchor: &str,
    width: f64,
    height: f64,
    should_focus: bool,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::show_floating_window(ns_window_ptr, anchor, width, height, should_focus)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ns_window_ptr, anchor, width, height, should_focus);
        false
    }
}

pub fn hide_floating_window() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::hide_floating_window()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn floating_panel_blur_generation() -> u64 {
    #[cfg(target_os = "macos")]
    {
        ffi::floating_panel_blur_generation()
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}

pub fn floating_panel_escape_generation() -> u64 {
    #[cfg(target_os = "macos")]
    {
        ffi::floating_panel_escape_generation()
    }
    #[cfg(not(target_os = "macos"))]
    {
        0
    }
}

pub fn start_floating_window_drag() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::start_floating_window_drag()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn reset_floating_window_positions() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::reset_floating_window_positions()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn clipboard_file_paths() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        ffi::clipboard_file_paths()
            .ok()
            .and_then(|v| v.get("paths").and_then(Value::as_array).cloned())
            .map(|arr| {
                arr.into_iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeVoicePermissions {
    pub microphone: String,
    pub speech: String,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeVoiceState {
    pub state: String,
    pub audio_level: f64,
    pub waveform: Vec<f64>,
    pub partial_transcript: String,
    pub final_transcript: String,
    pub audio_wav_base64: Option<String>,
    pub has_speech: bool,
    pub utterance_ready: bool,
    pub is_speaking: bool,
    pub speech_finished: bool,
    pub error: Option<String>,
}

pub fn voice_permissions_status() -> Result<NativeVoicePermissions, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_permissions_status()?;
        Ok(NativeVoicePermissions {
            microphone: v
                .get("microphone")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            speech: v
                .get("speech")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            ready: v.get("ready").and_then(Value::as_bool).unwrap_or(false),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(NativeVoicePermissions {
            microphone: "unsupported".to_string(),
            speech: "unsupported".to_string(),
            ready: false,
        })
    }
}

pub fn voice_request_permissions() -> Result<NativeVoicePermissions, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_request_permissions()?;
        Ok(NativeVoicePermissions {
            microphone: v
                .get("microphone")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            speech: v
                .get("speech")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            ready: v.get("ready").and_then(Value::as_bool).unwrap_or(false),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Native Voice Mode requires macOS.".to_string())
    }
}

pub fn voice_start_listening(
    locale: &str,
    auto_finalize: bool,
    silence_timeout: f64,
) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_start_listening(locale, auto_finalize, silence_timeout)?;
        if !v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed starting microphone listening")
                .to_string());
        }
        Ok(v.get("state")
            .and_then(Value::as_str)
            .unwrap_or("listening")
            .to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (locale, auto_finalize, silence_timeout);
        Err("Native Voice Mode requires macOS.".to_string())
    }
}

pub fn voice_pause_listening() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_pause_listening()?;
        Ok(v.get("state")
            .and_then(Value::as_str)
            .unwrap_or("paused")
            .to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok("paused".to_string())
    }
}

pub fn voice_stop_session() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = ffi::voice_stop_session()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

pub fn voice_poll_state() -> Result<NativeVoiceState, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_poll_state()?;
        Ok(NativeVoiceState {
            state: v
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("idle")
                .to_string(),
            audio_level: v.get("audio_level").and_then(Value::as_f64).unwrap_or(0.0),
            waveform: v
                .get("waveform")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_else(|| vec![0.08; 16]),
            partial_transcript: v
                .get("partial_transcript")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            final_transcript: v
                .get("final_transcript")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            audio_wav_base64: v
                .get("audio_wav_base64")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            has_speech: v
                .get("has_speech")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            utterance_ready: v
                .get("utterance_ready")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            is_speaking: v
                .get("is_speaking")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            speech_finished: v
                .get("speech_finished")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            error: v.get("error").and_then(Value::as_str).map(str::to_string),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(NativeVoiceState {
            state: "idle".to_string(),
            audio_level: 0.0,
            waveform: vec![0.08; 16],
            partial_transcript: String::new(),
            final_transcript: String::new(),
            audio_wav_base64: None,
            has_speech: false,
            utterance_ready: false,
            is_speaking: false,
            speech_finished: false,
            error: None,
        })
    }
}

pub fn voice_speak_text(text: &str, locale: &str, rate: f64, enqueue: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({
            "text": text,
            "locale": locale,
            "rate": rate,
            "enqueue": enqueue
        })
        .to_string();
        let v = ffi::voice_speak_text(&payload)?;
        if !v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed speaking text")
                .to_string());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, locale, rate, enqueue);
        Ok(())
    }
}

pub fn voice_play_audio_base64(audio_base64: &str, enqueue: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let payload = serde_json::json!({
            "audio_base64": audio_base64,
            "enqueue": enqueue
        })
        .to_string();
        let v = ffi::voice_play_audio_base64(&payload)?;
        if !v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            return Err(v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Failed playing audio")
                .to_string());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (audio_base64, enqueue);
        Ok(())
    }
}

pub fn voice_stop_speaking() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = ffi::voice_stop_speaking()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

pub fn voice_finish_utterance() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_finish_utterance()?;
        Ok(v.get("finalized").and_then(Value::as_bool).unwrap_or(false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(false)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeVoiceChunk {
    pub has_chunk: bool,
    pub transcript: Option<String>,
    pub audio_wav_base64: Option<String>,
}

pub fn voice_flush_chunk() -> Result<NativeVoiceChunk, String> {
    #[cfg(target_os = "macos")]
    {
        let v = ffi::voice_flush_chunk()?;
        Ok(NativeVoiceChunk {
            has_chunk: v.get("has_chunk").and_then(Value::as_bool).unwrap_or(false),
            transcript: v
                .get("transcript")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            audio_wav_base64: v
                .get("audio_wav_base64")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(NativeVoiceChunk {
            has_chunk: false,
            transcript: None,
            audio_wav_base64: None,
        })
    }
}

pub fn screen_capture_permission_status() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::screen_capture_permission_status()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn request_screen_capture_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        ffi::request_screen_capture_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn open_screen_recording_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .status()
            .map_err(|e| format!("Failed to open macOS Screen Recording settings: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Screen Recording settings shortcut is only supported on macOS.".to_string())
    }
}
