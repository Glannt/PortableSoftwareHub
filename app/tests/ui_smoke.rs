use i_slint_backend_testing::{
    AccessibleRole, ElementHandle, TestingBackend, TestingBackendOptions,
};
use portable_software_hub_lib::{
    application::{
        portal::PortalView,
        storage::{Action, MovePreview, MoveReport, RootPreview},
    },
    config::{CloseAction, ThemeMode},
    error::{AppError, AppErrorDto, StorageError, StorageReason},
    services::StorageChoice,
    ui_bridge::{
        apps::{finish_hub_update, wire_with, OpFuture, PortalOps},
        settings::{wire_close_action, wire_manifest},
        shell::{wire as wire_shell, wire_tray},
        storage::{
            show_preview, show_recovery, show_result, wire_with as wire_storage, Progress,
            StorageOps,
        },
    },
    Admin, AppWindow, HubTray, MoveStage, NotificationItem, PathParts, Portal, ProductItem,
    SettingsData, StorageRow, Theme,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

fn app() -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().unwrap();
    // Các trang chỉ hiện sau khi đăng nhập.
    app.global::<Portal>().set_signed_in(true);
    app
}

fn signed_out_app() -> AppWindow {
    let app = app();
    app.global::<Portal>().set_signed_in(false);
    app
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
fn theme_switch_fades_background() {
    // Chạy thời gian theo từng frame như event loop thật (Timer kích hoạt mỗi 16ms).
    let frames = |ms: u64| {
        for _ in 0..ms / 16 {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
        }
    };
    let app = app();
    let theme = app.global::<Theme>();
    theme.set_mode(1);
    frames(1000);
    let light = slint::Color::from_rgb_u8(0xFF, 0xF6, 0xEC);
    let dark = slint::Color::from_rgb_u8(0x1C, 0x1D, 0x21);
    assert_eq!(theme.get_bg(), light);
    theme.set_mode(2);
    frames(150);
    let mid = theme.get_bg();
    assert!(
        mid != light && mid != dark,
        "giữa chừng phải là màu trung gian: {mid:?}"
    );
    frames(500);
    assert_eq!(theme.get_bg(), dark);
}

#[test]
fn close_button_fits_the_narrowest_window() {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let close = ElementHandle::find_by_accessible_label(&app, "Đóng")
        .next()
        .expect("close button");
    let right = close.absolute_position().x + close.size().width;
    assert!(right <= 900.0, "nút Đóng kết thúc ở {right}px");
    let search = ElementHandle::find_by_element_type_name(&app, "SearchBox")
        .next()
        .expect("search box");
    let (left, width) = (search.absolute_position().x, search.size().width);
    let centre = left + width / 2.0;
    assert!(
        (centre - 450.0).abs() <= 8.0,
        "ô tìm kiếm ở giữa {centre}px"
    );
    // Cụm nút bên phải (Làm mới, chuông, tài khoản) không đè lên ô tìm kiếm.
    let refresh = ElementHandle::find_by_accessible_label(&app, "Làm mới")
        .map(|e| e.absolute_position())
        .find(|p| p.y < 48.0)
        .expect("refresh button");
    assert!(left + width <= refresh.x, "{} {}", left + width, refresh.x);
    let bell = ElementHandle::find_by_accessible_label(&app, "Thông báo")
        .next()
        .expect("bell");
    assert!(bell.absolute_position().x >= refresh.x + 46.0);
    assert!(bell.absolute_position().x + bell.size().width < close.absolute_position().x);
}

#[test]
fn window_is_opaque_without_mica() {
    let app = app();
    let theme = app.global::<Theme>();
    assert_eq!(theme.get_window_fill(), theme.get_bg());
    theme.set_mica(true);
    assert!(theme.get_window_fill().alpha() < 255);
}

/// Đếm số lần mỗi thao tác được gọi (lúc gọi, đồng bộ). Thao tác chưa giả lập thì
/// không bao giờ xong, để kết quả không quay về event loop của test khác.
#[derive(Default)]
struct MockPortal {
    logins: AtomicUsize,
    activations: AtomicUsize,
    installs: AtomicUsize,
    refreshes: AtomicUsize,
    hub_updates: AtomicUsize,
    /// `update_hub` báo lỗi ngay thay vì không bao giờ xong.
    hub_update_fails: AtomicBool,
    last_password: Mutex<String>,
    marked_read: Mutex<Vec<(String, String)>>,
}

fn pending<T: Send + 'static>() -> OpFuture<T> {
    Box::pin(std::future::pending())
}

impl PortalOps for MockPortal {
    fn status(&self) -> OpFuture<PortalView> {
        pending()
    }
    fn login(&self, _account_id: String, password: String) -> OpFuture<PortalView> {
        self.logins.fetch_add(1, Ordering::SeqCst);
        *self.last_password.lock().unwrap() = password;
        pending()
    }
    fn activate(
        &self,
        _account_id: String,
        _key: String,
        password: String,
    ) -> OpFuture<PortalView> {
        self.activations.fetch_add(1, Ordering::SeqCst);
        *self.last_password.lock().unwrap() = password;
        pending()
    }
    fn logout(&self) -> OpFuture<PortalView> {
        pending()
    }
    fn refresh(&self) -> OpFuture<PortalView> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::ready(Err(AppErrorDto {
            code: "PORTAL_NETWORK_UNAVAILABLE".into(),
            message: "offline".into(),
            retryable: true,
            details: None,
        })))
    }
    fn install(&self, _product_id: String) -> OpFuture<PortalView> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        pending()
    }
    fn uninstall(&self, _product_id: String) -> OpFuture<PortalView> {
        pending()
    }
    fn open(&self, _product_id: String) -> OpFuture<()> {
        pending()
    }
    fn update_hub(&self) -> OpFuture<()> {
        self.hub_updates.fetch_add(1, Ordering::SeqCst);
        if self.hub_update_fails.load(Ordering::SeqCst) {
            return Box::pin(std::future::ready(Err(AppErrorDto {
                code: "PORTAL_HUB_UPDATE_FAILED".into(),
                message: String::new(),
                retryable: false,
                details: None,
            })));
        }
        pending()
    }
    fn mark_read(&self, keys: Vec<(String, String)>) -> OpFuture<()> {
        self.marked_read.lock().unwrap().extend(keys);
        pending()
    }
}

fn wired(app: &AppWindow) -> (tokio::runtime::Runtime, Arc<MockPortal>) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mock = Arc::new(MockPortal::default());
    wire_with(app, rt.handle(), mock.clone());
    (rt, mock)
}

#[test]
fn apps_ignores_second_install_while_busy() {
    let app = app();
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    portal.invoke_install("so-cai".into());
    portal.invoke_install("so-cai".into());
    assert_eq!(mock.installs.load(Ordering::SeqCst), 1);
    assert!(portal.get_busy());
}

#[test]
fn password_cleared_after_submit() {
    let app = signed_out_app();
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    let field = ElementHandle::find_by_accessible_label(&app, "Mật khẩu")
        .next()
        .expect("password field");
    field.set_accessible_value("bí-mật");
    assert_eq!(portal.get_password(), "bí-mật");

    portal.invoke_login("acc".into(), portal.get_password());

    assert_eq!(portal.get_password(), "");
    assert_eq!(mock.logins.load(Ordering::SeqCst), 1);
    assert_eq!(*mock.last_password.lock().unwrap(), "bí-mật");
}

