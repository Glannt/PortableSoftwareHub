//! Trang Ứng dụng: đăng nhập portal, danh sách sản phẩm, Cài / Cập nhật / Mở / Gỡ, Làm mới, Đăng xuất.

use super::{admin::clear_issued_key, run_async};
use crate::{
    application::portal::{self, PortalView, ProductView},
    error::CommandResult,
    infrastructure::exe_icon,
    services,
    state::AppState,
    view_model::{self, ProductAction},
    Admin, AppWindow, Portal, ProductItem,
};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::{
    cell::RefCell,
    collections::HashMap,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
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
}

/// Gắn trang Ứng dụng với backend thật và tải trạng thái phiên lúc khởi động.
pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    let ops: Arc<dyn PortalOps> = Arc::new(Services(state.clone()));
    let products = wire_with(window, rt, ops.clone());
    // Trang Sync tới khi biết phiên (và đồng bộ xong nếu đã đăng nhập): không lóe form đăng nhập.
    window.global::<Portal>().set_loading(true);
    if begin(window) {
        // Hiện ngay bản đã lưu (không mạng), rồi làm mới vé + manifest để có nút Cài / Cập nhật.
        let (weak, rt2, ops2, products2) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        run_async(rt, window.as_weak(), ops.status(), move |w, r| {
            apply_view(w, &products, r);
            if !w.global::<Portal>().get_signed_in() {
                w.global::<Portal>().set_loading(false);
            }
            quiet_refresh(w, &rt2, ops2.clone(), products2.clone());
            schedule_refresh(weak, rt2, ops2, products2);
        });
    }
}

/// Làm mới nền mỗi `REFRESH_INTERVAL` trong lúc app mở.
fn schedule_refresh(
    weak: slint::Weak<AppWindow>,
    rt: Handle,
    ops: Arc<dyn PortalOps>,
    products: Products,
) {
    let handle = rt.clone();
    handle.spawn(async move {
        loop {
            tokio::time::sleep(portal::REFRESH_INTERVAL).await;
            let (rt, ops, products) = (rt.clone(), ops.clone(), products.clone());
            if weak
                .upgrade_in_event_loop(move |w| quiet_refresh(&w, &rt, ops, products))
                .is_err()
            {
                return;
            }
        }
    });
}

/// Làm mới không báo lỗi lên UI (lúc khởi động, theo lịch); đang có thao tác khác thì bỏ lượt này.
fn quiet_refresh(w: &AppWindow, rt: &Handle, ops: Arc<dyn PortalOps>, products: Products) {
    if !begin(w) {
        return;
    }
    run_async(rt, w.as_weak(), ops.refresh(), move |w, r| {
        match r {
            Ok(view) => apply_view(w, &products, Ok(view)),
            Err(e) => {
                tracing::info!(code = %e.code, "portal refresh skipped");
                w.global::<Portal>().set_busy(false);
            }
        }
        // Lần đồng bộ đầu (thành công hay lỗi mạng) xong thì rời trang Sync.
        w.global::<Portal>().set_loading(false);
    });
}

/// Danh sách đầy đủ (chưa lọc) theo phiên hiện tại; `Portal.products` là bản đã lọc.
type Products = Arc<Mutex<Vec<ProductView>>>;

/// Gắn các callback của `Portal` với `ops`. Không gọi gì lúc gắn.
pub fn wire_with(window: &AppWindow, rt: &Handle, ops: Arc<dyn PortalOps>) -> Products {
    let portal = window.global::<Portal>();
    let products: Products = Arc::default();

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
        let (weak, rt, ops, products) =
            (window.as_weak(), rt.clone(), ops.clone(), products.clone());
        move || {
            let Some(w) = weak.upgrade() else { return };
            if !begin(&w) {
                return;
            }
            let products = products.clone();
            run_async(&rt, weak.clone(), ops.refresh(), move |w, r| match r {
                // Mất mạng khi làm mới không phải lỗi: giữ danh sách và phiên đang hiện.
                Err(e) if e.code == "PORTAL_NETWORK_UNAVAILABLE" => {
                    w.global::<Portal>().set_busy(false)
                }
                r => apply_view(w, &products, r),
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

    products
}

/// Khóa trang cho một thao tác. `false` nếu đang có thao tác khác: bỏ qua lần bấm này.
fn begin(w: &AppWindow) -> bool {
    let portal = w.global::<Portal>();
    if portal.get_busy() {
        return false;
    }
    portal.set_busy(true);
    portal.set_error("".into());
    true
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
            let (version, portable) = view
                .hub_update
                .map(|u| (u.version, u.portable))
                .unwrap_or_default();
            portal.set_hub_version(version.into());
            portal.set_hub_portable(portable);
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
    use crate::application::portal::HubUpdate;

    #[test]
    fn hub_update_follows_the_latest_view() {
        i_slint_backend_testing::init_no_event_loop();
        let app = AppWindow::new().unwrap();
        let portal = app.global::<Portal>();
        let show = |hub_update| {
            let view = PortalView {
                hub_update,
                ..Default::default()
            };
            apply_view(&app, &Products::default(), Ok(view));
        };
        show(Some(HubUpdate {
            version: "9.9.9".into(),
            portable: true,
        }));
        assert_eq!(portal.get_hub_version(), "9.9.9");
        assert!(portal.get_hub_portable());
        show(None);
        assert_eq!(portal.get_hub_version(), "");
        assert!(!portal.get_hub_portable());
    }

    #[test]
    fn icon_is_read_again_only_when_the_version_changes() {
        let mut cache = IconCache::default();
        assert_eq!(cached(&mut cache, "a.exe", "0.2.0", || "old"), "old");
        assert_eq!(cached(&mut cache, "a.exe", "0.2.0", || "new"), "old");
        assert_eq!(cached(&mut cache, "a.exe", "0.3.0", || "new"), "new");
    }
}
