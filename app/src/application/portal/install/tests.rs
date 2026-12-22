use super::*;
use crate::application::portal::view;
use ed25519_dalek::SigningKey;
use license_format::{
    issue_cert, issue_ticket, sign_catalog, sign_manifest, Account, IssuerCert, PermissionInfo,
    PermissionScope,
};
use std::collections::BTreeMap;
use uuid::Uuid;

const MANIFEST_URL: &str = "https://example.test/manifest.json";
const ASSET_URL: &str = "https://example.test/so-cai_1.2.0_x64-setup.exe";
pub const INSTALLER: &[u8] = b"fake installer bytes";

pub fn now() -> DateTime<Utc> {
    "2026-12-14T00:00:00Z".parse().unwrap()
}
pub fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
pub fn root() -> VerifyingKey {
    key(1).verifying_key()
}
pub fn cert() -> IssuerCert {
    let scope: Vec<PermissionScope> =
        vec!["portal:*".parse().unwrap(), "acc-soft:*".parse().unwrap()];
    issue_cert(
        "worker",
        &key(2).verifying_key(),
        scope,
        "2026-01-01T00:00:00Z".parse().unwrap(),
        None,
        &key(1),
    )
}
fn ticket(perms: &[&str]) -> String {
    issue_ticket(
        Uuid::from_u128(7),
        Account {
            id: "ann".into(),
            display_name: "Ann".into(),
        },
        perms.iter().map(|p| p.parse().unwrap()).collect(),
        now(),
        &cert(),
        &key(2),
    )
    .unwrap()
}
fn product(id: &str) -> Product {
    Product {
        id: id.parse().unwrap(),
        app_data_id: "com.accsoft.kiotviet-audit".into(),
        display_name: "Sổ Cái".into(),
        manifest_url: MANIFEST_URL.into(),
        release_key: key(3).verifying_key().to_bytes(),
        permissions: vec![PermissionInfo {
            code: "ledger.read".into(),
            label: "Đọc".into(),
        }],
        role_templates: BTreeMap::new(),
    }
}
fn manifest_json(product_id: &str, version: &str, asset_name: &str, sha: &str) -> Vec<u8> {
    let m = Manifest {
        product: product_id.parse().unwrap(),
        version: version.into(),
        channel: "stable".into(),
        assets: vec![Asset {
            name: asset_name.into(),
            url: ASSET_URL.into(),
            sha256: sha.into(),
            size: INSTALLER.len() as u64,
        }],
    };
    sign_manifest(&m, &key(3)).unwrap().into_bytes()
}
fn good_manifest() -> Vec<u8> {
    manifest_json(
        "acc-soft",
        "1.2.0",
        "so-cai_1.2.0_x64-setup.exe",
        &sha256_hex(INSTALLER),
    )
}

