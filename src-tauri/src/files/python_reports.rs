use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::database::Database;
use crate::database::repositories::files::{self as file_repo, FileRecord};
use crate::files::storage;

static REPORT_VENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
const REPORT_VENV_INSTALL_TIMEOUT_SECS: u64 = 240;
const REPORT_SCRIPT_EXEC_TIMEOUT_SECS: u64 = 60;
const MAX_SCRIPT_CHARS: usize = 90_000;

#[derive(Debug, Clone, Deserialize)]
pub struct PythonDocxSpec {
    pub title: String,
    #[serde(default)]
    pub filename: Option<String>,
    pub python_code: String,
    #[serde(default)]
    pub template_file_id: Option<String>,
    #[serde(default)]
    pub also_export_pdf: bool,
    #[serde(default)]
    pub asset_file_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PythonPdfSpec {
    pub title: String,
    #[serde(default)]
    pub filename: Option<String>,
    pub python_code: String,
    #[serde(default)]
    pub asset_file_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonReportOutcome {
    pub primary_file: FileRecord,
    pub secondary_pdf_file: Option<FileRecord>,
    pub job_id: String,
    pub validation_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportTemplateProfile {
    pub file_id: String,
    pub filename: String,
    pub format: String, // "docx" | "pdf"
    pub page_size: String,
    pub margins_cm: Value,
    pub primary_font: String,
    pub line_spacing: String,
    pub page_count: usize,
    pub table_count: usize,
    pub image_count: usize,
    pub headers: Vec<String>,
    pub footers: Vec<String>,
    pub placeholders: Vec<String>,
    pub headings: Vec<Value>,
    pub sample_paragraphs: Vec<Value>,
    #[serde(default)]
    pub has_cover_page: bool,
    #[serde(default)]
    pub cover_paragraphs: Vec<String>,
    #[serde(default)]
    pub tables_preview: Vec<Value>,
    pub summary: String,
}

fn find_host_python3() -> Option<PathBuf> {
    let candidates = [
        "/opt/homebrew/bin/python3",
        "/usr/local/bin/python3",
        "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
        "/usr/bin/python3",
        "python3",
    ];
    for cand in candidates {
        let ok = Command::new(cand)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Some(PathBuf::from(cand));
        }
    }
    None
}

pub fn find_soffice() -> Option<PathBuf> {
    let candidates = [
        "/opt/homebrew/bin/soffice",
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "/usr/local/bin/soffice",
        "soffice",
    ];
    for cand in candidates {
        let ok = Command::new(cand)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Some(PathBuf::from(cand));
        }
    }
    None
}

fn python_has_report_libs(python_bin: &Path) -> bool {
    Command::new(python_bin)
        .args(["-c", "import docx, reportlab, pypdf, pdfplumber, PIL"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_command_with_timeout(
    mut cmd: Command,
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn process: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|e| format!("Failed collecting process output: {e}"))?;
                let code = output.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                return Ok((code, stdout, stderr));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "Process timed out after {} seconds.",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Failed waiting for process: {e}"));
            }
        }
    }
}

/// Ensures an isolated Python virtualenv with `python-docx`, `Pillow`, `reportlab`, `pypdf`,
/// and `pdfplumber` is ready under `<app_data_dir>/python-reports-venv` (installed once on demand).
pub fn ensure_python_reports_runtime(app_data_dir: &Path) -> Result<PathBuf, String> {
    let venv_dir = app_data_dir.join("python-reports-venv");
    let venv_python = if cfg!(windows) {
        venv_dir.join("Scripts").join("python.exe")
    } else {
        venv_dir.join("bin").join("python3")
    };

    if venv_python.exists() && python_has_report_libs(&venv_python) {
        return Ok(venv_python);
    }

    let lock = REPORT_VENV_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock
        .lock()
        .map_err(|_| "Python reports runtime lock poisoned".to_string())?;

    if venv_python.exists() && python_has_report_libs(&venv_python) {
        return Ok(venv_python);
    }

    let host_python = find_host_python3().ok_or_else(|| {
        "Python 3 was not found on this Mac. Install Python 3 (e.g. `brew install python`)."
            .to_string()
    })?;

    if python_has_report_libs(&host_python) {
        return Ok(host_python);
    }

    if let Some(parent) = venv_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating AERA runtime directory: {e}"))?;
    }

    if !venv_python.exists() {
        let mut venv_cmd = Command::new(&host_python);
        venv_cmd.args(["-m", "venv", &venv_dir.to_string_lossy()]);
        let (code, _, stderr) = run_command_with_timeout(venv_cmd, Duration::from_secs(60))?;
        if code != 0 {
            return Err(format!(
                "Failed creating Python reports virtualenv (exit {code}): {}",
                stderr.trim()
            ));
        }
    }

    let venv_pip = if cfg!(windows) {
        venv_dir.join("Scripts").join("pip.exe")
    } else {
        venv_dir.join("bin").join("pip")
    };
    let mut pip_cmd = Command::new(&venv_pip);
    pip_cmd.args([
        "install",
        "--disable-pip-version-check",
        "--no-input",
        "--quiet",
        "python-docx",
        "Pillow",
        "reportlab",
        "pypdf",
        "pdfplumber",
    ]);
    let (code, stdout, stderr) = run_command_with_timeout(
        pip_cmd,
        Duration::from_secs(REPORT_VENV_INSTALL_TIMEOUT_SECS),
    )?;
    if code != 0 {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        return Err(format!(
            "Failed installing report libraries in Python virtualenv (exit {code}): {detail}"
        ));
    }

    if !python_has_report_libs(&venv_python) {
        return Err(
            "Python report libraries installed but verification import failed.".to_string(),
        );
    }

    Ok(venv_python)
}

