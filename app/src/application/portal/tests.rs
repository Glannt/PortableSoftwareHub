use super::*;
use crate::error::{AppError, PortalError};
use chrono::{DateTime, Utc};
use ed25519_dalek::SigningKey;
use license_format::{
    issue_cert, issue_ticket, sign_catalog, verify_ticket_any_product, Account, IssuerCert,
    PermissionInfo, PermissionScope,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Mutex,
};
use uuid::Uuid;

fn t(s: &str) -> DateTime<Utc> {
    s.parse().unwrap()
}
fn now() -> DateTime<Utc> {
    t("2026-12-14T00:00:00Z")
}
fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
fn cert(root: &SigningKey, worker: &SigningKey) -> IssuerCert {
    let scope: Vec<PermissionScope> =
        vec!["portal:*".parse().unwrap(), "acc-soft:*".parse().unwrap()];
    issue_cert(
        "worker",
        &worker.verifying_key(),
        scope,
        t("2026-01-01T00:00:00Z"),
        None,
        root,
    )
}
/// Vé hợp lệ chuỗi root(1) → worker(2).
fn ticket_signed_by(root: &SigningKey, perms: &[&str]) -> String {
    let worker = key(2);
    issue_ticket(
        Uuid::from_u128(7),
        Account {
            id: "ann".into(),
            display_name: "Ann".into(),
        },
        perms.iter().map(|p| p.parse().unwrap()).collect(),
        now(),
        &cert(root, &worker),
        &worker,
    )
    .unwrap()
}
fn ticket_for(account: &str, perms: &[&str]) -> String {
    let worker = key(2);
    issue_ticket(
        Uuid::from_u128(7),
        Account {
            id: account.into(),
            display_name: "X".into(),
        },
        perms.iter().map(|p| p.parse().unwrap()).collect(),
        now(),
        &cert(&key(1), &worker),
        &worker,
    )
    .unwrap()
}
fn ticket(perms: &[&str]) -> String {
    ticket_signed_by(&key(1), perms)
}
fn product(id: &str, app_data_id: &str) -> Product {
    Product {
        id: id.parse().unwrap(),
        app_data_id: app_data_id.into(),
        display_name: "Sổ Cái".into(),
        manifest_url: "https://example.test/manifest.json".into(),
        release_key: [3; 32],
        permissions: vec![PermissionInfo {
            code: "ledger.read".into(),
            label: "Đọc".into(),
        }],
        role_templates: BTreeMap::new(),
    }
}
fn catalog(products: Vec<Product>) -> Catalog {
    Catalog {
        issued_at: now(),
        products,
    }
}
fn catalog_json(root: &SigningKey, products: Vec<Product>) -> Vec<u8> {
    let worker = key(2);
    sign_catalog(&catalog(products), &cert(root, &worker), &worker)
        .unwrap()
        .into_bytes()
}

#[derive(Default)]
struct Fake {
    posts: Mutex<VecDeque<Result<(u16, Value), PortalError>>>,
    gets: Mutex<VecDeque<Result<Vec<u8>, PortalError>>>,
}
impl Fake {
    fn post(self, r: Result<(u16, Value), PortalError>) -> Self {
        self.posts.lock().unwrap().push_back(r);
        self
    }
    fn get(self, r: Result<Vec<u8>, PortalError>) -> Self {
        self.gets.lock().unwrap().push_back(r);
        self
    }
}
impl PortalHttp for Fake {
    async fn post_json(&self, _: &str, _: Value) -> Result<(u16, Value), PortalError> {
        self.posts
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected post")
    }
    async fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        panic!("catalog must be fetched via get_worker (no redirects)")
    }
    async fn get_worker(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        self.gets
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected get")
    }
}