/// HTTP giả cho tài liệu: URL → bytes; mọi URL khác là lỗi test.
pub struct Docs(HashMap<&'static str, Vec<u8>>);
impl Docs {
    pub fn new(items: &[(&'static str, Vec<u8>)]) -> Self {
        Self(items.iter().cloned().collect())
    }
}
impl PortalHttp for Docs {
    async fn post_json(&self, _: &str, _: Value) -> Result<(u16, Value), PortalError> {
        panic!("unexpected post")
    }
    async fn get_worker(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        panic!("unexpected worker get")
    }
    async fn get_bytes(&self, url: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        Ok(self
            .0
            .get(url)
            .unwrap_or_else(|| panic!("unexpected get {url}"))
            .clone())
    }
}

#[derive(Default)]
pub struct Host {
    /// Khóa Uninstall của chính Hub và tệp Hub đang chạy.
    pub hub: Option<InstalledApp>,
    pub running: Option<PathBuf>,
    /// Bộ cài Hub không chạy được hoặc thoát ngay.
    pub setup_dies: bool,
    pub detached: Mutex<Vec<Vec<String>>>,
    installed: Mutex<Option<InstalledApp>>,
    /// Bản đã cài sau khi bộ cài chạy xong.
    after_install: Option<InstalledApp>,
    signature: &'static str,
    exit_code: i64,
    runs: Mutex<Vec<Vec<String>>>,
    /// `install_dir` của từng lần chạy, cùng thứ tự với `runs`.
    dirs: Mutex<Vec<Option<PathBuf>>>,
    launched: Mutex<Vec<PathBuf>>,
    /// Bộ cài bỏ qua `/D=` và cài vào đây (NSIS làm vậy khi không dùng được thư mục yêu cầu).
    lands_in: Option<PathBuf>,
    /// Bộ cài ghi khóa Uninstall và thoát 0 nhưng không chép được tệp.
    copies_nothing: bool,
    /// Bộ gỡ xóa khóa Uninstall (false: giả lập bộ gỡ không gỡ hết).
    uninstall_removes: bool,
}
impl Host {
    pub fn signed(signature: &'static str) -> Self {
        Self {
            signature,
            after_install: Some(InstalledApp {
                version: "1.2.0".into(),
                exe: None,
                ..Default::default()
            }),
            ..Self::default()
        }
    }
    pub fn runs(&self) -> Vec<Vec<String>> {
        self.runs.lock().unwrap().clone()
    }
}
impl AppHost for Host {
    fn installed_app(&self, display_name: &str) -> Option<InstalledApp> {
        if display_name == "PortableSoftwareHub" {
            return self.hub.clone();
        }
        assert_eq!(display_name, "Sổ Cái");
        self.installed.lock().unwrap().clone()
    }
    async fn signature(&self, file: &Path) -> AppResult<&'static str> {
        assert!(file.is_file(), "chỉ kiểm chữ ký trên tệp đã ghi");
        Ok(self.signature)
    }
    async fn run_installer(
        &self,
        argv: Vec<String>,
        install_dir: Option<PathBuf>,
    ) -> AppResult<i64> {
        self.dirs.lock().unwrap().push(install_dir.clone());
        let uninstaller = self
            .installed
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|a| a.uninstaller.clone());
        if uninstaller.is_some_and(|u| u.as_os_str() == argv[0].as_str()) {
            self.runs.lock().unwrap().push(argv);
            if self.exit_code == 0 && self.uninstall_removes {
                *self.installed.lock().unwrap() = None;
            }
            return Ok(self.exit_code);
        }
        assert_eq!(std::fs::read(&argv[0]).unwrap(), INSTALLER);
        self.runs.lock().unwrap().push(argv);
        if self.exit_code == 0 {
            let mut installed = self.installed.lock().unwrap();
            let previous = installed
                .take()
                .and_then(|a| a.exe)
                .and_then(|e| e.parent().map(Path::to_path_buf));
            let dir = self.lands_in.clone().or(install_dir).or(previous).unwrap();
            let exe = dir.join("so-cai.exe");
            if !self.copies_nothing {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&exe, b"").unwrap();
            }
            *installed = self.after_install.clone().map(|a| InstalledApp {
                exe: Some(exe),
                ..a
            });
        }
        Ok(self.exit_code)
    }
    async fn run_detached(&self, argv: Vec<String>) -> AppResult<()> {
        assert_eq!(std::fs::read(&argv[0]).unwrap(), INSTALLER);
        self.detached.lock().unwrap().push(argv);
        if self.setup_dies {
            return Err(PortalError::HubUpdateFailed.into());
        }
        Ok(())
    }
    fn current_exe(&self) -> Option<PathBuf> {
        self.running.clone()
    }
    fn launch(&self, exe: &Path) -> AppResult<()> {
        self.launched.lock().unwrap().push(exe.to_path_buf());
        Ok(())
    }
}

