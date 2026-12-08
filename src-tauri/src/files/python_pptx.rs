use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Database;
use crate::database::repositories::files as repo;
use crate::files::generator::GeneratedFileOutcome;
use crate::files::{adapters, security, storage};

const MAX_SCRIPT_CHARS: usize = 80_000;
const SCRIPT_TIMEOUT_SECS: u64 = 45;
const VENV_INSTALL_TIMEOUT_SECS: u64 = 180;

static VENV_SETUP_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PythonPptxSpec {
    pub title: String,
    #[serde(default)]
    pub filename: Option<String>,
    /// Python 3 script using `python-pptx` (and optional `PIL`/`Pillow`) that writes to `OUTPUT_PATH`.
    pub python_code: String,
    /// Optional AERA file_ids (extracted PDF illustrations, generated images, or uploaded .pptx templates)
    /// copied into the isolated run folder and exposed via pre-defined `ASSETS[file_id]` dict.
    #[serde(default)]
    pub asset_file_ids: Vec<String>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Validates AI-authored `python-pptx` scripts against dangerous system/network operations
/// before executing in an isolated workspace.
pub fn validate_python_pptx_script(code: &str) -> Result<(), String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err("Python script cannot be empty.".to_string());
    }
    if trimmed.chars().count() > MAX_SCRIPT_CHARS {
        return Err(format!(
            "Python script exceeds maximum allowed length of {MAX_SCRIPT_CHARS} characters."
        ));
    }

    const BLOCKED_MODULES: &[&str] = &[
        "subprocess",
        "socket",
        "http",
        "urllib",
        "requests",
        "httpx",
        "ftplib",
        "smtplib",
        "ctypes",
        "multiprocessing",
        "pty",
        "fcntl",
        "signal",
        "webbrowser",
        "importlib",
        "runpy",
        "pickle",
        "marshal",
        "sqlite3",
        "keyring",
    ];

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Check `import foo` / `from foo.bar import baz`
        if let Some(rest) = line.strip_prefix("import ") {
            for part in rest.split(',') {
                let root = part
                    .trim()
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .split('.')
                    .next()
                    .unwrap_or("");
                if BLOCKED_MODULES.contains(&root) {
                    return Err(format!(
                        "Disallowed Python import '{root}' in presentation script. Use python-pptx, PIL/Pillow, math, and standard data helpers only."
                    ));
                }
            }
        } else if let Some(rest) = line.strip_prefix("from ") {
            let root = rest
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or("");
            if BLOCKED_MODULES.contains(&root) {
                return Err(format!(
                    "Disallowed Python import '{root}' in presentation script. Use python-pptx, PIL/Pillow, math, and standard data helpers only."
                ));
            }
        }
    }

    const BLOCKED_CALLS: &[(&str, &str)] = &[
        ("os.system", "os.system"),
        ("os.popen", "os.popen"),
        ("os.exec", "os.exec*"),
        ("os.spawn", "os.spawn*"),
        ("os.remove", "os.remove"),
        ("os.unlink", "os.unlink"),
        ("os.rmdir", "os.rmdir"),
        ("shutil.rmtree", "shutil.rmtree"),
        ("__import__(", "__import__"),
        ("eval(", "eval"),
        ("exec(", "exec"),
        ("compile(", "compile"),
    ];
    for (needle, label) in BLOCKED_CALLS {
        if trimmed.contains(needle) {
            return Err(format!(
                "Disallowed Python call '{label}' in presentation script."
            ));
        }
    }

    if !trimmed.contains(".save(") {
        return Err(
            "Python script must save the presentation using `prs.save(OUTPUT_PATH)`.".to_string(),
        );
    }

    Ok(())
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