async fn pool() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::infrastructure::database::init_pool(&dir.path().join("t.db"))
        .await
        .unwrap();
    (pool, dir)
}
fn root() -> VerifyingKey {
    key(1).verifying_key()
}
fn code(e: AppError) -> &'static str {
    e.code()
}
async fn session_ticket(pool: &SqlitePool) -> Option<String> {
    sqlx::query_scalar("SELECT ticket FROM portal_session WHERE id = 1")
        .fetch_optional(pool)
        .await
        .unwrap()
}
async fn stored_catalog(pool: &SqlitePool) -> Option<String> {
    sqlx::query_scalar("SELECT json FROM portal_catalog WHERE id = 1")
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn login_ok_saves_verifiable_session_and_audits_without_secrets() {
    let (pool, _d) = pool().await;
    let tk = ticket(&["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": tk }))));
    login(&pool, &http, &root(), "ann", "pw-secret", now())
        .await
        .unwrap();
    let saved = session_ticket(&pool).await.unwrap();
    assert!(verify_ticket_any_product(&saved, &root(), now()).is_ok());
    let meta: Vec<String> = sqlx::query_scalar("SELECT metadata_json || coalesce(target_id,'') FROM audit_events WHERE event_type = 'portal.login'")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(meta.len(), 1);
    assert!(meta[0].contains("ann"));
    assert!(!meta[0].contains("pw-secret") && !meta[0].contains(&saved));
}

#[tokio::test]
async fn login_error_statuses_map_to_codes() {
    let (pool, _d) = pool().await;
    for (status, expected) in [
        (401, "PORTAL_LOGIN_FAILED"),
        (429, "PORTAL_LOGIN_LOCKED"),
        (403, "PORTAL_ACCOUNT_BLOCKED"),
    ] {
        let http = Fake::default().post(Ok((status, json!({ "code": "X" }))));
        let err = login(&pool, &http, &root(), "ann", "pw", now())
            .await
            .unwrap_err();
        assert_eq!(code(err), expected);
    }
    assert!(session_ticket(&pool).await.is_none());
}

#[tokio::test]
async fn login_with_ticket_from_other_root_is_rejected_and_not_saved() {
    let (pool, _d) = pool().await;
    let forged = ticket_signed_by(&key(9), &["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": forged }))));
    let err = login(&pool, &http, &root(), "ann", "pw", now())
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");
    assert!(session_ticket(&pool).await.is_none());
}

#[tokio::test]
async fn refresh_blocked_clears_session_but_network_error_keeps_it() {
    let (pool, _d) = pool().await;
    let tk = ticket(&["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": tk }))));
    login(&pool, &http, &root(), "ann", "pw", now())
        .await
        .unwrap();
    fetch_catalog(
        &pool,
        &Fake::default().get(Ok(catalog_json(
            &key(1),
            vec![product("acc-soft", "com.x.y")],
        ))),
        &root(),
    )
    .await
    .unwrap();

    let down = Fake::default().post(Err(PortalError::NetworkUnavailable));
    let err = refresh(&pool, &down, &root(), now()).await.unwrap_err();
    assert_eq!(code(err), "PORTAL_NETWORK_UNAVAILABLE");
    assert!(session_ticket(&pool).await.is_some());
    assert!(stored_catalog(&pool).await.is_some());

    let blocked = Fake::default().post(Ok((403, json!({ "code": "ACCOUNT_BLOCKED" }))));
    let err = refresh(&pool, &blocked, &root(), now()).await.unwrap_err();
    assert_eq!(code(err), "PORTAL_ACCOUNT_BLOCKED");
    assert!(session_ticket(&pool).await.is_none());
}

#[tokio::test]
async fn refresh_without_session_is_signed_out() {
    let (pool, _d) = pool().await;
    let err = refresh(&pool, &Fake::default(), &root(), now())
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_SIGNED_OUT");
}