pub struct Env {
    pub pool: SqlitePool,
    dir: tempfile::TempDir,
}
impl Env {
    pub fn apps(&self) -> PathBuf {
        self.dir.path().join("Apps")
    }
    pub fn staging(&self) -> PathBuf {
        self.dir.path().join("staging")
    }
    pub fn appdata(&self) -> PathBuf {
        self.dir.path().join("appdata")
    }
    fn inbox_ticket(&self) -> PathBuf {
        self.appdata()
            .join("com.accsoft.kiotviet-audit")
            .join("licenses")
            .join("inbox")
            .join("psh-portal.key")
    }
    fn staging_is_empty(&self) -> bool {
        let portal = self.staging().join("portal");
        !portal.exists() || std::fs::read_dir(portal).unwrap().next().is_none()
    }
    async fn install(&self, docs: &Docs, host: &Host) -> AppResult<()> {
        self.install_into(docs, host, &self.apps()).await
    }
    async fn install_into(&self, docs: &Docs, host: &Host, apps: &Path) -> AppResult<()> {
        install(
            &self.pool,
            docs,
            host,
            &root(),
            "acc-soft",
            apps,
            &self.staging(),
            &self.appdata(),
            now(),
        )
        .await
    }
    async fn install_audit(&self) -> String {
        sqlx::query_scalar(
            "SELECT status || ' ' || metadata_json FROM audit_events \
             WHERE event_type = 'portal.install'",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

/// DB có phiên (vé có permission acc-soft khi `perms` không rỗng) và danh mục ký.
pub async fn env(perms: &[&str]) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::infrastructure::database::init_pool(&dir.path().join("t.db"))
        .await
        .unwrap();
    let catalog = Catalog {
        issued_at: now(),
        products: vec![product("acc-soft")],
    };
    let json = sign_catalog(&catalog, &cert(), &key(2)).unwrap();
    sqlx::query("INSERT INTO portal_catalog (id, json, fetched_at) VALUES (1, ?, 'x')")
        .bind(json)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO portal_session (id, ticket, account_id, received_at) VALUES (1, ?, 'ann', 'x')",
    )
    .bind(ticket(perms))
    .execute(&pool)
    .await
    .unwrap();
    Env { pool, dir }
}

fn code(e: impl Into<AppError>) -> &'static str {
    e.into().code()
}

#[tokio::test]
async fn manifest_of_another_product_is_rejected() {
    let docs = Docs::new(&[(
        MANIFEST_URL,
        manifest_json("other-app", "1.0.0", "x-setup.exe", &sha256_hex(INSTALLER)),
    )]);
    let err = fetch_manifest(&docs, &product("acc-soft"))
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");
}

#[tokio::test]
async fn manifest_signed_by_another_key_is_rejected() {
    let mut p = product("acc-soft");
    p.release_key = key(9).verifying_key().to_bytes();
    let docs = Docs::new(&[(MANIFEST_URL, good_manifest())]);
    let err = fetch_manifest(&docs, &p).await.unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");
}

#[tokio::test]
async fn plain_http_manifest_url_is_refused_without_fetching() {
    let mut p = product("acc-soft");
    p.manifest_url = "http://example.test/manifest.json".into();
    let err = fetch_manifest(&Docs::new(&[]), &p).await.unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");
}

#[test]
fn pick_asset_takes_the_nsis_installer_only() {
    let m = verify_manifest(&good_manifest(), &product("acc-soft")).unwrap();
    assert_eq!(pick_asset(&m).unwrap().name, "so-cai_1.2.0_x64-setup.exe");
    let none = manifest_json(
        "acc-soft",
        "1.2.0",
        "so-cai_1.2.0_x64.msi",
        &sha256_hex(b"x"),
    );
    let m = verify_manifest(&none, &product("acc-soft")).unwrap();
    assert!(pick_asset(&m).is_none());
}

#[tokio::test]
async fn unsigned_installer_with_matching_sha_installs_and_delivers_ticket() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let host = Host::signed("unsigned");
    e.install(&docs, &host).await.unwrap();

    let runs = host.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0][1..],
        ["/S".to_string()],
        "argv cố định, không lấy từ manifest"
    );
    assert_eq!(
        *host.dirs.lock().unwrap(),
        [Some(e.apps().join("Sổ Cái"))],
        "cài mới vào thư mục Apps của Hub"
    );
    let left = std::fs::read_dir(e.apps()).unwrap().count();
    assert_eq!(left, 1, "thử ghi không để lại gì ngoài thư mục app");
    assert!(e.staging_is_empty(), "staging được dọn sau khi cài");
    let delivered = std::fs::read_to_string(e.inbox_ticket()).unwrap();
    let audit = e.install_audit().await;
    assert!(audit.starts_with("success"));
    assert!(audit.contains(&sha256_hex(INSTALLER)) && audit.contains("unsigned"));
    assert!(audit.contains("\"to\":\"1.2.0\"") && audit.contains("\"from\":null"));
    assert!(!audit.contains(&delivered), "vé không vào audit");
}

