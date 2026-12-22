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
use infrastructure::single_instance::{self, Launch};
use state::AppState;

slint::include_modules!();

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Trước mọi thứ khác: Hub thứ hai không được đụng tới config hay database.
    let launch = single_instance::claim(single_instance::HUB);
    if matches!(launch, Launch::AlreadyRunning) {
        return Ok(());
    }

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
    rt.block_on(portal::clean_hub_staging(&roots.downloads.join("staging")));

    tracing::info!(?db_path, ?config_path, "backend initialized");

    let state = AppState::new(pool, config, config_path, db_path);
    let window = AppWindow::new()?;
    ui_bridge::wire(&window, rt.handle(), &state);
    let tray = ui_bridge::shell::tray(&window);
    if let Launch::First(signal) = launch {
        ui_bridge::shell::show_on_next_launch(&window, signal)?;
    }
    // Cửa sổ tự hiện sau khi shell đặt xong vị trí; thoát khi shell gọi quit_event_loop.
    slint::run_event_loop_until_quit()?;
    // Gỡ icon ngay, không chờ runtime dừng.
    drop(tray);
    drop(state);
    drop(rt);
    Ok(())
}