// Test duy nhất trong tệp có event loop (proxy của Slint là toàn cục theo tiến trình),
// để kết quả async quay về qua `upgrade_in_event_loop` như khi chạy thật.
#[test]
fn async_results_come_back_through_the_event_loop() {
    i_slint_backend_testing::init_integration_test_with_mock_time();
    let app = AppWindow::new().unwrap();
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    portal.set_signed_in(true);
    let item = ProductItem {
        id: "so-cai".into(),
        name: "Sổ Cái".into(),
        primary: "open".into(),
        ..Default::default()
    };
    portal.set_products(ModelRc::new(VecModel::from(vec![item.clone()])));

    portal.invoke_refresh();
    assert!(portal.get_busy());
    run_until(&app, |app| !app.global::<Portal>().get_busy());

    assert_eq!(mock.refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(portal.get_error(), SharedString::new());
    let products: Vec<ProductItem> = portal.get_products().iter().collect();
    assert_eq!(products, vec![item]);
    assert!(portal.get_signed_in());

    // Cập nhật Hub lỗi: mở khóa cả Portal lẫn Admin và báo lỗi.
    mock.hub_update_fails.store(true, Ordering::SeqCst);
    let admin = app.global::<Admin>();
    show_notices(&app, vec![hub_notice()]);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Cập nhật và mở lại");
    assert!(portal.get_busy() && admin.get_busy());
    run_until(&app, |app| !app.global::<Admin>().get_busy());
    assert_eq!(mock.hub_updates.load(Ordering::SeqCst), 1);
    assert!(!portal.get_busy() && !portal.get_hub_updating());
    assert!(portal.get_error().contains("Hub chưa được cập nhật"));
    assert!(has_label(&app, &portal.get_error()));

    portal.set_error("".into());
    storage_folders_move_from_the_settings_page(&app);
}

const FOLDERS: [&str; 6] = [
    "Apps",
    "Downloads",
    "Cache",
    "Backups",
    "Repository",
    "Logs",
];
/// Dài gần hết mức cho phép và không có dấu cách để xuống dòng.
const LONG: &str = r"D:\Dữ-liệu-công-ty-và-các-ứng-dụng-nội-bộ-của-phòng-kế-toán-năm-2026\Kho-lưu-trữ-dùng-chung-cho-máy-tính-ở-văn-phòng-Hà-Nội\PortableHub";

fn preview() -> MovePreview {
    let roots = FOLDERS.iter().enumerate().map(|(i, folder)| RootPreview {
        from: format!(r"C:\Users\Một người dùng có tên rất dài\PortableHub\{folder}").into(),
        to: PathBuf::from(LONG).join(folder),
        action: match i {
            0 | 1 => Action::Move { copy: true },
            2 => Action::Empty,
            3 => Action::Stay,
            4 => Action::Unchanged,
            _ => Action::Logs,
        },
        files: if i < 2 { 1234 } else { 0 },
        bytes: if i < 2 { 3 << 30 } else { 0 },
    });
    MovePreview {
        roots: roots.collect(),
        free: 120 << 30,
        leaves_link: true,
        needs_restart: true,
    }
}

/// Giả lập phần đĩa của việc chuyển thư mục.
#[derive(Default)]
struct MockStorage {
    /// `None`: người dùng bấm hủy trong hộp thoại Windows.
    picked: Mutex<Option<PathBuf>>,
    previewed: Mutex<Vec<StorageChoice>>,
    moved: Mutex<Vec<StorageChoice>>,
}

impl StorageOps for MockStorage {
    fn roots(&self) -> OpFuture<Vec<(PathBuf, bool)>> {
        let base = if self.moved.lock().unwrap().is_empty() {
            r"C:\cũ"
        } else {
            r"D:\mới"
        };
        let roots = FOLDERS.map(|f| (PathBuf::from(base).join(f), f == "Logs"));
        Box::pin(async move { Ok(roots.into()) })
    }
    fn pick(&self, _owner: Option<isize>) -> OpFuture<Option<PathBuf>> {
        let picked = self.picked.lock().unwrap().clone();
        Box::pin(async move { Ok(picked) })
    }
    fn preview(&self, choice: StorageChoice) -> OpFuture<MovePreview> {
        self.previewed.lock().unwrap().push(choice);
        Box::pin(async { Ok(preview()) })
    }
    fn run(&self, choice: StorageChoice, progress: Progress) -> OpFuture<MoveReport> {
        self.moved.lock().unwrap().push(choice);
        Box::pin(async move {
            progress(0.5);
            Ok(MoveReport::default())
        })
    }
}

/// Chạy trong test có event loop ở trên.
fn storage_folders_move_from_the_settings_page(app: &AppWindow) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mock = Arc::new(MockStorage::default());
    wire_storage(app, rt.handle(), mock.clone());
    // Đủ cao để thấy cả sáu dòng: test chỉ tìm được phần tử trong khung nhìn.
    app.window()
        .set_size(slint::LogicalSize::new(900.0, 1400.0));
    app.set_page(2);
    let (portal, admin) = (app.global::<Portal>(), app.global::<Admin>());
    let data = app.global::<SettingsData>();
    let first_root = |app: &AppWindow| {
        let row = app.global::<SettingsData>().get_roots().row_data(0);
        let path = row.unwrap_or_default().path;
        format!("{}{}", path.head, path.tail)
    };
    let idle = |app: &AppWindow| app.global::<SettingsData>().get_move_stage() == MoveStage::Idle;
    run_until(app, |app| {
        app.global::<SettingsData>().get_roots().row_count() == 6
    });
    assert!(has_label(app, r"Ứng dụng: C:\cũ\Apps"));
    assert!(has_label(
        app,
        "Không thấy ổ đĩa này. Hãy cắm lại ổ đĩa hoặc đổi thư mục."
    ));

    // Hủy trong hộp thoại Windows.
    click(app, "Đổi thư mục Tải về");
    assert_eq!(data.get_move_stage(), MoveStage::Choosing);
    run_until(app, |app| {
        app.global::<SettingsData>().get_move_stage() == MoveStage::Idle
    });
    assert!(mock.previewed.lock().unwrap().is_empty());

    // Hủy ở hộp thoại xác nhận.
    *mock.picked.lock().unwrap() = Some(r"D:\".into());
    let confirming =
        |app: &AppWindow| app.global::<SettingsData>().get_move_stage() == MoveStage::Confirm;
    click(app, "Đổi thư mục Tải về");
    run_until(app, confirming);
    let one = StorageChoice {
        root: Some(1),
        picked: r"D:\".into(),
    };
    assert_eq!(*mock.previewed.lock().unwrap(), [one]);
    click(app, "Hủy");
    assert!(idle(app) && mock.moved.lock().unwrap().is_empty());
    assert!(!portal.get_busy() && !admin.get_busy());
    assert_eq!(first_root(app), r"C:\cũ\Apps");

    click(app, "Chuyển tất cả sang thư mục khác…");
    run_until(app, confirming);
    // Đang cài app: chưa chuyển được.
    portal.set_busy(true);
    data.invoke_confirm_move();
    assert!(confirming(app) && mock.moved.lock().unwrap().is_empty());
    portal.set_busy(false);
    click(app, "Chuyển");
    data.invoke_confirm_move();
    let all = StorageChoice {
        root: None,
        picked: r"D:\".into(),
    };
    assert_eq!(*mock.moved.lock().unwrap(), [all], "chỉ chạy một lần");
    assert_eq!(data.get_move_stage(), MoveStage::Moving);
    assert!(
        portal.get_busy() && admin.get_busy(),
        "chặn thoát và cài app"
    );
    run_until(app, |app| {
        let row = app.global::<SettingsData>().get_roots().row_data(0);
        row.is_some_and(|r| r.path.head.starts_with("D:"))
    });
    assert!(!portal.get_busy() && !admin.get_busy());
    assert!(has_label(app, "Đã chuyển xong"));
    click(app, "Xong");
    assert!(idle(app));
}

#[test]
fn close_is_blocked_while_portal_busy() {
    let app = app();
    let path = std::env::temp_dir().join(format!("psh-close-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    wire_shell(&app, ThemeMode::System, path.clone(), || true);
    let portal = app.global::<Portal>();
    portal.set_busy(true);
    app.global::<SettingsData>().set_close_action(2);

    app.invoke_close_window();

    // Không lưu cửa sổ nghĩa là không đi tới bước thoát.
    assert!(!path.exists());
    assert_eq!(portal.get_error(), "Đang xử lý, hãy chờ xong rồi đóng.");
}

/// Chạy event loop của testing backend tới khi `done` đúng.
fn run_until(app: &AppWindow, done: fn(&AppWindow) -> bool) {
    fn poll(weak: slint::Weak<AppWindow>, done: fn(&AppWindow) -> bool) {
        slint::invoke_from_event_loop(move || match weak.upgrade() {
            Some(app) if !done(&app) => poll(weak, done),
            _ => slint::quit_event_loop().unwrap(),
        })
        .unwrap();
    }
    // `quit_event_loop` là toàn cục: test khác gọi tới đường thoát có thể dừng vòng này sớm.
    while !done(app) {
        poll(app.as_weak(), done);
        slint::run_event_loop().unwrap();
    }
}

fn has_label(app: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(app, label)
        .next()
        .is_some()
}

#[test]
fn home_hides_empty_sections() {
    let app = app();
    app.set_page(0);
    assert!(!has_label(&app, "Có bản cập nhật"));
    assert!(!has_label(&app, "Đã cài"));

    let portal = app.global::<Portal>();
    portal.set_update_count(1);
    portal.set_products(ModelRc::new(VecModel::from(vec![ProductItem {
        id: "so-cai".into(),
        name: "Sổ Cái".into(),
        primary: "update".into(),
        ..Default::default()
    }])));
    assert!(has_label(&app, "Có bản cập nhật"));
    assert!(!has_label(&app, "Đã cài"));
}

#[test]
fn typing_on_home_switches_to_apps() {
    let app = app();
    app.set_page(0);
    app.set_query("so cai".into());
    // `changed` chạy khi Slint cập nhật timer/hoạt ảnh.
    slint::platform::update_timers_and_animations();
    assert_eq!(app.get_page(), 1);
}

#[test]
fn about_page_shows_about_slint() {
    let app = app();
    app.set_page(2);
    assert_eq!(
        ElementHandle::find_by_element_type_name(&app, "AboutSlint").count(),
        0
    );
    app.set_page(3);
    assert_eq!(
        ElementHandle::find_by_element_type_name(&app, "AboutSlint").count(),
        1
    );
    assert!(has_label(&app, "#MadeWithSlint"));
}

#[test]
fn invalid_manifest_reports_code() {
    let app = app();
    wire_manifest(&app, |_| {
        panic!("invalid JSON must not reach the validator")
    });
    let data = app.global::<SettingsData>();
    data.invoke_validate_manifest("{".into());
    assert_eq!(data.get_manifest_state(), "invalid");
    assert!(data.get_message().contains("E-PROV-003"));
}

/// Nút `label` nằm trọn trong cửa sổ 900x600.
fn assert_button_inside(app: &AppWindow, label: &str) {
    let button = ElementHandle::find_by_accessible_label(app, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .unwrap_or_else(|| panic!("no button {label}"));
    let (pos, size) = (button.absolute_position(), button.size());
    assert!(
        pos.x >= 0.0 && pos.x + size.width <= 900.0,
        "{label} {pos:?}"
    );
    assert!(
        pos.y >= 0.0 && pos.y + size.height <= 600.0,
        "{label} {pos:?}"
    );
}

#[test]
fn storage_rows_and_dialog_fit_the_smallest_window_with_long_paths() {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let data = app.global::<SettingsData>();
    let rows = FOLDERS.map(|folder| StorageRow {
        path: PathParts {
            head: LONG.into(),
            tail: format!(r"\{folder}").into(),
        },
        missing: false,
    });
    data.set_roots(ModelRc::new(VecModel::from(rows.to_vec())));
    app.set_page(2);
    assert_button_inside(&app, "Chuyển tất cả sang thư mục khác…");
    assert_button_inside(&app, "Đổi thư mục Ứng dụng");
    // Đường dẫn chỉ đọc, bản đầy đủ có cho trình đọc màn hình.
    assert!(has_label(&app, &format!(r"Ứng dụng: {LONG}\Apps")));

    show_preview(&app, None, &preview());
    assert!(has_label(&app, "Chuyển thư mục lưu trữ?"));
    assert!(has_label(&app, &format!(r"Đến {LONG}\Apps")));
    assert_eq!(data.get_move_rows().row_count(), 6);
    for label in ["Chuyển", "Hủy"] {
        assert_button_inside(&app, label);
    }
    // Đổi một mục thì chỉ hỏi về mục đó.
    show_preview(&app, Some(1), &preview());
    assert_eq!(data.get_move_rows().row_count(), 1);
    assert_eq!(data.get_move_rows().row_data(0).unwrap().label, "Tải về");

    let left = MoveReport {
        left: vec![format!(r"{LONG}\Downloads.psh-moving").into()],
    };
    show_result(&app, Ok(left));
    assert!(data.get_move_result().contains("Đừng xóa liên kết"));
    assert!(data.get_move_result().contains("Downloads.psh-moving"));
    assert_button_inside(&app, "Xong");
}

#[test]
fn a_refused_move_says_why_and_names_the_item() {
    let app = app();
    let refused = || {
        AppError::from(StorageError {
            reason: StorageReason::AppRunning,
            item: "Sổ Cái.exe".into(),
        })
    };
    show_result(&app, Err(refused().into()));
    assert!(has_label(&app, "Chưa chuyển xong"));
    let text = app.global::<SettingsData>().get_move_result();
    assert!(text.contains("đóng nó") && text.contains("Sổ Cái.exe"));
    click(&app, "Xong");
    assert!(!has_label(&app, "Chưa chuyển xong"));

    // Lúc khởi động: không có gì để nói thì im lặng.
    let portal = app.global::<Portal>();
    show_recovery(&app, Ok(MoveReport::default()));
    assert_eq!(portal.get_error(), "");
    show_recovery(&app, Err(refused()));
    assert!(portal.get_error().contains("Sổ Cái.exe"));
}

#[test]
fn move_dialog_owns_the_keyboard_and_gives_way_to_the_close_dialog() {
    use slint::platform::Key;
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    let data = app.global::<SettingsData>();
    show_preview(app, None, &preview());
    press(app, "a");
    assert_eq!(app.get_query(), "");
    press(app, Key::Tab);
    press(app, Key::Return);
    assert_eq!(data.get_move_stage(), MoveStage::Idle, "Tab tới Hủy");

    show_preview(app, None, &preview());
    press(app, Key::Escape);
    assert_eq!(data.get_move_stage(), MoveStage::Idle);

    // Đang chuyển: Esc và Enter không làm gì, thoát bị chặn, thu xuống khay thì được.
    show_preview(app, None, &preview());
    app.global::<Portal>().set_busy(true);
    data.set_move_stage(MoveStage::Moving);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    press(app, Key::Escape);
    press(app, Key::Return);
    assert_eq!(data.get_move_stage(), MoveStage::Moving);
    app.invoke_close_window();
    assert!(has_label(app, "Đóng Hub?") && !has_label(app, "Đang chuyển thư mục…"));
    click(app, "Thoát Hub");
    assert!(!rig.window_file.exists(), "không được thoát");
    assert!(has_label(app, "Đang chuyển thư mục…"));
    app.invoke_close_window();
    click(app, "Thu xuống khay");
    assert!(app.get_hidden());
}

#[test]
fn error_shows_as_toast_on_any_page_and_clears_after_five_seconds() {
    let app = app();
    let portal = app.global::<Portal>();
    app.set_page(2);
    portal.set_error("Không kết nối được máy chủ cấp phép.".into());
    let toasts = || {
        ElementHandle::find_by_accessible_label(&app, "Không kết nối được máy chủ cấp phép.")
            .count()
    };
    assert_eq!(toasts(), 1);

    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(4_000));
    assert_ne!(portal.get_error(), SharedString::new());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1_100));
    assert_eq!(portal.get_error(), SharedString::new());
    assert_eq!(toasts(), 0);
}

#[test]
fn theme_tabs_have_labels_and_follow_mode() {
    let app = app();
    app.set_page(2);
    app.global::<Theme>().set_mode(2);
    let selected = |label: &str| {
        ElementHandle::find_by_accessible_label(&app, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
            .unwrap_or_else(|| panic!("no tab {label}"))
            .accessible_item_selected()
    };
    assert_eq!(selected("Theo hệ thống"), Some(false));
    assert_eq!(selected("Ice-cream"), Some(false));
    assert_eq!(selected("Charcoal"), Some(true));
}

#[test]
fn tile_opens_detail_and_back_or_page_change_closes_it() {
    let app = app();
    let portal = app.global::<Portal>();
    portal.set_signed_in(true);
    portal.set_products(ModelRc::new(VecModel::from(vec![ProductItem {
        id: "so-cai".into(),
        name: "Sổ Cái".into(),
        installed: "0.2.0".into(),
        latest: "0.2.0".into(),
        primary: "open".into(),
        can_uninstall: true,
        location: r"C:\Apps\So Cai".into(),
        ..Default::default()
    }])));
    app.set_page(1);
    // Cho `changed page` chạy trước khi mở chi tiết.
    slint::platform::update_timers_and_animations();
    let back_button = || {
        ElementHandle::find_by_accessible_label(&app, "Tất cả ứng dụng")
            .next()
            .is_some()
    };
    assert!(!back_button());

    ElementHandle::find_by_accessible_label(&app, "Sổ Cái")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Groupbox))
        .expect("tile")
        .invoke_accessible_default_action();
    assert_eq!(portal.get_detail_id(), "so-cai");
    assert!(back_button());
    // Trượt từ phải sang trái: lúc đầu lệch 48px, xong hiệu ứng thì về chỗ.
    let back_x = || {
        ElementHandle::find_by_accessible_label(&app, "Tất cả ứng dụng")
            .next()
            .unwrap()
            .absolute_position()
            .x
    };
    let start = back_x();
    // Một bước để timer bật hiệu ứng, một bước để hiệu ứng chạy xong.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    assert!(
        (start - back_x() - 48.0).abs() < 0.5,
        "{start} -> {}",
        back_x()
    );
    assert!(has_label(&app, r"C:\Apps\So Cai"));
    assert!(has_label(&app, "Gỡ"));

    ElementHandle::find_by_accessible_label(&app, "Tất cả ứng dụng")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(portal.get_detail_id(), "");

    portal.set_detail_id("so-cai".into());
    app.set_page(2);
    slint::platform::update_timers_and_animations();
    assert_eq!(portal.get_detail_id(), "");
}