#[tokio::test]
async fn update_keeps_the_previous_folder_even_when_apps_root_is_bad() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let host = Host::signed("unsigned");
    let app = installed_with_uninstaller(&e);
    *host.installed.lock().unwrap() = Some(InstalledApp {
        version: "1.1.0".into(),
        ..app
    });
    e.install_into(&docs, &host, Path::new("relative"))
        .await
        .unwrap();
    assert_eq!(*host.dirs.lock().unwrap(), [None]);
}

#[tokio::test]
async fn bad_apps_root_stops_a_new_install_before_downloading() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let file = e.dir.path().join("a-file");
    std::fs::write(&file, b"").unwrap();
    // Tên thư mục của app đã là một tệp.
    let blocked = e.dir.path().join("Blocked");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("Sổ Cái"), b"").unwrap();
    let missing_drive = ('A'..='Z')
        .map(|c| PathBuf::from(format!(r"{c}:\")))
        .find(|d| !d.exists())
        .unwrap();
    for apps in [
        PathBuf::from("relative"),
        PathBuf::from(r"\no-drive"),
        e.dir.path().join("quo\"te"),
        e.dir.path().join("line\nbreak"),
        PathBuf::from(format!(r"\\?\{}", e.dir.path().display())),
        missing_drive.join("Apps"),
        file.join("Apps"),
        blocked,
    ] {
        // Chỉ có manifest: chạm tới URL bộ cài là lỗi test.
        let docs = Docs::new(&[(MANIFEST_URL, good_manifest())]);
        let host = Host::signed("verified");
        let err = e.install_into(&docs, &host, &apps).await.unwrap_err();
        assert_eq!(err.code(), "PORTAL_APPS_DIR_UNUSABLE", "{apps:?}");
        assert!(host.runs().is_empty());
    }
}

#[tokio::test]
async fn install_fails_when_the_app_is_not_where_it_should_be() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let elsewhere = Host {
        lands_in: Some(e.dir.path().join("Apps khác").join("Sổ Cái")),
        ..Host::signed("verified")
    };
    let empty = Host {
        copies_nothing: true,
        ..Host::signed("verified")
    };
    let broken_update = Host {
        copies_nothing: true,
        ..Host::signed("verified")
    };
    let old = e.dir.path().join("old");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join("cu.exe"), b"").unwrap();
    *broken_update.installed.lock().unwrap() = Some(InstalledApp {
        version: "1.1.0".into(),
        exe: Some(old.join("cu.exe")),
        ..Default::default()
    });
    for (host, dir) in [
        (elsewhere, Some(e.apps().join("Sổ Cái"))),
        (empty, Some(e.apps().join("Sổ Cái"))),
        (broken_update, None),
    ] {
        let err = e.install(&docs, &host).await.unwrap_err();
        assert_eq!(err.code(), "PORTAL_INSTALL_FAILED");
        assert_eq!(*host.dirs.lock().unwrap(), [dir]);
        assert!(!e.inbox_ticket().exists());
    }
}

#[tokio::test]
async fn app_deleted_by_hand_can_be_installed_again() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let latest: LatestCache = Default::default();
    refresh_latest(&e.pool, &docs, &root(), &latest)
        .await
        .unwrap();
    let host = Host::signed("verified");
    // Khóa Uninstall còn đúng bản mới nhất, thư mục app đã bị xóa.
    *host.installed.lock().unwrap() = Some(InstalledApp {
        version: "1.2.0".into(),
        exe: Some(e.dir.path().join("gone").join("so-cai.exe")),
        uninstaller: Some(e.dir.path().join("gone").join("uninstall.exe")),
    });
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert!(p.can_install && !p.can_update && !p.can_open && !p.can_uninstall);
    assert_eq!(p.installed_version, None);

    e.install(&docs, &host).await.unwrap();
    assert_eq!(
        *host.dirs.lock().unwrap(),
        [Some(e.apps().join("Sổ Cái"))],
        "như cài mới"
    );
}

