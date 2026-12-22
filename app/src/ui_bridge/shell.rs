//! Khung cửa sổ: theme, đặt vị trí lúc mở, kéo / đổi kích thước, lưu `window.toml` lúc đóng.

use crate::{
    config::ThemeMode,
    window_state::{self, MonitorRect, WindowState},
    AppWindow, Portal, Theme,
};
use slint::winit_030::winit::{
    event::WindowEvent,
    monitor::MonitorHandle,
    platform::windows::{BackdropType, CornerPreference, WindowExtWindows},
    window::{ResizeDirection, Theme as WinitTheme, Window as WinitWindow},
};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, ComponentHandle, PhysicalPosition, PhysicalSize};
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

/// Cùng thứ tự với `ResizeEdge.direction` trong `app.slint`.
const RESIZE_DIRECTIONS: [ResizeDirection; 8] = [
    ResizeDirection::East,
    ResizeDirection::North,
    ResizeDirection::NorthEast,
    ResizeDirection::NorthWest,
    ResizeDirection::South,
    ResizeDirection::SouthEast,
    ResizeDirection::SouthWest,
    ResizeDirection::West,
];

/// Dùng khi winit không báo được màn hình nào.
const FALLBACK_MONITOR: MonitorRect = MonitorRect {
    x: 0,
    y: 0,
    width: 1920,
    height: 1080,
    scale: 1.0,
};

/// Gắn khung cửa sổ vào `window`. Cửa sổ được hiện sau khi đã đặt vị trí, trong event loop.
pub fn wire(window: &AppWindow, theme: ThemeMode, state_path: PathBuf) {
    let theme_global = window.global::<Theme>();
    theme_global.set_mode(match theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    });
    // Màu theme lúc khởi động đúng ngay, không fade từ theme hệ thống sang theme đã lưu.
    theme_global.set_t(if theme_global.get_dark() { 1.0 } else { 0.0 });
    // Renderer software (ép qua SLINT_BACKEND) không vẽ được cửa sổ trong suốt.
    let mica = windows_draws_mica()
        && !std::env::var("SLINT_BACKEND").is_ok_and(|backend| backend.contains("software"));
    theme_global.set_mica(mica);

    // Rect thường (không phóng to) gần nhất, để thu về đúng kích thước sau khi mở lại.
    let last_normal: Rc<Cell<Option<WindowState>>> = Rc::default();

    let weak = window.as_weak();
    window.on_drag_window(move || {
        with_winit(&weak, |w| {
            if let Err(error) = w.drag_window() {
                tracing::debug!(%error, "drag_window failed");
            }
        })
    });

    let weak = window.as_weak();
    window.on_resize_window(move |direction| {
        let Some(&direction) = usize::try_from(direction)
            .ok()
            .and_then(|i| RESIZE_DIRECTIONS.get(i))
        else {
            return;
        };
        with_winit(&weak, |w| {
            if let Err(error) = w.drag_resize_window(direction) {
                tracing::debug!(%error, "drag_resize_window failed");
            }
        })
    });

    let weak = window.as_weak();
    window.on_toggle_maximize(move || {
        if let Some(app) = weak.upgrade() {
            let w = app.window();
            w.set_maximized(!w.is_maximized());
        }
    });

    let weak = window.as_weak();
    window.on_minimize(move || {
        if let Some(app) = weak.upgrade() {
            app.window().set_minimized(true);
        }
    });

    let save_and_quit: Rc<dyn Fn()> = {
        let weak = window.as_weak();
        let last_normal = last_normal.clone();
        let state_path = state_path.clone();
        Rc::new(move || {
            if let Some(app) = weak.upgrade() {
                let w = app.window();
                let normal = last_normal.get().unwrap_or(WindowState {
                    width: w.size().width,
                    height: w.size().height,
                    x: w.position().x,
                    y: w.position().y,
                    maximized: false,
                });
                let state = WindowState {
                    maximized: w.is_maximized(),
                    ..normal
                };
                if let Err(error) = window_state::save(&state_path, &state) {
                    tracing::warn!(%error, "saving window state failed");
                }
            }
            let _ = slint::quit_event_loop();
        })
    };
    window.on_save_and_quit({
        let save_and_quit = save_and_quit.clone();
        move || save_and_quit()
    });
    // Thoát lúc portal đang chạy sẽ giết installer giữa chừng (kill_on_drop) nên chặn lại.
    let try_quit: Rc<dyn Fn() -> CloseRequestResponse> = {
        let weak = window.as_weak();
        Rc::new(move || {
            if let Some(app) = weak.upgrade() {
                let portal = app.global::<Portal>();
                if portal.get_busy() {
                    portal.set_error("Đang xử lý, hãy chờ xong rồi đóng.".into());
                    return CloseRequestResponse::KeepWindowShown;
                }
            }
            save_and_quit();
            CloseRequestResponse::HideWindow
        })
    };
    let on_close = try_quit.clone();
    window.on_close_window(move || {
        on_close();
    });
    window.window().on_close_requested(move || try_quit());

    let weak = window.as_weak();
    let spawned = slint::spawn_local(async move {
        let Some(app) = weak.upgrade() else { return };
        let winit_window = match app.window().winit_window().await {
            Ok(w) => w,
            Err(error) => {
                tracing::warn!(%error, "no winit window; showing without restored placement");
                show(&app);
                return;
            }
        };

        let monitors: Vec<MonitorRect> = winit_window
            .available_monitors()
            .map(monitor_rect)
            .collect();
        let primary = winit_window
            .primary_monitor()
            .map(monitor_rect)
            .or_else(|| monitors.first().copied())
            .unwrap_or(FALLBACK_MONITOR);
        let placed = window_state::place(window_state::load(&state_path), &monitors, primary);
        last_normal.set(Some(WindowState {
            maximized: false,
            ..placed
        }));

        let w = app.window();
        w.set_size(PhysicalSize::new(placed.width, placed.height));
        w.set_position(PhysicalPosition::new(placed.x, placed.y));
        w.set_maximized(placed.maximized);
        if mica {
            // Mica Alt: Windows chỉ lấy mẫu hình nền một lần, nhẹ hơn Acrylic (làm mờ liên tục).
            winit_window.set_system_backdrop(BackdropType::TabbedWindow);
        }
        sync_window_theme(&app);
        winit_window.set_corner_preference(CornerPreference::Round);

        let tracked = std::sync::Arc::downgrade(&winit_window);
        let weak = app.as_weak();
        w.on_winit_window_event(move |_, event| {
            // winit trả cửa sổ về theme hệ thống mỗi lần Windows báo đổi cài đặt.
            if matches!(
                event,
                WindowEvent::Focused(true) | WindowEvent::ThemeChanged(_)
            ) {
                if let Some(app) = weak.upgrade() {
                    sync_window_theme(&app);
                }
            }
            if matches!(event, WindowEvent::Resized(_) | WindowEvent::Moved(_)) {
                // An OS maximize (Win+Up, Aero Snap) sends `Moved` before WM_SIZE sets the
                // maximized flag; read the rect once the message is fully handled.
                let tracked = tracked.clone();
                let last_normal = last_normal.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(rect) = tracked.upgrade().and_then(|ww| normal_rect(&ww)) {
                        last_normal.set(Some(rect));
                    }
                });
            }
            EventResult::Propagate
        });

        show(&app);
    });
    if let Err(error) = spawned {
        tracing::error!(%error, "cannot schedule window placement");
    }
}