#[test]
fn tile_buttons_share_the_version_row_inside_the_card() {
    let app = app();
    let portal = app.global::<Portal>();
    portal.set_signed_in(true);
    portal.set_products(ModelRc::new(VecModel::from(vec![ProductItem {
        id: "so-cai".into(),
        name: "Sổ Cái".into(),
        primary: "update".into(),
        secondary_open: true,
        ..Default::default()
    }])));
    portal.set_update_count(1);
    // Trang chủ (hàng "Có bản cập nhật") và trang Ứng dụng dùng cùng thẻ.
    for page in [0, 1] {
        app.set_page(page);
        slint::platform::update_timers_and_animations();
        let tile = ElementHandle::find_by_accessible_label(&app, "Sổ Cái")
            .find(|e| e.accessible_role() == Some(AccessibleRole::Groupbox))
            .expect("tile");
        let (pos, size) = (tile.absolute_position(), tile.size());
        assert_eq!((size.width, size.height), (240.0, 200.0), "page {page}");
        let mut rows = Vec::new();
        for label in ["Mở", "Cập nhật lên "] {
            let button = ElementHandle::find_by_accessible_label(&app, label)
                .next()
                .unwrap_or_else(|| panic!("no button {label}"));
            let (b, bs) = (button.absolute_position(), button.size());
            // Dưới thumbnail (padding 16 + 96), trong khung thẻ (trừ padding 16).
            assert!(b.y >= pos.y + 16.0 + 96.0, "page {page} {label}");
            assert!(
                b.y + bs.height <= pos.y + size.height - 16.0 + 0.5,
                "page {page} {label}"
            );
            assert!(
                b.x + bs.width <= pos.x + size.width - 16.0 + 0.5,
                "page {page} {label}"
            );
            rows.push(b.y + bs.height / 2.0);
        }
        assert!((rows[0] - rows[1]).abs() < 0.5, "page {page}: {rows:?}");
    }
}