#[test]
fn entry_without_display_icon_is_present_while_its_uninstaller_exists() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("uninstall.exe");
    std::fs::write(&file, b"").unwrap();
    let entry = |exe: Option<PathBuf>, uninstaller: Option<PathBuf>| InstalledApp {
        version: "1.0.0".into(),
        exe,
        uninstaller,
    };
    let gone = dir.path().join("gone.exe");
    assert!(entry(None, Some(file.clone())).is_present());
    assert!(entry(Some(file.clone()), None).is_present());
    assert!(!entry(Some(gone.clone()), Some(file)).is_present());
    assert!(!entry(None, Some(gone)).is_present());
    assert!(!entry(None, None).is_present());
}

#[test]
fn is_under_ignores_case_and_follows_junctions() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("Thật");
    std::fs::create_dir(&real).unwrap();
    let exe = real.join("App.exe");
    std::fs::write(&exe, b"").unwrap();
    let link = dir.path().join("link");
    // Junction không cần quyền như symlink.
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .args([&link, &real])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");

    assert!(is_under(&exe, &link));
    assert!(is_under(&link.join("APP.EXE"), &real));
    assert!(is_under(
        Path::new(r"Z:\Không Có\A.exe"),
        Path::new(r"z:\không có")
    ));
    let sibling = dir.path().join("Thật 2");
    std::fs::create_dir(&sibling).unwrap();
    assert!(!is_under(&exe, &sibling));
    assert!(!is_under(&sibling.join("x.exe"), &real));
}

#[test]
fn app_folder_name_is_safe_for_windows() {
    for (name, folder) in [
        ("Sổ Cái", "Sổ Cái"),
        (r#"  A<b>:"c"/d\e|f?g*h. . "#, "Abcdefgh"),
        (r"..\..\Windows", "....Windows"),
        ("a\nb", "ab"),
    ] {
        assert_eq!(app_folder_name(name).unwrap(), folder);
    }
    for name in ["", "  ", ".", "..", r"..\..", "nul", "COM1.txt"] {
        let err = app_folder_name(name).unwrap_err();
        assert_eq!(err.code(), "PORTAL_DOCUMENT_INVALID", "{name:?}");
    }
}

#[tokio::test]
async fn apps_root_with_forward_slashes_becomes_a_windows_path() {
    // NSIS gặp `/` hay dấu nháy trong `/D=` thì lặng lẽ cài vào thư mục mặc định ở ổ C.
    let e = env(&[]).await;
    let slashed = e.apps().to_string_lossy().replace('\\', "/");
    let dir = new_install_dir(Path::new(&slashed), "Sổ Cái")
        .await
        .unwrap();
    assert_eq!(dir.as_os_str(), e.apps().join("Sổ Cái").as_os_str());
}

#[tokio::test]
async fn sha_mismatch_never_runs_installer_and_leaves_no_file() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, b"tampered".to_vec()),
    ]);
    let host = Host::signed("verified");
    let err = e.install(&docs, &host).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_DOCUMENT_INVALID");
    assert!(host.runs().is_empty());
    assert!(e.staging_is_empty());
    assert!(!e.inbox_ticket().exists());
    assert!(e.install_audit().await.starts_with("failure"));
}

#[tokio::test]
async fn broken_signature_blocks_install_and_cleans_staging() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let host = Host::signed("unverified");
    let err = e.install(&docs, &host).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_DOCUMENT_INVALID");
    assert!(host.runs().is_empty());
    assert!(e.staging_is_empty());
}

#[tokio::test]
async fn installed_version_must_match_manifest_after_install() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let docs = Docs::new(&[
        (MANIFEST_URL, good_manifest()),
        (ASSET_URL, INSTALLER.to_vec()),
    ]);
    let mut host = Host::signed("verified");
    host.after_install = Some(InstalledApp {
        version: "1.1.0".into(),
        exe: None,
        ..Default::default()
    });
    let err = e.install(&docs, &host).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_INSTALL_FAILED");
    assert!(!e.inbox_ticket().exists());

    let mut host = Host::signed("verified");
    host.exit_code = 2;
    let err = e.install(&docs, &host).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_INSTALL_FAILED");
}

#[tokio::test]
async fn install_needs_session_and_product_permission() {
    let e = env(&["portal:catalog.read"]).await;
    let docs = Docs::new(&[]);
    let err = e
        .install(&docs, &Host::signed("verified"))
        .await
        .unwrap_err();
    assert_eq!(err.code(), AppError::Validation(String::new()).code());

    crate::application::portal::logout(&e.pool).await.unwrap();
    let err = e
        .install(&docs, &Host::signed("verified"))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "PORTAL_SIGNED_OUT");
}

