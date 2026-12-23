//! Cài/cập nhật và mở app first-party từ manifest đã ký (PSH-101, ADR-0010).
//! Bộ cài chỉ chạy khi: manifest qua `verify_manifest` với khóa phát hành trong danh mục,
//! SHA-256 tệp tải về khớp manifest, Authenticode không hỏng. Argv cố định (`/S`), không shell;
//! cài mới thêm thư mục đích do Hub tính (`/D=`), manifest không cho switch hay đường dẫn.
use super::{
    audit, deliver_tickets,
    hub_update::{hub_asset, is_hub},
    invalid, is_device_name, load_catalog, load_session,
};
use crate::{
    application::provider,
    config::ProviderConfig,
    domain::{ids::new_id, update::InstallerKind},
    error::{AppError, AppResult, PortalError},
    infrastructure::{
        portal_http::PortalHttp,
        provider::process::ProcessRequest,
        security::{
            hash_matches, parse_authenticode_output, sha256_hex, signature_allowed,
            signature_probe_request, silent_argv,
        },
    },
    view_model::fold,
};
use chrono::{DateTime, Utc};
use ed25519_dalek::VerifyingKey;
use license_format::{
    verify_manifest, verify_ticket_any_product, Asset, Catalog, Manifest, Product,
};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc, Mutex},
    time::Duration,
};

const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_INSTALLER_BYTES: usize = 512 * 1024 * 1024;
/// Timeout tải bộ cài (client tài liệu); Worker vẫn dùng `DOC_TIMEOUT`.
pub const INSTALL_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const VERIFY_TIMEOUT_MS: u64 = 30_000;
const INSTALL_TIMEOUT_MS: u64 = 600_000;
/// Bộ cài Hub thoát trong khoảng này là hỏng: đúng ra nó còn chờ Hub đóng.
const DETACHED_GRACE: Duration = Duration::from_secs(1);
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledApp {
    pub version: String,
    pub exe: Option<PathBuf>,
    /// Bộ gỡ NSIS (`UninstallString`); chạy với `/S`.
    pub uninstaller: Option<PathBuf>,
}

impl InstalledApp {
    /// App còn trên đĩa thật. Khóa Uninstall mà tệp chạy đã mất (thư mục bị xóa tay, cài hỏng) thì coi là
    /// chưa cài. Khóa không ghi `DisplayIcon` thì xét theo bộ gỡ, để không cài chồng một bản khác.
    pub fn is_present(&self) -> bool {
        self.exe
            .as_ref()
            .or(self.uninstaller.as_ref())
            .is_some_and(|file| file.is_file())
    }
}

/// Bản mới nhất theo manifest đã kiểm. Chỉ giữ trong bộ nhớ: mở PSH khi mất mạng thì chưa có,
/// lần làm mới kế tiếp điền lại; danh mục và app đã cài vẫn hiện.
#[derive(Debug, Clone)]
pub struct Latest {
    pub version: String,
    pub has_asset: bool,
}
pub type LatestCache = Arc<Mutex<HashMap<String, Latest>>>;

/// Cổng tới Windows (registry, Authenticode, chạy tiến trình); test thay bằng bản giả.
pub trait AppHost: Send + Sync {
    /// Khóa Uninstall của app, kể cả khi tệp đã mất (xem `InstalledApp::is_present`).
    fn installed_app(&self, display_name: &str) -> Option<InstalledApp>;
    /// Trạng thái Authenticode theo `parse_authenticode_output`.
    fn signature(&self, file: &Path) -> impl Future<Output = AppResult<&'static str>> + Send;
    /// Chạy bộ cài (hoặc bộ gỡ), chờ xong; trả exit code. `install_dir`: thư mục cài mới.
    fn run_installer(
        &self,
        argv: Vec<String>,
        install_dir: Option<PathBuf>,
    ) -> impl Future<Output = AppResult<i64>> + Send;
    /// Chạy bộ cài tách rời, sống tiếp sau khi Hub thoát. Lỗi nếu không chạy được hoặc thoát ngay.
    fn run_detached(&self, argv: Vec<String>) -> impl Future<Output = AppResult<()>> + Send;
    /// Tệp chạy của chính Hub.
    fn current_exe(&self) -> Option<PathBuf>;
    /// Mở app (không đối số, không shell, không chờ).
    fn launch(&self, exe: &Path) -> AppResult<()>;
}

