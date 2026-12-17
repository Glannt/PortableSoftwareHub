//! Trang Quản trị (CR-039): tài khoản và sản phẩm qua API quản trị của Worker.
//! Danh sách đầy đủ giữ ở `Cache` (Rust); Slint chỉ nhận bản hiển thị.

use super::run_async;
use crate::{
    application::portal::admin::{self, AdminAccount, AdminProduct, PermChoice, RoleChoice},
    error::CommandResult,
    services,
    state::AppState,
    view_model, AccountRow, Admin, AppWindow, PermRow, Portal, ProductRow,
};
use serde_json::json;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    rc::Rc,
    sync::{Arc, Mutex},
};
use tokio::runtime::Handle;

#[derive(Default)]
struct Cache {
    accounts: Vec<AdminAccount>,
    choices: Vec<PermChoice>,
    roles: Vec<RoleChoice>,
    products: Vec<AdminProduct>,
}

type Shared = Arc<Mutex<Cache>>;

fn lock(c: &Shared) -> std::sync::MutexGuard<'_, Cache> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

/// Khóa trang cho một thao tác; `false` nếu đang bận.
fn begin(w: &AppWindow) -> bool {
    let admin = w.global::<Admin>();
    if admin.get_busy() {
        return false;
    }
    admin.set_busy(true);
    w.global::<Portal>().set_error("".into());
    true
}

fn fail(w: &AppWindow, code: &str) {
    w.global::<Portal>()
        .set_error(view_model::error_message(code).into());
    w.global::<Admin>().set_busy(false);
}

fn show_accounts(w: &AppWindow, cache: &Cache) {
    let label = |p: &String| {
        cache
            .choices
            .iter()
            .find(|c| &c.permission == p)
            .map_or_else(|| p.clone(), |c| c.label.clone())
    };
    let rows: Vec<AccountRow> = cache
        .accounts
        .iter()
        .map(|a| AccountRow {
            id: a.id.as_str().into(),
            name: a.display_name.as_str().into(),
            blocked: a.status == "BLOCKED",
            needs_activation: a.needs_activation,
            permissions: a
                .permissions
                .iter()
                .map(label)
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        })
        .collect();
    w.global::<Admin>()
        .set_accounts(ModelRc::new(VecModel::from(rows)));
}

/// Đặt danh sách quyền với dấu chọn theo `checked`.
fn show_perms(w: &AppWindow, cache: &Cache, checked: &[String]) {
    let rows: Vec<PermRow> = cache
        .choices
        .iter()
        .map(|c| PermRow {
            permission: c.permission.as_str().into(),
            label: c.label.as_str().into(),
            checked: checked.contains(&c.permission),
        })
        .collect();
    let admin = w.global::<Admin>();
    admin.set_perms(ModelRc::new(VecModel::from(rows)));
    let roles: Vec<SharedString> = cache
        .roles
        .iter()
        .map(|r| r.label.as_str().into())
        .collect();
    admin.set_roles(ModelRc::new(VecModel::from(roles)));
}

fn checked_perms(w: &AppWindow) -> Vec<String> {
    w.global::<Admin>()
        .get_perms()
        .iter()
        .filter(|r| r.checked)
        .map(|r| r.permission.to_string())
        .collect()
}

fn show_products(w: &AppWindow, cache: &Cache) {
    let rows: Vec<ProductRow> = cache
        .products
        .iter()
        .map(|p| ProductRow {
            id: p.product.id.as_str().into(),
            name: p.product.display_name.as_str().into(),
            app_data_id: p.product.app_data_id.as_str().into(),
            in_scope: p.in_worker_scope,
        })
        .collect();
    w.global::<Admin>()
        .set_products(ModelRc::new(VecModel::from(rows)));
}