#[tokio::test]
async fn view_fills_install_update_and_open_flags() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let latest: LatestCache = Default::default();
    refresh_latest(
        &e.pool,
        &Docs::new(&[(MANIFEST_URL, good_manifest())]),
        &root(),
        &latest,
    )
    .await
    .unwrap();

    let host = Host::default();
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert_eq!(p.latest_version.as_deref(), Some("1.2.0"));
    assert!(p.can_install && !p.can_update && !p.can_open);

    let exe = e.dir.path().join("so-cai.exe");
    std::fs::write(&exe, b"").unwrap();
    *host.installed.lock().unwrap() = Some(InstalledApp {
        version: "1.1.0".into(),
        exe: Some(exe),
        ..Default::default()
    });
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert_eq!(p.installed_version.as_deref(), Some("1.1.0"));
    assert!(!p.can_install && p.can_update && p.can_open);

    // Không có bộ cài Windows → không cài/cập nhật được.
    let no_asset = manifest_json("acc-soft", "1.3.0", "so-cai.msi", &sha256_hex(b"x"));
    refresh_latest(
        &e.pool,
        &Docs::new(&[(MANIFEST_URL, no_asset)]),
        &root(),
        &latest,
    )
    .await
    .unwrap();
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert!(!p.can_install && !p.can_update && p.can_open);
}

#[tokio::test]
async fn open_launches_installed_exe_without_session() {
    let e = env(&["acc-soft:ledger.read"]).await;
    crate::application::portal::logout(&e.pool).await.unwrap();
    let host = Host::default();
    let err = open(&e.pool, &host, &root(), "acc-soft").await.unwrap_err();
    assert_eq!(err.code(), AppError::NotFound(String::new()).code());

    let exe = e.dir.path().join("so-cai.exe");
    std::fs::write(&exe, b"").unwrap();
    *host.installed.lock().unwrap() = Some(InstalledApp {
        version: "1.2.0".into(),
        exe: Some(exe.clone()),
        ..Default::default()
    });
    open(&e.pool, &host, &root(), "acc-soft").await.unwrap();
    assert_eq!(*host.launched.lock().unwrap(), vec![exe]);
}