/// Bản thật: lệnh đi qua `provider::run_cli` (allowlist, timeout, audit).
pub struct WindowsHost {
    pub pool: SqlitePool,
    pub config: ProviderConfig,
}

impl WindowsHost {
    async fn run(&self, request: ProcessRequest) -> AppResult<i64> {
        let mut config = self.config.clone();
        if !config.allowlist.contains(&request.executable) {
            config.allowlist.push(request.executable.clone());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let out = provider::run_cli(&self.pool, &config, request, false, &cancel).await?;
        Ok(out.exit_code.unwrap_or(-1))
    }
}

impl AppHost for WindowsHost {
    fn installed_app(&self, display_name: &str) -> Option<InstalledApp> {
        installed_app(UNINSTALL_KEY, display_name)
    }

    async fn signature(&self, file: &Path) -> AppResult<&'static str> {
        let mut config = self.config.clone();
        if !config.allowlist.iter().any(|e| e == "powershell.exe") {
            config.allowlist.push("powershell.exe".into());
        }
        let probe = signature_probe_request(&file.to_string_lossy(), VERIFY_TIMEOUT_MS);
        let cancel = Arc::new(AtomicBool::new(false));
        let out = provider::run_cli(&self.pool, &config, probe, false, &cancel).await?;
        Ok(parse_authenticode_output(&out.stdout))
    }

    async fn run_installer(
        &self,
        argv: Vec<String>,
        install_dir: Option<PathBuf>,
    ) -> AppResult<i64> {
        let (executable, args) = argv
            .split_first()
            .ok_or_else(|| AppError::Validation("argv rỗng".into()))?;
        self.run(ProcessRequest {
            executable: executable.clone(),
            args: args.to_vec(),
            working_directory: None,
            timeout_ms: INSTALL_TIMEOUT_MS,
            requires_elevation: false,
            nsis_install_dir: install_dir,
        })
        .await
    }

    /// Không qua `run_cli`: lệnh ở đó bị giết khi Hub thoát.
    async fn run_detached(&self, argv: Vec<String>) -> AppResult<()> {
        let (executable, args) = argv
            .split_first()
            .ok_or_else(|| AppError::Validation("argv rỗng".into()))?;
        let mut child = std::process::Command::new(executable)
            .args(args)
            .spawn()
            .map_err(|error| {
                tracing::warn!(%error, "hub setup did not start");
                PortalError::HubUpdateFailed
            })?;
        tokio::time::sleep(DETACHED_GRACE).await;
        match child.try_wait()? {
            None => Ok(()),
            Some(status) => {
                tracing::warn!(%status, "hub setup exited at once");
                Err(PortalError::HubUpdateFailed.into())
            }
        }
    }

    fn current_exe(&self) -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    fn launch(&self, exe: &Path) -> AppResult<()> {
        std::process::Command::new(exe).spawn()?;
        Ok(())
    }
}

