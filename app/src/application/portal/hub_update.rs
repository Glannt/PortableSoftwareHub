//! Hub tự cập nhật (ADR-0012). Hub là một mục trong danh mục ký, nên bản mới đi qua đúng các bước
//! kiểm của app khác (khóa phát hành, SHA-256, Authenticode); khác ở chỗ bộ cài chạy tách rời và
//! chờ Hub tự thoát. Module này không bao giờ tự thoát Hub: việc đó của lớp giao diện.
use super::{
    audit,
    install::{check_signature, download_checked, fetch_manifest, real_path, AppHost, Latest},
    load_catalog,
};
use crate::{
    domain::update::InstallerKind,
    error::{AppError, AppResult, PortalError},
    infrastructure::{portal_http::PortalHttp, security::silent_argv},
};
use ed25519_dalek::VerifyingKey;
use license_format::{Asset, Catalog, Manifest, Product};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{collections::HashMap, path::Path};

/// Id của Hub trong danh mục; app người dùng không bao giờ mang id này.
pub const HUB_PRODUCT_ID: &str = "portable-software-hub";
/// Tên khóa Uninstall do `installer/hub.nsi` ghi.
const HUB_UNINSTALL_NAME: &str = "PortableSoftwareHub";
pub(super) const CURRENT: &str = env!("CARGO_PKG_VERSION");
const STAGING_DIR: &str = "hub-update";

/// Bản Hub mới hơn bản đang chạy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubUpdate {
    pub version: String,
    /// Hub không chạy từ thư mục đã cài: không tự cập nhật được, chỉ mở trang tải.
    pub portable: bool,
}

pub(super) fn is_hub(product: &Product) -> bool {
    product.id.as_str() == HUB_PRODUCT_ID
}

/// `a.b.c` toàn chữ số; dạng khác → `None`.
fn parse_version(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| {
        let digits = part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse().ok()).flatten()
    });
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

/// Chống quay lui: manifest cũ vẫn có chữ ký hợp lệ, nên chỉ nhận bản mới hơn hẳn.
pub(super) fn is_newer(candidate: &str, current: &str) -> bool {
    parse_version(candidate)
        .zip(parse_version(current))
        .is_some_and(|(new, old)| new > old)
}

/// Bộ cài của Hub: đúng kênh và đúng tên tệp của phiên bản đó, không đoán theo hậu tố.
pub(super) fn hub_asset(manifest: &Manifest) -> Option<&Asset> {
    let name = format!("{HUB_PRODUCT_ID}_{}_x64-setup.exe", manifest.version);
    manifest
        .assets
        .iter()
        .find(|a| manifest.channel == "stable" && a.name == name)
}

/// Hub đang chạy từ chính thư mục mà bộ cài đã ghi.
fn is_installed_copy(host: &impl AppHost) -> bool {
    let installed = host.installed_app(HUB_UNINSTALL_NAME).and_then(|a| a.exe);
    let folder = |exe: &Path| exe.parent().map(real_path);
    installed
        .zip(host.current_exe())
        .is_some_and(|(installed, running)| folder(&installed) == folder(&running))
}

/// Bản mới để báo cho người dùng; chỉ xét khi Hub còn trong danh mục hiện tại.
pub(super) fn available(
    catalog: &Catalog,
    latest: &HashMap<String, Latest>,
    host: &impl AppHost,
) -> Option<HubUpdate> {
    catalog.products.iter().find(|p| is_hub(p))?;
    let newest = latest
        .get(HUB_PRODUCT_ID)
        .filter(|l| l.has_asset && is_newer(&l.version, CURRENT))?;
    Some(HubUpdate {
        version: newest.version.clone(),
        portable: !is_installed_copy(host),
    })
}

/// Xóa bộ cài Hub đã tải lần trước; lỗi (bộ cài còn đang chạy) thì để lần sau.
pub async fn clean_hub_staging(staging_root: &Path) {
    let _ = tokio::fs::remove_dir_all(staging_root.join(STAGING_DIR)).await;
}

/// Tải, kiểm và chạy bộ cài Hub. `Ok` nghĩa là bộ cài đang chờ: người gọi phải thoát Hub.
/// Không cần phiên: chuông thông báo có cả ở màn hình đăng nhập.
pub async fn update_hub(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    host: &impl AppHost,
    root: &VerifyingKey,
    staging_root: &Path,
) -> AppResult<()> {
    let mut meta = json!({ "from": CURRENT });
    let result = update_inner(pool, http, host, root, staging_root, &mut meta).await;
    let status = match &result {
        Ok(()) => "success",
        Err(e) => {
            meta["code"] = json!(e.code());
            "failure"
        }
    };
    audit(
        pool,
        "portal.hub_update",
        "user",
        HUB_PRODUCT_ID,
        status,
        meta,
    )
    .await;
    result
}

async fn update_inner(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    host: &impl AppHost,
    root: &VerifyingKey,
    staging_root: &Path,
    meta: &mut Value,
) -> AppResult<()> {
    let product = load_catalog(pool, root)
        .await?
        .and_then(|c| c.products.into_iter().find(is_hub))
        .ok_or_else(|| AppError::NotFound("Danh mục không có Hub.".into()))?;
    if !is_installed_copy(host) {
        return Err(PortalError::HubUpdateFailed.into());
    }
    let manifest = fetch_manifest(http, &product).await?;
    meta["to"] = json!(manifest.version);
    // Kiểm lại: manifest có thể đã đổi từ lúc báo cho người dùng.
    let asset = hub_asset(&manifest)
        .filter(|_| is_newer(&manifest.version, CURRENT))
        .ok_or_else(|| PortalError::DocumentInvalid("không phải bản Hub mới hơn".into()))?;
    clean_hub_staging(staging_root).await;
    let bytes = download_checked(http, asset, meta).await?;
    let dir = staging_root.join(STAGING_DIR);
    let staged = dir.join(&asset.name);
    tokio::fs::create_dir_all(&dir).await?;
    tokio::fs::write(&staged, &bytes).await?;
    if let Err(e) = check_signature(host, &staged, meta).await {
        clean_hub_staging(staging_root).await;
        return Err(e);
    }
    let mut argv = silent_argv(InstallerKind::Nsis, &staged.to_string_lossy());
    argv.push("/RELAUNCH".into());
    host.run_detached(argv).await
}

#[cfg(test)]
mod tests;
