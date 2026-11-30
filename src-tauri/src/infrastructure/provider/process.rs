use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncReadExt;

pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const MIN_TIMEOUT_MS: u64 = 1_000;
const MAX_TIMEOUT_MS: u64 = 600_000;

fn default_timeout_ms() -> u64 {
    120_000
}

/// Boundary duy nhất giữa Hub và OS. Không có field shell/cmd/commandLine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRequest {
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub working_directory: Option<String>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub requires_elevation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessResult {
    pub exit_code: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

fn normalize(raw: &str) -> String {
    raw.trim().replace('/', "\\").to_lowercase()
}

pub fn is_allowed(executable: &str, allowlist: &[String]) -> bool {
    let needle = normalize(executable);
    // Entry dạng tên (không có separator) chỉ khớp executable không có path — tức PATH lookup.
    // Entry dạng path phải khớp toàn bộ normalized path. Không cho đổi tên file trùng allowlist.
    let bare_executable = !needle.contains('\\');
    allowlist.iter().any(|entry| {
        let allowed = normalize(entry);
        if allowed.is_empty() {
            return false;
        }
        if allowed.contains('\\') {
            allowed == needle
        } else {
            bare_executable && allowed == needle
        }
    })
}

pub fn validate(
    request: &ProcessRequest,
    allowlist: &[String],
    elevation_confirmed: bool,
) -> AppResult<()> {
    let executable = request.executable.trim();
    if executable.is_empty()
        || executable.contains('\0')
        || (!Path::new(executable).is_absolute() && executable.contains('\\'))
    {
        return Err(AppError::ProcessPolicy("executable không hợp lệ".into()));
    }
    if !is_allowed(executable, allowlist) {
        return Err(AppError::ProcessDenied(executable.to_string()));
    }
    if request.args.len() > 64 {
        return Err(AppError::ProcessPolicy("quá nhiều args".into()));
    }
    for arg in &request.args {
        if arg.is_empty() || arg.len() > 4096 || arg.chars().any(|ch| ch == '\0' || ch.is_control())
        {
            return Err(AppError::ProcessPolicy("arg không hợp lệ".into()));
        }
    }
    if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&request.timeout_ms) {
        return Err(AppError::ProcessPolicy(
            "timeoutMs nằm ngoài 1s–600s".into(),
        ));
    }
    if request.requires_elevation && !elevation_confirmed {
        return Err(AppError::ElevationDenied);
    }
    if let Some(dir) = &request.working_directory {
        let dir = Path::new(dir);
        if !dir.is_absolute() || !dir.exists() {
            return Err(AppError::ProcessPolicy(
                "workingDirectory phải là đường dẫn tuyệt đối tồn tại".into(),
            ));
        }
    }
    Ok(())
}

pub async fn execute(
    request: &ProcessRequest,
    allowlist: &[String],
    elevation_confirmed: bool,
    cancel: &Arc<AtomicBool>,
) -> AppResult<ProcessResult> {
    validate(request, allowlist, elevation_confirmed)?;

    let mut command = tokio::process::Command::new(&request.executable);
    command
        .args(&request.args)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(dir) = &request.working_directory {
        command.current_dir(dir);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command.spawn()?;
    let started = Instant::now();

    let stdout_task = child.stdout.take().map(|reader| {
        tokio::spawn(async move {
            let mut buffer = Vec::new();
            let _ = reader
                .take(MAX_OUTPUT_BYTES as u64)
                .read_to_end(&mut buffer)
                .await;
            buffer
        })
    });
    let stderr_task = child.stderr.take().map(|reader| {
        tokio::spawn(async move {
            let mut buffer = Vec::new();
            let _ = reader
                .take(MAX_OUTPUT_BYTES as u64)
                .read_to_end(&mut buffer)
                .await;
            buffer
        })
    });

    let cancel_wait = async {
        loop {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };

    let status = tokio::select! {
        status = child.wait() => status.map_err(AppError::Io)?,
        _ = tokio::time::sleep(Duration::from_millis(request.timeout_ms)) => {
            let _ = child.kill().await;
            if let Some(task) = stdout_task { task.abort(); }
            if let Some(task) = stderr_task { task.abort(); }
            return Err(AppError::ProcessTimeout);
        }
        _ = cancel_wait => {
            let _ = child.kill().await;
            if let Some(task) = stdout_task { task.abort(); }
            if let Some(task) = stderr_task { task.abort(); }
            return Err(AppError::Cancelled);
        }
    };

    let stdout = match stdout_task {
        Some(task) => task.await.unwrap_or_default(),
        None => Vec::new(),
    };
    let stderr = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => Vec::new(),
    };

    Ok(ProcessResult {
        exit_code: status.code().map(i64::from),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ProcessRequest {
        ProcessRequest {
            executable: "winget.exe".into(),
            args: vec!["list".into()],
            working_directory: None,
            timeout_ms: 10_000,
            requires_elevation: false,
        }
    }

    #[test]
    fn allowlist_matches_basename_and_normalized_path() {
        let allowlist = vec!["winget.exe".into(), "C:\\Tools\\7z.exe".into()];
        assert!(is_allowed("winget.exe", &allowlist));
        assert!(is_allowed("C:/Tools/7Z.EXE", &allowlist));
        assert!(!is_allowed("C:\\Windows\\System32\\cmd.exe", &allowlist));
        // Tên trùng allowlist nhưng đặt ở path khác không được phép.
        assert!(!is_allowed("C:\\Temp\\winget.exe", &allowlist));
    }

    #[test]
    fn validation_denies_unlisted_executable_and_elevation() {
        let allowlist = vec!["winget.exe".into()];
        let mut req = request();
        req.executable = "powershell.exe".into();
        assert!(matches!(
            validate(&req, &allowlist, false),
            Err(AppError::ProcessDenied(_))
        ));

        let mut req = request();
        req.requires_elevation = true;
        assert!(matches!(
            validate(&req, &allowlist, false),
            Err(AppError::ElevationDenied)
        ));
        assert!(validate(&req, &allowlist, true).is_ok());
    }

    #[test]
    fn validation_rejects_shell_like_args_and_timeout() {
        let allowlist = vec!["winget.exe".into()];
        let mut req = request();
        req.args = vec!["list\0; calc.exe".into()];
        assert!(matches!(
            validate(&req, &allowlist, false),
            Err(AppError::ProcessPolicy(_))
        ));

        let mut req = request();
        req.timeout_ms = 700_000;
        assert!(matches!(
            validate(&req, &allowlist, false),
            Err(AppError::ProcessPolicy(_))
        ));
    }
}