#[test]
fn home_tile_opens_detail_on_apps_page() {
    let app = app();
    let portal = app.global::<Portal>();
    portal.set_signed_in(true);
    portal.set_products(ModelRc::new(VecModel::from(vec![ProductItem {
        id: "so-cai".into(),
        name: "Sổ Cái".into(),
        primary: "open".into(),
        ..Default::default()
    }])));
    portal.set_open_count(1);
    app.set_page(0);
    slint::platform::update_timers_and_animations();

    ElementHandle::find_by_accessible_label(&app, "Sổ Cái")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Groupbox))
        .expect("home tile")
        .invoke_accessible_default_action();
    // `changed page` chạy ở lần cập nhật kế tiếp và không được xóa chi tiết vừa mở.
    slint::platform::update_timers_and_animations();
    assert_eq!(app.get_page(), 1);
    assert_eq!(portal.get_detail_id(), "so-cai");
}

#[test]
fn signed_out_shows_only_the_sign_in_screen() {
    let app = signed_out_app();
    assert!(has_label(&app, "Đăng nhập"));
    assert!(!has_label(&app, "Trang chủ"));
    assert!(!has_label(&app, "Cài đặt"));

    app.global::<Portal>().set_signed_in(true);
    assert!(has_label(&app, "Trang chủ"));
    assert!(!has_label(&app, "Mật khẩu"));
}

#[test]
fn startup_sync_screen_hides_sign_in_and_pages() {
    let app = signed_out_app();
    let portal = app.global::<Portal>();
    portal.set_loading(true);
    assert!(has_label(&app, "Đang đồng bộ"));
    assert!(!has_label(&app, "Mật khẩu"));
    assert!(!has_label(&app, "Trang chủ"));

    // Đồng bộ xong, đã đăng nhập: vào thẳng app, không qua form đăng nhập.
    portal.set_signed_in(true);
    portal.set_loading(false);
    assert!(!has_label(&app, "Đang đồng bộ"));
    assert!(has_label(&app, "Trang chủ"));
}

