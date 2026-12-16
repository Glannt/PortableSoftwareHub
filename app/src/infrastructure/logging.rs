use crate::error::AppResult;
use std::path::Path;
use tracing_appender::rolling;

/// Logger chạy suốt vòng đời process; guard được giữ lại bằng `mem::forget`
/// để worker thread không bị drop khi hàm setup kết thúc.
pub fn init(log_dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(log_dir)?;
    let appender = rolling::daily(log_dir, "hub.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    std::mem::forget(guard);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_log_directory() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nested").join("logs");
        init(&target).unwrap();
        assert!(target.is_dir());
    }
}