fn python_has_pptx(python_bin: &Path) -> bool {
    Command::new(python_bin)
        .args(["-c", "import pptx"])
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
                        "Python execution timed out after {} seconds.",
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

/// Ensures an isolated Python virtualenv with `python-pptx` and `Pillow` is ready under
/// `<app_data_dir>/python-pptx-venv` (installed once on demand).
pub fn ensure_python_pptx_runtime(app_data_dir: &Path) -> Result<PathBuf, String> {
    let venv_dir = app_data_dir.join("python-pptx-venv");
    let venv_python = if cfg!(windows) {
        venv_dir.join("Scripts").join("python.exe")
    } else {
        venv_dir.join("bin").join("python3")
    };

    if venv_python.exists() && python_has_pptx(&venv_python) {
        return Ok(venv_python);
    }

    let lock = VENV_SETUP_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock
        .lock()
        .map_err(|_| "Python runtime lock poisoned".to_string())?;

    // Re-check after acquiring lock in case another call finished setup
    if venv_python.exists() && python_has_pptx(&venv_python) {
        return Ok(venv_python);
    }

    let host_python = find_host_python3().ok_or_else(|| {
        "Python 3 was not found on this Mac. Install Python 3 (e.g. `brew install python`) or use `create_presentation` instead.".to_string()
    })?;

    // Fast path if system Python already has python-pptx available and venv hasn't been created
    if python_has_pptx(&host_python) {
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
                "Failed creating isolated Python virtualenv (exit {code}): {}",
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
        "python-pptx",
        "Pillow",
    ]);
    let (code, stdout, stderr) =
        run_command_with_timeout(pip_cmd, Duration::from_secs(VENV_INSTALL_TIMEOUT_SECS))?;
    if code != 0 {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        return Err(format!(
            "Failed installing python-pptx in isolated virtualenv (exit {code}): {detail}"
        ));
    }

    if !python_has_pptx(&venv_python) {
        return Err(
            "python-pptx installation completed but `import pptx` still failed.".to_string(),
        );
    }

    Ok(venv_python)
}

/// Runs an AI-generated `python-pptx` script inside an isolated temp workspace, validates the
/// resulting `.pptx` archive, persists it into AERA File Library, and links it to the conversation.
pub fn generate_presentation_with_python(
    db: &Database,
    app_data_dir: &Path,
    spec: &PythonPptxSpec,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
    model_used: Option<&str>,
    provider_used: Option<&str>,
) -> Result<GeneratedFileOutcome, String> {
    validate_python_pptx_script(&spec.python_code)?;

    let spec_json = serde_json::to_string(spec).ok();
    let job = repo::create_generation_job(
        db,
        conversation_id,
        message_id,
        "pptx",
        &spec.title,
        model_used,
        provider_used,
        spec_json.as_deref(),
    )?;

    let exec_result = execute_python_pptx_build(db, app_data_dir, spec);
    let (bytes, validation_summary) = match exec_result {
        Ok(ok) => ok,
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            return Err(err);
        }
    };

    let desired_name = spec
        .filename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&spec.title);

    match storage::store_generated_file(
        db,
        app_data_dir,
        desired_name,
        "pptx",
        &bytes,
        conversation_id,
        message_id,
        Some(validation_summary.clone()),
    ) {
        Ok(file) => {
            let _ = repo::finish_generation_job(
                db,
                &job.id,
                "completed",
                Some(&file.id),
                Some(&validation_summary),
                None,
            );
            Ok(GeneratedFileOutcome {
                file,
                job_id: job.id,
                validation_summary,
            })
        }
        Err(err) => {
            let _ = repo::finish_generation_job(db, &job.id, "failed", None, None, Some(&err));
            Err(err)
        }
    }
}