#[test]
fn issued_key_is_cleared_when_the_session_changes() {
    let app = app();
    let (_rt, _mock) = wired(&app);
    let (portal, admin) = (app.global::<Portal>(), app.global::<Admin>());
    let show = || {
        admin.set_issued_key("ABCD-EFGH-IJKL-MNOP".into());
        admin.set_issued_for("oanh".into());
    };

    show();
    portal.invoke_logout();
    assert_eq!(admin.get_issued_key(), "");
    assert_eq!(admin.get_issued_for(), "");

    // Mock không trả kết quả nên trang vẫn khóa; mở khóa để lần bấm sau không bị bỏ qua.
    portal.set_busy(false);
    show();
    portal.invoke_login("acc".into(), "mật-khẩu".into());
    assert_eq!(admin.get_issued_key(), "");

    portal.set_busy(false);
    show();
    portal.invoke_activate("acc".into(), "ABCD".into(), "mật-khẩu-mới".into());
    assert_eq!(admin.get_issued_key(), "");
}

#[test]
fn activation_sends_new_password_and_clears_it() {
    let app = signed_out_app();
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    ElementHandle::find_by_accessible_label(&app, "Kích hoạt bằng key")
        .next()
        .expect("switch to activation")
        .invoke_accessible_default_action();
    assert!(has_label(&app, "Key kích hoạt"));
    portal.set_new_password("mật-khẩu-mới".into());

    portal.invoke_activate("acc".into(), "ABCD-EFGH".into(), portal.get_new_password());

    assert_eq!(portal.get_new_password(), "");
    assert_eq!(mock.activations.load(Ordering::SeqCst), 1);
    assert_eq!(*mock.last_password.lock().unwrap(), "mật-khẩu-mới");
}

#[test]
fn admin_page_only_for_admins_and_shows_sections_by_permission() {
    let app = app();
    let portal = app.global::<Portal>();
    assert!(!has_label(&app, "Quản trị"));

    portal.set_can_manage_accounts(true);
    assert!(has_label(&app, "Quản trị"));
    app.set_page(4);
    assert!(has_label(&app, "Tài khoản"));
    assert!(!has_label(&app, "Sản phẩm"));

    portal.set_can_manage_products(true);
    assert!(has_label(&app, "Sản phẩm"));
}

#[test]
fn home_button_fits_its_text_and_sits_mid_panel() {
    let app = app();
    app.window().set_size(slint::PhysicalSize::new(1400, 800));
    app.set_page(0);
    let button = ElementHandle::find_by_accessible_label(&app, "Mở Ứng dụng")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .expect("home button");
    let size = button.size();
    assert!(size.width < 200.0, "button stretched to {}px", size.width);
    assert!(size.width > 100.0, "button too tight: {}px", size.width);
}

#[test]
fn toast_is_as_tall_as_its_text_not_the_window() {
    let app = app();
    app.window().set_size(slint::PhysicalSize::new(1200, 800));
    app.global::<Portal>()
        .set_error("Không kết nối được máy chủ cấp phép.".into());
    let toast =
        ElementHandle::find_by_accessible_label(&app, "Không kết nối được máy chủ cấp phép.")
            .find(|e| e.accessible_role() == Some(AccessibleRole::Text))
            .expect("toast");
    let size = toast.size();
    assert!(size.height < 100.0, "toast {}px tall", size.height);
    assert!(size.width <= 520.0);
}

