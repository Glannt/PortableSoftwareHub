//! Khung cửa sổ: theme, đặt vị trí lúc mở, kéo / đổi kích thước, lưu `window.toml` lúc đóng,
//! thu xuống khay và hiện lại.

use super::settings::close_action;
use crate::{
    config::{CloseAction, ThemeMode},
    infrastructure::{single_instance::ShowSignal, tray},
    window_state::{self, MonitorRect, WindowState},
    AppWindow, HubTray, Portal, SettingsData, Theme,
};
use slint::winit_030::winit::{
    event::WindowEvent,
    monitor::MonitorHandle,
    platform::windows::{BackdropType, CornerPreference, WindowExtWindows},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{ResizeDirection, Theme as WinitTheme, Window as WinitWindow},
};
// shortcut: API riêng của Slint, bản ghim `=1.19.1` nên không tự đổi; Slint chưa có API công khai để đóng
// mọi popup từ Rust. Nâng Slint thì kiểm lại.
use slint::private_unstable_api::re_exports::WindowInner;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{CloseRequestResponse, ComponentHandle, PhysicalPosition, PhysicalSize};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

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

/// Bước tiếp theo khi người dùng muốn đóng Hub.
#[derive(Debug, PartialEq, Eq)]
enum CloseStep {
    Ask,
    Hide,
    Quit,
    /// Thoát lúc portal đang chạy sẽ giết installer giữa chừng (kill_on_drop) nên chặn lại.
    Busy,
}

/// `tray`: icon khay đang hiện. Không có icon thì không bao giờ ẩn: người dùng sẽ mất Hub.
fn close_step(action: CloseAction, busy: bool, tray: bool) -> CloseStep {
    match action {
        CloseAction::Tray if tray => CloseStep::Hide,
        CloseAction::Quit if busy => CloseStep::Busy,
        CloseAction::Quit => CloseStep::Quit,
        CloseAction::Ask | CloseAction::Tray => CloseStep::Ask,
    }
}

