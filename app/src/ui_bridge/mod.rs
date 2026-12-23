//! Nối callback của Slint với backend. Việc nặng chạy trên tokio runtime nền,
//! kết quả quay về luồng giao diện qua `upgrade_in_event_loop`.

pub mod admin;
pub mod apps;
pub mod home;
pub mod settings;
pub mod shell;
pub mod storage;

use crate::{config, infrastructure::tray, state::AppState, AppWindow};
use std::future::Future;

/// Gắn mọi callback của giao diện. Gọi một lần, trước event loop.
pub fn wire(window: &AppWindow, rt: &tokio::runtime::Handle, state: &AppState) {
    let ui = state.config.blocking_read().ui.clone();
    let window_state_path = state.config_path.with_file_name("window.toml");
    shell::wire(window, ui.theme, window_state_path, tray::icon_present);
    apps::wire(window, rt, state);
    admin::wire(window, rt, state);
    home::wire(window, rt, state);
    settings::wire(window, rt, state);
    storage::wire(window, rt, state);
    settings::wire_close_action(window, ui.close_action, {
        let state = state.clone();
        move |action| {
            let mut config = state.config.blocking_write();
            config::save_close_action(&state.config_path, &mut config, action)
        }
    });
    window.set_app_version(env!("CARGO_PKG_VERSION").into());
}

/// Chạy `fut` trên `rt`, rồi gọi `done` trên luồng giao diện nếu cửa sổ còn sống.
pub fn run_async<T: Send + 'static>(
    rt: &tokio::runtime::Handle,
    weak: slint::Weak<AppWindow>,
    fut: impl Future<Output = T> + Send + 'static,
    done: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    rt.spawn(async move {
        let value = fut.await;
        if let Err(error) = weak.upgrade_in_event_loop(move |window| done(&window, value)) {
            tracing::warn!(%error, "UI event loop is gone; dropping async result");
        }
    });
}