fn click(app: &AppWindow, label: &str) {
    ElementHandle::find_by_accessible_label(app, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .unwrap_or_else(|| panic!("no button {label}"))
        .invoke_accessible_default_action();
}

fn hub_notice() -> NotificationItem {
    NotificationItem {
        app: ProductItem {
            id: "portable-software-hub".into(),
            name: "Portable Software Hub".into(),
            ..Default::default()
        },
        hub: true,
        version: "9.9.9".into(),
        installed: "0.1.3".into(),
        time: "22/12/2026 09:00".into(),
        status: "Có thể cập nhật".into(),
        read: false,
        can_update: true,
    }
}

fn app_notice(id: &str, name: &str, read: bool) -> NotificationItem {
    NotificationItem {
        app: ProductItem {
            id: id.into(),
            name: name.into(),
            initials: "SC".into(),
            ..Default::default()
        },
        hub: false,
        version: "2.0.0".into(),
        read,
        ..hub_notice()
    }
}

fn show_notices(app: &AppWindow, items: Vec<NotificationItem>) {
    let portal = app.global::<Portal>();
    portal.set_unread_count(items.iter().filter(|n| !n.read).count() as i32);
    portal.set_notifications(ModelRc::new(VecModel::from(items)));
}

fn select_tab(app: &AppWindow, label: &str) {
    ElementHandle::find_by_accessible_label(app, label)
        .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
        .unwrap_or_else(|| panic!("no tab {label}"))
        .invoke_accessible_default_action();
}

fn key(id: &str, version: &str) -> (String, String) {
    (id.into(), version.into())
}

#[test]
fn bell_is_on_every_screen_but_the_startup_sync_and_counts_unread_only() {
    let app = signed_out_app();
    let portal = app.global::<Portal>();
    let bell = "Thông báo, 2 chưa đọc";
    show_notices(
        &app,
        vec![
            hub_notice(),
            app_notice("so-cai", "Sổ Cái", false),
            app_notice("kho", "Kho", true),
        ],
    );
    assert!(has_label(&app, bell) && has_label(&app, "Đăng nhập"));
    // Ô số trên chuông; nội dung không có nhãn riêng vì nhãn của chuông đã đọc số.
    let badges = || ElementHandle::find_by_element_id(&app, "NotificationBell::number").count();
    assert_eq!(badges(), 1);
    portal.set_loading(true);
    assert!(!has_label(&app, bell));
    portal.set_loading(false);
    portal.set_signed_in(true);
    for page in 0..5 {
        app.set_page(page);
        assert!(has_label(&app, bell), "page {page}");
    }
    for (unread, badge) in [(9, "9"), (10, "9+")] {
        portal.set_unread_count(unread);
        assert_eq!(portal.invoke_unread_badge(), badge);
    }
    portal.set_unread_count(0);
    assert!(has_label(&app, "Thông báo"));
    assert_eq!(badges(), 0);
}

#[test]
fn bell_popup_splits_unread_and_read_and_opening_it_marks_nothing() {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let (_rt, mock) = wired(&app);
    let long = "Phần mềm quản lý kho và bán hàng có cái tên rất dài không vừa một dòng";
    let mut old = app_notice("kho", long, true);
    old.can_update = false;
    let mut items = vec![hub_notice(), app_notice("so-cai", "Sổ Cái", false), old];
    show_notices(&app, items.clone());
    click(&app, "Thông báo, 2 chưa đọc");
    assert!(has_label(&app, "Portable Software Hub 9.9.9"));
    assert!(has_label(&app, "Sổ Cái 2.0.0"));
    assert!(!has_label(&app, &format!("{long} 2.0.0")));

    // Tên dài không đẩy nút ra ngoài khung 320 px.
    select_tab(&app, "Đã đọc");
    assert!(!has_label(&app, "Sổ Cái 2.0.0") && has_label(&app, &format!("{long} 2.0.0")));
    assert!(!has_label(&app, "Đánh dấu tất cả đã đọc"));
    let row = ElementHandle::find_by_accessible_label(&app, &format!("{long} 2.0.0"))
        .next()
        .unwrap();
    assert!(row.size().width <= 320.0, "{:?}", row.size());
    assert!(
        !has_label(&app, "Cập nhật"),
        "hết hiệu lực thì không có nút"
    );
    assert!(mock.marked_read.lock().unwrap().is_empty());

    // Làm mới thay cả danh sách khi đang mở: vẫn mở, đúng tab, có nội dung mới.
    items.push(app_notice("moi", "App mới", true));
    show_notices(&app, items);
    assert!(has_label(&app, "App mới 2.0.0"));

    select_tab(&app, "Chưa đọc (2)");
    click(&app, "Đánh dấu tất cả đã đọc");
    assert_eq!(
        *mock.marked_read.lock().unwrap(),
        [
            key("portable-software-hub", "9.9.9"),
            key("so-cai", "2.0.0")
        ]
    );
    assert!(has_label(&app, "Không có thông báo mới."));
    assert_eq!(app.global::<Portal>().get_unread_count(), 0);

    show_notices(&app, vec![]);
    select_tab(&app, "Đã đọc");
    assert!(has_label(&app, "Chưa có thông báo nào đã đọc."));
}

#[test]
fn many_notifications_scroll_inside_the_smallest_window() {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let items = (0..50).map(|i| app_notice(&i.to_string(), "Sổ Cái", false));
    show_notices(&app, items.collect());
    click(&app, "Thông báo, 50 chưa đọc");
    let button = ElementHandle::find_by_accessible_label(&app, "Đánh dấu tất cả đã đọc")
        .next()
        .unwrap();
    let bottom = button.absolute_position().y + button.size().height;
    assert!(bottom <= 600.0, "{bottom}");
}

#[test]
fn app_update_from_the_bell_installs_and_marks_read() {
    let app = app();
    let (_rt, mock) = wired(&app);
    show_notices(&app, vec![app_notice("so-cai", "Sổ Cái", false)]);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Cập nhật");
    assert_eq!(mock.installs.load(Ordering::SeqCst), 1);
    assert_eq!(*mock.marked_read.lock().unwrap(), [key("so-cai", "2.0.0")]);
    assert!(app.global::<Portal>().get_busy());
    // Tự sang tab "Đã đọc" theo dòng vừa bấm. Đang bận: nút mờ, bấm nữa không cài lần hai.
    let button = ElementHandle::find_by_accessible_label(&app, "Cập nhật")
        .next()
        .unwrap();
    assert_eq!(button.accessible_enabled(), Some(false));
    button.invoke_accessible_default_action();
    assert_eq!(mock.installs.load(Ordering::SeqCst), 1);
}

#[test]
fn detail_marks_read_and_back_returns_to_the_previous_page() {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    let long = "Phần mềm quản lý kho và bán hàng có cái tên rất dài không vừa một dòng nào cả";
    show_notices(&app, vec![app_notice("so-cai", long, false)]);
    app.set_page(2);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Xem chi tiết");

    assert_eq!(app.get_page(), 5);
    assert!(!has_label(&app, "Xem chi tiết"), "popover đã đóng");
    assert_eq!(*mock.marked_read.lock().unwrap(), [key("so-cai", "2.0.0")]);
    assert_eq!(portal.get_unread_count(), 0);
    for text in ["Có thể cập nhật", "0.1.3", "2.0.0", "22/12/2026 09:00"] {
        assert!(has_label(&app, text), "{text}");
    }
    assert!(!has_label(&app, "Xem ghi chú phát hành"), "chỉ Hub mới có");
    let name = ElementHandle::find_by_accessible_label(&app, long)
        .next()
        .unwrap();
    let right = name.absolute_position().x + name.size().width;
    assert!(right <= 900.0, "tên dài phải cắt bớt: {right}");
    let button = ElementHandle::find_by_accessible_label(&app, "Cập nhật")
        .next()
        .unwrap();
    assert!(button.absolute_position().y + button.size().height <= 600.0);

    // Mở thông báo khác ngay từ trang chi tiết: quay lại vẫn về trang ban đầu.
    show_notices(&app, vec![hub_notice()]);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Xem chi tiết");
    click(&app, "Quay lại");
    assert_eq!(app.get_page(), 2);
}

#[test]
fn hub_detail_works_on_the_sign_in_screen() {
    let app = signed_out_app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let (_rt, _mock) = wired(&app);
    show_notices(&app, vec![hub_notice()]);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Xem chi tiết");
    assert!(has_label(&app, "Xem ghi chú phát hành"));
    assert!(has_label(&app, "Cập nhật và mở lại"));
    assert!(!has_label(&app, "Đăng nhập") && !has_label(&app, "Trang chủ"));
    click(&app, "Quay lại");
    assert!(has_label(&app, "Đăng nhập"));
}

#[test]
fn hub_update_runs_once_and_locks_portal_and_admin() {
    let app = app();
    let (_rt, mock) = wired(&app);
    let (portal, admin) = (app.global::<Portal>(), app.global::<Admin>());
    let updates = || mock.hub_updates.load(Ordering::SeqCst);
    show_notices(&app, vec![hub_notice()]);
    click(&app, "Thông báo, 1 chưa đọc");
    select_tab(&app, "Chưa đọc (1)");

    portal.set_busy(true);
    portal.invoke_update_hub();
    portal.set_busy(false);
    admin.set_busy(true);
    portal.invoke_update_hub();
    admin.set_busy(false);
    assert_eq!(updates(), 0, "đang bận thì không làm gì");

    admin.set_issued_key("ABCD-EFGH-IJKL-MNOP".into());
    click(&app, "Cập nhật và mở lại");
    assert_eq!(updates(), 0);
    assert!(portal.get_error().contains("Key kích hoạt"));
    assert_eq!(admin.get_issued_key(), "ABCD-EFGH-IJKL-MNOP");
    assert!(!portal.get_busy());
    admin.set_issued_key("".into());

    assert!(
        mock.marked_read.lock().unwrap().is_empty(),
        "bị từ chối thì vẫn chưa đọc"
    );
    click(&app, "Cập nhật và mở lại");
    assert_eq!(
        *mock.marked_read.lock().unwrap(),
        [key("portable-software-hub", "9.9.9")]
    );
    portal.invoke_update_hub();
    assert_eq!(updates(), 1);
    assert!(portal.get_busy() && admin.get_busy());
    assert_eq!(portal.get_error(), "");
    assert!(has_label(&app, "Đang tải…"));
}

#[test]
fn portable_hub_opens_the_download_page_instead_of_updating() {
    let backend = TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        ..Default::default()
    });
    let opened = backend.open_url.clone();
    slint::platform::set_platform(Box::new(backend)).unwrap();
    let app = AppWindow::new().unwrap();
    let (_rt, mock) = wired(&app);
    let portal = app.global::<Portal>();
    portal.set_hub_portable(true);
    show_notices(&app, vec![hub_notice()]);
    click(&app, "Thông báo, 1 chưa đọc");
    click(&app, "Tải bản mới");
    assert_eq!(mock.hub_updates.load(Ordering::SeqCst), 0);
    assert_eq!(
        opened.borrow().as_deref(),
        Some("https://github.com/Glannt/PortableSoftwareHub/releases/latest")
    );
    assert_eq!(portal.get_error(), "");
    assert!(!portal.get_busy());

    click(&app, "Xem chi tiết");
    click(&app, "Xem ghi chú phát hành");
    assert_eq!(
        opened.borrow().as_deref(),
        Some("https://github.com/Glannt/PortableSoftwareHub/releases/tag/v9.9.9")
    );
}

