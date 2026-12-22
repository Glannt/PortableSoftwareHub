use super::*;
use crate::{
    application::portal::{
        admin::permission_choices,
        deliver_tickets,
        install::{
            install,
            tests::{cert, env, key, now, root, Docs, Env, Host, INSTALLER},
            InstalledApp,
        },
        open, refresh_latest, revoke_delivered, uninstall, view, LatestCache, WindowsHost,
        SIGNOUT_FILE,
    },
    error::PortalError,
};
use license_format::{sign_catalog, sign_manifest, Permission, PermissionInfo};
use std::collections::{BTreeMap, BTreeSet};

const HUB_MANIFEST: &str = "https://example.test/hub/manifest.json";
const HUB_SETUP: &str = "https://example.test/hub/setup.exe";
const APP_DATA_ID: &str = "com.glannt.portable-software-hub";
const NEWER: &str = "99.0.0";

fn hub_product() -> Product {
    Product {
        id: HUB_PRODUCT_ID.parse().unwrap(),
        app_data_id: APP_DATA_ID.into(),
        display_name: "Portable Software Hub".into(),
        manifest_url: HUB_MANIFEST.into(),
        release_key: key(3).verifying_key().to_bytes(),
        // Danh mục thật không khai quyền; ở đây có để chứng minh Hub bị bỏ qua dù có quyền.
        permissions: vec![PermissionInfo {
            code: "app.use".into(),
            label: "Dùng".into(),
        }],
        role_templates: BTreeMap::from([("Người dùng".into(), vec!["app.use".into()])]),
    }
}

async fn save_catalog(e: &Env, products: Vec<Product>) {
    let catalog = Catalog {
        issued_at: now(),
        products,
    };
    sqlx::query("UPDATE portal_catalog SET json = ? WHERE id = 1")
        .bind(sign_catalog(&catalog, &cert(), &key(2)).unwrap())
        .execute(&e.pool)
        .await
        .unwrap();
}

/// Danh mục chỉ có Hub.
async fn hub_env() -> Env {
    let e = env(&[]).await;
    save_catalog(&e, vec![hub_product()]).await;
    e
}

fn setup_name(version: &str) -> String {
    format!("portable-software-hub_{version}_x64-setup.exe")
}

fn manifest(version: &str, channel: &str, asset: &str, signer: u8) -> Vec<u8> {
    let m = Manifest {
        product: HUB_PRODUCT_ID.parse().unwrap(),
        version: version.into(),
        channel: channel.into(),
        assets: vec![Asset {
            name: asset.into(),
            url: HUB_SETUP.into(),
            sha256: crate::infrastructure::security::sha256_hex(INSTALLER),
            size: INSTALLER.len() as u64,
        }],
    };
    sign_manifest(&m, &key(signer)).unwrap().into_bytes()
}

fn docs(version: &str) -> Docs {
    Docs::new(&[
        (
            HUB_MANIFEST,
            manifest(version, "stable", &setup_name(version), 3),
        ),
        (HUB_SETUP, INSTALLER.to_vec()),
    ])
}

/// Hub đang chạy từ đúng thư mục ghi trong khóa Uninstall.
fn installed_host(signature: &'static str) -> Host {
    let mut host = Host::signed(signature);
    host.hub = Some(InstalledApp {
        exe: Some(r"Z:\Programs\Hub\portable-software-hub.exe".into()),
        ..Default::default()
    });
    host.running = Some(r"z:\programs\HUB\portable-software-hub.exe".into());
    host
}

async fn shown(e: &Env, docs: &Docs, host: &Host) -> Option<HubUpdate> {
    let latest: LatestCache = Default::default();
    refresh_latest(&e.pool, docs, &root(), &latest)
        .await
        .unwrap();
    view(&e.pool, &root(), now(), host, &latest)
        .await
        .unwrap()
        .hub_update
}

async fn update(e: &Env, docs: &Docs, host: &Host) -> AppResult<()> {
    update_hub(&e.pool, docs, host, &root(), &e.staging()).await
}

async fn audit_row(e: &Env) -> String {
    sqlx::query_scalar(
        "SELECT target_id || ' ' || status || ' ' || metadata_json FROM audit_events \
         WHERE event_type = 'portal.hub_update'",
    )
    .fetch_one(&e.pool)
    .await
    .unwrap()
}

