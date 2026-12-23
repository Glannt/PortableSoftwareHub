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
use infrastructure::single_instance::{self, Launch, ShowSignal};
use state::AppState;
use std::time::Duration;

slint::include_modules!();

type RunResult = Result<(), Box<dyn std::error::Error>>;

pub fn run() -> RunResult {
    run_once(
        single_instance::claim(single_instance::HUB),
        single_instance::explain_out_of_reach,
        run_hub,
    )
}

/// Hub thứ hai không được đụng tới config hay database, nên `start` chỉ chạy khi được phép.
fn run_once(
    launch: Launch,
    explain: impl FnOnce(),
    start: impl FnOnce(Option<ShowSignal>) -> RunResult,
) -> RunResult {
    match launch {
        Launch::First(signal) => start(Some(signal)),
        Launch::Unguarded => start(None),
        Launch::AlreadyRunning => Ok(()),
        Launch::OutOfReach => {
            explain();
            Ok(())
        }
    }
}

fn run_hub(next_launch: Option<ShowSignal>) -> RunResult {
    // Runtime sống suốt vòng đời app; ui_bridge chạy việc nặng trên nó.
    let rt = tokio::runtime::Runtime::new()?;

    let config_path = config::config_path()?;
    let mut config = config::load_or_init(&config_path)?;
    let db_path = storage::default_db_path(&config_path);

    // Trước mọi thứ ghi vào thư mục lưu trữ, kể cả nhật ký.
    let recovered = storage::recover(&config_path, &config, &storage::ThisPc);
    let waiting_logs = storage::bring_old_logs(&config_path, &mut config);
    infrastructure::logging::init(&config.storage.logs, &config::StorageRoots::default().logs);
    if !waiting_logs.is_empty() {
        tracing::warn!(?waiting_logs, "old log files are still in their old folder");
    }

    let pool = rt.block_on(infrastructure::database::init_pool(&db_path))?;
    let roots = config.storage.clone();
    rt.block_on(storage::ensure_roots(&pool, &roots))?;
    rt.block_on(provider::seed_builtins(&pool))?;
    rt.block_on(portal::clean_hub_staging(&roots.downloads.join("staging")));

    tracing::info!(?db_path, ?config_path, "backend initialized");

    let state = AppState::new(pool, config, config_path, db_path);
    let window = AppWindow::new()?;
    ui_bridge::wire(&window, rt.handle(), &state);
    ui_bridge::storage::show_recovery(&window, recovered);
    let tray = ui_bridge::shell::tray(&window);
    if let Some(signal) = next_launch {
        ui_bridge::shell::show_on_next_launch(&window, signal)?;
    }
    // Cửa sổ tự hiện sau khi shell đặt xong vị trí; thoát khi shell gọi quit_event_loop.
    slint::run_event_loop_until_quit()?;
    // Gỡ icon ngay, không chờ runtime dừng.
    drop(tray);
    drop(state);
    // Có giới hạn: Hub đang thoát mà chờ lâu thì nuốt mất lần mở tiếp theo. Cắt ngang được vì SQLite ghi
    // theo giao dịch, còn tệp thì ghi bản tạm rồi mới đổi tên.
    rt.shutdown_timeout(Duration::from_secs(2));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_hub_never_starts_the_backend() {
        for (launch, explained) in [(Launch::AlreadyRunning, 0), (Launch::OutOfReach, 1)] {
            let mut explains = 0;
            run_once(
                launch,
                || explains += 1,
                |_| panic!("không được mở config hay database"),
            )
            .unwrap();
            assert_eq!(explains, explained);
        }
    }

    #[test]
    fn an_unguarded_hub_still_starts() {
        let mut started = false;
        run_once(
            Launch::Unguarded,
            || panic!("không có gì để báo"),
            |signal| {
                started = signal.is_none();
                Ok(())
            },
        )
        .unwrap();
        assert!(started);
    }
}