#[tokio::test]
async fn bad_or_oversized_catalog_keeps_previous_copy() {
    let (pool, _d) = pool().await;
    let good = catalog_json(&key(1), vec![product("acc-soft", "com.x.y")]);
    fetch_catalog(&pool, &Fake::default().get(Ok(good.clone())), &root())
        .await
        .unwrap();

    let forged = catalog_json(&key(9), vec![product("acc-soft", "com.evil")]);
    let err = fetch_catalog(&pool, &Fake::default().get(Ok(forged)), &root())
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");

    let huge = vec![b' '; 4 * 1024 * 1024 + 1];
    let err = fetch_catalog(&pool, &Fake::default().get(Ok(huge)), &root())
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");

    assert_eq!(
        stored_catalog(&pool).await.unwrap().as_bytes(),
        good.as_slice()
    );
}

#[tokio::test]
async fn view_shows_account_and_stored_catalog() {
    let (pool, _d) = pool().await;
    assert!(
        view(&pool, &root(), now(), &NoApps, &LatestCache::default())
            .await
            .unwrap()
            .account_id
            .is_none()
    );
    let tk = ticket(&["acc-soft:ledger.read"]);
    login(
        &pool,
        &Fake::default().post(Ok((200, json!({ "ticket": tk })))),
        &root(),
        "ann",
        "pw",
        now(),
    )
    .await
    .unwrap();
    fetch_catalog(
        &pool,
        &Fake::default().get(Ok(catalog_json(
            &key(1),
            vec![product("acc-soft", "com.x.y")],
        ))),
        &root(),
    )
    .await
    .unwrap();
    let v = view(&pool, &root(), now(), &NoApps, &LatestCache::default())
        .await
        .unwrap();
    assert_eq!(v.account_id.as_deref(), Some("ann"));
    assert_eq!(v.display_name.as_deref(), Some("Ann"));
    assert_eq!(v.expires_at.as_deref(), Some("2026-12-21T00:00:00+00:00"));
    assert_eq!(v.products.len(), 1);
    assert!(!v.products[0].can_open);
    logout(&pool).await.unwrap();
    let v = view(&pool, &root(), now(), &NoApps, &LatestCache::default())
        .await
        .unwrap();
    assert!(v.account_id.is_none());
    assert_eq!(v.products.len(), 1, "danh mục vẫn hiện khi đã đăng xuất");
}

fn perms(tk: &str) -> BTreeSet<Permission> {
    verify_ticket_any_product(tk, &root(), now())
        .unwrap()
        .permissions
}

#[tokio::test]
async fn deliver_writes_key_only_for_installed_products_with_permission() {
    let dir = tempfile::tempdir().unwrap();
    let tk = ticket(&["acc-soft:ledger.read"]);
    let cat = catalog(vec![
        product("acc-soft", "com.accsoft.kiotviet-audit"),
        product("other-app", "com.other.app"),
        product("not-installed", "com.not.installed"),
    ]);
    let report = deliver_tickets(&tk, &perms(&tk), &cat, dir.path(), |p| {
        p.id.as_str() != "not-installed"
    })
    .await;
    assert_eq!(report.delivered.len(), 1);
    assert_eq!(report.delivered[0].as_str(), "acc-soft");
    assert_eq!(report.skipped.len(), 2);
    let inbox = dir
        .path()
        .join("com.accsoft.kiotviet-audit")
        .join("licenses")
        .join("inbox");
    let files: Vec<_> = std::fs::read_dir(&inbox)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].extension().unwrap(), "key");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), tk);
    assert!(!dir.path().join("com.other.app").exists());
    // Gọi lại không để lại .tmp và không nhân bản khi vé cùng license_id.
    deliver_tickets(&tk, &perms(&tk), &cat, dir.path(), |_| true).await;
    let names: Vec<_> = std::fs::read_dir(&inbox)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1);
}