#[test]
fn hub_quits_only_after_the_setup_has_started() {
    let app = app();
    let path = std::env::temp_dir().join(format!("psh-hub-update-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    wire_shell(&app, ThemeMode::System, path.clone(), || true);
    let (portal, admin) = (app.global::<Portal>(), app.global::<Admin>());
    let lock = || {
        portal.set_busy(true);
        portal.set_hub_updating(true);
        admin.set_busy(true);
    };

    lock();
    finish_hub_update(
        &app,
        Err(AppErrorDto {
            code: "PORTAL_HUB_UPDATE_FAILED".into(),
            message: String::new(),
            retryable: false,
            details: None,
        }),
    );
    assert!(!path.exists(), "lỗi thì không thoát");
    assert!(portal.get_error().contains("Hub chưa được cập nhật"));
    assert!(!portal.get_busy() && !portal.get_hub_updating() && !admin.get_busy());

    // Lưu cửa sổ nghĩa là đã đi đường thoát, dù Portal đang bận.
    lock();
    finish_hub_update(&app, Ok(()));
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn activation_form_stays_reachable_in_the_smallest_window() {
    let app = signed_out_app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let portal = app.global::<Portal>();
    click(&app, "Kích hoạt bằng key");
    // Chưa nhập lại mật khẩu mới: có thêm dòng nhắc, form cao nhất.
    portal.set_new_password("mật-khẩu".into());

    // Mép trên và mép dưới của form.
    let edges = || {
        let form = ElementHandle::find_by_element_type_name(&app, "GlassPanel")
            .next()
            .expect("form");
        let top = form.absolute_position().y;
        (top, top + form.size().height)
    };
    let start = edges();
    assert!(start.0 >= 48.0, "đầu form bị che: {start:?}");

    app.window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(450.0, 400.0),
            delta_x: 0.0,
            delta_y: -1000.0,
        });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1_000));
    let end = edges();
    assert!(end.1 <= 600.0, "cuộn hết vẫn mất cuối form: {end:?}");

    // Cửa sổ đủ cao: form nằm giữa.
    app.window().set_size(slint::LogicalSize::new(900.0, 900.0));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1_000));
    let (top, bottom) = edges();
    assert!(
        (top - 48.0 - (900.0 - bottom)).abs() < 1.0,
        "{top} {bottom}"
    );
}

/// Khung cửa sổ thật với icon khay giả; giữ các lựa chọn đã lưu.
struct CloseRig {
    app: AppWindow,
    tray: Arc<AtomicBool>,
    saved: Arc<Mutex<Vec<CloseAction>>>,
    window_file: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

fn close_rig(stored: CloseAction) -> CloseRig {
    let app = app();
    app.window().set_size(slint::LogicalSize::new(900.0, 600.0));
    let dir = tempfile::tempdir().unwrap();
    let window_file = dir.path().join("window.toml");
    let tray = Arc::new(AtomicBool::new(true));
    let present = tray.clone();
    wire_shell(&app, ThemeMode::System, window_file.clone(), move || {
        present.load(Ordering::SeqCst)
    });
    let saved = Arc::new(Mutex::new(Vec::new()));
    let log = saved.clone();
    wire_close_action(&app, stored, move |action| {
        log.lock().unwrap().push(action);
        Ok(())
    });
    CloseRig {
        app,
        tray,
        saved,
        window_file,
        _dir: dir,
    }
}

fn press(app: &AppWindow, key: impl Into<SharedString>) {
    let text = key.into();
    let window = app.window();
    window.dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}

const REMEMBER: &str = "Ghi nhớ lựa chọn, không hỏi lại";

fn toggle_remember(app: &AppWindow) {
    ElementHandle::find_by_accessible_label(app, REMEMBER)
        .next()
        .expect("ô ghi nhớ")
        .invoke_accessible_default_action();
}

#[test]
fn closing_asks_and_cancel_changes_nothing() {
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    assert!(!has_label(app, "Đóng Hub?"));
    app.invoke_close_window();
    assert!(has_label(app, "Đóng Hub?"));
    for label in ["Thu xuống khay", "Thoát Hub", "Hủy"] {
        let button = ElementHandle::find_by_accessible_label(app, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Button))
            .unwrap_or_else(|| panic!("no button {label}"));
        let (pos, size) = (button.absolute_position(), button.size());
        assert!(
            pos.x >= 0.0 && pos.x + size.width <= 900.0,
            "{label} {pos:?}"
        );
        assert!(
            pos.y >= 0.0 && pos.y + size.height <= 600.0,
            "{label} {pos:?}"
        );
    }
    toggle_remember(app);
    click(app, "Hủy");
    assert!(!has_label(app, "Đóng Hub?"));
    assert!(!app.get_hidden() && !rig.window_file.exists());

    app.invoke_close_window();
    press(app, slint::platform::Key::Escape);
    assert!(!has_label(app, "Đóng Hub?"));
    assert!(rig.saved.lock().unwrap().is_empty());
}

#[test]
fn hiding_without_remember_asks_again_and_with_remember_does_not() {
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    app.invoke_close_window();
    click(app, "Thu xuống khay");
    assert!(app.get_hidden() && !app.get_closing());
    assert!(rig.window_file.exists(), "lưu vị trí lúc ẩn");
    assert!(rig.saved.lock().unwrap().is_empty());

    app.invoke_bring_to_front();
    assert!(!app.get_hidden());
    app.invoke_close_window();
    assert!(app.get_closing(), "không ghi nhớ thì hỏi lại");
    toggle_remember(app);
    click(app, "Thu xuống khay");
    assert_eq!(*rig.saved.lock().unwrap(), [CloseAction::Tray]);

    app.invoke_bring_to_front();
    app.invoke_close_window();
    assert!(app.get_hidden() && !app.get_closing(), "đã nhớ thì ẩn luôn");
}

#[test]
fn busy_portal_can_hide_but_not_quit() {
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    let portal = app.global::<Portal>();
    portal.set_busy(true);
    app.invoke_close_window();
    click(app, "Thoát Hub");
    assert_eq!(portal.get_error(), "Đang xử lý, hãy chờ xong rồi đóng.");
    assert!(!app.get_closing() && !rig.window_file.exists());

    app.invoke_close_window();
    click(app, "Thu xuống khay");
    assert!(app.get_hidden());

    // "Thoát" ở khay lúc đang bận: hiện cửa sổ kèm lời báo.
    portal.set_error("".into());
    app.invoke_quit_from_tray();
    assert!(!app.get_hidden());
    assert_eq!(portal.get_error(), "Đang xử lý, hãy chờ xong rồi đóng.");
}

#[test]
fn quitting_from_the_dialog_saves_the_window() {
    let rig = close_rig(CloseAction::Ask);
    rig.app.invoke_close_window();
    toggle_remember(&rig.app);
    click(&rig.app, "Thoát Hub");
    assert_eq!(*rig.saved.lock().unwrap(), [CloseAction::Quit]);
    assert!(rig.window_file.exists());
    assert!(!rig.app.get_hidden());
}

#[test]
fn without_a_tray_icon_the_window_is_never_hidden() {
    // Kể cả khi đã nhớ "thu xuống khay".
    let rig = close_rig(CloseAction::Tray);
    rig.tray.store(false, Ordering::SeqCst);
    let app = &rig.app;
    app.invoke_close_window();
    assert!(!app.get_hidden() && app.get_closing());
    assert!(!has_label(app, "Thu xuống khay"));
    assert!(has_label(app, "Thoát Hub") && has_label(app, "Hủy"));
    press(app, slint::platform::Key::Escape);

    // Icon mất đúng lúc hộp thoại đang mở.
    rig.tray.store(true, Ordering::SeqCst);
    app.global::<SettingsData>().set_close_action(0);
    app.invoke_close_window();
    rig.tray.store(false, Ordering::SeqCst);
    click(app, "Thu xuống khay");
    assert!(!app.get_hidden() && app.get_closing());
    assert!(!has_label(app, "Thu xuống khay"));
}

