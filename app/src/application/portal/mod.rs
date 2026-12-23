//! Đăng nhập Worker một lần, giữ phiên, lấy danh mục ký và giao vé vào hộp thư app (ADR-0010).
//! Mật khẩu không lưu/log; vé không vào log/audit. Mọi tài liệu qua `license-format`.
use crate::{
    domain::{ids::new_id, time::now_millis},
    error::{AppError, AppResult, PortalError},
    infrastructure::portal_http::PortalHttp,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use ed25519_dalek::VerifyingKey;
use license_format::{
    verify_catalog, verify_ticket_any_product, Catalog, LicenseError, Permission, Product,
    ProductId, TICKET_TTL,
};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{collections::BTreeSet, path::Path, time::Duration};

/// Khóa công khai gốc (base64url) — đổi khóa cần phát hành bản PSH mới.
const ROOT_KEY: &str = "TiT12bqbjQfKLVF86fw7qrHnpTOT1i90CPjtHK8UUQg";
/// Làm mới vé nền mỗi 6 giờ (như acc-soft).
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_CATALOG_BYTES: usize = 4 * 1024 * 1024;
/// Một tệp cố định do PSH sở hữu: giao lại thì ghi đè, hộp thư không phình ra.
const TICKET_FILE: &str = "psh-portal.key";
/// Hub đã đăng xuất: app đăng xuất tài khoản ghi trong tệp (CR-039).
pub const SIGNOUT_FILE: &str = "psh-portal.signout";

pub fn root_key() -> AppResult<VerifyingKey> {
    URL_SAFE_NO_PAD
        .decode(ROOT_KEY)
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .and_then(|b| VerifyingKey::from_bytes(&b).ok())
        .ok_or_else(|| AppError::Config("khóa gốc portal không hợp lệ".into()))
}

/// Kết quả giao vé; `skipped` gồm sản phẩm chưa cài, vé không có permission, tên thư mục không an toàn.
#[derive(Debug, Default)]
pub struct DeliveryReport {
    pub delivered: Vec<ProductId>,
    pub skipped: Vec<ProductId>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductView {
    pub id: String,
    pub display_name: String,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    /// Vé có quyền của sản phẩm này.
    pub allowed: bool,
    pub can_install: bool,
    pub can_update: bool,
    pub can_open: bool,
    pub can_uninstall: bool,
    /// Tệp chạy của app đã cài, để lấy icon làm ảnh thẻ.
    pub icon_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalView {
    pub account_id: Option<String>,
    pub display_name: Option<String>,
    pub expires_at: Option<String>,
    /// Có vé còn hạn: vào được Hub kể cả khi mất mạng (CR-039 Q-39.5).
    pub signed_in: bool,
    /// Vé có `portal:owner`.
    pub is_owner: bool,
    /// Vé có `portal:owner` hoặc `portal:admin`: thấy trang Quản lý tài khoản.
    pub can_manage_accounts: bool,
    /// Vé có `portal:owner` hoặc `portal:products`: thấy trang Sản phẩm.
    pub can_manage_products: bool,
    pub products: Vec<ProductView>,
    /// Bản Hub mới hơn bản đang chạy.
    pub hub_update: Option<HubUpdate>,
    /// `view` để trống; lớp services điền bằng `sync_notifications`.
    pub notifications: Vec<Notification>,
}

fn invalid(e: LicenseError) -> PortalError {
    PortalError::DocumentInvalid(e.code().into())
}

/// Ghi audit; lỗi ghi audit chỉ được log, không làm hỏng thao tác đã thành công.
async fn audit(
    pool: &SqlitePool,
    event_type: &str,
    actor: &str,
    target_id: &str,
    status: &str,
    metadata: Value,
) {
    let result = sqlx::query(
        "INSERT INTO audit_events \
         (id, event_type, actor, target_type, target_id, action, status, metadata_json, created_at) \
         VALUES (?, ?, ?, 'portal', ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(event_type)
    .bind(actor)
    .bind(target_id)
    .bind(event_type.trim_start_matches("portal."))
    .bind(status)
    .bind(metadata.to_string())
    .bind(now_millis())
    .execute(pool)
    .await;
    if result.is_err() {
        tracing::warn!(event_type, "portal audit write failed");
    }
}

/// Kiểm vé nhận từ Worker (chữ ký, chưa hết hạn); trả id tài khoản đã ký trong vé.
fn verify_new_ticket(
    ticket: &str,
    root: &VerifyingKey,
    now: DateTime<Utc>,
) -> Result<String, PortalError> {
    let verified = verify_ticket_any_product(ticket, root, now).map_err(invalid)?;
    if verified.expired {
        return Err(PortalError::DocumentInvalid("vé đã hết hạn".into()));
    }
    Ok(verified.account.id)
}

fn ticket_from_body(body: &Value) -> Result<String, PortalError> {
    body.get("ticket")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| PortalError::DocumentInvalid("thiếu vé".into()))
}

pub async fn login(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    account_id: &str,
    password: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let body = json!({ "accountId": account_id, "password": password });
    sign_in(pool, http, root, "/v1/login", body, account_id, now).await
}

/// Lần đầu (hoặc quên mật khẩu): key kích hoạt do quản trị viên cấp + mật khẩu mới → phiên
/// như đăng nhập (CR-039). Key và mật khẩu không lưu, không log.
pub async fn activate(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    account_id: &str,
    key: &str,
    password: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let body = json!({ "accountId": account_id, "key": key, "password": password });
    sign_in(pool, http, root, "/v1/activate", body, account_id, now).await
}

async fn sign_in(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    path: &str,
    body: Value,
    account_id: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let activating = path == "/v1/activate";
    let outcome = async {
        let (status, body) = http.post_json(path, body).await?;
        let ticket = match status {
            200 => ticket_from_body(&body)?,
            401 if activating => return Err(PortalError::ActivationFailed),
            401 => return Err(PortalError::LoginFailed),
            429 => return Err(PortalError::LoginLocked),
            403 => return Err(PortalError::AccountBlocked),
            400 => return Err(PortalError::BadRequest),
            _ => return Err(PortalError::NetworkUnavailable),
        };
        // Vé phải thuộc đúng tài khoản đã gõ (so khớp phân biệt hoa/thường như Worker lưu).
        if verify_new_ticket(&ticket, root, now)? != account_id {
            return Err(PortalError::DocumentInvalid(
                "vé không khớp tài khoản".into(),
            ));
        }
        Ok(ticket)
    }
    .await;
    let result = match outcome {
        Ok(ticket) => sqlx::query(
            "INSERT INTO portal_session (id, ticket, account_id, received_at) VALUES (1, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET ticket = excluded.ticket, \
             account_id = excluded.account_id, received_at = excluded.received_at",
        )
        .bind(ticket)
        .bind(account_id)
        .bind(now.to_rfc3339())
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(AppError::from),
        Err(e) => Err(e.into()),
    };
    let (status, metadata) = match &result {
        Ok(()) => ("success", json!({})),
        Err(e) => ("failure", json!({ "code": e.code() })),
    };
    let event = if activating {
        "portal.activate"
    } else {
        "portal.login"
    };
    audit(pool, event, "user", account_id, status, metadata).await;
    result
}

async fn load_session(pool: &SqlitePool) -> AppResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT ticket FROM portal_session WHERE id = 1")
            .fetch_optional(pool)
            .await?,
    )
}

/// Đăng xuất Hub thì đăng xuất các app (CR-039 Q-39.4): xóa vé chưa đọc và để tệp
/// `psh-portal.signout` (ghi id tài khoản) trong hộp thư của mọi app đã từng chạy trên máy.
/// Gọi TRƯỚC `logout` (cần phiên để biết tài khoản). Trả số app đã báo.
pub async fn revoke_delivered(
    pool: &SqlitePool,
    root: &VerifyingKey,
    appdata: &Path,
) -> AppResult<usize> {
    let account: Option<String> =
        sqlx::query_scalar("SELECT account_id FROM portal_session WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    let (Some(account), Some(catalog)) = (account, load_catalog(pool, root).await?) else {
        return Ok(0);
    };
    let mut told = Vec::new();
    for p in catalog.products.iter().filter(|p| !is_hub(p)) {
        let base = appdata.join(&p.app_data_id);
        let licenses = base.join("licenses");
        let inbox = licenses.join("inbox");
        // App chưa từng chạy (không có thư mục): không tạo thư mục mới cho nó.
        if !safe_dir_name(&p.app_data_id)
            || !tokio::fs::try_exists(&base).await.unwrap_or(false)
            || is_link(&base).await
            || is_link(&licenses).await
            || is_link(&inbox).await
        {
            continue;
        }
        let _ = tokio::fs::remove_file(inbox.join(TICKET_FILE)).await;
        if write_atomic(&inbox, SIGNOUT_FILE, &account).await.is_ok() {
            told.push(p.id.to_string());
        }
    }
    if !told.is_empty() {
        audit(
            pool,
            "portal.revoke",
            "user",
            &account,
            "success",
            json!({ "products": told }),
        )
        .await;
    }
    Ok(told.len())
}

pub async fn logout(pool: &SqlitePool) -> AppResult<()> {
    sqlx::query("DELETE FROM portal_session WHERE id = 1")
        .execute(pool)
        .await?;
    Ok(())
}

/// Đổi vé hiện có lấy vé mới. 403/401 → xóa phiên; mất mạng → giữ phiên và danh mục đã lưu.
/// Mọi ghi vào phiên có điều kiện `ticket = <vé đã gửi>`: nếu trong lúc chờ Worker người dùng
/// đã đăng xuất hoặc đăng nhập tài khoản khác thì kết quả làm mới bị bỏ, không ghi đè.
pub async fn refresh(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let ticket = load_session(pool).await?.ok_or(PortalError::SignedOut)?;
    let result = async {
        let (status, body) = http
            .post_json("/v1/refresh", json!({ "ticket": ticket }))
            .await?;
        match status {
            200 => {
                let new_ticket = ticket_from_body(&body)?;
                let account = verify_new_ticket(&new_ticket, root, now)?;
                sqlx::query(
                    "UPDATE portal_session SET ticket = ?, account_id = ?, received_at = ? \
                     WHERE id = 1 AND ticket = ?",
                )
                .bind(new_ticket)
                .bind(&account)
                .bind(now.to_rfc3339())
                .bind(&ticket)
                .execute(pool)
                .await?;
                Ok(account)
            }
            403 => Err(AppError::from(PortalError::AccountBlocked)),
            401 => Err(PortalError::SignedOut.into()),
            429 => Err(PortalError::LoginLocked.into()),
            _ => Err(PortalError::NetworkUnavailable.into()),
        }
    }
    .await;
    match &result {
        Ok(account) => {
            audit(
                pool,
                "portal.refresh",
                "system",
                account,
                "success",
                json!({}),
            )
            .await
        }
        Err(e) => {
            if matches!(
                e,
                AppError::Portal(PortalError::AccountBlocked | PortalError::SignedOut)
            ) {
                sqlx::query("DELETE FROM portal_session WHERE id = 1 AND ticket = ?")
                    .bind(&ticket)
                    .execute(pool)
                    .await?;
            }
            audit(
                pool,
                "portal.refresh",
                "system",
                "-",
                "failure",
                json!({ "code": e.code() }),
            )
            .await;
        }
    }
    result.map(|_| ())
}

/// Tải danh mục, kiểm chữ ký rồi mới thay bản lưu; lỗi thì giữ bản cũ.
pub async fn fetch_catalog(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
) -> AppResult<()> {
    // Worker không được chuyển hướng: dùng get_worker (không theo redirect).
    let bytes = http.get_worker("/v1/catalog", MAX_CATALOG_BYTES).await?;
    verify_catalog(&bytes, root).map_err(invalid)?;
    let json = String::from_utf8(bytes)
        .map_err(|_| PortalError::DocumentInvalid("danh mục không phải UTF-8".into()))?;
    sqlx::query(
        "INSERT INTO portal_catalog (id, json, fetched_at) VALUES (1, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET json = excluded.json, fetched_at = excluded.fetched_at",
    )
    .bind(json)
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// Danh mục đã lưu, kiểm lại chữ ký mỗi lần đọc (không tin DB).
async fn load_catalog(pool: &SqlitePool, root: &VerifyingKey) -> AppResult<Option<Catalog>> {
    let json: Option<String> = sqlx::query_scalar("SELECT json FROM portal_catalog WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(json.and_then(|j| verify_catalog(j.as_bytes(), root).ok()))
}

/// Không gọi mạng: bản mới nhất lấy từ `latest` (điền khi đăng nhập/làm mới), bản đã cài từ `host`.
pub async fn view(
    pool: &SqlitePool,
    root: &VerifyingKey,
    now: DateTime<Utc>,
    host: &impl AppHost,
    latest: &LatestCache,
) -> AppResult<PortalView> {
    let mut view = PortalView::default();
    let mut permissions = BTreeSet::new();
    if let Some(ticket) = load_session(pool).await? {
        if let Ok(t) = verify_ticket_any_product(&ticket, root, now) {
            view.account_id = Some(t.account.id);
            view.display_name = Some(t.account.display_name);
            view.expires_at = Some((t.issued_at + TICKET_TTL).to_rfc3339());
            if !t.expired {
                view.signed_in = true;
                let has = |code: &str| {
                    t.permissions
                        .iter()
                        .any(|p| p.product.as_str() == "portal" && p.code == code)
                };
                view.is_owner = has("owner");
                view.can_manage_accounts = view.is_owner || has("admin");
                view.can_manage_products = view.is_owner || has("products");
                permissions = t.permissions;
            }
        }
    }
    if let Some(catalog) = load_catalog(pool, root).await? {
        let latest = latest.lock().expect("latest cache poisoned").clone();
        view.hub_update = hub_update::available(&catalog, &latest, host);
        view.products = catalog
            .products
            .into_iter()
            .filter(|p| !is_hub(p))
            .map(|p| {
                let entry = host.installed_app(&p.display_name);
                // Gỡ thì xét theo khóa: còn bộ gỡ là còn dọn được, dù tệp chạy đã mất.
                let can_uninstall = entry
                    .as_ref()
                    .and_then(|i| i.uninstaller.as_ref())
                    .is_some_and(|e| e.is_file());
                let installed = entry.filter(InstalledApp::is_present);
                let newest = latest.get(&p.id.to_string());
                let allowed = permissions.iter().any(|x| x.product == p.id);
                let installable = allowed && newest.is_some_and(|l| l.has_asset);
                ProductView {
                    allowed,
                    can_install: installed.is_none() && installable,
                    can_update: installable
                        && installed
                            .as_ref()
                            .zip(newest)
                            .is_some_and(|(i, l)| i.version != l.version),
                    can_open: installed
                        .as_ref()
                        .and_then(|i| i.exe.as_ref())
                        .is_some_and(|e| e.is_file()),
                    can_uninstall,
                    icon_path: installed
                        .as_ref()
                        .and_then(|i| i.exe.as_ref())
                        .filter(|e| e.is_file())
                        .map(|e| e.to_string_lossy().into_owned()),
                    installed_version: installed.map(|i| i.version),
                    latest_version: newest.map(|l| l.version.clone()),
                    id: p.id.to_string(),
                    display_name: p.display_name,
                }
            })
            .collect();
    }
    Ok(view)
}

/// Tên thiết bị Windows (`CON`, `COM1.txt`, …) không dùng làm tên thư mục được.
fn is_device_name(name: &str) -> bool {
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    RESERVED.contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

/// `appDataId` đi vào đường dẫn: chỉ nhận `[A-Za-z0-9._-]`, không bắt đầu/kết thúc bằng `.`, không `..`.
fn safe_dir_name(name: &str) -> bool {
    !is_device_name(name)
        && !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
}

/// Symlink/junction (reparse point) thì không ghi qua nó.
async fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    tokio::fs::symlink_metadata(path)
        .await
        .is_ok_and(|m| m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0)
}

async fn write_ticket(ticket: &str, inbox: &Path) -> std::io::Result<()> {
    // Đăng nhập lại sau đăng xuất: bỏ dấu đăng xuất cũ trước khi app thấy vé mới.
    match tokio::fs::remove_file(inbox.join(SIGNOUT_FILE)).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    write_atomic(inbox, TICKET_FILE, ticket).await
}

async fn write_atomic(inbox: &Path, name: &str, content: &str) -> std::io::Result<()> {
    tokio::fs::create_dir_all(inbox).await?;
    // Ghi `.tmp` rồi đổi tên để app không đọc tệp dở.
    let tmp = inbox.join(format!("{}.tmp", new_id()));
    tokio::fs::write(&tmp, content).await?;
    if let Err(e) = tokio::fs::rename(&tmp, inbox.join(name)).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// Ghi vé (đã được người gọi kiểm chữ ký; `permissions` lấy từ chính vé đó) vào
/// `<appdata>\<appDataId>\licenses\inbox\` của mọi sản phẩm đã cài mà vé có permission.
pub async fn deliver_tickets(
    ticket: &str,
    permissions: &BTreeSet<Permission>,
    catalog: &Catalog,
    appdata: &Path,
    installed: impl Fn(&Product) -> bool,
) -> DeliveryReport {
    let mut report = DeliveryReport::default();
    for p in &catalog.products {
        let eligible = !is_hub(p)
            && safe_dir_name(&p.app_data_id)
            && permissions.iter().any(|x| x.product == p.id)
            && installed(p);
        let base = appdata.join(&p.app_data_id);
        let licenses = base.join("licenses");
        let inbox = licenses.join("inbox");
        let linked = is_link(&base).await || is_link(&licenses).await || is_link(&inbox).await;
        if eligible && !linked && write_ticket(ticket, &inbox).await.is_ok() {
            report.delivered.push(p.id.clone());
        } else {
            report.skipped.push(p.id.clone());
        }
    }
    report
}

/// Sản phẩm coi là đã cài khi có khóa Uninstall tên bằng tên hiển thị trong danh mục và app còn trên đĩa.
fn is_installed(product: &Product) -> bool {
    installed_app(UNINSTALL_KEY, &product.display_name).is_some_and(|a| a.is_present())
}

/// Sau đăng nhập/làm mới thành công: tải lại danh mục (lỗi thì dùng bản lưu) rồi giao vé.
/// Không bao giờ làm hỏng thao tác gọi nó; lỗi chỉ ghi mã vào log.
pub async fn publish(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    appdata: &Path,
    now: DateTime<Utc>,
) {
    if let Err(e) = fetch_catalog(pool, http, root).await {
        tracing::warn!(code = e.code(), "portal catalog fetch failed");
    }
    if let Err(e) = deliver_from_store(pool, root, appdata, now).await {
        tracing::warn!(code = e.code(), "portal ticket delivery failed");
    }
}

pub async fn deliver_from_store(
    pool: &SqlitePool,
    root: &VerifyingKey,
    appdata: &Path,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let Some(ticket) = load_session(pool).await? else {
        return Ok(());
    };
    let Some(catalog) = load_catalog(pool, root).await? else {
        return Ok(());
    };
    let verified = verify_ticket_any_product(&ticket, root, now)
        .map_err(invalid)
        .map_err(AppError::from)?;
    let report = deliver_tickets(
        &ticket,
        &verified.permissions,
        &catalog,
        appdata,
        is_installed,
    )
    .await;
    if !report.delivered.is_empty() {
        let ids: Vec<String> = report.delivered.iter().map(ToString::to_string).collect();
        audit(
            pool,
            "portal.deliver",
            "system",
            &verified.account.id,
            "success",
            json!({ "products": ids, "files": ids.len() }),
        )
        .await;
    }
    Ok(())
}

/// Làm mới vé rồi giao lại (dùng cho nền và nút làm mới).
pub async fn sync(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    appdata: &Path,
) -> AppResult<()> {
    let now = Utc::now();
    refresh(pool, http, root, now).await?;
    publish(pool, http, root, appdata, now).await;
    Ok(())
}

pub mod admin;
mod hub_update;
mod install;
mod notifications;
use hub_update::is_hub;
pub use hub_update::{clean_hub_staging, update_hub, HubUpdate};
pub use install::{
    exe_from_command, exe_from_display_icon, fetch_manifest, install, installed_app, nsis_can_use,
    open, pick_asset, refresh_latest, uninstall, AppHost, InstalledApp, Latest, LatestCache,
    WindowsHost, INSTALL_DOWNLOAD_TIMEOUT, UNINSTALL_KEY,
};
pub use notifications::{
    mark_notifications_read, sync_notifications, Notification, NotificationStatus,
};

#[cfg(test)]
mod tests;