/// Gắn khung cửa sổ vào `window`. Cửa sổ được hiện sau khi đã đặt vị trí, trong event loop.
/// `tray_present`: icon khay đang hiện hay không, hỏi lại mỗi lần đóng.
pub fn wire(
    window: &AppWindow,
    theme: ThemeMode,
    state_path: PathBuf,
    tray_present: impl Fn() -> bool + 'static,
) {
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

    let save_state: Rc<dyn Fn(&AppWindow)> = {
        let last_normal = last_normal.clone();
        let state_path = state_path.clone();
        Rc::new(move |app| {
            // Đã lưu lúc thu xuống khay.
            if app.get_hidden() {
                return;
            }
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
        })
    };
    window.on_save_and_quit({
        let (weak, save_state) = (window.as_weak(), save_state.clone());
        move || {
            if let Some(app) = weak.upgrade() {
                save_state(&app);
            }
            let _ = slint::quit_event_loop();
        }
    });

    window.on_bring_to_front({
        let (weak, state_path) = (window.as_weak(), state_path.clone());
        move || {
            let Some(app) = weak.upgrade() else { return };
            let was_hidden = app.get_hidden();
            if was_hidden {
                show(&app);
                app.set_hidden(false);
            }
            app.window().set_minimized(false);
            // Slint bỏ qua lệnh trên nếu nó chưa biết Windows đã thu nhỏ cửa sổ.
            app.window().with_winit_window(|w| w.set_minimized(false));
            if was_hidden {
                keep_on_a_monitor(&app, &state_path);
            }
            app.window().with_winit_window(|w| w.focus_window());
            if was_hidden {
                app.invoke_shown();
            }
        }
    });

    let close: Rc<dyn Fn(CloseAction)> = {
        let weak = window.as_weak();
        Rc::new(move |action| {
            let Some(app) = weak.upgrade() else { return };
            let portal = app.global::<Portal>();
            let tray = tray_present();
            let step = close_step(action, portal.get_busy(), tray);
            // Popup nằm trên hộp thoại và giữ bàn phím.
            WindowInner::from_pub(app.window()).close_all_popups();
            app.set_can_hide(tray);
            app.set_closing(step == CloseStep::Ask);
            match step {
                CloseStep::Hide => {
                    save_state(&app);
                    app.window().with_winit_window(remember_minimized);
                    if let Err(error) = app.hide() {
                        tracing::warn!(%error, "hiding main window failed");
                        return;
                    }
                    app.set_hidden(true);
                }
                CloseStep::Quit => app.invoke_save_and_quit(),
                // Hỏi hay báo thì cửa sổ phải đang hiện (lệnh thoát từ khay).
                CloseStep::Ask => app.invoke_bring_to_front(),
                CloseStep::Busy => {
                    portal.set_error("Đang xử lý, hãy chờ xong rồi đóng.".into());
                    app.invoke_bring_to_front();
                }
            }
        })
    };
    // Nút X và Alt+F4: theo lựa chọn đã lưu.
    let on_close: Rc<dyn Fn()> = {
        let (weak, close) = (window.as_weak(), close.clone());
        Rc::new(move || {
            if let Some(app) = weak.upgrade() {
                close(close_action(
                    app.global::<SettingsData>().get_close_action(),
                ));
            }
        })
    };
    window.on_close_chosen({
        let close = close.clone();
        move |action| close(close_action(action))
    });
    window.on_quit_from_tray(move || close(CloseAction::Quit));
    window.on_close_window({
        let on_close = on_close.clone();
        move || on_close()
    });
    window.window().on_close_requested(move || {
        on_close();
        // Ẩn hay thoát đã do `close` làm.
        CloseRequestResponse::KeepWindowShown
    });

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

        let placed = place_on_monitors(&winit_window, window_state::load(&state_path));
        last_normal.set(Some(WindowState {
            maximized: false,
            ..placed
        }));

        let w = app.window();
        apply_placement(w, &placed);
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

fn place_on_monitors(w: &WinitWindow, saved: Option<WindowState>) -> WindowState {
    let monitors: Vec<MonitorRect> = w.available_monitors().map(monitor_rect).collect();
    let primary = w
        .primary_monitor()
        .map(monitor_rect)
        .or_else(|| monitors.first().copied())
        .unwrap_or(FALLBACK_MONITOR);
    window_state::place(saved, &monitors, primary)
}

/// winit không biết cửa sổ bị thu nhỏ bằng thanh tác vụ hay Win+D. Ẩn lúc đó thì nó ghi đè kiểu cửa sổ
/// và cửa sổ kẹt ngoài màn hình; gọi lại `set_minimized` để nó cập nhật theo Windows.
fn remember_minimized(w: &WinitWindow) {
    if w.is_minimized() == Some(true) {
        w.set_minimized(true);
    }
}

fn apply_placement(w: &slint::Window, placed: &WindowState) {
    // Đang phóng to thì đổi cỡ không có tác dụng, và Slint bỏ qua lệnh phóng to thứ hai.
    w.set_maximized(false);
    w.set_size(PhysicalSize::new(placed.width, placed.height));
    w.set_position(PhysicalPosition::new(placed.x, placed.y));
    w.set_maximized(placed.maximized);
}

/// Cửa sổ vừa hiện vẫn ở chỗ cũ; chỉ đặt lại khi màn hình của nó đã rút hoặc đổi cỡ trong lúc ẩn, hay
/// khi nó nằm ngoài mọi màn hình.
fn keep_on_a_monitor(app: &AppWindow, state_path: &Path) {
    let saved = window_state::load(state_path);
    let placed = app.window().with_winit_window(|w| {
        let placed = place_on_monitors(w, saved);
        let changed = saved.is_some_and(|saved| saved != placed);
        (changed || !is_reachable(w)).then_some(placed)
    });
    if let Some(placed) = placed.flatten() {
        apply_placement(app.window(), &placed);
    }
}

fn is_reachable(w: &WinitWindow) -> bool {
    let monitors: Vec<MonitorRect> = w.available_monitors().map(monitor_rect).collect();
    current_rect(w).is_some_and(|rect| window_state::is_reachable(&rect, &monitors))
}

/// Tạo icon khay, sống tới khi giá trị trả về bị hủy. Không tạo được thì Hub vẫn chạy, chỉ là
/// không thu xuống khay được.
pub fn tray(window: &AppWindow) -> Option<HubTray> {
    let created = HubTray::new().and_then(|tray| {
        // shortcut: chọn màu lúc khởi động; đổi màu thanh tác vụ thì mở lại Hub mới đúng.
        tray.set_picture(tray_picture(tray::taskbar_is_light()));
        wire_tray(&tray, window);
        tray.show()?;
        Ok(tray)
    });
    created
        .inspect_err(|error| tracing::warn!(%error, "creating tray icon failed"))
        .ok()
}

pub fn wire_tray(tray: &HubTray, window: &AppWindow) {
    let weak = window.as_weak();
    tray.on_open(move || {
        if let Some(app) = weak.upgrade() {
            app.invoke_bring_to_front();
        }
    });
    let weak = window.as_weak();
    tray.on_quit(move || {
        if let Some(app) = weak.upgrade() {
            app.invoke_quit_from_tray();
        }
    });
}

/// Logo đen cho thanh tác vụ sáng, trắng cho tối. Đặt cỡ 32 px ngay trong SVG: không có thì Slint vẽ
/// theo viewBox (650 px) rồi Windows thu nhỏ, icon bị vỡ.
fn tray_picture(light_taskbar: bool) -> slint::Image {
    let svg = if light_taskbar {
        include_str!("../../ui/icons/app.svg")
    } else {
        include_str!("../../ui/icons/app-dark.svg")
    };
    let sized = svg.replacen("<svg ", r#"<svg width="32" height="32" "#, 1);
    slint::Image::load_from_svg_data(sized.as_bytes()).unwrap_or_default()
}

/// Mở Hub lần nữa thì Hub này hiện lên. Luồng riêng vì chờ event của Windows là lời gọi chặn.
pub fn show_on_next_launch(window: &AppWindow, signal: ShowSignal) -> std::io::Result<()> {
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("next-launch".into())
        .spawn(move || {
            while signal.wait() {
                if weak
                    .upgrade_in_event_loop(|app| app.invoke_bring_to_front())
                    .is_err()
                {
                    return;
                }
            }
        })?;
    Ok(())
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

/// HWND của cửa sổ, để hộp thoại Windows mở đúng trên nó. `None` khi chưa có cửa sổ thật.
pub fn native_handle(app: &AppWindow) -> Option<isize> {
    let handle = app.window().with_winit_window(|w| {
        w.window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                _ => None,
            })
    });
    handle.flatten()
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
    current_rect(w)
}

fn current_rect(w: &WinitWindow) -> Option<WindowState> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_step_follows_the_choice_the_portal_and_the_tray() {
        use CloseAction::*;
        for (action, busy, tray, step) in [
            (Ask, false, true, CloseStep::Ask),
            (Ask, true, true, CloseStep::Ask),
            (Tray, false, true, CloseStep::Hide),
            (Tray, true, true, CloseStep::Hide),
            (Tray, false, false, CloseStep::Ask),
            (Tray, true, false, CloseStep::Ask),
            (Quit, false, true, CloseStep::Quit),
            (Quit, false, false, CloseStep::Quit),
            (Quit, true, true, CloseStep::Busy),
        ] {
            assert_eq!(
                close_step(action, busy, tray),
                step,
                "{action:?} {busy} {tray}"
            );
        }
    }

    #[test]
    fn tray_picture_is_small_and_matches_the_taskbar() {
        for (light, colour) in [(true, 0), (false, 255)] {
            let pixels = tray_picture(light).to_rgba8().expect("vẽ được SVG");
            assert_eq!((pixels.width(), pixels.height()), (32, 32));
            assert!(pixels
                .as_slice()
                .iter()
                .any(|p| p.a == 255 && p.r == colour));
        }
    }
}
