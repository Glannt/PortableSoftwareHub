//! Trang chủ: tình trạng backend, nạp lúc khởi động và khi bấm làm mới ở thanh tiêu đề.

use super::run_async;
use crate::{services, state::AppState, AppWindow, HomeData};
use slint::ComponentHandle;
use tokio::runtime::Handle;

pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    window.global::<HomeData>().on_refresh({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move || load(&weak, &rt, &state)
    });
    load(&window.as_weak(), rt, state);
}

fn load(weak: &slint::Weak<AppWindow>, rt: &Handle, state: &AppState) {
    let state = state.clone();
    run_async(
        rt,
        weak.clone(),
        async move { services::system_health(&state).await },
        |w, result| {
            let home = w.global::<HomeData>();
            match result {
                Ok(h) => {
                    home.set_version(h.version.into());
                    home.set_migrations(h.migrations as i32);
                    home.set_database(h.database.into());
                    home.set_config_path(h.config_path.into());
                    home.set_healthy(h.ok);
                }
                Err(e) => {
                    tracing::warn!(code = %e.code, "system_health failed");
                    home.set_healthy(false);
                }
            }
        },
    );
}