fn python_has_matplotlib(python_bin: &Path) -> bool {
    Command::new(python_bin)
        .args(["-c", "import matplotlib"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Ensures `matplotlib` is installed in the isolated Python runtime (on-demand, once).
pub fn ensure_matplotlib_runtime(app_data_dir: &Path) -> Result<PathBuf, String> {
    let python_bin = ensure_python_reports_runtime(app_data_dir)?;
    if python_has_matplotlib(&python_bin) {
        return Ok(python_bin);
    }

    let lock = REPORT_VENV_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock
        .lock()
        .map_err(|_| "Python reports runtime lock poisoned".to_string())?;

    if python_has_matplotlib(&python_bin) {
        return Ok(python_bin);
    }

    let venv_dir = app_data_dir.join("python-reports-venv");
    let venv_pip = if cfg!(windows) {
        venv_dir.join("Scripts").join("pip.exe")
    } else {
        venv_dir.join("bin").join("pip")
    };
    if !venv_pip.exists() {
        return Err("Python virtualenv pip was not found for matplotlib installation.".to_string());
    }

    let mut pip_cmd = Command::new(&venv_pip);
    pip_cmd.args([
        "install",
        "--disable-pip-version-check",
        "--no-input",
        "--quiet",
        "matplotlib",
    ]);
    let (code, stdout, stderr) = run_command_with_timeout(
        pip_cmd,
        Duration::from_secs(REPORT_VENV_INSTALL_TIMEOUT_SECS),
    )?;
    if code != 0 {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        return Err(format!("Failed installing matplotlib (exit {code}): {detail}"));
    }
    Ok(python_bin)
}

/// Executes a sandboxed `matplotlib` chart script (`OUTPUT_PATH` pre-defined, `MPLBACKEND=Agg`)
/// and returns a `data:image/png;base64,...` data URL.
pub fn render_matplotlib_chart_to_data_url(
    app_data_dir: &Path,
    python_code: &str,
) -> Result<String, String> {
    validate_python_report_script(python_code, "chart")?;
    let python_bin = ensure_matplotlib_runtime(app_data_dir)?;

    let sandbox_dir = app_data_dir
        .join("tmp")
        .join(format!("quiz-chart-{}", Uuid::new_v4()));
    fs::create_dir_all(&sandbox_dir)
        .map_err(|e| format!("Failed creating chart sandbox: {e}"))?;

    let output_path = sandbox_dir.join("chart.png");
    let prelude = format!(
        "import matplotlib\nmatplotlib.use('Agg')\nimport matplotlib.pyplot as plt\nOUTPUT_PATH = {}\nplt.rcParams['figure.facecolor'] = '#0f172a'\nplt.rcParams['axes.facecolor'] = '#1e293b'\nplt.rcParams['axes.edgecolor'] = '#64748b'\nplt.rcParams['axes.labelcolor'] = '#e2e8f0'\nplt.rcParams['xtick.color'] = '#cbd5e1'\nplt.rcParams['ytick.color'] = '#cbd5e1'\nplt.rcParams['text.color'] = '#f8fafc'\nplt.rcParams['grid.color'] = '#334155'\n\n",
        serde_json::to_string(&output_path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "\"chart.png\"".to_string()),
    );
    let mut full_script = format!("{prelude}{python_code}");
    if !full_script.contains("savefig") {
        full_script.push_str("\nplt.tight_layout()\nplt.savefig(OUTPUT_PATH, dpi=150, bbox_inches='tight')\n");
    }

    let script_path = sandbox_dir.join("render_chart.py");
    fs::write(&script_path, &full_script)
        .map_err(|e| format!("Failed writing chart script: {e}"))?;

    let mut cmd = Command::new(&python_bin);
    cmd.current_dir(&sandbox_dir)
        .env("MPLBACKEND", "Agg")
        .args(["-I", "render_chart.py"]);
    let exec_res = run_command_with_timeout(cmd, Duration::from_secs(20));
    let (code, _stdout, stderr) = match exec_res {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_dir_all(&sandbox_dir);
            return Err(err);
        }
    };

    if code != 0 || !output_path.exists() {
        let _ = fs::remove_dir_all(&sandbox_dir);
        return Err(format!(
            "Chart rendering failed (exit {code}): {}",
            stderr.trim()
        ));
    }

    let bytes = fs::read(&output_path)
        .map_err(|e| format!("Failed reading rendered chart PNG: {e}"))?;
    let _ = fs::remove_dir_all(&sandbox_dir);

    if bytes.len() < 100 || !bytes.starts_with(b"\x89PNG") {
        return Err("Rendered chart output is not a valid PNG image.".to_string());
    }

    let b64 = crate::files::adapters::encode_base64(&bytes);
    Ok(format!("data:image/png;base64,{b64}"))
}

/// Static safety check blocking shell execution, network access, and dangerous builtins.
pub fn validate_python_report_script(code: &str, expect_kind: &str) -> Result<(), String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err("Python script cannot be empty.".to_string());
    }
    if trimmed.len() > MAX_SCRIPT_CHARS {
        return Err(format!(
            "Python script is too large ({} chars; max {MAX_SCRIPT_CHARS}).",
            trimmed.len()
        ));
    }

    let forbidden_patterns = [
        ("import subprocess", "subprocess is not allowed"),
        ("from subprocess", "subprocess is not allowed"),
        ("import socket", "network sockets are not allowed"),
        ("from socket", "network sockets are not allowed"),
        ("import urllib", "network requests are not allowed"),
        ("from urllib", "network requests are not allowed"),
        ("import requests", "network requests are not allowed"),
        ("from requests", "network requests are not allowed"),
        ("import http", "network requests are not allowed"),
        ("from http", "network requests are not allowed"),
        ("import shutil", "shutil is not allowed"),
        ("from shutil", "shutil is not allowed"),
        ("import ctypes", "ctypes is not allowed"),
        ("from ctypes", "ctypes is not allowed"),
        ("os.system", "os.system is not allowed"),
        ("os.popen", "os.popen is not allowed"),
        ("os.exec", "os.exec* is not allowed"),
        ("os.spawn", "os.spawn* is not allowed"),
        ("os.remove", "os.remove is not allowed"),
        ("os.unlink", "os.unlink is not allowed"),
        ("__import__", "dynamic __import__ is not allowed"),
        ("eval(", "eval() is not allowed"),
        ("exec(", "exec() is not allowed"),
    ];

    let lower = trimmed.to_lowercase();
    for (pat, reason) in forbidden_patterns {
        if lower.contains(pat) {
            return Err(format!("Unsafe Python script rejected: {reason}."));
        }
    }

    if expect_kind != "chart" && !trimmed.contains("OUTPUT_PATH") {
        return Err(
            "Python script must write the generated file to the pre-defined `OUTPUT_PATH` variable."
                .to_string(),
        );
    }
    if expect_kind == "docx" && !trimmed.contains(".save(") {
        return Err("DOCX Python script must save using `doc.save(OUTPUT_PATH)`.".to_string());
    }

    Ok(())
}