/// Mica cần Windows 11 22H2 (build 22621); bản cũ hơn thì cửa sổ dùng nền đặc.
fn windows_draws_mica() -> bool {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_value::<String, _>("CurrentBuildNumber"))
        .is_ok_and(|build| build.parse::<u32>().is_ok_and(|build| build >= 22621))
}

/// Mica sáng hay tối theo theme của cửa sổ, không theo màu Slint vẽ: hai bên phải khớp.
pub fn sync_window_theme(app: &AppWindow) {
    let theme = match app.global::<Theme>().get_mode() {
        1 => Some(WinitTheme::Light),
        2 => Some(WinitTheme::Dark),
        _ => None,
    };
    app.window().with_winit_window(|w| w.set_theme(theme));
}

fn show(app: &AppWindow) {
    if let Err(error) = app.show() {
        tracing::error!(%error, "showing main window failed");
        let _ = slint::quit_event_loop();
    }
}

fn with_winit(weak: &slint::Weak<AppWindow>, f: impl FnOnce(&WinitWindow)) {
    if let Some(app) = weak.upgrade() {
        app.window().with_winit_window(f);
    }
}

/// Rect hiện tại nếu cửa sổ đang ở trạng thái thường (không phóng to, không thu nhỏ).
fn normal_rect(w: &WinitWindow) -> Option<WindowState> {
    if w.is_maximized() || w.is_minimized() == Some(true) {
        return None;
    }
    let size = w.inner_size();
    let pos = w.outer_position().ok()?;
    (size.width > 0 && size.height > 0).then_some(WindowState {
        width: size.width,
        height: size.height,
        x: pos.x,
        y: pos.y,
        maximized: false,
    })
}

// shortcut: dùng cả vùng màn hình, winit 0.30 không cho biết work area (trừ taskbar);
// nâng cấp khi winit có API này.
fn monitor_rect(m: MonitorHandle) -> MonitorRect {
    MonitorRect {
        x: m.position().x,
        y: m.position().y,
        width: m.size().width,
        height: m.size().height,
        scale: m.scale_factor(),
    }
}
