use crate::config::AppConfig;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc, Mutex},
};
use tokio::sync::RwLock;

/// State dùng chung cho mọi Tauri command. Config được bọc RwLock vì
/// settings/privacy có thể thay đổi lúc runtime mà không restart app.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: Arc<RwLock<AppConfig>>,
    pub config_path: PathBuf,
    pub db_path: PathBuf,
    /// Flag huỷ của các scan đang chạy, keyed by session id.
    pub scan_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// Flag huỷ của các lệnh CLI đang chạy, keyed by operation id.
    pub cli_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// Flag huỷ của installer đang chạy, keyed by update job id.
    /// `update_cancel` bật flag này để `execute_update` kill process trong `applying`.
    pub update_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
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
            scan_flags: Arc::new(Mutex::new(HashMap::new())),
            cli_flags: Arc::new(Mutex::new(HashMap::new())),
            update_flags: Arc::new(Mutex::new(HashMap::new())),
            portal_latest: Default::default(),
        }
    }
}
