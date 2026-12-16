pub mod application;
pub mod commands;
pub mod config;
pub mod domain;
pub mod error;
pub mod infrastructure;
pub mod state;
pub mod window_layout;

use application::{provider, storage};
use error::AppError;
use state::AppState;
use std::time::Duration;
use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let config_path = config::config_path()?;
            let config = config::load_or_init(&config_path)?;
            let db_path = storage::default_db_path(&config_path);

            infrastructure::logging::init(&config.storage.logs)?;

            let pool =
                tauri::async_runtime::block_on(infrastructure::database::init_pool(&db_path))?;
            let roots = config.storage.clone();
            tauri::async_runtime::block_on(storage::ensure_roots(&pool, &roots))?;
            tauri::async_runtime::block_on(provider::seed_builtins(&pool))?;

            tracing::info!(?db_path, ?config_path, "backend initialized");

            let portal_pool = pool.clone();
            let state = AppState::new(pool, config, config_path, db_path);
            let portal_latest = state.portal_latest.clone();
            app.manage(state);

            // Làm mới vé Worker ở nền (không chặn khởi động), rồi mỗi 6 giờ.
            if let Some(appdata) = dirs::data_dir() {
                tauri::async_runtime::spawn(application::portal::run_background(
                    portal_pool,
                    appdata,
                    portal_latest,
                ));
            }

            // Fallback: nếu WebView không chạy được JS sizing, tự tính kích thước
            // theo work area rồi hiện cửa sổ sau 2s — không để khung ẩn/tràn màn hình.
            if let Some(window) = app.get_webview_window("main") {
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    if !window.is_visible().unwrap_or(true) {
                        if let Ok(Some(monitor)) = window.current_monitor() {
                            let work_area = monitor.work_area();
                            let (width, height) = window_layout::compute_window_size(
                                (work_area.size.width, work_area.size.height),
                                monitor.scale_factor(),
                            );
                            let _ = window.set_size(tauri::PhysicalSize::new(width, height));
                            let _ = window.center();
                        }
                        let _ = window.show();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system_health,
            commands::storage_get_roots,
            commands::storage_set_roots,
            commands::analytics_usage_stats,
            commands::analytics_set_tracking,
            commands::provider_list,
            commands::provider_get_config,
            commands::provider_set_grant,
            commands::provider_revoke_grants,
            commands::provider_validate_manifest,
            commands::portal_status,
            commands::portal_login,
            commands::portal_logout,
            commands::portal_refresh,
            commands::portal_install,
            commands::portal_open,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}

/// Dùng cho test integration: đảm bảo mọi lỗi có mã ổn định trước khi qua IPC.
pub fn error_code(error: &AppError) -> &'static str {
    error.code()
}
