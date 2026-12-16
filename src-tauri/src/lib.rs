pub mod application;
pub mod config;
pub mod domain;
pub mod error;
pub mod infrastructure;
pub mod services;
pub mod state;
pub mod ui_bridge;
pub mod view_model;
pub mod window_layout;
pub mod window_state;

use application::{portal, provider, storage};
use error::AppError;
use state::AppState;

slint::include_modules!();

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Runtime sống suốt vòng đời app; ui_bridge chạy việc nặng trên nó.
    let rt = tokio::runtime::Runtime::new()?;

    let config_path = config::config_path()?;
    let config = config::load_or_init(&config_path)?;
    let db_path = storage::default_db_path(&config_path);

    infrastructure::logging::init(&config.storage.logs)?;

    let pool = rt.block_on(infrastructure::database::init_pool(&db_path))?;
    let roots = config.storage.clone();
    rt.block_on(storage::ensure_roots(&pool, &roots))?;
    rt.block_on(provider::seed_builtins(&pool))?;

    tracing::info!(?db_path, ?config_path, "backend initialized");

    let portal_pool = pool.clone();
    let state = AppState::new(pool, config, config_path, db_path);
    let portal_latest = state.portal_latest.clone();

    // Làm mới vé Worker ở nền (không chặn khởi động), rồi mỗi 6 giờ.
    if let Some(appdata) = dirs::data_dir() {
        rt.spawn(portal::run_background(portal_pool, appdata, portal_latest));
    }

    let window = AppWindow::new()?;
    ui_bridge::wire(&window, rt.handle(), &state);
    // Cửa sổ tự hiện sau khi shell đặt xong vị trí; thoát khi shell gọi quit_event_loop.
    slint::run_event_loop_until_quit()?;
    drop(state);
    drop(rt);
    Ok(())
}

/// Dùng cho test integration: đảm bảo mọi lỗi có mã ổn định.
pub fn error_code(error: &AppError) -> &'static str {
    error.code()
}