/// Đọc `HKCU\<base>\<displayName>`: `DisplayVersion` là bản đã cài, `DisplayIcon` là tệp chạy,
/// `UninstallString` là bộ gỡ.
/// Không có khóa trùng tên thì tìm khóa có tên hoặc `DisplayName` giống khi bỏ dấu, không phân biệt
/// hoa thường: bộ cài NSIS ghi `So Cai` dù danh mục ghi `Sổ Cái`. Không thấy → `None` (chưa cài).
pub fn installed_app(base: &str, display_name: &str) -> Option<InstalledApp> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    if display_name.is_empty() || display_name.contains(['\\', '/']) {
        return None;
    }
    let parent = RegKey::predef(HKEY_CURRENT_USER).open_subkey(base).ok()?;
    let key = parent.open_subkey(display_name).ok().or_else(|| {
        let wanted = fold(display_name);
        parent
            .enum_keys()
            .filter_map(Result::ok)
            .filter_map(|name| parent.open_subkey(&name).ok().map(|k| (name, k)))
            .find(|(name, k)| {
                fold(name) == wanted
                    || k.get_value::<String, _>("DisplayName")
                        .is_ok_and(|shown| fold(&shown) == wanted)
            })
            .map(|(_, k)| k)
    })?;
    Some(InstalledApp {
        version: key.get_value("DisplayVersion").unwrap_or_default(),
        exe: key
            .get_value::<String, _>("DisplayIcon")
            .ok()
            .and_then(|raw| exe_from_display_icon(&raw)),
        uninstaller: key
            .get_value::<String, _>("UninstallString")
            .ok()
            .and_then(|raw| exe_from_command(&raw)),
    })
}

/// `"C:\…\app.exe",0` → `C:\…\app.exe` (bỏ hậu tố chỉ số icon và dấu nháy).
pub fn exe_from_display_icon(raw: &str) -> Option<PathBuf> {
    let mut s = raw.trim();
    if let Some((head, index)) = s.rsplit_once(',') {
        let index = index.trim().trim_start_matches('-');
        if !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
            s = head.trim();
        }
    }
    let s = s.trim_matches('"').trim();
    (!s.is_empty()).then(|| PathBuf::from(s))
}

/// `"C:\…\uninstall.exe" /x` → `C:\…\uninstall.exe`: tệp chạy của một dòng lệnh, bỏ đối số.
/// Không có dấu nháy thì cả chuỗi là đường dẫn (đường dẫn có dấu cách vẫn đúng).
pub fn exe_from_command(raw: &str) -> Option<PathBuf> {
    let s = raw.trim();
    let path = match s.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default(),
        None => s,
    }
    .trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Tải manifest từ URL trong danh mục đã ký và kiểm bằng khóa phát hành của sản phẩm.
pub async fn fetch_manifest(
    http: &impl PortalHttp,
    product: &Product,
) -> Result<Manifest, PortalError> {
    if !product.manifest_url.starts_with("https://") {
        return Err(PortalError::DocumentInvalid(
            "manifest không dùng https".into(),
        ));
    }
    let bytes = http
        .get_bytes(&product.manifest_url, MAX_MANIFEST_BYTES)
        .await?;
    verify_manifest(&bytes, product).map_err(invalid)
}

/// Bộ cài NSIS: tài sản đầu tiên tên kết thúc `-setup.exe`.
pub fn pick_asset(manifest: &Manifest) -> Option<&Asset> {
    manifest
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
}

/// Tải manifest của mọi sản phẩm trong danh mục đã lưu; lỗi một sản phẩm thì giữ giá trị cũ.
pub async fn refresh_latest(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    root: &VerifyingKey,
    cache: &LatestCache,
) -> AppResult<()> {
    let Some(catalog) = load_catalog(pool, root).await? else {
        return Ok(());
    };
    for product in &catalog.products {
        match fetch_manifest(http, product).await {
            Ok(m) => {
                let asset = if is_hub(product) {
                    hub_asset(&m)
                } else {
                    pick_asset(&m)
                };
                let latest = Latest {
                    has_asset: asset.is_some(),
                    version: m.version,
                };
                cache
                    .lock()
                    .expect("latest cache poisoned")
                    .insert(product.id.to_string(), latest);
            }
            Err(e) => {
                tracing::warn!(product = %product.id, code = e.code(), "portal manifest fetch failed");
            }
        }
    }
    Ok(())
}

