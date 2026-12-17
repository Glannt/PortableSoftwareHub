//! Nối callback của Slint với backend. Việc nặng chạy trên tokio runtime nền,
//! kết quả quay về luồng giao diện qua `upgrade_in_event_loop`.

pub mod admin;
pub mod apps;
pub mod home;
pub mod settings;
pub mod shell;

use crate::{state::AppState, AppWindow};
use std::future::Future;

/// Gắn mọi callback của giao diện. Gọi một lần, trước event loop.
pub fn wire(window: &AppWindow, rt: &tokio::runtime::Handle, state: &AppState) {
    let theme = state.config.blocking_read().ui.theme;
    let window_state_path = state.config_path.with_file_name("window.toml");
    shell::wire(window, theme, window_state_path);
    apps::wire(window, rt, state);
    admin::wire(window, rt, state);
    home::wire(window, rt, state);
    settings::wire(window, rt, state);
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