fn execute_python_pptx_build(
    db: &Database,
    app_data_dir: &Path,
    spec: &PythonPptxSpec,
) -> Result<(Vec<u8>, String), String> {
    let python_bin = ensure_python_pptx_runtime(app_data_dir)?;

    let run_dir = std::env::temp_dir().join(format!("aera-pptx-py-{}", Uuid::new_v4()));
    fs::create_dir_all(&run_dir)
        .map_err(|e| format!("Failed creating isolated Python workspace: {e}"))?;
    let _cleanup = TempDirGuard(run_dir.clone());

    // Copy any requested workspace assets (images / template .pptx) into run_dir/assets/
    let mut asset_map: BTreeMap<String, String> = BTreeMap::new();
    if !spec.asset_file_ids.is_empty() {
        let assets_dir = run_dir.join("assets");
        fs::create_dir_all(&assets_dir)
            .map_err(|e| format!("Failed creating assets folder: {e}"))?;
        for (idx, fid) in spec.asset_file_ids.iter().enumerate() {
            let clean_id = fid.trim();
            if clean_id.is_empty() || asset_map.contains_key(clean_id) {
                continue;
            }
            let (rec, bytes) = storage::read_file_bytes(db, app_data_dir, clean_id)?;
            let safe_name = security::sanitize_filename(
                &rec.display_name,
                &format!("asset_{idx}"),
                Some(&rec.extension),
            );
            let target = assets_dir.join(format!("{}_{}", idx + 1, safe_name));
            fs::write(&target, &bytes)
                .map_err(|e| format!("Failed staging asset '{}': {e}", rec.display_name))?;
            asset_map.insert(clean_id.to_string(), target.to_string_lossy().into_owned());
        }
    }

    let output_path = run_dir.join("output.pptx");
    let output_path_json =
        serde_json::to_string(&output_path.to_string_lossy().into_owned()).unwrap_or_default();
    let assets_json = serde_json::to_string(&asset_map).unwrap_or_else(|_| "{}".to_string());

    let full_script = format!(
        "# AERA Isolated Python-PPTX Bootstrap\n\
         import json as _aera_json\n\
         OUTPUT_PATH = {output_path_json}\n\
         ASSETS = _aera_json.loads({assets_json:?})\n\n\
         {}\n",
        spec.python_code
    );

    let script_path = run_dir.join("build_deck.py");
    fs::write(&script_path, full_script.as_bytes())
        .map_err(|e| format!("Failed writing Python script: {e}"))?;

    let mut cmd = Command::new(&python_bin);
    cmd.arg(&script_path)
        .current_dir(&run_dir)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1");

    let (code, stdout, stderr) =
        run_command_with_timeout(cmd, Duration::from_secs(SCRIPT_TIMEOUT_SECS))?;

    if code != 0 {
        let combined = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else {
            stdout.trim().to_string()
        };
        let bounded: String = combined.chars().take(3_500).collect();
        return Err(format!(
            "Python `python-pptx` script failed (exit {code}). Fix the Python error and retry:\n{bounded}"
        ));
    }

    // Locate output.pptx (or fallback to any newly generated .pptx in run_dir)
    let resolved_output = if output_path.exists() {
        output_path
    } else {
        let mut found = None;
        if let Ok(entries) = fs::read_dir(&run_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("pptx"))
                        .unwrap_or(false)
                {
                    found = Some(p);
                    break;
                }
            }
        }
        found.ok_or_else(|| {
            "Python script exited 0 but did not write a .pptx file to OUTPUT_PATH. Make sure to call `prs.save(OUTPUT_PATH)`.".to_string()
        })?
    };

    let bytes = fs::read(&resolved_output)
        .map_err(|e| format!("Failed reading generated PPTX output: {e}"))?;
    if bytes.is_empty() {
        return Err("Generated PPTX file is empty.".to_string());
    }

    // Validate generated .pptx by reading back slide structure
    let extracted = adapters::extract_document_representation(
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &bytes,
        10_000,
        None,
    )
    .map_err(|e| format!("Generated Python PPTX failed OOXML validation: {e}"))?;
    let verified_slides = extracted.total_units.unwrap_or(0);

    Ok((
        bytes,
        format!(
            "Validated Python-PPTX ({verified_slides} slide{})",
            if verified_slides == 1 { "" } else { "s" }
        ),
    ))
}
