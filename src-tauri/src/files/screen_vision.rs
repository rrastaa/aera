use std::fs;
use std::path::Path;
use std::process::Command;

use chrono::Local;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;
use crate::database::repositories::files::FileRecord;
use crate::files::storage;
use crate::native::macos_bridge;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenCaptureMode {
    Area,
    FullScreen,
}

impl ScreenCaptureMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fullscreen" | "full" | "full_screen" | "screen" => Self::FullScreen,
            _ => Self::Area,
        }
    }

    pub fn filename_prefix(self) -> &'static str {
        match self {
            Self::Area => "screen-snip",
            Self::FullScreen => "screen-full",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ScreenCaptureOutcome {
    pub captured: bool,
    pub cancelled: bool,
    pub permission_denied: bool,
    pub file: Option<FileRecord>,
    pub error: Option<String>,
}

pub fn clamp_max_dimension(raw: Option<u32>) -> u32 {
    raw.unwrap_or(1600).clamp(800, 3200)
}

pub fn build_capture_filename(mode: ScreenCaptureMode, ext: &str) -> String {
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    format!("{}-{}.{}", mode.filename_prefix(), stamp, ext)
}

pub enum RawScreenCapture {
    Captured {
        bytes: Vec<u8>,
        filename: String,
        mime: String,
    },
    Cancelled,
    PermissionDenied(String),
}

/// Runs the blocking macOS `screencapture` + `sips` optimization without touching SQLite
/// so it can safely execute inside `tokio::task::spawn_blocking`.
pub fn capture_screen_raw(
    app_data_dir: &Path,
    mode: ScreenCaptureMode,
    max_dimension_px: Option<u32>,
) -> Result<RawScreenCapture, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_data_dir, mode, max_dimension_px);
        return Err("Screen Vision is currently supported on macOS only.".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        // Note: Do NOT gate `/usr/sbin/screencapture` behind `CGPreflightScreenCaptureAccess()` /
        // `CGRequestScreenCaptureAccess()`. On macOS, `CGPreflightScreenCaptureAccess()` caches
        // `false` for the lifetime of a process (and resets on every `tauri dev` recompile),
        // causing endless permission prompts even when Screen Recording is already granted.
        // Calling `/usr/sbin/screencapture` directly works seamlessly as soon as permission is active.
        let tmp_dir = app_data_dir
            .join("tmp")
            .join(format!("screen-vision-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir)
            .map_err(|e| format!("Failed to create Screen Vision temp directory: {e}"))?;

        let raw_png = tmp_dir.join("capture.png");
        let optimized_jpg = tmp_dir.join("capture.jpg");

        let mut cmd = Command::new("/usr/sbin/screencapture");
        match mode {
            ScreenCaptureMode::Area => {
                cmd.args(["-i", "-x", "-t", "png"]);
            }
            ScreenCaptureMode::FullScreen => {
                cmd.args(["-x", "-t", "png"]);
            }
        }
        cmd.arg(&raw_png);

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to launch macOS screencapture: {e}"))?;

        if !raw_png.exists() {
            let _ = fs::remove_dir_all(&tmp_dir);
            let stderr_lower = String::from_utf8_lossy(&output.stderr).to_lowercase();
            let looks_denied = !output.status.success()
                && (stderr_lower.contains("could not create image")
                    || stderr_lower.contains("permission")
                    || stderr_lower.contains("denied")
                    || (mode == ScreenCaptureMode::FullScreen
                        && !macos_bridge::screen_capture_permission_status()));
            if looks_denied {
                return Ok(RawScreenCapture::PermissionDenied(
                    "Izin macOS Screen Recording diperlukan. Aktifkan AERA (atau Terminal saat mode dev) di System Settings → Privacy & Security → Screen Recording, lalu restart aplikasi."
                        .to_string(),
                ));
            }
            return Ok(RawScreenCapture::Cancelled);
        }

        let max_dim = clamp_max_dimension(max_dimension_px);
        let sips_ok = Command::new("/usr/bin/sips")
            .args([
                "-Z",
                &max_dim.to_string(),
                "-s",
                "format",
                "jpeg",
                "-s",
                "formatOptions",
                "85",
            ])
            .arg(&raw_png)
            .arg("--out")
            .arg(&optimized_jpg)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        let (final_bytes, final_ext, final_mime) = if sips_ok && optimized_jpg.exists() {
            let bytes = fs::read(&optimized_jpg)
                .map_err(|e| format!("Failed reading optimized screenshot: {e}"))?;
            (bytes, "jpg", "image/jpeg")
        } else {
            let bytes = fs::read(&raw_png)
                .map_err(|e| format!("Failed reading raw screenshot: {e}"))?;
            (bytes, "png", "image/png")
        };

        let _ = fs::remove_dir_all(&tmp_dir);

        if final_bytes.is_empty() {
            return Ok(RawScreenCapture::Cancelled);
        }

        Ok(RawScreenCapture::Captured {
            bytes: final_bytes,
            filename: build_capture_filename(mode, final_ext),
            mime: final_mime.to_string(),
        })
    }
}

pub fn persist_raw_screen_capture(
    db: &Database,
    app_data_dir: &Path,
    raw: RawScreenCapture,
    conversation_id: Option<&str>,
) -> Result<ScreenCaptureOutcome, String> {
    match raw {
        RawScreenCapture::Cancelled => Ok(ScreenCaptureOutcome {
            captured: false,
            cancelled: true,
            permission_denied: false,
            file: None,
            error: None,
        }),
        RawScreenCapture::PermissionDenied(msg) => Ok(ScreenCaptureOutcome {
            captured: false,
            cancelled: false,
            permission_denied: true,
            file: None,
            error: Some(msg),
        }),
        RawScreenCapture::Captured {
            bytes,
            filename,
            mime,
        } => {
            let stored = storage::store_uploaded_file(
                db,
                app_data_dir,
                &filename,
                Some(&mime),
                &bytes,
                conversation_id,
                None,
            )?;
            Ok(ScreenCaptureOutcome {
                captured: true,
                cancelled: false,
                permission_denied: false,
                file: Some(stored.record),
                error: None,
            })
        }
    }
}

/// Captures the user's screen (either interactive Area Snip or silent Full Screen) on macOS,
/// optimizes the image via `sips` for fast multimodal AI vision, and persists it into AERA's file library.
pub fn capture_screen_to_file(
    db: &Database,
    app_data_dir: &Path,
    mode: ScreenCaptureMode,
    max_dimension_px: Option<u32>,
    conversation_id: Option<&str>,
) -> Result<ScreenCaptureOutcome, String> {
    let raw = capture_screen_raw(app_data_dir, mode, max_dimension_px)?;
    persist_raw_screen_capture(db, app_data_dir, raw, conversation_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modes_and_clamps_dimensions() {
        assert_eq!(ScreenCaptureMode::parse("area"), ScreenCaptureMode::Area);
        assert_eq!(ScreenCaptureMode::parse("snip"), ScreenCaptureMode::Area);
        assert_eq!(
            ScreenCaptureMode::parse("fullscreen"),
            ScreenCaptureMode::FullScreen
        );
        assert_eq!(
            ScreenCaptureMode::parse("full_screen"),
            ScreenCaptureMode::FullScreen
        );
        assert_eq!(clamp_max_dimension(None), 1600);
        assert_eq!(clamp_max_dimension(Some(200)), 800);
        assert_eq!(clamp_max_dimension(Some(2400)), 2400);
        assert_eq!(clamp_max_dimension(Some(9999)), 3200);
        assert!(build_capture_filename(ScreenCaptureMode::Area, "jpg").starts_with("screen-snip-"));
        assert!(
            build_capture_filename(ScreenCaptureMode::FullScreen, "jpg")
                .starts_with("screen-full-")
        );
    }
}
