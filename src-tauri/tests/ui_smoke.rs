use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use portable_software_hub_lib::{AppWindow, Theme};
use slint::{Brush, ComponentHandle};

fn app() -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    AppWindow::new().unwrap()
}

#[test]
fn nav_has_four_pages_with_labels() {
    let app = app();
    for label in ["Trang chủ", "Ứng dụng", "Cài đặt", "Giới thiệu"] {
        let tabs: Vec<_> = ElementHandle::find_by_accessible_label(&app, label)
            .filter(|e| e.accessible_role() == Some(AccessibleRole::Tab))
            .collect();
        assert_eq!(tabs.len(), 1, "nav item {label}");
    }
}

#[test]
fn opaque_glass_without_blur() {
    let app = app();
    let theme = app.global::<Theme>();
    theme.set_blur_supported(false);
    assert_eq!(
        theme.get_glass_fill(),
        Brush::SolidColor(theme.get_glass_fill_opaque())
    );
    theme.set_blur_supported(true);
    assert_ne!(
        theme.get_glass_fill(),
        Brush::SolidColor(theme.get_glass_fill_opaque())
    );
}