#[test]
fn only_a_strictly_newer_plain_version_counts() {
    assert!(is_newer("0.1.1", "0.1.0"));
    assert!(is_newer("0.10.0", "0.9.9"), "so số, không so chuỗi");
    assert!(is_newer("1.0.0", "0.99.99"));
    for (candidate, current) in [
        ("0.1.0", "0.1.0"),
        ("0.0.9", "0.1.0"),
        ("1.0", "0.1.0"),
        ("1.0.0.0", "0.1.0"),
        ("1.0.0-beta", "0.1.0"),
        ("v1.0.0", "0.1.0"),
        ("+1.0.0", "0.1.0"),
        ("1..0", "0.1.0"),
        ("", "0.1.0"),
        ("99999999999999999999999.0.0", "0.1.0"),
    ] {
        assert!(!is_newer(candidate, current), "{candidate} > {current}");
    }
}

#[tokio::test]
async fn newer_hub_is_announced_as_installed_or_portable() {
    let e = hub_env().await;
    let announced = |portable| {
        Some(HubUpdate {
            version: NEWER.into(),
            portable,
        })
    };
    let host = installed_host("unsigned");
    assert_eq!(shown(&e, &docs(NEWER), &host).await, announced(false));

    let mut elsewhere = installed_host("unsigned");
    elsewhere.running = Some(r"Z:\Downloads\portable-software-hub.exe".into());
    let mut never_installed = installed_host("unsigned");
    never_installed.hub = None;
    for host in [elsewhere, never_installed] {
        assert_eq!(shown(&e, &docs(NEWER), &host).await, announced(true));
    }
}

#[tokio::test]
async fn nothing_is_announced_without_a_valid_newer_release() {
    let e = hub_env().await;
    let host = installed_host("unsigned");
    let only = |bytes| Docs::new(&[(HUB_MANIFEST, bytes)]);
    for (why, docs) in [
        ("bằng", docs(CURRENT)),
        ("cũ hơn", docs("0.0.1")),
        ("chuỗi lạ", docs("99.0.0-beta")),
        (
            "kênh khác",
            only(manifest(NEWER, "beta", &setup_name(NEWER), 3)),
        ),
        (
            "tên bản khác",
            only(manifest(NEWER, "stable", &setup_name("98.0.0"), 3)),
        ),
        (
            "không phải bộ cài Hub",
            only(manifest(NEWER, "stable", "x-setup.exe", 3)),
        ),
        (
            "khóa ký lạ",
            only(manifest(NEWER, "stable", &setup_name(NEWER), 9)),
        ),
    ] {
        assert_eq!(shown(&e, &docs, &host).await, None, "{why}");
    }

    // Mục Hub bị gỡ khỏi danh mục: bản còn trong bộ nhớ không được hiện nữa.
    let latest: LatestCache = Default::default();
    refresh_latest(&e.pool, &docs(NEWER), &root(), &latest)
        .await
        .unwrap();
    save_catalog(&e, vec![]).await;
    let v = view(&e.pool, &root(), now(), &host, &latest).await.unwrap();
    assert_eq!(v.hub_update, None);
}

#[tokio::test]
async fn hub_is_never_treated_as_a_user_app() {
    let e = hub_env().await;
    let host = installed_host("unsigned");
    let v = view(&e.pool, &root(), now(), &host, &Default::default())
        .await
        .unwrap();
    assert!(v.products.is_empty());

    let none = Docs::new(&[]);
    let (apps, staging, appdata) = (e.apps(), e.staging(), e.appdata());
    let not_found = AppError::NotFound(String::new()).code();
    let installed = install(
        &e.pool,
        &none,
        &host,
        &root(),
        HUB_PRODUCT_ID,
        &apps,
        &staging,
        &appdata,
        now(),
    )
    .await;
    let opened = open(&e.pool, &host, &root(), HUB_PRODUCT_ID).await;
    let removed = uninstall(&e.pool, &host, &root(), HUB_PRODUCT_ID).await;
    for result in [installed, opened, removed] {
        assert_eq!(result.unwrap_err().code(), not_found);
    }
    assert!(host.runs().is_empty());

    // Hub đã chạy trên máy (có thư mục dữ liệu) vẫn không nhận vé hay dấu đăng xuất.
    std::fs::create_dir_all(appdata.join(APP_DATA_ID)).unwrap();
    let perms: BTreeSet<Permission> =
        BTreeSet::from([format!("{HUB_PRODUCT_ID}:app.use").parse().unwrap()]);
    let catalog = Catalog {
        issued_at: now(),
        products: vec![hub_product()],
    };
    let report = deliver_tickets("vé", &perms, &catalog, &appdata, |_| true).await;
    assert!(report.delivered.is_empty());
    assert_eq!(
        revoke_delivered(&e.pool, &root(), &appdata).await.unwrap(),
        0
    );
    let inbox = appdata.join(APP_DATA_ID).join("licenses").join("inbox");
    assert!(!inbox.join(SIGNOUT_FILE).exists() && !inbox.exists());

    let (perms, roles) = permission_choices(&e.pool, &root(), false).await.unwrap();
    assert!(perms.is_empty() && roles.is_empty());
}

