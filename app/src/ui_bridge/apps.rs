//! Trang Ứng dụng: đăng nhập portal, danh sách sản phẩm, Cài / Cập nhật / Mở / Gỡ, Làm mới, Đăng xuất.

use super::{admin::clear_issued_key, run_async};
use crate::{
    application::portal::{self, Notification, PortalView, ProductView},
    error::CommandResult,
    infrastructure::exe_icon,
    services,
    state::AppState,
    view_model::{self, ProductAction},
    Admin, AppWindow, NotificationItem, Portal, ProductItem,
};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::{
    cell::RefCell,
    collections::HashMap,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::runtime::Handle;

pub type OpFuture<T> = Pin<Box<dyn Future<Output = CommandResult<T>> + Send>>;

/// Các thao tác portal mà trang gọi; bản thật là `services::portal_*`, test thay bằng mock.
pub trait PortalOps: Send + Sync {
    fn status(&self) -> OpFuture<PortalView>;
    fn login(&self, account_id: String, password: String) -> OpFuture<PortalView>;
    fn activate(&self, account_id: String, key: String, password: String) -> OpFuture<PortalView>;
    fn logout(&self) -> OpFuture<PortalView>;
    fn refresh(&self) -> OpFuture<PortalView>;
    fn install(&self, product_id: String) -> OpFuture<PortalView>;
    fn uninstall(&self, product_id: String) -> OpFuture<PortalView>;
    fn open(&self, product_id: String) -> OpFuture<()>;
    fn update_hub(&self) -> OpFuture<()>;
    /// Các cặp (id sản phẩm, phiên bản).
    fn mark_read(&self, keys: Vec<(String, String)>) -> OpFuture<()>;
}

struct Services(AppState);

impl PortalOps for Services {
    fn status(&self) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_status(&state).await })
    }
    fn login(&self, account_id: String, password: String) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_login(&state, account_id, password).await })
    }
    fn activate(&self, account_id: String, key: String, password: String) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_activate(&state, account_id, key, password).await })
    }
    fn logout(&self) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_logout(&state).await })
    }
    fn refresh(&self) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_refresh(&state).await })
    }
    fn install(&self, product_id: String) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_install(&state, product_id).await })
    }
    fn uninstall(&self, product_id: String) -> OpFuture<PortalView> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_uninstall(&state, product_id).await })
    }
    fn open(&self, product_id: String) -> OpFuture<()> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_open(&state, product_id).await })
    }
    fn update_hub(&self) -> OpFuture<()> {
        let state = self.0.clone();
        Box::pin(async move { services::portal_update_hub(&state).await })
    }
    fn mark_read(&self, keys: Vec<(String, String)>) -> OpFuture<()> {
        let state = self.0.clone();
        Box::pin(async move { services::notifications_mark_read(&state, keys).await })
    }
}

/// Gắn trang Ứng dụng với backend thật và tải trạng thái phiên lúc khởi động.
pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    let ops: Arc<dyn PortalOps> = Arc::new(Services(state.clone()));
    let refresher = wire_with(window, rt, ops.clone());
    // Trang Sync tới khi biết phiên (và đồng bộ xong nếu đã đăng nhập): không lóe form đăng nhập.
    window.global::<Portal>().set_loading(true);
    if begin(window) {
        // Hiện ngay bản đã lưu (không mạng), rồi làm mới vé + manifest để có nút Cài / Cập nhật.
        run_async(rt, window.as_weak(), ops.status(), move |w, r| {
            apply_view(w, &refresher.products, r);
            if !w.global::<Portal>().get_signed_in() {
                w.global::<Portal>().set_loading(false);
            }
            refresher.run(w);
            refresher.schedule(w.as_weak());
        });
    }
}

/// Làm mới không báo lỗi lên UI: lúc khởi động, theo lịch, và khi hiện lại từ khay.
#[derive(Clone)]
pub struct Refresher {
    rt: Handle,
    ops: Arc<dyn PortalOps>,
    products: Products,
    /// Lần làm mới gần nhất thành công.
    last: Arc<Mutex<Option<Instant>>>,
}