/// Sản phẩm cài/mở/gỡ được theo id. Hub không nằm trong số này: nó có đường cập nhật riêng.
async fn find_product(
    pool: &SqlitePool,
    root: &VerifyingKey,
    product_id: &str,
) -> AppResult<(Catalog, Product)> {
    let catalog = load_catalog(pool, root)
        .await?
        .ok_or_else(|| AppError::NotFound("Chưa có danh mục sản phẩm.".into()))?;
    let product = catalog
        .products
        .iter()
        .find(|p| p.id.to_string() == product_id && !is_hub(p))
        .cloned()
        .ok_or_else(|| AppError::NotFound(format!("Không có sản phẩm `{product_id}`.")))?;
    Ok((catalog, product))
}

/// Cài mới hoặc cập nhật lên bản trong manifest, rồi giao vé cho sản phẩm đó.
/// So sánh phiên bản: chuỗi khác là "có bản khác" (chống quay lui chưa quyết, ADR-015 §5.3).
#[allow(clippy::too_many_arguments)]
pub async fn install(
    pool: &SqlitePool,
    http: &impl PortalHttp,
    host: &impl AppHost,
    root: &VerifyingKey,
    product_id: &str,
    apps_root: &Path,
    staging_root: &Path,
    appdata: &Path,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let ticket = load_session(pool).await?.ok_or(PortalError::SignedOut)?;
    let verified = verify_ticket_any_product(&ticket, root, now)
        .ok()
        .filter(|t| !t.expired)
        .ok_or(PortalError::SignedOut)?;
    let (catalog, product) = find_product(pool, root, product_id).await?;
    if !verified.permissions.iter().any(|x| x.product == product.id) {
        return Err(AppError::Validation(
            "Tài khoản không có quyền dùng sản phẩm này.".into(),
        ));
    }
    let from = host
        .installed_app(&product.display_name)
        .filter(InstalledApp::is_present)
        .map(|a| a.version);
    let mut meta = json!({ "product": product_id, "from": from });
    let result = install_inner(http, host, &product, apps_root, staging_root, &mut meta).await;
    if result.is_ok() {
        let single = Catalog {
            issued_at: catalog.issued_at,
            products: vec![product.clone()],
        };
        let report =
            deliver_tickets(&ticket, &verified.permissions, &single, appdata, |_| true).await;
        meta["delivered"] = json!(!report.delivered.is_empty());
    }
    let status = match &result {
        Ok(()) => "success",
        Err(e) => {
            meta["code"] = json!(e.code());
            "failure"
        }
    };
    audit(pool, "portal.install", "user", product_id, status, meta).await;
    result
}

