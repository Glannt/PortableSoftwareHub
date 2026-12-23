use std::path::Path;
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};

/// Ghi nhật ký vào `log_dir`; không ghi được vào đó (ổ đĩa vắng mặt) thì vào `fallback`. Không chỗ nào ghi
/// được thì Hub vẫn chạy, chỉ là không có nhật ký.
pub fn init(log_dir: &Path, fallback: &Path) {
    let Ok(appender) = open(log_dir).or_else(|_| open(fallback)) else {
        return;
    };
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    // Logger chạy suốt vòng đời process; bỏ guard là luồng ghi dừng ngay khi hàm này xong.
    std::mem::forget(guard);
}

/// Tạo cả thư mục nếu chưa có.
fn open(dir: &Path) -> Result<RollingFileAppender, InitError> {
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("hub.log")
        .build(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_the_log_folder_and_falls_back_when_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let (good, spare) = (dir.path().join("nested/logs"), dir.path().join("spare"));
        init(&good, &spare);
        assert!(good.is_dir() && !spare.exists());

        // Đường dẫn đi qua một tệp: không bao giờ tạo được, như ổ đĩa vắng mặt.
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        init(&file.join("logs"), &spare);
        assert_eq!(std::fs::read_dir(&spare).unwrap().count(), 1);
        init(&file.join("logs"), &file.join("spare"));
    }
}
