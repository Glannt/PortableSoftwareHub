//! Nhật ký đang mở nên không chuyển ngay được: lần mở Hub sau, trước khi ghi nhật ký, tệp cũ mới sang
//! chỗ mới.

use super::{is_log_file, is_real_dir, moving::copy_file, old_base, remove_empty_dir};
use crate::{
    config::{self, AppConfig},
    infrastructure::disk,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Chuyển nhật ký từ các thư mục cũ. Thư mục nào chưa xong thì giữ lại cho lần sau; trả về các thư mục đó.
pub fn bring_old_logs(config_path: &Path, config: &mut AppConfig) -> Vec<PathBuf> {
    if config.moved.old_logs.is_empty() {
        return Vec::new();
    }
    let to = &config.storage.logs;
    let waiting: Vec<PathBuf> = config
        .moved
        .old_logs
        .iter()
        .filter(|old| bring(old, to).is_err())
        .cloned()
        .collect();
    // Lưu lỗi thì lần sau làm lại: thư mục đã chuyển xong sẽ không còn gì để chuyển.
    let _ = config::update(config_path, config, |c| c.moved.old_logs = waiting.clone());
    waiting
}

fn bring(old: &Path, to: &Path) -> io::Result<()> {
    // Ổ cũ đang vắng thì chờ.
    disk::volume_of(old)?;
    if !is_real_dir(old) {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for item in fs::read_dir(old)? {
        let item = item?;
        if item.file_type()?.is_file() && is_log_file(&item.file_name()) {
            move_file(
                &item.path(),
                &free_name(to, &item.file_name().to_string_lossy()),
            )?;
        }
    }
    remove_empty_dir(old);
    if let Some(base) = old_base(old) {
        remove_empty_dir(&base);
    }
    Ok(())
}

/// Tên chưa có trong `to`: nhật ký trùng tên thì giữ cả hai.
fn free_name(to: &Path, name: &str) -> PathBuf {
    std::iter::once(to.join(name))
        .chain((2..).map(|n| to.join(format!("{name}-{n}"))))
        .find(|p| p.symlink_metadata().is_err())
        .expect("số tên là vô hạn")
}

fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // Chép xong mới mang tên thật, để lần chép dở không bị coi là nhật ký.
            let mut part = to.as_os_str().to_owned();
            part.push(".psh-new");
            copy_file(from, Path::new(&part))?;
            fs::rename(&part, to)?;
            fs::remove_file(from)
        }
        done => done,
    }
}