#[tokio::test]
async fn deliver_skips_unsafe_app_data_ids() {
    let dir = tempfile::tempdir().unwrap();
    let appdata = dir.path().join("Roaming");
    std::fs::create_dir(&appdata).unwrap();
    let tk = ticket(&["acc-soft:ledger.read"]);
    for bad in [
        "..", "../evil", "a/b", "a\\b", "a:b", "con?", "", ".hidden", "a b", "x..y",
    ] {
        let cat = catalog(vec![product("acc-soft", bad)]);
        let report = deliver_tickets(&tk, &perms(&tk), &cat, &appdata, |_| true).await;
        assert!(report.delivered.is_empty(), "{bad:?} must be skipped");
    }
    assert_eq!(std::fs::read_dir(&appdata).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn production_root_key_parses() {
    assert!(root_key().is_ok());
}

#[tokio::test]
async fn login_rejects_ticket_for_a_different_account() {
    let (pool, _d) = pool().await;
    let tk = ticket_for("bob", &["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": tk }))));
    let err = login(&pool, &http, &root(), "ann", "pw", now())
        .await
        .unwrap_err();
    assert_eq!(code(err), "PORTAL_DOCUMENT_INVALID");
    assert!(session_ticket(&pool).await.is_none());
}

/// Giả Worker: trong lúc "đang chờ" phản hồi refresh thì phiên bị đổi.
struct Racing<'a> {
    pool: &'a SqlitePool,
    /// None = đăng xuất; Some(vé) = đăng nhập tài khoản khác.
    interfere: Option<String>,
    reply: String,
}
impl PortalHttp for Racing<'_> {
    async fn post_json(&self, _: &str, _: Value) -> Result<(u16, Value), PortalError> {
        match &self.interfere {
            None => logout(self.pool).await.unwrap(),
            Some(t) => {
                sqlx::query(
                    "UPDATE portal_session SET ticket = ?, account_id = 'bob' WHERE id = 1",
                )
                .bind(t)
                .execute(self.pool)
                .await
                .unwrap();
            }
        }
        Ok((200, json!({ "ticket": self.reply })))
    }
    async fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        unreachable!()
    }
    async fn get_worker(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        unreachable!()
    }
}

async fn signed_in_as_ann(pool: &SqlitePool) {
    let tk = ticket(&["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": tk }))));
    login(pool, &http, &root(), "ann", "pw", now())
        .await
        .unwrap();
}

#[tokio::test]
async fn logout_during_in_flight_refresh_stays_signed_out() {
    let (pool, _d) = pool().await;
    signed_in_as_ann(&pool).await;
    let http = Racing {
        pool: &pool,
        interfere: None,
        reply: ticket(&["acc-soft:ledger.read"]),
    };
    refresh(&pool, &http, &root(), now()).await.unwrap();
    assert!(session_ticket(&pool).await.is_none());
}

#[tokio::test]
async fn login_as_other_account_during_refresh_keeps_the_new_account() {
    let (pool, _d) = pool().await;
    signed_in_as_ann(&pool).await;
    let bob = ticket_for("bob", &["acc-soft:ledger.read"]);
    let http = Racing {
        pool: &pool,
        interfere: Some(bob.clone()),
        reply: ticket(&["acc-soft:ledger.read"]),
    };
    refresh(&pool, &http, &root(), now()).await.unwrap();
    assert_eq!(session_ticket(&pool).await.unwrap(), bob);
}

#[tokio::test]
async fn deliver_skips_symlinked_inbox_path() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let appdata = dir.path().join("Roaming");
    std::fs::create_dir(&appdata).unwrap();
    if std::os::windows::fs::symlink_dir(&outside, appdata.join("com.x.y")).is_err() {
        return; // không có quyền tạo symlink trên máy này
    }
    let tk = ticket(&["acc-soft:ledger.read"]);
    let cat = catalog(vec![product("acc-soft", "com.x.y")]);
    let report = deliver_tickets(&tk, &perms(&tk), &cat, &appdata, |_| true).await;
    assert!(report.delivered.is_empty());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

/// Máy không cài app nào (view không chạm registry thật).
struct NoApps;
impl AppHost for NoApps {
    async fn run_detached(&self, _: Vec<String>) -> AppResult<()> {
        unreachable!()
    }
    fn current_exe(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn installed_app(&self, _: &str) -> Option<InstalledApp> {
        None
    }
    async fn signature(&self, _: &Path) -> AppResult<&'static str> {
        unreachable!()
    }
    async fn run_installer(&self, _: Vec<String>, _: Option<std::path::PathBuf>) -> AppResult<i64> {
        unreachable!()
    }
    fn launch(&self, _: &Path) -> AppResult<()> {
        unreachable!()
    }
}