/// Inspects an uploaded `.docx` or `.pdf` report template using Python to extract its
/// page geometry, margins, fonts, styles, headers/footers, logos, placeholders, and section outline.
pub fn inspect_report_template(
    db: &Database,
    app_data_dir: &Path,
    file_id: &str,
) -> Result<ReportTemplateProfile, String> {
    let (record, bytes) = storage::read_file_bytes(db, app_data_dir, file_id)?;
    let ext = record.extension.to_ascii_lowercase();
    if ext != "docx" && ext != "pdf" {
        return Err(format!(
            "inspect_report_template only supports .docx and .pdf files (got .{}).",
            record.extension
        ));
    }

    let python_bin = ensure_python_reports_runtime(app_data_dir)?;

    let sandbox_dir = app_data_dir
        .join("tmp")
        .join(format!("report-inspect-{}", Uuid::new_v4()));
    fs::create_dir_all(&sandbox_dir)
        .map_err(|e| format!("Failed creating inspect sandbox: {e}"))?;
    let input_path = sandbox_dir.join(format!("template.{ext}"));
    fs::write(&input_path, &bytes)
        .map_err(|e| format!("Failed staging template for inspection: {e}"))?;

    let inspector_py = if ext == "docx" {
        DOCX_INSPECTOR_SCRIPT
    } else {
        PDF_INSPECTOR_SCRIPT
    };
    let script_path = sandbox_dir.join("inspect.py");
    fs::write(&script_path, inspector_py)
        .map_err(|e| format!("Failed writing inspector script: {e}"))?;

    let mut cmd = Command::new(&python_bin);
    cmd.current_dir(&sandbox_dir)
        .args(["-I", "inspect.py", &input_path.to_string_lossy()]);

    let exec_res = run_command_with_timeout(cmd, Duration::from_secs(30));
    let _ = fs::remove_dir_all(&sandbox_dir);

    let (code, stdout, stderr) = exec_res?;
    if code != 0 {
        return Err(format!(
            "Template inspection failed (exit {code}): {}",
            stderr.trim()
        ));
    }

    let raw: Value = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("Invalid inspector JSON output: {e}"))?;

    let page_size = raw
        .get("page_size")
        .and_then(Value::as_str)
        .unwrap_or("A4")
        .to_string();
    let margins_cm = raw.get("margins_cm").cloned().unwrap_or_else(|| json!({}));
    let primary_font = raw
        .get("primary_font")
        .and_then(Value::as_str)
        .unwrap_or("Default")
        .to_string();
    let line_spacing = raw
        .get("line_spacing")
        .and_then(Value::as_str)
        .unwrap_or("1.15")
        .to_string();
    let page_count = raw.get("page_count").and_then(Value::as_u64).unwrap_or(1) as usize;
    let table_count = raw.get("table_count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let image_count = raw.get("image_count").and_then(Value::as_u64).unwrap_or(0) as usize;

    let to_str_vec = |k: &str| -> Vec<String> {
        raw.get(k)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let to_val_vec = |k: &str| -> Vec<Value> {
        raw.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };

    let headers = to_str_vec("headers");
    let footers = to_str_vec("footers");
    let placeholders = to_str_vec("placeholders");
    let headings = to_val_vec("headings");
    let sample_paragraphs = to_val_vec("sample_paragraphs");
    let has_cover_page = raw
        .get("has_cover_page")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let cover_paragraphs = to_str_vec("cover_paragraphs");
    let tables_preview = to_val_vec("tables_preview");

    let summary = format!(
        "{} · Font {} · {}{} heading(s) · {} table(s) · {} image(s)",
        page_size,
        primary_font,
        if has_cover_page { "Cover Page · " } else { "" },
        headings.len(),
        table_count,
        image_count
    );

    Ok(ReportTemplateProfile {
        file_id: record.id,
        filename: record.display_name,
        format: ext,
        page_size,
        margins_cm,
        primary_font,
        line_spacing,
        page_count,
        table_count,
        image_count,
        headers,
        footers,
        placeholders,
        headings,
        sample_paragraphs,
        has_cover_page,
        cover_paragraphs,
        tables_preview,
        summary,
    })
}

/// Converts a `.docx` file to `.pdf` using locally installed LibreOffice (`soffice --headless`).
pub fn convert_docx_to_pdf_via_soffice(docx_path: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let soffice = find_soffice().ok_or_else(|| {
        "LibreOffice (`soffice`) is not installed on this Mac for direct DOCX→PDF conversion."
            .to_string()
    })?;

    let mut cmd = Command::new(&soffice);
    cmd.args([
        "--headless",
        "--convert-to",
        "pdf",
        "--outdir",
        &out_dir.to_string_lossy(),
        &docx_path.to_string_lossy(),
    ]);
    let (code, stdout, stderr) = run_command_with_timeout(cmd, Duration::from_secs(60))?;
    if code != 0 {
        return Err(format!(
            "LibreOffice DOCX→PDF conversion failed (exit {code}): {} {}",
            stderr.trim(),
            stdout.trim()
        ));
    }

    let stem = docx_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let pdf_path = out_dir.join(format!("{stem}.pdf"));
    if !pdf_path.exists() {
        return Err("LibreOffice conversion succeeded but output PDF file was not found.".to_string());
    }
    Ok(pdf_path)
}

fn sanitize_output_filename(raw: Option<&str>, title: &str, ext: &str) -> String {
    let base = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(title);
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim().trim_matches('.');
    let stem = if trimmed.is_empty() {
        "aera-report"
    } else {
        trimmed
    };
    let lower_ext = format!(".{ext}");
    if stem.to_ascii_lowercase().ends_with(&lower_ext) {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

fn extract_xml_text(fragment: &str) -> String {
    let mut out = String::new();
    let mut rest = fragment;
    while let Some(start) = rest.find("<w:t") {
        let after_tag = &rest[start..];
        let Some(gt) = after_tag.find('>') else { break };
        let content_start = &after_tag[gt + 1..];
        let Some(end) = content_start.find("</w:t>") else { break };
        out.push_str(&content_start[..end]);
        out.push(' ');
        rest = &content_start[end + 6..];
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Checks for structural defects in generated `.docx` XML (e.g. orphaned stacked tables left over
/// from `doc.paragraphs` deletion without removing `doc.tables`).
fn check_docx_body_structure(doc_xml: &str) -> Result<(), String> {
    let Some(body_start) = doc_xml.find("<w:body") else {
        return Ok(());
    };
    let after_body = &doc_xml[body_start..];
    let Some(gt) = after_body.find('>') else {
        return Ok(());
    };
    let body_content = &after_body[gt + 1..];
    let body_end = body_content.find("</w:body>").unwrap_or(body_content.len());
    let body = &body_content[..body_end];

    // Scan top-level <w:tbl> blocks and check if two tables appear back-to-back with no
    // non-empty paragraph text between them.
    let mut cursor = 0usize;
    let mut prev_was_table = false;
    let mut adjacent_table_pairs = 0usize;

    while cursor < body.len() {
        let slice = &body[cursor..];
        let next_tbl = slice.find("<w:tbl");
        let next_p = slice.find("<w:p");

        match (next_tbl, next_p) {
            (Some(ti), Some(pi)) if ti < pi => {
                // Verify it's actually `<w:tbl>` or `<w:tbl ` (not `<w:tblPr>` etc.)
                let after = slice.as_bytes().get(ti + 6).copied();
                if after == Some(b'>') || after == Some(b' ') {
                    if prev_was_table {
                        adjacent_table_pairs += 1;
                    }
                    prev_was_table = true;
                    // Advance past matching </w:tbl> (accounting for nested tables)
                    let mut depth = 1usize;
                    let mut pos = cursor + ti + 6;
                    while depth > 0 && pos < body.len() {
                        let rem = &body[pos..];
                        let open = rem.find("<w:tbl");
                        let close = rem.find("</w:tbl>");
                        match (open, close) {
                            (Some(o), Some(c)) if o < c => {
                                let ch = rem.as_bytes().get(o + 6).copied();
                                if ch == Some(b'>') || ch == Some(b' ') {
                                    depth += 1;
                                }
                                pos += o + 6;
                            }
                            (_, Some(c)) => {
                                depth -= 1;
                                pos += c + 8;
                            }
                            _ => {
                                pos = body.len();
                                break;
                            }
                        }
                    }
                    cursor = pos;
                } else {
                    cursor += ti + 6;
                }
            }
            (Some(ti), None) => {
                let after = slice.as_bytes().get(ti + 6).copied();
                if after == Some(b'>') || after == Some(b' ') {
                    if prev_was_table {
                        adjacent_table_pairs += 1;
                    }
                    prev_was_table = true;
                    if let Some(c) = slice[ti + 6..].find("</w:tbl>") {
                        cursor += ti + 6 + c + 8;
                    } else {
                        break;
                    }
                } else {
                    cursor += ti + 6;
                }
            }
            (_, Some(pi)) => {
                let after = slice.as_bytes().get(pi + 4).copied();
                if after == Some(b'>') || after == Some(b' ') {
                    if let Some(c) = slice[pi + 4..].find("</w:p>") {
                        let p_xml = &slice[pi..pi + 4 + c + 6];
                        if !extract_xml_text(p_xml).is_empty() {
                            prev_was_table = false;
                        }
                        cursor += pi + 4 + c + 6;
                    } else {
                        break;
                    }
                } else {
                    cursor += pi + 4;
                }
            }
            (None, None) => break,
        }
    }

    if adjacent_table_pairs >= 2 {
        return Err(format!(
            "DOCX layout sanity check failed: detected {adjacent_table_pairs} pairs of tables stacked directly back-to-back with no heading or caption paragraphs between them. This happens when old template tables were not cleared (deleting doc.paragraphs does NOT delete doc.tables). Fix: call `clear_body_after_cover(doc)` (to preserve cover) or `clear_body(doc)` BEFORE adding new sections, and always add a heading or caption paragraph before every table."
        ));
    }

    // Check paragraph quality: no raw Markdown hashes (`### `), no double bullets (`• •`), no lazy `...` truncation
    let mut raw_md_headings = 0usize;
    let mut double_bullets = 0usize;
    let mut lazy_ellipses = 0usize;
    let mut p_cursor = 0usize;
    while let Some(p_rel) = body[p_cursor..].find("<w:p") {
        let abs_p = p_cursor + p_rel;
        let after = body.as_bytes().get(abs_p + 4).copied();
        if after == Some(b'>') || after == Some(b' ') {
            if let Some(p_end_rel) = body[abs_p + 4..].find("</w:p>") {
                let p_xml = &body[abs_p..abs_p + 4 + p_end_rel + 6];
                let txt = extract_xml_text(p_xml);
                let trimmed = txt.trim();
                if trimmed.starts_with("### ") || trimmed.starts_with("## ") || trimmed.starts_with("# ") {
                    raw_md_headings += 1;
                }
                if trimmed.contains("• •") || trimmed.contains("•  •") || trimmed.contains("••") {
                    double_bullets += 1;
                }
                if trimmed.ends_with("...") || trimmed.starts_with("...") {
                    lazy_ellipses += 1;
                }
                p_cursor = abs_p + 4 + p_end_rel + 6;
                continue;
            }
        }
        p_cursor = abs_p + 4;
    }

    if raw_md_headings > 0 || double_bullets > 0 || lazy_ellipses >= 3 {
        let mut issues = Vec::new();
        if raw_md_headings > 0 {
            issues.push(format!("{raw_md_headings} raw Markdown heading(s) like `### ` leaked into document text"));
        }
        if double_bullets > 0 {
            issues.push(format!("{double_bullets} paragraph(s) with duplicate bullets `• •`"));
        }
        if lazy_ellipses >= 3 {
            issues.push(format!("{lazy_ellipses} paragraphs lazily abbreviated with `...` instead of including full text"));
        }
        return Err(format!(
            "DOCX content quality sanity check failed: {}. Fix: NEVER abbreviate the user's text with `...`, NEVER leave raw `###` or `**` Markdown syntax, and NEVER duplicate bullets. Simply pass `USER_MATERIAL` (which already holds the user's complete verbatim text!) directly into `add_markdown_content(doc, USER_MATERIAL, font_name=..., font_size_pt=..., line_spacing=...)`!",
            issues.join("; ")
        ));
    }

    Ok(())
}

fn validate_docx_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 100 || !bytes.starts_with(b"PK") {
        return Err("Generated file is not a valid .docx ZIP archive.".to_string());
    }
    let cursor = Cursor::new(bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Corrupt .docx archive: {e}"))?;
    let mut doc_xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|_| "Generated .docx is missing word/document.xml.".to_string())?
        .read_to_string(&mut doc_xml)
        .map_err(|e| format!("Failed reading word/document.xml: {e}"))?;

    check_docx_body_structure(&doc_xml)?;

    let para_count = doc_xml.matches("<w:p").count();
    let table_count = doc_xml.matches("<w:tbl").count();
    Ok(format!(
        "Validated .docx ({} bytes, {} paragraphs, {} tables)",
        bytes.len(),
        para_count,
        table_count
    ))
}

fn validate_pdf_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 100 || !bytes.starts_with(b"%PDF-") {
        return Err("Generated file is not a valid PDF document.".to_string());
    }
    Ok(format!("Validated .pdf ({} bytes)", bytes.len()))
}

fn extract_user_material_for_conversation(db: &Database, conversation_id: Option<&str>) -> String {
    let Some(conv_id) = conversation_id else {
        return String::new();
    };
    let Ok(msgs) = crate::database::repositories::message::list(db, conv_id.to_string()) else {
        return String::new();
    };
    let mut best = String::new();
    for m in msgs.into_iter().filter(|m| m.role == "user") {
        let mut cleaned = m.content.trim().to_string();
        if cleaned.starts_with("[GRILL_ME_MODE]") {
            cleaned = cleaned.trim_start_matches("[GRILL_ME_MODE]").trim().to_string();
        }
        if cleaned.starts_with("[Use Report Template:") {
            if let Some(end_bracket) = cleaned.find("]\n") {
                cleaned = cleaned[end_bracket + 2..].trim().to_string();
            } else if let Some(end_bracket) = cleaned.find(']') {
                cleaned = cleaned[end_bracket + 1..].trim().to_string();
            }
        }
        if cleaned.to_lowercase().starts_with("/grill-me") {
            cleaned = cleaned[9..].trim().to_string();
        }
        if cleaned.len() > best.len() && cleaned.len() >= 150 {
            best = cleaned;
        }
    }
    best
}

fn stage_assets(
    db: &Database,
    app_data_dir: &Path,
    sandbox_dir: &Path,
    asset_file_ids: &[String],
) -> HashMap<String, String> {
    let mut assets_map = HashMap::new();
    let assets_dir = sandbox_dir.join("assets");
    let _ = fs::create_dir_all(&assets_dir);
    for (idx, fid) in asset_file_ids.iter().enumerate() {
        if let Ok((rec, bytes)) = storage::read_file_bytes(db, app_data_dir, fid) {
            let ext = if rec.extension.is_empty() {
                "bin"
            } else {
                rec.extension.as_str()
            };
            let target = assets_dir.join(format!("asset_{idx}.{ext}"));
            if fs::write(&target, &bytes).is_ok() {
                assets_map.insert(fid.clone(), target.to_string_lossy().into_owned());
            }
        }
    }
    assets_map
}

/// Executes an AI-generated `python-docx` script in an isolated sandbox (supporting optional
/// `TEMPLATE_PATH` cloning and optional lossless LibreOffice `.pdf` export).
pub fn generate_docx_with_python(
    db: &Database,
    app_data_dir: &Path,
    spec: &PythonDocxSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<PythonReportOutcome, String> {
    validate_python_report_script(&spec.python_code, "docx")?;
    let python_bin = ensure_python_reports_runtime(app_data_dir)?;

    let job = file_repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        if spec.also_export_pdf { "docx+pdf" } else { "docx" },
        &spec.title,
        model_used,
        provider_used,
        Some(&json!({ "template_file_id": spec.template_file_id, "also_export_pdf": spec.also_export_pdf }).to_string()),
    )?;

    let sandbox_dir = app_data_dir
        .join("tmp")
        .join(format!("report-docx-{}", Uuid::new_v4()));
    fs::create_dir_all(&sandbox_dir)
        .map_err(|e| format!("Failed creating DOCX sandbox: {e}"))?;

    let filename = sanitize_output_filename(spec.filename.as_deref(), &spec.title, "docx");
    let output_path = sandbox_dir.join(&filename);
    let assets_map = stage_assets(db, app_data_dir, &sandbox_dir, &spec.asset_file_ids);

    let mut template_path_str: Option<String> = None;
    if let Some(tpl_id) = spec
        .template_file_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok((rec, bytes)) = storage::read_file_bytes(db, app_data_dir, tpl_id) {
            if rec.extension.eq_ignore_ascii_case("docx") {
                let tpl_file = sandbox_dir.join("template.docx");
                fs::write(&tpl_file, &bytes)
                    .map_err(|e| format!("Failed staging .docx template: {e}"))?;
                template_path_str = Some(tpl_file.to_string_lossy().into_owned());
            }
        }
    }

    let user_material = extract_user_material_for_conversation(db, conversation_id);
    let prelude = format!(
        "OUTPUT_PATH = {}\nTEMPLATE_PATH = {}\nASSETS = {}\nUSER_MATERIAL = {}\n\n{}\n\n",
        serde_json::to_string(&output_path.to_string_lossy().into_owned()).unwrap_or_else(|_| "\"output.docx\"".to_string()),
        match &template_path_str {
            Some(p) => serde_json::to_string(p).unwrap_or_else(|_| "None".to_string()),
            None => "None".to_string(),
        },
        serde_json::to_string(&assets_map).unwrap_or_else(|_| "{}".to_string()),
        serde_json::to_string(&user_material).unwrap_or_else(|_| "\"\"".to_string()),
        DOCX_PRELUDE_HELPERS,
    );
    let full_script = format!("{prelude}{}", spec.python_code);
    let script_path = sandbox_dir.join("build_docx.py");
    fs::write(&script_path, &full_script)
        .map_err(|e| format!("Failed writing DOCX script: {e}"))?;

    let mut cmd = Command::new(&python_bin);
    cmd.current_dir(&sandbox_dir).args(["-I", "build_docx.py"]);
    let exec_res = run_command_with_timeout(cmd, Duration::from_secs(REPORT_SCRIPT_EXEC_TIMEOUT_SECS));

    let (code, stdout, stderr) = match exec_res {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_dir_all(&sandbox_dir);
            let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    if code != 0 || !output_path.exists() {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("Script exited with code {code} without creating OUTPUT_PATH.")
        };
        let _ = fs::remove_dir_all(&sandbox_dir);
        let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&detail));
        return Err(format!("Python DOCX generation failed:\n{detail}"));
    }

    let docx_bytes = fs::read(&output_path)
        .map_err(|e| format!("Failed reading generated .docx: {e}"))?;
    let mut validation = match validate_docx_bytes(&docx_bytes) {
        Ok(v) => v,
        Err(err) => {
            let _ = fs::remove_dir_all(&sandbox_dir);
            let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let primary_file = storage::store_generated_file(
        db,
        app_data_dir,
        &filename,
        "docx",
        &docx_bytes,
        conversation_id,
        message_id,
        Some(validation.clone()),
    )?;

    let mut secondary_pdf_file: Option<FileRecord> = None;
    if spec.also_export_pdf {
        match convert_docx_to_pdf_via_soffice(&output_path, &sandbox_dir) {
            Ok(pdf_path) => {
                if let Ok(pdf_bytes) = fs::read(&pdf_path) {
                    if let Ok(pdf_val) = validate_pdf_bytes(&pdf_bytes) {
                        let pdf_name = sanitize_output_filename(
                            Some(filename.trim_end_matches(".docx")),
                            &spec.title,
                            "pdf",
                        );
                        if let Ok(saved_pdf) = storage::store_generated_file(
                            db,
                            app_data_dir,
                            &pdf_name,
                            "pdf",
                            &pdf_bytes,
                            conversation_id,
                            message_id,
                            Some(pdf_val.clone()),
                        ) {
                            validation.push_str(&format!(" + {pdf_val} (via LibreOffice)"));
                            secondary_pdf_file = Some(saved_pdf);
                        }
                    }
                }
            }
            Err(conv_err) => {
                validation.push_str(&format!(" (PDF export skipped: {conv_err})"));
            }
        }
    }

    let _ = fs::remove_dir_all(&sandbox_dir);
    let _ = file_repo::finish_generation_job(
        db,
        &job.id,
        "completed",
        Some(&primary_file.id),
        Some(&validation),
        None,
    );

    Ok(PythonReportOutcome {
        primary_file,
        secondary_pdf_file,
        job_id: job.id,
        validation_summary: validation,
    })
}

/// Executes an AI-generated `reportlab` PDF script in an isolated sandbox and stores the resulting `.pdf`.
pub fn generate_pdf_with_python(
    db: &Database,
    app_data_dir: &Path,
    spec: &PythonPdfSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<PythonReportOutcome, String> {
    validate_python_report_script(&spec.python_code, "pdf")?;
    let python_bin = ensure_python_reports_runtime(app_data_dir)?;

    let job = file_repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        "pdf",
        &spec.title,
        model_used,
        provider_used,
        None,
    )?;

    let sandbox_dir = app_data_dir
        .join("tmp")
        .join(format!("report-pdf-{}", Uuid::new_v4()));
    fs::create_dir_all(&sandbox_dir)
        .map_err(|e| format!("Failed creating PDF sandbox: {e}"))?;

    let filename = sanitize_output_filename(spec.filename.as_deref(), &spec.title, "pdf");
    let output_path = sandbox_dir.join(&filename);
    let assets_map = stage_assets(db, app_data_dir, &sandbox_dir, &spec.asset_file_ids);

    let prelude = format!(
        "OUTPUT_PATH = {}\nASSETS = {}\n\n",
        serde_json::to_string(&output_path.to_string_lossy().into_owned()).unwrap_or_else(|_| "\"output.pdf\"".to_string()),
        serde_json::to_string(&assets_map).unwrap_or_else(|_| "{}".to_string()),
    );
    let full_script = format!("{prelude}{}", spec.python_code);
    let script_path = sandbox_dir.join("build_pdf.py");
    fs::write(&script_path, &full_script)
        .map_err(|e| format!("Failed writing PDF script: {e}"))?;

    let mut cmd = Command::new(&python_bin);
    cmd.current_dir(&sandbox_dir).args(["-I", "build_pdf.py"]);
    let exec_res = run_command_with_timeout(cmd, Duration::from_secs(REPORT_SCRIPT_EXEC_TIMEOUT_SECS));

    let (code, stdout, stderr) = match exec_res {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_dir_all(&sandbox_dir);
            let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    if code != 0 || !output_path.exists() {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("Script exited with code {code} without creating OUTPUT_PATH.")
        };
        let _ = fs::remove_dir_all(&sandbox_dir);
        let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&detail));
        return Err(format!("Python PDF generation failed:\n{detail}"));
    }

    let pdf_bytes = fs::read(&output_path)
        .map_err(|e| format!("Failed reading generated .pdf: {e}"))?;
    let validation = match validate_pdf_bytes(&pdf_bytes) {
        Ok(v) => v,
        Err(err) => {
            let _ = fs::remove_dir_all(&sandbox_dir);
            let _ = file_repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let primary_file = storage::store_generated_file(
        db,
        app_data_dir,
        &filename,
        "pdf",
        &pdf_bytes,
        conversation_id,
        message_id,
        Some(validation.clone()),
    )?;

    let _ = fs::remove_dir_all(&sandbox_dir);
    let _ = file_repo::finish_generation_job(
        db,
        &job.id,
        "completed",
        Some(&primary_file.id),
        Some(&validation),
        None,
    );

    Ok(PythonReportOutcome {
        primary_file,
        secondary_pdf_file: None,
        job_id: job.id,
        validation_summary: validation,
    })
}

const DOCX_PRELUDE_HELPERS: &str = r##"
# --- AERA Built-in DOCX Helpers (safe body clearing, cover preservation, and table styling) ---
def clear_body(doc):
    """Removes ALL body elements (both paragraphs AND tables) while preserving sectPr (margins, headers, footers, styles)."""
    body = doc.element.body
    for child in list(body):
        if not child.tag.endswith('}sectPr'):
            body.remove(child)

def clear_body_after_cover(doc):
    """Preserves the cover page (everything up to and including the first explicit page/section break)
    and removes ALL subsequent paragraphs AND tables while preserving final sectPr.
    Returns True if a cover page break was found and preserved, or False if no cover break existed (in which case full body is cleared)."""
    body = doc.element.body
    children = list(body)
    break_idx = None
    for idx, child in enumerate(children):
        if child.tag.endswith('}sectPr'):
            continue
        # Detect explicit page break (<w:br w:type="page"/>), section break inside paragraph (<w:pPr><w:sectPr>), or pageBreakBefore on a later paragraph
        xml_str = child.xml if hasattr(child, 'xml') else ''
        if 'w:type="page"' in xml_str or 'w:type=\'page\'' in xml_str or '<w:sectPr' in xml_str:
            break_idx = idx
            break
        if idx > 0 and '<w:pageBreakBefore' in xml_str:
            break_idx = idx - 1
            break
    if break_idx is None:
        clear_body(doc)
        return False
    for child in children[break_idx + 1:]:
        if not child.tag.endswith('}sectPr'):
            body.remove(child)
    return True

def replace_text_in_doc(doc, replacements):
    """Safely replaces exact substrings across paragraphs, tables, headers, and footers while preserving run styling & logos."""
    def _replace_in_paragraph(p):
        if not p.runs:
            return
        full_text = p.text
        updated = full_text
        for old, new in replacements.items():
            if old and old in updated:
                updated = updated.replace(old, str(new))
        if updated == full_text:
            return
        # Try per-run replacement first to keep mixed formatting intact
        run_changed = False
        for r in p.runs:
            for old, new in replacements.items():
                if old and old in r.text:
                    r.text = r.text.replace(old, str(new))
                    run_changed = True
        if not run_changed:
            # Fallback: keep first text run's formatting, clear remaining text runs (preserve runs with drawings/images)
            first_text_run = None
            for r in p.runs:
                has_drawing = '<w:drawing' in (r._element.xml if hasattr(r._element, 'xml') else '')
                if has_drawing:
                    continue
                if first_text_run is None:
                    first_text_run = r
                    r.text = updated
                else:
                    r.text = ''

    for p in doc.paragraphs:
        _replace_in_paragraph(p)
    for t in doc.tables:
        for row in t.rows:
            for cell in row.cells:
                for p in cell.paragraphs:
                    _replace_in_paragraph(p)
    for sec in doc.sections:
        for p in sec.header.paragraphs:
            _replace_in_paragraph(p)
        for p in sec.footer.paragraphs:
            _replace_in_paragraph(p)

def style_table(table, header_bg_hex="1F4E79", header_text_hex="FFFFFF", border_color="BFBFBF", font_name=None, font_size_pt=10, col_widths_cm=None):
    """Applies clean borders, cell padding, header shading, repeating header row, and cantSplit to a python-docx Table."""
    from docx.oxml import OxmlElement, parse_xml
    from docx.oxml.ns import nsdecls, qn
    from docx.shared import Cm, Pt, RGBColor

    tblPr = table._tbl.tblPr
    borders = parse_xml(
        f'<w:tblBorders {nsdecls("w")}>'
        f'<w:top w:val="single" w:sz="6" w:space="0" w:color="{border_color}"/>'
        f'<w:left w:val="single" w:sz="4" w:space="0" w:color="{border_color}"/>'
        f'<w:bottom w:val="single" w:sz="6" w:space="0" w:color="{border_color}"/>'
        f'<w:right w:val="single" w:sz="4" w:space="0" w:color="{border_color}"/>'
        f'<w:insideH w:val="single" w:sz="4" w:space="0" w:color="{border_color}"/>'
        f'<w:insideV w:val="single" w:sz="4" w:space="0" w:color="{border_color}"/>'
        f'</w:tblBorders>'
    )
    existing_borders = tblPr.find(qn('w:tblBorders'))
    if existing_borders is not None:
        tblPr.remove(existing_borders)
    tblPr.append(borders)

    cell_mar = parse_xml(
        f'<w:tblCellMar {nsdecls("w")}>'
        f'<w:top w:w="90" w:type="dxa"/>'
        f'<w:bottom w:w="90" w:type="dxa"/>'
        f'<w:left w:w="130" w:type="dxa"/>'
        f'<w:right w:w="130" w:type="dxa"/>'
        f'</w:tblCellMar>'
    )
    existing_mar = tblPr.find(qn('w:tblCellMar'))
    if existing_mar is not None:
        tblPr.remove(existing_mar)
    tblPr.append(cell_mar)

    h_hex = header_text_hex.lstrip('#')
    hr, hg, hb = int(h_hex[0:2], 16), int(h_hex[2:4], 16), int(h_hex[4:6], 16)

    for r_idx, row in enumerate(table.rows):
        trPr = row._tr.get_or_add_trPr()
        if trPr.find(qn('w:cantSplit')) is None:
            trPr.append(OxmlElement('w:cantSplit'))
        if r_idx == 0 and trPr.find(qn('w:tblHeader')) is None:
            trPr.append(OxmlElement('w:tblHeader'))
        for c_idx, cell in enumerate(row.cells):
            if col_widths_cm and c_idx < len(col_widths_cm):
                cell.width = Cm(col_widths_cm[c_idx])
            if r_idx == 0:
                tcPr = cell._tc.get_or_add_tcPr()
                shd = parse_xml(f'<w:shd {nsdecls("w")} w:fill="{header_bg_hex.lstrip("#")}"/>')
                tcPr.append(shd)
            for p in cell.paragraphs:
                p.paragraph_format.space_before = Pt(2)
                p.paragraph_format.space_after = Pt(2)
                for run in p.runs:
                    if font_name:
                        run.font.name = font_name
                    if font_size_pt:
                        run.font.size = Pt(font_size_pt)
                    if r_idx == 0:
                        run.bold = True
                        run.font.color.rgb = RGBColor(hr, hg, hb)

def add_table_of_contents(doc, title="DAFTAR ISI", entries=None, font_name=None, font_size_pt=11, add_page_break_after=True):
    """Inserts a Hybrid Table of Contents (real Word TOC field with auto-update on open + visible pre-populated entries for instant preview)."""
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn
    from docx.shared import Cm, Pt, RGBColor

    # Enable automatic field update when opened in Microsoft Word / LibreOffice
    settings_el = doc.settings.element
    if settings_el.find(qn('w:updateFields')) is None:
        uf = OxmlElement('w:updateFields')
        uf.set(qn('w:val'), 'true')
        settings_el.append(uf)

    # Heading: DAFTAR ISI
    h = doc.add_paragraph()
    h.alignment = WD_ALIGN_PARAGRAPH.CENTER
    h.paragraph_format.space_before = Pt(0)
    h.paragraph_format.space_after = Pt(12)
    h_run = h.add_run(title)
    h_run.bold = True
    if font_name:
        h_run.font.name = font_name
    h_run.font.size = Pt((font_size_pt or 11) + 2)

    # Real OOXML Word TOC field (begin -> instrText -> separate -> preview entries -> end)
    p_field = doc.add_paragraph()
    p_field.paragraph_format.space_after = Pt(4)
    r_begin = p_field.add_run()
    fld_begin = OxmlElement('w:fldChar')
    fld_begin.set(qn('w:fldCharType'), 'begin')
    fld_begin.set(qn('w:dirty'), 'true')
    r_begin._r.append(fld_begin)

    r_instr = p_field.add_run()
    instr = OxmlElement('w:instrText')
    instr.set(qn('xml:space'), 'preserve')
    instr.text = ' TOC \\o "1-3" \\h \\z \\u '
    r_instr._r.append(instr)

    r_sep = p_field.add_run()
    fld_sep = OxmlElement('w:fldChar')
    fld_sep.set(qn('w:fldCharType'), 'separate')
    r_sep._r.append(fld_sep)

    # Pre-populated visible entries inside the TOC field so Quick Look / Preview / PDF show the full outline immediately
    if entries:
        for item in entries:
            if isinstance(item, (list, tuple)) and len(item) >= 2:
                lvl = int(item[0])
                label = str(item[1])
            else:
                label = str(item)
                lvl = 1 if label.upper().startswith(("BAB ", "DAFTAR ", "KATA PENGANTAR", "ABSTRAK", "LAMPIRAN")) else 2
            ep = doc.add_paragraph()
            ep.paragraph_format.left_indent = Cm(0.0 if lvl <= 1 else (0.75 if lvl == 2 else 1.5))
            ep.paragraph_format.space_before = Pt(2 if lvl <= 1 else 1)
            ep.paragraph_format.space_after = Pt(2)
            er = ep.add_run(label)
            if font_name:
                er.font.name = font_name
            er.font.size = Pt(font_size_pt or 11)
            if lvl <= 1:
                er.bold = True
    else:
        ep = doc.add_paragraph()
        er = ep.add_run("Klik kanan lalu pilih 'Update Field' di Microsoft Word untuk memperbarui nomor halaman otomatis.")
        er.italic = True
        er.font.color.rgb = RGBColor(100, 116, 139)
        if font_name:
            er.font.name = font_name
        er.font.size = Pt(max(9, (font_size_pt or 11) - 1))

    p_end = doc.add_paragraph()
    p_end.paragraph_format.space_after = Pt(0)
    r_end = p_end.add_run()
    fld_end = OxmlElement('w:fldChar')
    fld_end.set(qn('w:fldCharType'), 'end')
    r_end._r.append(fld_end)

    if add_page_break_after:
        doc.add_page_break()

# Auto-patch python-docx Document.add_paragraph & add_heading so missing template styles
# (e.g., 'List Bullet', 'List Number', 'Heading 1') gracefully fall back instead of raising KeyError.
try:
    from docx.document import Document as _AeraDocxDocument
    from docx.shared import Cm as _AeraCm, Pt as _AeraPt

    _orig_add_paragraph = _AeraDocxDocument.add_paragraph
    _orig_add_heading = _AeraDocxDocument.add_heading

    def _safe_add_paragraph(self, text='', style=None):
        if style is None:
            return _orig_add_paragraph(self, text, None)
        try:
            return _orig_add_paragraph(self, text, style)
        except KeyError:
            s_lower = str(style).lower()
            p = _orig_add_paragraph(self, '')
            if 'bullet' in s_lower:
                p.paragraph_format.left_indent = _AeraCm(0.75)
                if text:
                    p.add_run(f"• {text}")
            elif 'number' in s_lower or 'list' in s_lower:
                p.paragraph_format.left_indent = _AeraCm(0.75)
                if text:
                    p.add_run(str(text))
            elif 'heading' in s_lower or 'title' in s_lower:
                r = p.add_run(str(text))
                r.bold = True
                r.font.size = _AeraPt(14 if ('1' in s_lower or 'title' in s_lower) else 12)
            else:
                if text:
                    p.add_run(str(text))
            return p

    def _safe_add_heading(self, text='', level=1):
        try:
            return _orig_add_heading(self, text, level=level)
        except KeyError:
            p = _orig_add_paragraph(self, '')
            p.paragraph_format.space_before = _AeraPt(12 if level <= 1 else 8)
            p.paragraph_format.space_after = _AeraPt(4)
            r = p.add_run(str(text))
            r.bold = True
            r.font.size = _AeraPt(14 if level <= 1 else (12 if level == 2 else 11))
            return p

    _AeraDocxDocument.add_paragraph = _safe_add_paragraph
    _AeraDocxDocument.add_heading = _safe_add_heading
except Exception:
    pass

def _add_inline_markdown_runs(p, text, font_name=None, font_size_pt=11, base_bold=False):
    import re as _re
    from docx.shared import Pt as _Pt
    # Tokenize **bold** and *italic* cleanly without leaking raw asterisks
    tokens = _re.split(r'(\*\*[^*]+\*\*|\*[^*\n]+\*)', text)
    for tok in tokens:
        if not tok:
            continue
        is_bold = base_bold
        is_italic = False
        content = tok
        if tok.startswith('**') and tok.endswith('**') and len(tok) > 4:
            content = tok[2:-2]
            is_bold = True
        elif tok.startswith('*') and tok.endswith('*') and len(tok) > 2:
            content = tok[1:-1]
            is_italic = True
        r = p.add_run(content)
        if font_name:
            r.font.name = font_name
        if font_size_pt:
            r.font.size = _Pt(font_size_pt)
        if is_bold:
            r.bold = True
        if is_italic:
            r.italic = True

def extract_markdown_toc(md_text):
    """Extracts [(level, heading_text), ...] from Markdown text for add_table_of_contents()."""
    import re as _re
    entries = []
    for raw_line in (md_text or '').splitlines():
        line = raw_line.strip()
        if not line:
            continue
        m = _re.match(r'^(#{2,4})\s+(.+)$', line)
        if m:
            lvl = max(1, len(m.group(1)) - 1)
            entries.append((lvl, m.group(2).strip()))
        elif _re.match(r'^(BAB\s+[IVX0-9]+[\.\s]|DAFTAR\s+PUSTAKA\b)', line, _re.IGNORECASE):
            entries.append((1, line))
        elif _re.match(r'^[0-9]+\.[0-9]+\s+\S', line):
            entries.append((2, line))
    return entries

def add_markdown_content(doc, md_text, font_name=None, font_size_pt=11, line_spacing=1.5, skip_h1=True, page_break_before_bab=True):
    """Renders full Markdown text verbatim into Word paragraphs, headings, bold/italic runs, numbered lists, and clean single bullets — ZERO truncation and ZERO raw Markdown leakage."""
    import re as _re
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.shared import Cm as _Cm, Pt as _Pt

    lines = (md_text or '').splitlines()
    # Drop trailing short chat instruction line if present at the very end (e.g. "buat laporan dari materi tersebut...")
    while lines and not lines[-1].strip():
        lines.pop()
    if lines and _re.match(r'^(buat|tolong|bikin|generate|jadikan|susun)\s+(laporan|dokumen|file)\b', lines[-1].strip(), _re.IGNORECASE):
        lines.pop()

    bab_seen = 0
    for raw_line in lines:
        line = raw_line.strip()
        if not line:
            continue

        # H1 title lines (# LAPORAN / # JUDUL)
        m_h1 = _re.match(r'^#\s+(.+)$', line)
        if m_h1:
            if skip_h1:
                continue
            p = doc.add_heading(m_h1.group(1).strip(), level=1)
            p.alignment = WD_ALIGN_PARAGRAPH.CENTER
            continue

        # H2 (## BAB I. ...) or standalone BAB / DAFTAR PUSTAKA
        m_h2 = _re.match(r'^##\s+(.+)$', line)
        is_bab_plain = bool(_re.match(r'^(BAB\s+[IVX0-9]+[\.\s]|DAFTAR\s+PUSTAKA\b)', line, _re.IGNORECASE))
        if m_h2 or is_bab_plain:
            heading_txt = m_h2.group(1).strip() if m_h2 else line
            if page_break_before_bab and bab_seen > 0:
                doc.add_page_break()
            bab_seen += 1
            p = doc.add_heading('', level=1)
            p.alignment = WD_ALIGN_PARAGRAPH.CENTER
            p.paragraph_format.space_before = _Pt(6)
            p.paragraph_format.space_after = _Pt(10)
            _add_inline_markdown_runs(p, heading_txt, font_name=font_name, font_size_pt=(font_size_pt or 11) + 2, base_bold=True)
            continue

        # H3 (### 1.1 ...) or plain "1.1 Title"
        m_h3 = _re.match(r'^###\s+(.+)$', line)
        is_sub_plain = bool(_re.match(r'^[0-9]+\.[0-9]+\s+\S', line)) and len(line) <= 100
        if m_h3 or is_sub_plain:
            sub_txt = m_h3.group(1).strip() if m_h3 else line
            p = doc.add_heading('', level=2)
            p.paragraph_format.space_before = _Pt(10)
            p.paragraph_format.space_after = _Pt(4)
            _add_inline_markdown_runs(p, sub_txt, font_name=font_name, font_size_pt=(font_size_pt or 11) + 1, base_bold=True)
            continue

        # H4 (#### ...)
        m_h4 = _re.match(r'^####\s+(.+)$', line)
        if m_h4:
            p = doc.add_heading('', level=3)
            p.paragraph_format.space_before = _Pt(8)
            p.paragraph_format.space_after = _Pt(3)
            _add_inline_markdown_runs(p, m_h4.group(1).strip(), font_name=font_name, font_size_pt=font_size_pt, base_bold=True)
            continue

        # Numbered list item (1. ...)
        m_num = _re.match(r'^([0-9]+\.)\s+(.+)$', line)
        if m_num:
            p = doc.add_paragraph()
            p.alignment = WD_ALIGN_PARAGRAPH.JUSTIFY
            p.paragraph_format.left_indent = _Cm(0.75)
            p.paragraph_format.first_line_indent = _Cm(-0.5)
            p.paragraph_format.space_before = _Pt(1)
            p.paragraph_format.space_after = _Pt(4)
            if line_spacing:
                p.paragraph_format.line_spacing = line_spacing
            _add_inline_markdown_runs(p, f"{m_num.group(1)} {m_num.group(2).strip()}", font_name=font_name, font_size_pt=font_size_pt)
            continue

        # Bullet list item (- ..., * ..., • ...) — strip any existing bullets so `• •` NEVER occurs
        m_bul = _re.match(r'^[-*•]+\s+(.+)$', line)
        if m_bul:
            clean_item = _re.sub(r'^[•\-\*\s]+', '', m_bul.group(1).strip())
            p = doc.add_paragraph()
            p.alignment = WD_ALIGN_PARAGRAPH.JUSTIFY
            p.paragraph_format.left_indent = _Cm(0.75)
            p.paragraph_format.first_line_indent = _Cm(-0.4)
            p.paragraph_format.space_before = _Pt(1)
            p.paragraph_format.space_after = _Pt(4)
            if line_spacing:
                p.paragraph_format.line_spacing = line_spacing
            _add_inline_markdown_runs(p, f"• {clean_item}", font_name=font_name, font_size_pt=font_size_pt)
            continue

        # Regular body paragraph
        p = doc.add_paragraph()
        p.alignment = WD_ALIGN_PARAGRAPH.JUSTIFY
        p.paragraph_format.space_before = _Pt(0)
        p.paragraph_format.space_after = _Pt(6)
        if line_spacing:
            p.paragraph_format.line_spacing = line_spacing
        _add_inline_markdown_runs(p, line, font_name=font_name, font_size_pt=font_size_pt)
"##;

const DOCX_INSPECTOR_SCRIPT: &str = r#"
import json, re, sys
from docx import Document

path = sys.argv[1]
doc = Document(path)

sec = doc.sections[0] if doc.sections else None
w_cm = round(sec.page_width.cm, 1) if sec and sec.page_width else 21.0
h_cm = round(sec.page_height.cm, 1) if sec and sec.page_height else 29.7
size_name = "A4" if (abs(w_cm - 21.0) <= 0.5 and abs(h_cm - 29.7) <= 0.5) else (
    "Letter" if (abs(w_cm - 21.6) <= 0.5 and abs(h_cm - 27.9) <= 0.5) else "Custom"
)
page_size = f"{size_name} ({w_cm} x {h_cm} cm)"
margins_cm = {
    "top": round(sec.top_margin.cm, 2) if sec and sec.top_margin else 2.54,
    "bottom": round(sec.bottom_margin.cm, 2) if sec and sec.bottom_margin else 2.54,
    "left": round(sec.left_margin.cm, 2) if sec and sec.left_margin else 2.54,
    "right": round(sec.right_margin.cm, 2) if sec and sec.right_margin else 2.54,
}

font_counts = {}
spacing_vals = []
headings = []
sample_paragraphs = []
placeholders = set()

try:
    normal_style = doc.styles["Normal"]
    if normal_style.font.name:
        pt = round(normal_style.font.size.pt, 1) if normal_style.font.size else 11.0
        font_counts[f"{normal_style.font.name} {pt}pt"] = 5
except Exception:
    pass

for idx, p in enumerate(doc.paragraphs):
    txt = p.text.strip()
    if not txt:
        continue
    for ph in re.findall(r"\{\{[^{}]+\}\}", txt):
        placeholders.add(ph)
    style_name = p.style.name if p.style else "Normal"
    if p.paragraph_format and p.paragraph_format.line_spacing:
        try:
            ls = float(p.paragraph_format.line_spacing)
            if 0.8 <= ls <= 3.0:
                spacing_vals.append(round(ls, 2))
        except Exception:
            pass
    run_font = None
    run_size = None
    for r in p.runs:
        if r.text.strip():
            if r.font.name:
                run_font = r.font.name
            if r.font.size:
                run_size = round(r.font.size.pt, 1)
            break
    if run_font:
        key = f"{run_font} {run_size or 11.0}pt"
        font_counts[key] = font_counts.get(key, 0) + 1

    is_heading = (
        style_name.lower().startswith("heading")
        or style_name.lower() in ("title", "subtitle")
        or bool(re.match(r"^(BAB\s+[IVX0-9]+|[0-9]+(\.[0-9]+)*\.?\s+\S)", txt))
    )
    if is_heading and len(headings) < 40:
        headings.append({
            "index": idx,
            "style": style_name,
            "text": txt[:140],
            "font": run_font,
            "size_pt": run_size,
        })
    if len(sample_paragraphs) < 35:
        sample_paragraphs.append({
            "index": idx,
            "style": style_name,
            "text": txt[:180],
        })

headers = []
footers = []
for s in doc.sections[:3]:
    ht = " ".join(p.text.strip() for p in s.header.paragraphs if p.text.strip())
    ft = " ".join(p.text.strip() for p in s.footer.paragraphs if p.text.strip())
    if ht and ht not in headers:
        headers.append(ht[:140])
    if ft and ft not in footers:
        footers.append(ft[:140])

primary_font = max(font_counts.items(), key=lambda kv: kv[1])[0] if font_counts else "Calibri 11pt"
line_spacing = str(spacing_vals[0]) if spacing_vals else "1.15"
image_count = len(doc.inline_shapes)

# Detect cover page (paragraphs before first explicit page/section break)
has_cover_page = False
cover_paragraphs = []
body_children = list(doc.element.body)
for idx, child in enumerate(body_children):
    if child.tag.endswith('}sectPr'):
        continue
    xml_str = child.xml if hasattr(child, 'xml') else ''
    if child.tag.endswith('}p'):
        t = "".join(child.itertext()).strip()
        if t and len(cover_paragraphs) < 20:
            cover_paragraphs.append(t[:160])
    if 'w:type="page"' in xml_str or "w:type='page'" in xml_str or '<w:sectPr' in xml_str:
        has_cover_page = True
        break
    if idx > 0 and '<w:pageBreakBefore' in xml_str:
        has_cover_page = True
        break
if not has_cover_page:
    cover_paragraphs = []

tables_preview = []
for t_idx, tbl in enumerate(doc.tables[:8]):
    hdr = []
    if tbl.rows:
        hdr = [c.text.strip()[:50] for c in tbl.rows[0].cells[:8]]
    tables_preview.append({
        "index": t_idx,
        "rows": len(tbl.rows),
        "cols": len(tbl.columns),
        "headers": hdr,
    })

print(json.dumps({
    "page_size": page_size,
    "margins_cm": margins_cm,
    "primary_font": primary_font,
    "line_spacing": line_spacing,
    "page_count": max(1, len(doc.sections)),
    "table_count": len(doc.tables),
    "image_count": image_count,
    "headers": headers,
    "footers": footers,
    "placeholders": sorted(list(placeholders))[:30],
    "headings": headings,
    "sample_paragraphs": sample_paragraphs,
    "has_cover_page": has_cover_page,
    "cover_paragraphs": cover_paragraphs,
    "tables_preview": tables_preview,
}))
"#;

const PDF_INSPECTOR_SCRIPT: &str = r#"
import json, re, sys
import pdfplumber

path = sys.argv[1]
headings = []
sample_paragraphs = []
font_counts = {}
table_count = 0
image_count = 0
page_size = "A4 (21.0 x 29.7 cm)"
margins_cm = {"top": 2.5, "bottom": 2.5, "left": 2.5, "right": 2.5}
headers = []
footers = []

with pdfplumber.open(path) as pdf:
    page_count = len(pdf.pages)
    if page_count > 0:
        p0 = pdf.pages[0]
        w_cm = round(float(p0.width) * 2.54 / 72.0, 1)
        h_cm = round(float(p0.height) * 2.54 / 72.0, 1)
        size_name = "A4" if (abs(w_cm - 21.0) <= 0.6 and abs(h_cm - 29.7) <= 0.6) else (
            "Letter" if (abs(w_cm - 21.6) <= 0.6 and abs(h_cm - 27.9) <= 0.6) else "Custom"
        )
        page_size = f"{size_name} ({w_cm} x {h_cm} cm)"
        if p0.chars:
            xs0 = [c["x0"] for c in p0.chars]
            xs1 = [c["x1"] for c in p0.chars]
            tops = [c["top"] for c in p0.chars]
            bots = [c["bottom"] for c in p0.chars]
            margins_cm = {
                "left": round(min(xs0) * 2.54 / 72.0, 2),
                "right": round(max(0.0, float(p0.width) - max(xs1)) * 2.54 / 72.0, 2),
                "top": round(min(tops) * 2.54 / 72.0, 2),
                "bottom": round(max(0.0, float(p0.height) - max(bots)) * 2.54 / 72.0, 2),
            }

    for p_idx, page in enumerate(pdf.pages[:12]):
        image_count += len(page.images or [])
        try:
            table_count += len(page.extract_tables() or [])
        except Exception:
            pass
        for c in (page.chars or [])[:1500]:
            fname = (c.get("fontname") or "Helvetica").split("+")[-1]
            fsize = round(float(c.get("size") or 11.0), 1)
            key = f"{fname} {fsize}pt"
            font_counts[key] = font_counts.get(key, 0) + 1
        txt = page.extract_text() or ""
        lines = [l.strip() for l in txt.splitlines() if l.strip()]
        if lines and p_idx < 3:
            if len(lines[0]) <= 100 and lines[0] not in headers:
                headers.append(lines[0])
            if len(lines[-1]) <= 100 and lines[-1] not in footers:
                footers.append(lines[-1])
        for line in lines:
            if len(headings) < 40 and (
                re.match(r"^(BAB\s+[IVX0-9]+|[0-9]+(\.[0-9]+)*\.?\s+\S)", line)
                or (line.isupper() and 4 <= len(line) <= 70)
            ):
                headings.append({"page": p_idx + 1, "text": line[:140]})
            if len(sample_paragraphs) < 35:
                sample_paragraphs.append({"page": p_idx + 1, "text": line[:180]})

primary_font = max(font_counts.items(), key=lambda kv: kv[1])[0] if font_counts else "Helvetica 11pt"

print(json.dumps({
    "page_size": page_size,
    "margins_cm": margins_cm,
    "primary_font": primary_font,
    "line_spacing": "1.15",
    "page_count": page_count,
    "table_count": table_count,
    "image_count": image_count,
    "headers": headers[:3],
    "footers": footers[:3],
    "placeholders": [],
    "headings": headings,
    "sample_paragraphs": sample_paragraphs,
}))
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_unsafe_python_imports() {
        assert!(validate_python_report_script("import subprocess\ndoc.save(OUTPUT_PATH)", "docx").is_err());
        assert!(validate_python_report_script("import socket\ndoc.save(OUTPUT_PATH)", "docx").is_err());
        assert!(validate_python_report_script("import os\nos.system('rm -rf /')\ndoc.save(OUTPUT_PATH)", "docx").is_err());
        assert!(validate_python_report_script("from docx import Document\ndoc = Document()\ndoc.save(OUTPUT_PATH)", "docx").is_ok());
        assert!(validate_python_report_script("from reportlab.pdfgen import canvas\nc = canvas.Canvas(OUTPUT_PATH)\nc.save()", "pdf").is_ok());
    }

    #[test]
    fn detects_stacked_orphaned_tables_in_docx_xml() {
        let broken_xml = r#"<w:document><w:body>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Stakeholder</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Aspek</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Level</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        </w:body></w:document>"#;
        assert!(check_docx_body_structure(broken_xml).is_err());

        let clean_xml = r#"<w:document><w:body>
            <w:p><w:r><w:t>Tabel 1. Pemangku Kepentingan</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Stakeholder</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:p><w:r><w:t>Tabel 2. Rumusan SMART</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Aspek</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        </w:body></w:document>"#;
        assert!(check_docx_body_structure(clean_xml).is_ok());

        let md_leak_xml = r#"<w:document><w:body>
            <w:p><w:r><w:t>### 1.1 Latar Belakang</w:t></w:r></w:p>
            <w:p><w:r><w:t>• • Apa yang dimaksud AI?</w:t></w:r></w:p>
        </w:body></w:document>"#;
        assert!(check_docx_body_structure(md_leak_xml).is_err());
    }
}
