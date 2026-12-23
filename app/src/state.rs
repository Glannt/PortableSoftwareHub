use crate::{
    config::AppConfig,
    error::{AppError, AppResult},
};
use sqlx::SqlitePool;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::sync::RwLock;

/// State dùng chung cho mọi hàm trong `services`. Config được bọc RwLock vì
/// settings/privacy có thể thay đổi lúc runtime mà không restart app.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: Arc<RwLock<AppConfig>>,
    pub config_path: PathBuf,
    pub db_path: PathBuf,
    /// Giữ trong lúc chuyển thư mục lưu trữ hoặc dọn lần chuyển dở: hai việc cùng lúc sẽ giẫm lên nhau.
    /// Bên trong: thư mục cũ còn sót mà người dùng chưa được báo.
    pub storage_job: Arc<Mutex<Vec<PathBuf>>>,
    /// Bản mới nhất theo manifest đã kiểm của từng sản phẩm portal (chỉ trong bộ nhớ).
    pub portal_latest: crate::application::portal::LatestCache,
}

impl AppState {
    pub fn new(
        pool: SqlitePool,
        config: AppConfig,
        config_path: PathBuf,
        db_path: PathBuf,
    ) -> Self {
        Self {
            pool,
            config: Arc::new(RwLock::new(config)),
            config_path,
            db_path,
            storage_job: Default::default(),
            portal_latest: Default::default(),
        }
    }

    pub fn portal_appdata(&self) -> AppResult<PathBuf> {
        dirs::data_dir()
            .ok_or_else(|| AppError::Config("không xác định được thư mục AppData".into()))
    }
}