#[tokio::test]
async fn activate_signs_in_and_maps_bad_key_to_activation_failed() {
    let (pool, _d) = pool().await;
    for (status, expected) in [
        (401, "PORTAL_ACTIVATION_FAILED"),
        (400, "PORTAL_BAD_REQUEST"),
        (429, "PORTAL_LOGIN_LOCKED"),
    ] {
        let http = Fake::default().post(Ok((status, json!({ "code": "X" }))));
        let err = activate(&pool, &http, &root(), "ann", "KEY", "new-pass-1", now())
            .await
            .unwrap_err();
        assert_eq!(code(err), expected);
    }
    let tk = ticket(&["acc-soft:ledger.read"]);
    let http = Fake::default().post(Ok((200, json!({ "ticket": tk }))));
    activate(
        &pool,
        &http,
        &root(),
        "ann",
        "KEY-SECRET",
        "new-pass-1",
        now(),
    )
    .await
    .unwrap();
    assert_eq!(session_ticket(&pool).await.as_deref(), Some(tk.as_str()));
    let meta: Vec<String> = sqlx::query_scalar(
        "SELECT metadata_json FROM audit_events WHERE event_type = 'portal.activate'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(meta.len(), 4);
    assert!(meta
        .iter()
        .all(|m| !m.contains("KEY-SECRET") && !m.contains("new-pass-1")));
}

#[tokio::test]
async fn expired_ticket_is_not_signed_in() {
    let (pool, _d) = pool().await;
    signed_in_as_ann(&pool).await;
    let v = view(&pool, &root(), now(), &NoApps, &LatestCache::default())
        .await
        .unwrap();
    assert!(v.signed_in);
    let later = now() + TICKET_TTL + chrono::TimeDelta::seconds(1);
    let v = view(&pool, &root(), later, &NoApps, &LatestCache::default())
        .await
        .unwrap();
    assert!(!v.signed_in);
    assert_eq!(v.account_id.as_deref(), Some("ann"));
}

#[tokio::test]
async fn logout_revokes_tickets_of_apps_that_ran_and_login_clears_the_mark() {
    let (pool, _d) = pool().await;
    let dir = tempfile::tempdir().unwrap();
    signed_in_as_ann(&pool).await;
    fetch_catalog(
        &pool,
        &Fake::default().get(Ok(catalog_json(
            &key(1),
            vec![
                product("acc-soft", "com.x.y"),
                product("never-ran", "com.never.ran"),
            ],
        ))),
        &root(),
    )
    .await
    .unwrap();
    let tk = session_ticket(&pool).await.unwrap();
    let cat = catalog(vec![product("acc-soft", "com.x.y")]);
    deliver_tickets(&tk, &perms(&tk), &cat, dir.path(), |_| true).await;
    let inbox = dir.path().join("com.x.y").join("licenses").join("inbox");
    assert!(inbox.join(TICKET_FILE).exists());

    assert_eq!(
        revoke_delivered(&pool, &root(), dir.path()).await.unwrap(),
        1
    );
    assert!(!inbox.join(TICKET_FILE).exists());
    assert_eq!(
        std::fs::read_to_string(inbox.join(SIGNOUT_FILE)).unwrap(),
        "ann"
    );
    assert!(!dir.path().join("com.never.ran").exists());

    deliver_tickets(&tk, &perms(&tk), &cat, dir.path(), |_| true).await;
    assert!(inbox.join(TICKET_FILE).exists());
    assert!(!inbox.join(SIGNOUT_FILE).exists());

    logout(&pool).await.unwrap();
    assert_eq!(
        revoke_delivered(&pool, &root(), dir.path()).await.unwrap(),
        0
    );
}