#[test]
fn display_icon_with_quotes_and_index_gives_exe_path() {
    assert_eq!(
        exe_from_display_icon(r#""C:\Users\a\AppData\Local\Sổ Cái\so-cai.exe",0"#),
        Some(PathBuf::from(r"C:\Users\a\AppData\Local\Sổ Cái\so-cai.exe"))
    );
    assert_eq!(
        exe_from_display_icon(r"C:\Apps\x,y\app.exe"),
        Some(PathBuf::from(r"C:\Apps\x,y\app.exe"))
    );
    assert_eq!(exe_from_display_icon("  "), None);
}

#[test]
fn registry_key_with_unicode_display_name_is_read() {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let base = format!(
        r"Software\PortableSoftwareHub-test-{}",
        crate::domain::ids::new_id()
    );
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(format!(r"{base}\Sổ Cái")).unwrap();
    key.set_value("DisplayVersion", &"1.2.0").unwrap();
    key.set_value("DisplayIcon", &r#""C:\Apps\Sổ Cái\so-cai.exe",0"#)
        .unwrap();
    key.set_value("UninstallString", &r#""C:\Apps\Sổ Cái\uninstall.exe""#)
        .unwrap();
    let found = installed_app(&base, "Sổ Cái");
    let missing = installed_app(&base, "Không Có");
    // Khóa không dấu (như bộ cài NSIS ghi) vẫn khớp tên có dấu trong danh mục.
    let (plain, _) = hkcu.create_subkey(format!(r"{base}\Phan Mem")).unwrap();
    plain.set_value("DisplayVersion", &"0.1.0").unwrap();
    let folded = installed_app(&base, "Phần Mềm").map(|a| a.version);
    let not_prefix = installed_app(&base, "Phần Mềm Khác");
    let unsafe_name = installed_app(&base, r"..\Sổ Cái");
    hkcu.delete_subkey_all(&base).unwrap();

    assert_eq!(
        found,
        Some(InstalledApp {
            version: "1.2.0".into(),
            exe: Some(PathBuf::from(r"C:\Apps\Sổ Cái\so-cai.exe")),
            uninstaller: Some(PathBuf::from(r"C:\Apps\Sổ Cái\uninstall.exe")),
        })
    );
    assert_eq!(missing, None);
    assert_eq!(folded.as_deref(), Some("0.1.0"));
    assert_eq!(not_prefix, None);
    assert_eq!(unsafe_name, None);
}

#[test]
fn uninstall_command_gives_exe_without_arguments() {
    assert_eq!(
        exe_from_command(r#""C:\Apps\Sổ Cái\uninstall.exe" /currentuser"#),
        Some(PathBuf::from(r"C:\Apps\Sổ Cái\uninstall.exe"))
    );
    assert_eq!(
        exe_from_command(r"C:\Apps\So Cai\uninstall.exe"),
        Some(PathBuf::from(r"C:\Apps\So Cai\uninstall.exe"))
    );
    assert_eq!(exe_from_command(r#" "" "#), None);
}

/// App đã cài có tệp chạy và bộ gỡ thật trên đĩa (tệp rỗng).
fn installed_with_uninstaller(e: &Env) -> InstalledApp {
    let exe = e.dir.path().join("so-cai.exe");
    let uninstaller = e.dir.path().join("uninstall.exe");
    std::fs::write(&exe, b"").unwrap();
    std::fs::write(&uninstaller, b"").unwrap();
    InstalledApp {
        version: "1.2.0".into(),
        exe: Some(exe),
        uninstaller: Some(uninstaller),
    }
}

#[tokio::test]
async fn view_offers_uninstall_and_icon_only_when_files_exist() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let latest: LatestCache = Default::default();
    let host = Host::default();
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert!(!p.can_uninstall && p.icon_path.is_none());

    let app = installed_with_uninstaller(&e);
    let exe = app.exe.clone().unwrap();
    *host.installed.lock().unwrap() = Some(app);
    let p = &view(&e.pool, &root(), now(), &host, &latest)
        .await
        .unwrap()
        .products[0];
    assert!(p.can_uninstall);
    assert_eq!(p.icon_path.as_deref(), Some(exe.to_string_lossy().as_ref()));
}

#[tokio::test]
async fn uninstall_runs_silent_uninstaller_without_session_and_audits() {
    let e = env(&["acc-soft:ledger.read"]).await;
    crate::application::portal::logout(&e.pool).await.unwrap();
    let host = Host {
        uninstall_removes: true,
        ..Host::default()
    };
    let app = installed_with_uninstaller(&e);
    let uninstaller = app.uninstaller.clone().unwrap();
    *host.installed.lock().unwrap() = Some(app);

    uninstall(&e.pool, &host, &root(), "acc-soft")
        .await
        .unwrap();

    assert_eq!(
        host.runs(),
        vec![vec![
            uninstaller.to_string_lossy().into_owned(),
            "/S".into()
        ]]
    );
    assert_eq!(*host.dirs.lock().unwrap(), [None]);
    assert!(host.installed.lock().unwrap().is_none());
    let status: String =
        sqlx::query_scalar("SELECT status FROM audit_events WHERE event_type = 'portal.uninstall'")
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert_eq!(status, "success");
}

#[tokio::test]
async fn uninstall_without_uninstaller_or_with_failing_one_is_an_error() {
    let e = env(&["acc-soft:ledger.read"]).await;
    let host = Host::default();
    let err = uninstall(&e.pool, &host, &root(), "acc-soft")
        .await
        .unwrap_err();
    assert_eq!(err.code(), AppError::NotFound(String::new()).code());
    assert!(host.runs().is_empty());

    let host = Host {
        exit_code: 2,
        ..Host::default()
    };
    *host.installed.lock().unwrap() = Some(installed_with_uninstaller(&e));
    let err = uninstall(&e.pool, &host, &root(), "acc-soft")
        .await
        .unwrap_err();
    assert_eq!(err.code(), "PORTAL_UNINSTALL_FAILED");
    assert!(host.installed.lock().unwrap().is_some());
}
