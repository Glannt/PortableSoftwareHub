//! Sáu thư mục lưu trữ: ghi vào CSDL, và chuyển sang chỗ khác mà không mất tệp (ADR-0014).

mod moving;
mod old_logs;
mod plan;

pub use moving::{execute, recover, MoveReport};
pub use old_logs::bring_old_logs;
pub use plan::{
    plan, targets, Action, Machine, MovePlan, MovePreview, Places, RootPreview, ThisPc,
};

use crate::{
    config::StorageRoots,
    domain::time::now_millis,
    error::{AppError, AppResult, StorageError, StorageReason},
};
use sqlx::SqlitePool;
use std::{
    fs,
    path::{Path, PathBuf},
};

const KEYS: [&str; 6] = [
    "apps",
    "downloads",
    "cache",
    "backups",
    "repository",
    "logs",
];
/// Tên thư mục của từng mục, cùng thứ tự với `StorageRoots::paths`.
const FOLDERS: [&str; 6] = [
    "Apps",
    "Downloads",
    "Cache",
    "Backups",
    "Repository",
    "Logs",
];
const APPS: usize = 0;
const LOGS: usize = 5;
/// Thư mục chung chứa sáu mục trên.
const BASE: &str = "PortableHub";

pub async fn ensure_roots(pool: &SqlitePool, roots: &StorageRoots) -> AppResult<()> {
    let now = now_millis();
    for (key, path) in KEYS.into_iter().zip(roots.paths()) {
        sqlx::query(
            "INSERT INTO storage_locations (key, path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(key) DO UPDATE SET path = excluded.path, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(path.to_string_lossy().into_owned())
        .bind(now)
        .bind(now)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub fn default_db_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("portable-hub.sqlite3")
}

fn refuse(reason: StorageReason, item: impl AsRef<Path>) -> AppError {
    let item = item.as_ref().display().to_string();
    StorageError { reason, item }.into()
}

/// Thư mục thật, không phải liên kết tới thư mục.
fn is_real_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

/// Chỉ xóa thư mục rỗng. Kiểm liên kết trước vì `remove_dir` xóa luôn cả liên kết của người dùng.
fn remove_empty_dir(path: &Path) {
    if is_real_dir(path) {
        let _ = fs::remove_dir(path);
    }
}

/// Thư mục `PortableHub` cũ chứa `root`, để dọn khi đã rỗng.
fn old_base(root: &Path) -> Option<PathBuf> {
    root.parent()
        .filter(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(BASE)))
        .map(Path::to_path_buf)
}

fn is_log_file(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with("hub.log")
}

#[cfg(test)]
mod tests;