impl Refresher {
    /// Mỗi `REFRESH_INTERVAL` trong lúc cửa sổ không ẩn.
    fn schedule(&self, weak: slint::Weak<AppWindow>) {
        let this = self.clone();
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(portal::REFRESH_INTERVAL).await;
                let this = this.clone();
                if weak.upgrade_in_event_loop(move |w| this.tick(&w)).is_err() {
                    return;
                }
            }
        });
    }

    /// Một lượt theo lịch.
    pub fn tick(&self, w: &AppWindow) {
        if !w.get_hidden() {
            self.run(w);
        }
    }

    /// Bù cho các lượt đã bỏ lúc ẩn.
    fn catch_up(&self, w: &AppWindow) {
        let last = *self.last.lock().unwrap_or_else(|e| e.into_inner());
        if refresh_is_stale(last.map(|at| at.elapsed())) {
            self.run(w);
        }
    }

    /// Đang có thao tác khác thì bỏ lượt này. Không xóa lỗi đang hiện: có thể người dùng chưa thấy.
    fn run(&self, w: &AppWindow) {
        if !lock(w) {
            return;
        }
        let this = self.clone();
        run_async(&self.rt, w.as_weak(), self.ops.refresh(), move |w, r| {
            match r {
                Ok(view) => {
                    this.mark();
                    apply_view(w, &this.products, Ok(view));
                }
                Err(e) => {
                    tracing::info!(code = %e.code, "portal refresh skipped");
                    w.global::<Portal>().set_busy(false);
                }
            }
            // Lần đồng bộ đầu (thành công hay lỗi mạng) xong thì rời trang Sync.
            w.global::<Portal>().set_loading(false);
        });
    }

    fn mark(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// `None`: chưa lần nào thành công.
fn refresh_is_stale(age: Option<Duration>) -> bool {
    age.is_none_or(|age| age >= portal::REFRESH_INTERVAL)
}

/// Danh sách đầy đủ (chưa lọc) theo phiên hiện tại; `Portal.products` là bản đã lọc.
type Products = Arc<Mutex<Vec<ProductView>>>;

/// Gắn các callback của `Portal` với `ops`. Không gọi gì lúc gắn.
pub fn wire_with(window: &AppWindow, rt: &Handle, ops: Arc<dyn PortalOps>) -> Refresher {
    let portal = window.global::<Portal>();
    let products: Products = Arc::default();
    let refresher = Refresher {
        rt: rt.clone(),
        ops: ops.clone(),
        products: products.clone(),
        last: Arc::default(),
    };

    window.on_shown({
        let (weak, refresher) = (window.as_weak(), refresher.clone());
        move || {
            if let Some(w) = weak.upgrade() {
                refresher.catch_up(&w);
            }
        }
    });

    portal.on_login({
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move |account, password| {
            let Some(w) = weak.upgrade() else { return };
            let account = account.trim().to_string();
            if account.is_empty() || password.is_empty() || !begin(&w) {
                return;
            }
            // Mật khẩu chỉ đi qua tham số; xóa khỏi ô nhập trước khi gửi, thành công hay không.
            w.global::<Portal>().set_password("".into());
            clear_issued_key(&w);
            let products = products.clone();
            run_async(
                &rt,
                weak.clone(),
                ops.login(account, password.into()),
                move |w, r| apply_view(w, &products, r),
            );
        }
    });

    portal.on_activate({
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move |account, key, password| {
            let Some(w) = weak.upgrade() else { return };
            let (account, key) = (account.trim().to_string(), key.trim().to_string());
            if account.is_empty() || key.is_empty() || password.is_empty() || !begin(&w) {
                return;
            }
            // Như đăng nhập: key và mật khẩu mới chỉ đi qua tham số, xóa khỏi ô nhập ngay.
            let portal = w.global::<Portal>();
            portal.set_password("".into());
            portal.set_new_password("".into());
            clear_issued_key(&w);
            let products = products.clone();
            run_async(
                &rt,
                weak.clone(),
                ops.activate(account, key, password.into()),
                move |w, r| apply_view(w, &products, r),
            );
        }
    });

    portal.on_install({
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move |id| {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            let products = products.clone();
            run_async(&rt, weak.clone(), ops.install(id.into()), move |w, r| {
                apply_view(w, &products, r)
            });
        }
    });

    portal.on_uninstall({
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move |id| {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            let products = products.clone();
            run_async(&rt, weak.clone(), ops.uninstall(id.into()), move |w, r| {
                apply_view(w, &products, r)
            });
        }
    });

    portal.on_logout({
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move || {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            clear_issued_key(&w);
            let products = products.clone();
            run_async(&rt, weak.clone(), ops.logout(), move |w, r| {
                apply_view(w, &products, r)
            });
        }
    });

    portal.on_refresh({
        let (weak, rt, ops, refresher) =
            (window.as_weak(), rt.clone(), ops.clone(), refresher.clone());
        move || {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            let refresher = refresher.clone();
            run_async(&rt, weak.clone(), ops.refresh(), move |w, r| match r {
                // Mất mạng khi làm mới không phải lỗi: giữ danh sách và phiên đang hiện.
                Err(e) if e.code == "PORTAL_NETWORK_UNAVAILABLE" => {
                    w.global::<Portal>().set_busy(false)
                }
                r => {
                    if r.is_ok() {
                        refresher.mark();
                    }
                    apply_view(w, &refresher.products, r)
                }
            });
        }
    });

    portal.on_open({
        let (weak, rt, ops) = (window.as_weak(), rt.clone(), ops.clone());
        move |id| {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            run_async(&rt, weak.clone(), ops.open(id.into()), |w, r| {
                let portal = w.global::<Portal>();
                if let Err(e) = r {
                    portal.set_error(view_model::error_message(&e.code).into());
                }
                portal.set_busy(false);
            });
        }
    });

    portal.on_update_hub({
        let (weak, rt, ops) = (window.as_weak(), rt.clone(), ops.clone());
        move || {
            let Some(w) = weak.upgrade() else { return };
            let (portal, admin) = (w.global::<Portal>(), w.global::<Admin>());
            if portal.get_busy() || admin.get_busy() {
                return;
            }
            if !admin.get_issued_key().is_empty() {
                portal.set_error(
                    "Key kích hoạt vừa cấp chỉ hiện một lần. Hãy gửi key rồi bấm \"Đã gửi, ẩn key\" trước khi cập nhật Hub.".into(),
                );
                return;
            }
            begin(&w);
            // Khóa cả trang Quản trị: Hub sắp thoát, không để một thao tác quản trị bị cắt ngang.
            admin.set_busy(true);
            portal.set_hub_updating(true);
            run_async(&rt, weak.clone(), ops.update_hub(), finish_hub_update);
        }
    });

    portal.on_mark_read({
        let (weak, rt, ops) = (window.as_weak(), rt.clone(), ops.clone());
        move |id, version| {
            if let Some(w) = weak.upgrade() {
                mark_read(&w, &rt, &ops, |n| n.app.id == id && n.version == version);
            }
        }
    });

    portal.on_mark_all_read({
        let (weak, rt, ops) = (window.as_weak(), rt.clone(), ops.clone());
        move || {
            if let Some(w) = weak.upgrade() {
                mark_read(&w, &rt, &ops, |_| true);
            }
        }
    });

    portal.on_search({
        let (weak, products) = (window.as_weak(), products.clone());
        move |query| {
            if let Some(w) = weak.upgrade() {
                show_products(
                    &w,
                    &products.lock().unwrap_or_else(|e| e.into_inner()),
                    &query,
                );
            }
        }
    });

    refresher
}

/// Khóa trang cho một thao tác. `false` nếu đang có thao tác khác: bỏ qua lần bấm này.
fn lock(w: &AppWindow) -> bool {
    let portal = w.global::<Portal>();
    if portal.get_busy() {
        return false;
    }
    portal.set_busy(true);
    true
}

/// `lock` cho thao tác người dùng bấm: lỗi của lần trước không còn đúng nữa.
fn begin(w: &AppWindow) -> bool {
    let locked = lock(w);
    if locked {
        w.global::<Portal>().set_error("".into());
    }
    locked
}

/// Bộ cài đang chờ thì thoát ngay, không qua `try_quit` (nó chặn khi `Portal.busy`); lỗi thì mở khóa.
pub fn finish_hub_update(w: &AppWindow, result: CommandResult<()>) {
    match result {
        Ok(()) => w.invoke_save_and_quit(),
        Err(e) => {
            let portal = w.global::<Portal>();
            portal.set_error(view_model::error_message(&e.code).into());
            portal.set_hub_updating(false);
            portal.set_busy(false);
            w.global::<Admin>().set_busy(false);
        }
    }
}

/// Ghi kết quả một thao tác lên `Portal`, rồi mở khóa.
fn apply_view(w: &AppWindow, products: &Products, result: CommandResult<PortalView>) {
    let portal = w.global::<Portal>();
    match result {
        Ok(view) => {
            let name = view
                .display_name
                .clone()
                .or_else(|| view.account_id.clone())
                .unwrap_or_default();
            portal.set_signed_in(view.signed_in);
            portal.set_is_owner(view.is_owner);
            portal.set_can_manage_accounts(view.can_manage_accounts);
            portal.set_can_manage_products(view.can_manage_products);
            portal.set_account(name.as_str().into());
            portal.set_account_initials(view_model::initials(&name).into());
            portal.set_expires(
                view.expires_at
                    .as_deref()
                    .map(view_model::format_expiry)
                    .unwrap_or_default()
                    .into(),
            );
            portal.set_hub_portable(view.hub_update.as_ref().is_some_and(|u| u.portable));
            show_notifications(w, &view);
            show_products(w, &view.products, &w.get_query());
            *products.lock().unwrap_or_else(|e| e.into_inner()) = view.products;
        }
        Err(e) => portal.set_error(view_model::error_message(&e.code).into()),
    }
    portal.set_busy(false);
}

fn show_products(w: &AppWindow, all: &[ProductView], query: &str) {
    let items: Vec<ProductItem> = view_model::filter_products(all, query)
        .iter()
        .map(product_item)
        .collect();
    let count = |kind: &str| items.iter().filter(|i| i.primary == kind).count() as i32;
    let portal = w.global::<Portal>();
    portal.set_update_count(count("update"));
    portal.set_open_count(count("open"));
    portal.set_products(ModelRc::new(VecModel::from(items)));
}

/// Trang chi tiết thông báo trong `app.slint`.
const NOTICE_PAGE: i32 = 5;

fn show_notifications(w: &AppWindow, view: &PortalView) {
    let items: Vec<NotificationItem> = view
        .notifications
        .iter()
        .map(|n| {
            let product = view.products.iter().find(|p| p.id == n.product_id);
            notification_item(n, product)
        })
        .collect();
    let portal = w.global::<Portal>();
    let (id, version) = (portal.get_notice_id(), portal.get_notice_version());
    // Đăng xuất hoặc mất quyền: thông báo đang xem không còn thì rời trang của nó.
    let gone = !items.iter().any(|n| n.app.id == id && n.version == version);
    portal.set_unread_count(items.iter().filter(|n| !n.read).count() as i32);
    portal.set_notifications(ModelRc::new(VecModel::from(items)));
    if gone && w.get_page() == NOTICE_PAGE {
        w.invoke_close_notice();
    }
}

fn notification_item(n: &Notification, product: Option<&ProductView>) -> NotificationItem {
    let time = chrono::DateTime::from_timestamp_millis(n.created_at)
        .map(view_model::format_time)
        .unwrap_or_default();
    NotificationItem {
        app: ProductItem {
            id: n.product_id.as_str().into(),
            name: n.display_name.as_str().into(),
            ..product.map(product_item).unwrap_or_default()
        },
        hub: n.is_hub(),
        version: n.version.as_str().into(),
        installed: view_model::notification_installed(n).into(),
        time: time.into(),
        status: view_model::notification_status(n.status).into(),
        read: n.read,
        can_update: n.can_update,
    }
}

/// Đánh dấu ngay trên giao diện, lưu ở nền. Không khóa trang: không đụng tới portal.
fn mark_read(
    w: &AppWindow,
    rt: &Handle,
    ops: &Arc<dyn PortalOps>,
    wanted: impl Fn(&NotificationItem) -> bool,
) {
    let portal = w.global::<Portal>();
    let model = portal.get_notifications();
    let mut keys = Vec::new();
    for (row, mut item) in model.iter().enumerate() {
        if !item.read && wanted(&item) {
            keys.push((item.app.id.to_string(), item.version.to_string()));
            item.read = true;
            model.set_row_data(row, item);
        }
    }
    if keys.is_empty() {
        return;
    }
    portal.set_unread_count(portal.get_unread_count() - keys.len() as i32);
    run_async(rt, w.as_weak(), ops.mark_read(keys), |_, r| {
        if let Err(e) = r {
            tracing::warn!(code = %e.code, "saving read notifications failed");
        }
    });
}

fn product_item(p: &ProductView) -> ProductItem {
    let actions = view_model::product_actions(p);
    ProductItem {
        id: p.id.as_str().into(),
        name: p.display_name.as_str().into(),
        initials: view_model::initials(&p.display_name).into(),
        hue: view_model::tile_hue(&p.id),
        installed: p.installed_version.clone().unwrap_or_default().into(),
        latest: p.latest_version.clone().unwrap_or_default().into(),
        primary: match actions.first() {
            Some(ProductAction::Update) => "update",
            Some(ProductAction::Install) => "install",
            Some(ProductAction::Open) => "open",
            None => "",
        }
        .into(),
        secondary_open: actions.contains(&ProductAction::Update)
            && actions.contains(&ProductAction::Open),
        can_uninstall: p.can_uninstall,
        location: p
            .icon_path
            .as_deref()
            .and_then(|exe| Path::new(exe).parent())
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into(),
        icon: p
            .icon_path
            .as_deref()
            .and_then(|exe| exe_icon(exe, p.installed_version.as_deref().unwrap_or_default()))
            .unwrap_or_default(),
    }
}

/// Cỡ đọc icon: thẻ vẽ 96 px, lấy gấp đôi cho màn hình scale 200%.
const ICON_SIZE: u32 = 192;

thread_local! {
    // `slint::Image` chỉ sống trên luồng UI; mỗi lần gõ tìm kiếm dựng lại thẻ nên giữ lại ảnh.
    static ICONS: RefCell<IconCache<Option<Image>>> = RefCell::default();
}

/// Đường dẫn exe → (phiên bản đã đọc, ảnh). App cập nhật tại chỗ nên đường dẫn không đổi.
type IconCache<T> = HashMap<String, (String, T)>;

/// Ảnh đã giữ, đọc lại khi phiên bản đã cài đổi.
fn cached<T: Clone>(
    cache: &mut IconCache<T>,
    path: &str,
    version: &str,
    load: impl FnOnce() -> T,
) -> T {
    match cache.get(path) {
        Some((seen, icon)) if seen == version => icon.clone(),
        _ => {
            let icon = load();
            cache.insert(path.to_string(), (version.to_string(), icon.clone()));
            icon
        }
    }
}

fn exe_icon(path: &str, version: &str) -> Option<Image> {
    ICONS.with_borrow_mut(|cache| {
        cached(cache, path, version, || {
            let icon = exe_icon::extract(Path::new(path), ICON_SIZE)?;
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &icon.pixels,
                icon.width,
                icon.height,
            );
            Some(Image::from_rgba8(buffer))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::portal::{HubUpdate, NotificationStatus};

    fn notice(id: &str, version: &str, read: bool) -> Notification {
        Notification {
            product_id: id.into(),
            version: version.into(),
            display_name: "Portable Software Hub".into(),
            from_version: Some("1.0.0".into()),
            installed: Some("1.0.0".into()),
            created_at: 0,
            read,
            status: NotificationStatus::Available,
            can_update: true,
        }
    }

    #[test]
    fn notifications_follow_the_latest_view_not_the_search() {
        i_slint_backend_testing::init_no_event_loop();
        let app = AppWindow::new().unwrap();
        let portal = app.global::<Portal>();
        let products = Products::default();
        app.set_query("không khớp gì".into());
        let view = PortalView {
            signed_in: true,
            hub_update: Some(HubUpdate {
                version: "9.9.9".into(),
                portable: true,
            }),
            notifications: vec![notice("a", "2.0.0", false), notice("a", "1.9.0", true)],
            ..Default::default()
        };
        apply_view(&app, &products, Ok(view));
        assert_eq!(portal.get_notifications().row_count(), 2);
        assert_eq!(portal.get_unread_count(), 1);
        assert!(portal.get_hub_portable());
        let first = portal.get_notifications().row_data(0).unwrap();
        assert_eq!(first.status, "Có thể cập nhật");
        assert!(!first.hub && first.can_update);

        // Đang xem thông báo thì đăng xuất: nó không còn trong danh sách, rời trang.
        portal.set_notice_id("a".into());
        portal.set_notice_version("2.0.0".into());
        app.set_page(NOTICE_PAGE);
        apply_view(&app, &products, Ok(PortalView::default()));
        assert_eq!(portal.get_notifications().row_count(), 0);
        assert_eq!(portal.get_unread_count(), 0);
        assert_eq!(app.get_page(), 0);
        assert!(!portal.get_hub_portable());
    }

    #[test]
    fn refresh_on_show_only_when_the_last_one_is_old() {
        let interval = portal::REFRESH_INTERVAL;
        assert!(refresh_is_stale(None));
        assert!(!refresh_is_stale(Some(interval - Duration::from_secs(1))));
        assert!(refresh_is_stale(Some(interval)));
    }

    #[test]
    fn icon_is_read_again_only_when_the_version_changes() {
        let mut cache = IconCache::default();
        assert_eq!(cached(&mut cache, "a.exe", "0.2.0", || "old"), "old");
        assert_eq!(cached(&mut cache, "a.exe", "0.2.0", || "new"), "old");
        assert_eq!(cached(&mut cache, "a.exe", "0.3.0", || "new"), "new");
    }
}