#[tokio::test]
async fn update_starts_the_verified_setup_detached_and_audits() {
    let e = hub_env().await;
    let dir = e.staging().join("hub-update");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("old-setup.exe"), b"").unwrap();
    let host = installed_host("unsigned");

    update(&e, &docs(NEWER), &host).await.unwrap();

    let staged = dir.join(setup_name(NEWER));
    assert_eq!(
        *host.detached.lock().unwrap(),
        [[&staged.to_string_lossy(), "/S", "/RELAUNCH"]]
    );
    assert!(host.runs().is_empty(), "không dùng đường chạy có chờ");
    assert_eq!(std::fs::read(&staged).unwrap(), INSTALLER, "còn để chạy");
    assert!(!dir.join("old-setup.exe").exists());
    let audit = audit_row(&e).await;
    assert!(audit.starts_with("portable-software-hub success"));
    for part in [
        format!("\"from\":\"{CURRENT}\""),
        format!("\"to\":\"{NEWER}\""),
        crate::infrastructure::security::sha256_hex(INSTALLER),
        "\"signature\":\"unsigned\"".into(),
    ] {
        assert!(audit.contains(&part), "{audit} thiếu {part}");
    }

    clean_hub_staging(&e.staging()).await;
    assert!(!dir.exists());
}

#[tokio::test]
async fn bad_downloads_never_start_the_setup() {
    let good = |v: &str| manifest(v, "stable", &setup_name(v), 3);
    for (why, manifest, setup, signature) in [
        (
            "sai khóa ký",
            manifest(NEWER, "stable", &setup_name(NEWER), 9),
            INSTALLER,
            "verified",
        ),
        ("lệch SHA-256", good(NEWER), &b"tampered"[..], "verified"),
        ("Authenticode hỏng", good(NEWER), INSTALLER, "unverified"),
        (
            "quay lui sau khi hiện",
            good("0.0.1"),
            INSTALLER,
            "verified",
        ),
        (
            "đổi kênh sau khi hiện",
            manifest(NEWER, "beta", &setup_name(NEWER), 3),
            INSTALLER,
            "verified",
        ),
    ] {
        let e = hub_env().await;
        let host = installed_host(signature);
        let docs = Docs::new(&[(HUB_MANIFEST, manifest), (HUB_SETUP, setup.to_vec())]);
        let err = update(&e, &docs, &host).await.unwrap_err();
        assert_eq!(err.code(), "PORTAL_DOCUMENT_INVALID", "{why}");
        assert!(host.detached.lock().unwrap().is_empty(), "{why}");
        assert!(!e.staging().join("hub-update").exists(), "{why}");
        let audit = audit_row(&e).await;
        assert!(audit.contains("failure") && audit.contains("PORTAL_DOCUMENT_INVALID"));
    }
}

#[tokio::test]
async fn portable_copy_and_dead_setup_report_update_failed() {
    let e = hub_env().await;
    let mut portable = installed_host("unsigned");
    portable.hub = None;
    // Không có tài liệu nào: bản portable phải bị từ chối trước khi tải.
    let err = update(&e, &Docs::new(&[]), &portable).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_HUB_UPDATE_FAILED");

    let e = hub_env().await;
    let mut host = installed_host("unsigned");
    host.setup_dies = true;
    let err = update(&e, &docs(NEWER), &host).await.unwrap_err();
    assert_eq!(err.code(), "PORTAL_HUB_UPDATE_FAILED");
    assert!(audit_row(&e).await.contains("PORTAL_HUB_UPDATE_FAILED"));
}

#[tokio::test]
async fn detached_start_fails_when_the_process_is_missing_or_exits_at_once() {
    let e = env(&[]).await;
    let host = WindowsHost {
        pool: e.pool.clone(),
        config: Default::default(),
    };
    let system = std::path::PathBuf::from(std::env::var("WINDIR").unwrap()).join("System32");
    let argv = |exe: &str, args: &[&str]| {
        let mut argv = vec![system.join(exe).to_string_lossy().into_owned()];
        argv.extend(args.iter().map(|a| a.to_string()));
        argv
    };
    let failed = PortalError::HubUpdateFailed.code();
    for bad in [argv("không-có.exe", &[]), argv("whoami.exe", &[])] {
        assert_eq!(host.run_detached(bad).await.unwrap_err().code(), failed);
    }
    host.run_detached(argv("ping.exe", &["-n", "4", "127.0.0.1"]))
        .await
        .unwrap();
}