#[test]
fn close_dialog_keeps_the_keyboard_and_mouse_inside() {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    app.invoke_close_window();

    // Mục "Ứng dụng" ở thanh trái nằm dưới lớp phủ.
    let nav = ElementHandle::find_by_accessible_label(app, "Ứng dụng")
        .find(|e| e.accessible_role() == Some(AccessibleRole::Tab))
        .unwrap();
    let position = slint::LogicalPosition::new(
        nav.absolute_position().x + 20.0,
        nav.absolute_position().y + 20.0,
    );
    let button = PointerEventButton::Left;
    app.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    app.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(app.get_page(), 0);
    press(app, "a");
    assert_eq!(app.get_query(), "");

    // Khay, thoát, hủy, ghi nhớ rồi quay lại khay.
    let remembered = || {
        ElementHandle::find_by_accessible_label(app, REMEMBER)
            .next()
            .unwrap()
            .accessible_checked()
    };
    for _ in 0..3 {
        press(app, Key::Tab);
    }
    press(app, Key::Space);
    assert_eq!(remembered(), Some(true));
    press(app, Key::Space);
    assert_eq!(remembered(), Some(false));
    press(app, Key::Backtab);
    press(app, Key::Return);
    assert!(!app.get_closing(), "Shift+Tab từ ô ghi nhớ về Hủy");

    app.invoke_close_window();
    for _ in 0..4 {
        press(app, Key::Tab);
    }
    press(app, Key::Return);
    assert!(app.get_hidden(), "hết vòng thì về nút Thu xuống khay");
}

#[test]
fn close_setting_shows_the_stored_value_and_can_go_back_to_asking() {
    let rig = close_rig(CloseAction::Tray);
    let app = &rig.app;
    app.set_page(2);
    let choices = ["Hỏi mỗi lần", "Thu xuống khay hệ thống", "Thoát Hub"];
    let picked = || {
        choices.map(|label| {
            ElementHandle::find_by_accessible_label(app, label)
                .find(|e| e.accessible_role() == Some(AccessibleRole::RadioButton))
                .unwrap_or_else(|| panic!("no choice {label}"))
                .accessible_checked()
                .unwrap()
        })
    };
    assert_eq!(picked(), [false, true, false]);
    ElementHandle::find_by_accessible_label(app, "Hỏi mỗi lần")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(picked(), [true, false, false]);
    assert_eq!(*rig.saved.lock().unwrap(), [CloseAction::Ask]);

    // Không lưu được: vẫn hiện giá trị trong tệp, kèm lời báo.
    wire_close_action(app, CloseAction::Ask, |_| {
        Err(AppError::Config("đĩa đầy".into()))
    });
    app.global::<SettingsData>().invoke_save_close_action(2);
    assert_eq!(picked(), [true, false, false]);
    assert!(has_label(app, "Không lưu được lựa chọn khi đóng cửa sổ."));
}

#[test]
fn showing_from_the_tray_catches_up_on_the_missed_refresh() {
    let rig = close_rig(CloseAction::Tray);
    let app = &rig.app;
    let (_rt, mock) = wired(app);
    let refreshes = || mock.refreshes.load(Ordering::SeqCst);
    app.invoke_bring_to_front();
    assert_eq!(refreshes(), 0, "cửa sổ đang hiện thì chỉ đưa lên trước");
    app.invoke_close_window();
    assert_eq!(refreshes(), 0);
    app.invoke_bring_to_front();
    assert_eq!(refreshes(), 1);
}

#[test]
fn an_error_while_hidden_is_still_there_when_shown() {
    let rig = close_rig(CloseAction::Tray);
    let app = &rig.app;
    let (_rt, mock) = wired(app);
    app.invoke_close_window();
    let portal = app.global::<Portal>();
    portal.set_error("Cài không thành công.".into());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(60));
    assert_eq!(portal.get_error(), "Cài không thành công.");
    app.invoke_bring_to_front();
    assert_eq!(mock.refreshes.load(Ordering::SeqCst), 1);
    assert_eq!(
        portal.get_error(),
        "Cài không thành công.",
        "làm mới ngầm không được xóa lỗi"
    );
    // Bước đầu để Slint thấy `paused` đổi và chạy lại đồng hồ.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(6));
    assert_eq!(portal.get_error(), "");
}

#[test]
fn periodic_refresh_is_skipped_while_hidden() {
    let rig = close_rig(CloseAction::Tray);
    let app = &rig.app;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mock = Arc::new(MockPortal::default());
    let refresher = wire_with(app, rt.handle(), mock.clone());
    let refreshes = || mock.refreshes.load(Ordering::SeqCst);
    app.invoke_close_window();
    refresher.tick(app);
    assert_eq!(refreshes(), 0);
    app.set_hidden(false);
    refresher.tick(app);
    assert_eq!(refreshes(), 1);
}

#[test]
fn quitting_while_hidden_keeps_the_saved_window() {
    let rig = close_rig(CloseAction::Tray);
    rig.app.invoke_close_window();
    std::fs::write(&rig.window_file, "lưu lúc ẩn").unwrap();
    rig.app.invoke_quit_from_tray();
    assert_eq!(
        std::fs::read_to_string(&rig.window_file).unwrap(),
        "lưu lúc ẩn"
    );
}

#[test]
fn tray_icon_opens_the_window_and_quits() {
    let rig = close_rig(CloseAction::Tray);
    let app = &rig.app;
    // Không đặt hình và không gọi `show`: không có icon thật nào được tạo.
    let tray = HubTray::new().unwrap();
    wire_tray(&tray, app);
    app.invoke_close_window();
    assert!(app.get_hidden());
    tray.invoke_open();
    assert!(!app.get_hidden());

    std::fs::remove_file(&rig.window_file).unwrap();
    tray.invoke_quit();
    assert!(rig.window_file.exists(), "thoát thì lưu cửa sổ");
}

#[test]
fn native_close_request_follows_the_same_choice() {
    use slint::platform::WindowEvent::CloseRequested;
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    app.window().dispatch_event(CloseRequested);
    assert!(app.get_closing() && !app.get_hidden());
    press(app, slint::platform::Key::Escape);

    app.global::<SettingsData>().set_close_action(1);
    app.window().dispatch_event(CloseRequested);
    assert!(app.get_hidden() && !app.get_closing());
}

#[test]
fn close_dialog_replaces_an_open_popup() {
    use slint::platform::Key;
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    app.global::<Portal>().set_account("An".into());
    show_notices(app, vec![hub_notice()]);
    let in_popup = || has_label(app, "Portable Software Hub 9.9.9") || has_label(app, "Đăng xuất");
    for button in ["Thông báo, 1 chưa đọc", "Tài khoản An"] {
        click(app, button);
        assert!(in_popup(), "{button}");

        app.invoke_close_window();
        assert!(!in_popup() && app.get_closing(), "{button}");
        // Bàn phím ở trong hộp thoại: vòng Tab về đúng nút đầu.
        for _ in 0..4 {
            press(app, Key::Tab);
        }
        press(app, Key::Return);
        assert!(app.get_hidden(), "{button}");
        app.invoke_bring_to_front();
    }
}

#[test]
fn a_choice_that_cannot_be_remembered_is_reported() {
    const FAILED: &str = "Không lưu được lựa chọn khi đóng cửa sổ.";
    let rig = close_rig(CloseAction::Ask);
    let app = &rig.app;
    let (_rt, _mock) = wired(app);
    let portal = app.global::<Portal>();
    wire_close_action(app, CloseAction::Ask, |_| {
        Err(AppError::Config("đĩa đầy".into()))
    });

    // Thoát: ở lại để người dùng thấy.
    app.invoke_close_window();
    toggle_remember(app);
    click(app, "Thoát Hub");
    assert_eq!(portal.get_error(), FAILED);
    assert!(!has_label(app, "Đóng Hub?") && !rig.window_file.exists());

    // Thu xuống khay: vẫn ẩn, lời báo chờ tới lúc hiện lại.
    portal.set_error("".into());
    app.invoke_close_window();
    toggle_remember(app);
    click(app, "Thu xuống khay");
    assert!(app.get_hidden());
    // Bước đầu để Slint thấy `paused` đổi và dừng đồng hồ.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(60));
    app.invoke_bring_to_front();
    assert_eq!(portal.get_error(), FAILED);
}
