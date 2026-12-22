//! Quản trị qua Worker (CR-039): tài khoản (owner/admin) và sản phẩm (owner/`portal:products`).
//! Worker quyết định quyền; Hub chỉ gửi vé phiên hiện tại. Key kích hoạt chỉ hiện một lần, không lưu.
use super::{audit, load_session};
use crate::error::{AppError, AppResult, PortalError};
use crate::infrastructure::portal_http::PortalHttp;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::SigningKey;
use license_format::Product;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AdminAccount {
    pub id: String,
    pub display_name: String,
    /// `ACTIVE` hoặc `BLOCKED`.
    pub status: String,
    pub permissions: Vec<String>,
    /// Worker trước CR-039 không gửi trường này.
    #[serde(default)]
    pub needs_activation: bool,
}

/// Key kích hoạt vừa cấp: chỉ trả về một lần để quản trị viên gửi cho người dùng.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Activation {
    pub key: String,
    pub expires_at: String,
}

#[derive(Debug, Clone)]
pub struct AdminProduct {
    pub product: Product,
    /// `false`: chứng chỉ Worker chưa phủ quyền của sản phẩm, vé sẽ thiếu các quyền đó.
    pub in_worker_scope: bool,
}

/// Một lần gọi API quản trị bằng vé phiên. Mã lỗi Worker → `PortalError`.
async fn call(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> AppResult<Value> {
    let ticket = load_session(pool).await?.ok_or(PortalError::SignedOut)?;
    let (status, body) = http.admin_json(method, path, &ticket, body).await?;
    let code = body.get("code").and_then(Value::as_str).unwrap_or("");
    let err = match status {
        200 | 201 => return Ok(body),
        401 => PortalError::SignedOut,
        403 if code == "ACCOUNT_BLOCKED" => PortalError::AccountBlocked,
        403 => PortalError::Forbidden,
        // Danh sách luôn có ở Worker CR-039; 404/405 khi đọc nghĩa là Worker cũ chưa deploy.
        404 | 405 if method == "GET" => PortalError::ServerOutdated,
        400 | 404 | 405 => PortalError::BadRequest,
        _ => PortalError::NetworkUnavailable,
    };
    Err(err.into())
}

fn field<T: serde::de::DeserializeOwned>(body: &Value, name: &str) -> AppResult<T> {
    body.get(name)
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .ok_or_else(|| PortalError::DocumentInvalid(format!("thiếu {name}")).into())
}

/// Path segment: id tài khoản/sản phẩm chỉ gồm ký tự an toàn, không để chèn `/` hay `?`.
fn segment(id: &str) -> AppResult<&str> {
    let ok = !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if ok {
        Ok(id)
    } else {
        Err(PortalError::BadRequest.into())
    }
}

pub async fn list_accounts(
    pool: &SqlitePool,
    http: &impl PortalHttp,
) -> AppResult<Vec<AdminAccount>> {
    let body = call(pool, http, "GET", "/v1/admin/accounts", None).await?;
    field(&body, "accounts")
}

/// Tạo tài khoản. Không có mật khẩu → Worker cấp key kích hoạt (trả về ở đây).
pub async fn create_account(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    id: &str,
    display_name: &str,
    password: Option<&str>,
    permissions: &[String],
) -> AppResult<Option<Activation>> {
    let mut req = json!({ "id": id, "displayName": display_name, "permissions": permissions });
    if let Some(p) = password {
        req["password"] = json!(p);
    }
    let body = call(pool, http, "POST", "/v1/admin/accounts", Some(req)).await?;
    audit(
        pool,
        "portal.admin",
        "user",
        id,
        "success",
        json!({ "action": "account.create" }),
    )
    .await;
    Ok(body
        .get("activation")
        .and_then(|a| serde_json::from_value(a.clone()).ok()))
}

/// Đổi trạng thái / quyền / mật khẩu. `change` theo `PATCH /v1/admin/accounts/{id}`.
pub async fn update_account(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    id: &str,
    change: Value,
) -> AppResult<()> {
    let path = format!("/v1/admin/accounts/{}", segment(id)?);
    call(pool, http, "PATCH", &path, Some(change)).await?;
    audit(
        pool,
        "portal.admin",
        "user",
        id,
        "success",
        json!({ "action": "account.update" }),
    )
    .await;
    Ok(())
}

/// Key kích hoạt mới (lần đầu hoặc quên mật khẩu); thay key cũ chưa dùng.
pub async fn new_activation_key(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    id: &str,
) -> AppResult<Activation> {
    let path = format!("/v1/admin/accounts/{}/activation-key", segment(id)?);
    let body = call(pool, http, "POST", &path, None).await?;
    audit(
        pool,
        "portal.admin",
        "user",
        id,
        "success",
        json!({ "action": "account.activation_key" }),
    )
    .await;
    field(&body, "activation")
}

pub async fn list_products(
    pool: &SqlitePool,
    http: &impl PortalHttp,
) -> AppResult<Vec<AdminProduct>> {
    let body = call(pool, http, "GET", "/v1/admin/products", None).await?;
    let items: Vec<Value> = field(&body, "products")?;
    items
        .into_iter()
        .map(|mut v| {
            let in_worker_scope = v
                .as_object_mut()
                .and_then(|o| o.remove("inWorkerScope"))
                .and_then(|s| s.as_bool())
                .unwrap_or(false);
            let product = serde_json::from_value(v)
                .map_err(|_| PortalError::DocumentInvalid("sản phẩm".into()))?;
            Ok(AdminProduct {
                product,
                in_worker_scope,
            })
        })
        .collect()
}

/// Thêm (`create`) hoặc sửa sản phẩm; `new_key`: gửi khóa phát hành mới trong `product`.
pub async fn save_product(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    product: &Product,
    create: bool,
    new_key: bool,
) -> AppResult<()> {
    let mut v = serde_json::to_value(product).map_err(|e| AppError::Config(e.to_string()))?;
    if !create && !new_key {
        // Không gửi lại khóa cũ: Worker ghi audit mỗi lần trường này có mặt.
        v.as_object_mut().map(|o| o.remove("releaseKey"));
    }
    let (method, path) = if create {
        ("POST", "/v1/admin/products".to_owned())
    } else {
        // `id` không đổi được; PATCH từ chối trường lạ.
        v.as_object_mut().map(|o| o.remove("id"));
        (
            "PATCH",
            format!("/v1/admin/products/{}", segment(product.id.as_str())?),
        )
    };
    call(pool, http, method, &path, Some(v)).await?;
    let action = if create {
        "product.create"
    } else {
        "product.update"
    };
    audit(
        pool,
        "portal.admin",
        "user",
        product.id.as_str(),
        "success",
        json!({ "action": action, "releaseKey": URL_SAFE_NO_PAD.encode(product.release_key) }),
    )
    .await;
    Ok(())
}

/// Tạo cặp khóa phát hành Ed25519 trên máy này. Khóa riêng (seed base64url, cùng dạng với
/// `keytool gen-key`) ghi vào tệp mới trong `dir`; chỉ khóa công khai rời máy.
/// shortcut: tệp khóa riêng không mã hóa, chủ sở hữu tự chép ra USB/két; nâng cấp ở PSH-105.
pub fn generate_release_key(dir: &Path, product_id: &str) -> AppResult<([u8; 32], PathBuf)> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed)
        .map_err(|_| AppError::Config("không lấy được số ngẫu nhiên".into()))?;
    let public = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    std::fs::create_dir_all(dir)?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let path = dir.join(format!("{}-release-{stamp}.key", segment(product_id)?));
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(URL_SAFE_NO_PAD.encode(seed).as_bytes())?;
    file.sync_all()?;
    Ok((public, path))
}