/// Tải lại tài khoản (nếu được quyền), quyền chọn và sản phẩm (nếu được quyền).
fn reload(w: &AppWindow, rt: &Handle, state: &AppState, cache: &Shared) {
    if !begin(w) {
        return;
    }
    let portal = w.global::<Portal>();
    let (accounts, products, owner) = (
        portal.get_can_manage_accounts(),
        portal.get_can_manage_products(),
        portal.get_is_owner(),
    );
    let state = state.clone();
    let cache = cache.clone();
    run_async(
        rt,
        w.as_weak(),
        async move {
            let choices = services::admin_permission_choices(&state, owner).await?;
            let list = if accounts {
                services::admin_accounts(&state).await?
            } else {
                Vec::new()
            };
            let items = if products {
                services::admin_products(&state).await?
            } else {
                Vec::new()
            };
            CommandResult::Ok((choices, list, items))
        },
        move |w, r| match r {
            Ok(((choices, roles), list, items)) => {
                let mut c = lock(&cache);
                (c.choices, c.roles, c.accounts, c.products) = (choices, roles, list, items);
                show_accounts(w, &c);
                if w.global::<Admin>().get_editing_id().is_empty() {
                    show_perms(w, &c, &checked_perms(w));
                }
                show_products(w, &c);
                w.global::<Admin>().set_busy(false);
            }
            Err(e) => fail(w, &e.code),
        },
    );
}

/// Chạy `op`, rồi (thành công) gọi `then` và tải lại danh sách.
fn act<T: Send + 'static>(
    w: &AppWindow,
    rt: &Handle,
    state: &AppState,
    cache: &Shared,
    op: impl std::future::Future<Output = CommandResult<T>> + Send + 'static,
    then: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    if !begin(w) {
        return;
    }
    w.global::<Admin>().set_notice("".into());
    let (rt2, state, cache) = (rt.clone(), state.clone(), cache.clone());
    run_async(rt, w.as_weak(), op, move |w, r| match r {
        Ok(v) => {
            then(w, v);
            w.global::<Admin>().set_busy(false);
            reload(w, &rt2, &state, &cache);
        }
        Err(e) => fail(w, &e.code),
    });
}

fn show_key(w: &AppWindow, id: &str, a: admin::Activation) {
    let admin = w.global::<Admin>();
    admin.set_issued_for(id.into());
    admin.set_issued_key(a.key.into());
    admin.set_issued_expires(view_model::format_expiry(&a.expires_at).into());
}

/// Bỏ key vừa cấp khỏi màn hình. Gọi khi bấm "Đã gửi, ẩn key" và khi phiên đổi
/// (đăng nhập, kích hoạt, đăng xuất): key không được lọt sang phiên của người khác.
pub(super) fn clear_issued_key(w: &AppWindow) {
    let admin = w.global::<Admin>();
    admin.set_issued_key("".into());
    admin.set_issued_for("".into());
    admin.set_issued_expires("".into());
}

pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    let admin = window.global::<Admin>();
    let cache: Shared = Arc::default();
    // Mọi callback cần cùng bộ (weak, rt, state, cache).
    let ctx = Rc::new((window.as_weak(), rt.clone(), state.clone(), cache.clone()));

    admin.on_load({
        let ctx = ctx.clone();
        move || {
            let (weak, rt, state, cache) = &*ctx;
            if let Some(w) = weak.upgrade() {
                reload(&w, rt, state, cache);
            }
        }
    });

    admin.on_set_perm({
        let weak = window.as_weak();
        move |i, v| {
            let Some(w) = weak.upgrade() else { return };
            let perms = w.global::<Admin>().get_perms();
            if let Some(mut row) = perms.row_data(i as usize) {
                row.checked = v;
                perms.set_row_data(i as usize, row);
            }
        }
    });

    admin.on_apply_role({
        let ctx = ctx.clone();
        move |i| {
            let (weak, _, _, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let c = lock(cache);
            let Some(role) = c.roles.get(i as usize) else {
                return;
            };
            let mut checked = checked_perms(&w);
            checked.extend(role.permissions.iter().cloned());
            show_perms(&w, &c, &checked);
        }
    });

    admin.on_create_account({
        let ctx = ctx.clone();
        move || {
            let (weak, rt, state, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let a = w.global::<Admin>();
            let (id, name) = (
                a.get_new_id().trim().to_string(),
                a.get_new_name().trim().to_string(),
            );
            let password = a.get_new_password().to_string();
            // Mật khẩu chỉ đi qua tham số; xóa khỏi ô nhập trước khi gửi.
            a.set_new_password("".into());
            if id.is_empty() || name.is_empty() {
                fail(&w, "PORTAL_BAD_REQUEST");
                return;
            }
            let perms = checked_perms(&w);
            let s = state.clone();
            let shown_id = id.clone();
            act(
                &w,
                rt,
                state,
                cache,
                async move {
                    let password = (!password.is_empty()).then_some(password);
                    services::admin_create_account(&s, id, name, password, perms).await
                },
                move |w, activation| {
                    let a = w.global::<Admin>();
                    a.set_new_id("".into());
                    a.set_new_name("".into());
                    match activation {
                        Some(k) => show_key(w, &shown_id, k),
                        None => a.set_notice(format!("Đã tạo tài khoản {shown_id}.").into()),
                    }
                    show_perms_from_cache(w, &[]);
                },
            );
        }
    });

    admin.on_edit_permissions({
        let ctx = ctx.clone();
        move |id| {
            let (weak, _, _, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let c = lock(cache);
            let Some(acc) = c.accounts.iter().find(|a| a.id == id.as_str()) else {
                return;
            };
            w.global::<Admin>().set_editing_id(id);
            show_perms(&w, &c, &acc.permissions);
        }
    });

    admin.on_cancel_edit({
        let ctx = ctx.clone();
        move || {
            let (weak, _, _, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            w.global::<Admin>().set_editing_id("".into());
            show_perms(&w, &lock(cache), &[]);
        }
    });

    admin.on_save_permissions({
        let ctx = ctx.clone();
        move || {
            let (weak, rt, state, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let id = w.global::<Admin>().get_editing_id().to_string();
            let perms = checked_perms(&w);
            // Quyền tài khoản có mà danh mục không còn (Hub không hiện) thì giữ nguyên.
            let hidden: Vec<String> = {
                let c = lock(cache);
                c.accounts
                    .iter()
                    .find(|a| a.id == id)
                    .map(|a| {
                        a.permissions
                            .iter()
                            .filter(|p| !c.choices.iter().any(|ch| &&ch.permission == p))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let all: Vec<String> = perms.into_iter().chain(hidden).collect();
            let s = state.clone();
            let id2 = id.clone();
            act(
                &w,
                rt,
                state,
                cache,
                async move {
                    services::admin_update_account(&s, id2, json!({ "permissions": all })).await
                },
                move |w, ()| {
                    let a = w.global::<Admin>();
                    a.set_editing_id("".into());
                    a.set_notice(format!("Đã lưu quyền của {id}.").into());
                    show_perms_from_cache(w, &[]);
                },
            );
        }
    });

    admin.on_set_blocked({
        let ctx = ctx.clone();
        move |id, blocked| {
            let (weak, rt, state, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let status = if blocked { "BLOCKED" } else { "ACTIVE" };
            let s = state.clone();
            act(
                &w,
                rt,
                state,
                cache,
                async move {
                    services::admin_update_account(&s, id.into(), json!({ "status": status })).await
                },
                |_, ()| {},
            );
        }
    });

    admin.on_new_key({
        let ctx = ctx.clone();
        move |id| {
            let (weak, rt, state, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let s = state.clone();
            let shown = id.to_string();
            act(
                &w,
                rt,
                state,
                cache,
                async move { services::admin_new_key(&s, id.into()).await },
                move |w, k| show_key(w, &shown, k),
            );
        }
    });

    admin.on_hide_key({
        let weak = window.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                clear_issued_key(&w);
            }
        }
    });

    admin.on_new_product({
        let weak = window.as_weak();
        move || {
            let Some(w) = weak.upgrade() else { return };
            let a = w.global::<Admin>();
            for set in [
                Admin::set_p_id,
                Admin::set_p_name,
                Admin::set_p_app_data_id,
                Admin::set_p_manifest_url,
                Admin::set_p_perms,
                Admin::set_p_roles,
            ] {
                set(&a, "".into());
            }
            a.set_product_create(true);
            a.set_product_form_open(true);
        }
    });

    admin.on_edit_product({
        let ctx = ctx.clone();
        move |id| {
            let (weak, _, _, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let c = lock(cache);
            let Some(p) = c
                .products
                .iter()
                .find(|p| p.product.id.as_str() == id.as_str())
            else {
                return;
            };
            let p = &p.product;
            let a = w.global::<Admin>();
            a.set_p_id(id);
            a.set_p_name(p.display_name.as_str().into());
            a.set_p_app_data_id(p.app_data_id.as_str().into());
            a.set_p_manifest_url(p.manifest_url.as_str().into());
            a.set_p_perms(admin::permissions_text(p).into());
            a.set_p_roles(admin::roles_text(p).into());
            a.set_product_create(false);
            a.set_product_form_open(true);
        }
    });

    admin.on_save_product({
        let ctx = ctx.clone();
        move |new_key| {
            let (weak, rt, state, cache) = &*ctx;
            let Some(w) = weak.upgrade() else { return };
            let a = w.global::<Admin>();
            let create = a.get_product_create();
            let existing = (!create)
                .then(|| {
                    lock(cache)
                        .products
                        .iter()
                        .find(|p| p.product.id.as_str() == a.get_p_id().as_str())
                        .map(|p| p.product.release_key)
                })
                .flatten();
            let product = (|| -> Option<license_format::Product> {
                Some(license_format::Product {
                    id: a.get_p_id().trim().parse().ok()?,
                    app_data_id: a.get_p_app_data_id().trim().into(),
                    display_name: a.get_p_name().trim().into(),
                    manifest_url: a.get_p_manifest_url().trim().into(),
                    // Thêm mới: thay bằng khóa vừa tạo trong `admin_save_product`.
                    release_key: existing.unwrap_or([0; 32]),
                    permissions: admin::parse_permissions(&a.get_p_perms()).ok()?,
                    role_templates: admin::parse_roles(&a.get_p_roles()).ok()?,
                })
            })();
            let Some(product) = product.filter(|_| create || existing.is_some()) else {
                fail(&w, "PORTAL_BAD_REQUEST");
                return;
            };
            let s = state.clone();
            act(
                &w,
                rt,
                state,
                cache,
                async move { services::admin_save_product(&s, product, create, new_key).await },
                |w, key_path| {
                    let a = w.global::<Admin>();
                    a.set_product_form_open(false);
                    a.set_notice(
                        match key_path {
                            Some(p) => format!(
                                "Đã lưu sản phẩm. Khóa riêng phát hành: {p}. Chép tệp này ra nơi an toàn; ai có tệp này ký được bản cài."
                            ),
                            None => "Đã lưu sản phẩm.".into(),
                        }
                        .into(),
                    );
                },
            );
        }
    });
}

/// Bỏ hết dấu chọn sau khi tạo/lưu (danh sách quyền vẫn giữ).
fn show_perms_from_cache(w: &AppWindow, checked: &[String]) {
    let admin = w.global::<Admin>();
    let rows: Vec<PermRow> = admin
        .get_perms()
        .iter()
        .map(|mut r| {
            r.checked = checked.iter().any(|c| c.as_str() == r.permission.as_str());
            r
        })
        .collect();
    admin.set_perms(ModelRc::new(VecModel::from(rows)));
}