async fn install_inner(
    http: &impl PortalHttp,
    host: &impl AppHost,
    product: &Product,
    apps_root: &Path,
    staging_root: &Path,
    meta: &mut Value,
) -> AppResult<()> {
    let manifest = fetch_manifest(http, product).await?;
    meta["to"] = json!(manifest.version);
    let installed = host
        .installed_app(&product.display_name)
        .filter(InstalledApp::is_present);
    if installed
        .as_ref()
        .is_some_and(|a| a.version == manifest.version)
    {
        return Ok(());
    }
    let asset = pick_asset(&manifest)
        .ok_or_else(|| AppError::Validation("Chưa có bộ cài cho Windows.".into()))?;
    // Cập nhật thì không chỉ định thư mục: bộ cài giữ nguyên chỗ đã cài.
    let install_dir = match installed {
        Some(_) => None,
        None => Some(new_install_dir(apps_root, &product.display_name).await?),
    };
    let bytes = download_checked(http, asset, meta).await?;
    let dir = staging_root.join("portal").join(new_id());
    let staged = dir.join("installer-setup.exe");
    tokio::fs::create_dir_all(&dir).await?;
    let result = async {
        tokio::fs::write(&staged, &bytes).await?;
        run_verified(host, &staged, install_dir.clone(), meta).await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    result?;
    // NSIS chạy im lặng thoát 0 và vẫn ghi khóa dù không chép được tệp: phải thấy tệp chạy đúng chỗ.
    let done = host
        .installed_app(&product.display_name)
        .filter(|a| a.version == manifest.version)
        .and_then(|a| a.exe)
        .filter(|exe| exe.is_file())
        .is_some_and(|exe| install_dir.is_none_or(|dir| is_under(&exe, &dir)));
    if !done {
        return Err(PortalError::InstallFailed.into());
    }
    Ok(())
}

/// Tải bộ cài và kiểm SHA-256. Người gọi ghi đĩa sau: tệp lệch không bao giờ nằm trong staging.
pub(super) async fn download_checked(
    http: &impl PortalHttp,
    asset: &Asset,
    meta: &mut Value,
) -> AppResult<Vec<u8>> {
    let bytes = http.get_bytes(&asset.url, MAX_INSTALLER_BYTES).await?;
    let actual = sha256_hex(&bytes);
    meta["sha256"] = json!(actual);
    if !hash_matches(&actual, &asset.sha256) {
        return Err(PortalError::DocumentInvalid("bộ cài không khớp SHA-256".into()).into());
    }
    Ok(bytes)
}

/// Đường dẫn để so sánh: không phân biệt hoa thường, tên ngắn 8.3 hay junction.
pub(super) fn real_path(path: &Path) -> PathBuf {
    let path = path.canonicalize().unwrap_or_else(|_| path.into());
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

/// `file` nằm trong `dir` (so theo `real_path`).
fn is_under(file: &Path, dir: &Path) -> bool {
    real_path(file).starts_with(real_path(dir))
}

/// Tên thư mục của app trong `Apps`: tên hiển thị bỏ các ký tự Windows không cho dùng.
fn app_folder_name(display_name: &str) -> AppResult<String> {
    let kept: String = display_name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .collect();
    let name = kept.trim_start().trim_end_matches([' ', '.']);
    if name.is_empty() || is_device_name(name) {
        return Err(
            PortalError::DocumentInvalid("tên sản phẩm không đặt tên thư mục được".into()).into(),
        );
    }
    Ok(name.into())
}

/// Bộ cài NSIS nhận được đường dẫn này qua `/D=`.
pub fn nsis_can_use(dir: &Path) -> bool {
    // `?` chặn dạng `\\?\`: NSIS không hiểu.
    let bad = |c: char| c.is_control() || matches!(c, '"' | '?');
    dir.is_absolute() && !dir.to_string_lossy().contains(bad)
}

/// `<apps_root>\<tên app>` cho bản cài mới; thư mục gốc không dùng được thì báo lỗi, không đổi sang ổ C.
async fn new_install_dir(apps_root: &Path, display_name: &str) -> AppResult<PathBuf> {
    let name = app_folder_name(display_name)?;
    if !nsis_can_use(apps_root) {
        return Err(PortalError::AppsDirUnusable.into());
    }
    // Thử bằng một thư mục con vì bộ cài cũng tạo thư mục con (gốc ổ C cho tạo thư mục, cấm tạo tệp).
    let probe = async {
        let root = std::path::absolute(apps_root)?;
        tokio::fs::create_dir_all(&root).await?;
        let probe = root.join(new_id());
        tokio::fs::create_dir(&probe).await?;
        tokio::fs::remove_dir(&probe).await?;
        Ok::<_, std::io::Error>(root)
    };
    match probe.await {
        Ok(root) => {
            let dir = root.join(name);
            // Có sẵn mà không phải thư mục (tệp, liên kết hỏng): NSIS sẽ lặng lẽ cài sang ổ C.
            if dir.symlink_metadata().is_ok() && !dir.is_dir() {
                return Err(PortalError::AppsDirUnusable.into());
            }
            Ok(dir)
        }
        Err(e) => {
            tracing::warn!(error = %e, "apps folder is not writable");
            Err(PortalError::AppsDirUnusable.into())
        }
    }
}

/// Chặn bộ cài có chữ ký Authenticode hỏng.
pub(super) async fn check_signature(
    host: &impl AppHost,
    staged: &Path,
    meta: &mut Value,
) -> AppResult<()> {
    let signature = host.signature(staged).await?;
    meta["signature"] = json!(signature);
    // Tài sản từ manifest đã kiểm khóa phát hành: `unsigned` được, chữ ký hỏng thì chặn.
    if !signature_allowed(signature, true) {
        return Err(
            PortalError::DocumentInvalid("chữ ký số của bộ cài không hợp lệ".into()).into(),
        );
    }
    Ok(())
}

async fn run_verified(
    host: &impl AppHost,
    staged: &Path,
    install_dir: Option<PathBuf>,
    meta: &mut Value,
) -> AppResult<()> {
    check_signature(host, staged, meta).await?;
    let argv = silent_argv(InstallerKind::Nsis, &staged.to_string_lossy());
    if host.run_installer(argv, install_dir).await? != 0 {
        return Err(PortalError::InstallFailed.into());
    }
    Ok(())
}

/// Mở app đã cài; không cần phiên (mở được khi mất mạng hoặc đã đăng xuất PSH).
pub async fn open(
    pool: &SqlitePool,
    host: &impl AppHost,
    root: &VerifyingKey,
    product_id: &str,
) -> AppResult<()> {
    let (_, product) = find_product(pool, root, product_id).await?;
    let exe = host
        .installed_app(&product.display_name)
        .and_then(|a| a.exe)
        .filter(|e| e.is_file())
        .ok_or_else(|| AppError::NotFound("App chưa được cài.".into()))?;
    let result = host.launch(&exe);
    let (status, meta) = match &result {
        Ok(()) => ("success", json!({ "product": product_id })),
        Err(e) => (
            "failure",
            json!({ "product": product_id, "code": e.code() }),
        ),
    };
    audit(pool, "portal.open", "user", product_id, status, meta).await;
    result
}

/// Bộ gỡ NSIS báo xong trước khi gỡ hết (nó tự chép ra %TEMP% rồi chạy tiếp): chờ khóa registry mất.
const UNINSTALL_WAIT: Duration = Duration::from_secs(60);
const UNINSTALL_POLL: Duration = Duration::from_millis(500);

/// Gỡ app đã cài bằng bộ gỡ của chính nó (`/S`); không cần phiên. Xong khi khóa Uninstall mất.
pub async fn uninstall(
    pool: &SqlitePool,
    host: &impl AppHost,
    root: &VerifyingKey,
    product_id: &str,
) -> AppResult<()> {
    let (_, product) = find_product(pool, root, product_id).await?;
    let installed = host.installed_app(&product.display_name);
    let mut meta = json!({ "product": product_id, "from": installed.as_ref().map(|a| &a.version) });
    let result = async {
        let uninstaller = installed
            .and_then(|a| a.uninstaller)
            .filter(|e| e.is_file())
            .ok_or_else(|| AppError::NotFound("Không tìm thấy bộ gỡ của app.".into()))?;
        let argv = vec![uninstaller.to_string_lossy().into_owned(), "/S".into()];
        if host.run_installer(argv, None).await? != 0 {
            return Err(PortalError::UninstallFailed.into());
        }
        let deadline = tokio::time::Instant::now() + UNINSTALL_WAIT;
        while host.installed_app(&product.display_name).is_some() {
            if tokio::time::Instant::now() >= deadline {
                return Err(PortalError::UninstallFailed.into());
            }
            tokio::time::sleep(UNINSTALL_POLL).await;
        }
        Ok::<(), AppError>(())
    }
    .await;
    let status = match &result {
        Ok(()) => "success",
        Err(e) => {
            meta["code"] = json!(e.code());
            "failure"
        }
    };
    audit(pool, "portal.uninstall", "user", product_id, status, meta).await;
    result
}

#[cfg(test)]
pub(super) mod tests;