#[cfg(test)]
mod tests;

/// Một quyền chọn được khi tạo/sửa tài khoản, lấy từ danh mục ký.
#[derive(Debug, Clone, PartialEq)]
pub struct PermChoice {
    /// `product:code`.
    pub permission: String,
    /// "Sổ Cái — Đọc".
    pub label: String,
}

/// Vai trò mẫu của sản phẩm: bấm để chọn sẵn một nhóm quyền.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleChoice {
    pub label: String,
    pub permissions: Vec<String>,
}

/// Quyền và vai trò mẫu từ danh mục đã lưu. `owner` thêm các quyền `portal:*` (chỉ owner cấp được).
pub async fn permission_choices(
    pool: &SqlitePool,
    root: &ed25519_dalek::VerifyingKey,
    owner: bool,
) -> AppResult<(Vec<PermChoice>, Vec<RoleChoice>)> {
    let mut perms = Vec::new();
    let mut roles = Vec::new();
    if owner {
        for (code, label) in [
            ("portal:admin", "Hub — Quản lý tài khoản"),
            ("portal:products", "Hub — Quản lý sản phẩm"),
        ] {
            perms.push(PermChoice {
                permission: code.into(),
                label: label.into(),
            });
        }
    }
    if let Some(catalog) = super::load_catalog(pool, root).await? {
        // Hub không cấp quyền dùng: ai cũng có nó.
        for p in catalog.products.into_iter().filter(|p| !super::is_hub(p)) {
            for info in &p.permissions {
                perms.push(PermChoice {
                    permission: format!("{}:{}", p.id, info.code),
                    label: format!("{} — {}", p.display_name, info.label),
                });
            }
            for (name, codes) in &p.role_templates {
                roles.push(RoleChoice {
                    label: format!("{}: {name}", p.display_name),
                    permissions: codes.iter().map(|c| format!("{}:{c}", p.id)).collect(),
                });
            }
        }
    }
    Ok((perms, roles))
}

/// Dòng "code = Nhãn" → quyền của sản phẩm. Dòng trống bỏ qua.
pub fn parse_permissions(text: &str) -> AppResult<Vec<license_format::PermissionInfo>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (code, label) = l.split_once('=').ok_or(PortalError::BadRequest)?;
            Ok(license_format::PermissionInfo {
                code: code.trim().into(),
                label: label.trim().into(),
            })
        })
        .collect()
}

/// Dòng "Tên vai trò: code1, code2" → vai trò mẫu.
pub fn parse_roles(text: &str) -> AppResult<std::collections::BTreeMap<String, Vec<String>>> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (name, codes) = l.split_once(':').ok_or(PortalError::BadRequest)?;
            let codes = codes
                .split(',')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(String::from)
                .collect();
            Ok((name.trim().to_owned(), codes))
        })
        .collect()
}

/// Ngược lại của `parse_permissions` / `parse_roles`, để điền form sửa.
pub fn permissions_text(p: &Product) -> String {
    p.permissions
        .iter()
        .map(|i| format!("{} = {}", i.code, i.label))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn roles_text(p: &Product) -> String {
    p.role_templates
        .iter()
        .map(|(n, c)| format!("{n}: {}", c.join(", ")))
        .collect::<Vec<_>>()
        .join("\n")
}
