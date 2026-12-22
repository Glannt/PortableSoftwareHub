use super::*;
use crate::{
    application::portal::{HubUpdate, ProductView},
    infrastructure::database::init_pool,
};
use NotificationStatus::*;

fn app(id: &str, installed: &str, latest: &str) -> ProductView {
    ProductView {
        id: id.into(),
        display_name: format!("App {id}"),
        installed_version: Some(installed.into()),
        latest_version: Some(latest.into()),
        allowed: true,
        can_install: false,
        can_update: installed != latest,
        can_open: true,
        can_uninstall: true,
        icon_path: None,
    }
}

fn view(products: Vec<ProductView>) -> PortalView {
    PortalView {
        signed_in: true,
        products,
        ..Default::default()
    }
}

fn with_hub(mut view: PortalView, version: &str) -> PortalView {
    view.hub_update = Some(HubUpdate {
        version: version.into(),
        portable: false,
    });
    view
}

async fn pool() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (init_pool(&dir.path().join("t.db")).await.unwrap(), dir)
}

fn key(id: &str, version: &str) -> (String, String) {
    (id.into(), version.into())
}

/// (id, phiên bản, đã đọc)
fn rows(list: &[Notification]) -> Vec<(&str, &str, bool)> {
    list.iter()
        .map(|n| (n.product_id.as_str(), n.version.as_str(), n.read))
        .collect()
}

#[tokio::test]
async fn read_state_survives_refresh_and_reopening_the_database() {
    let (pool, dir) = pool().await;
    let v = view(vec![app("a", "1.0.0", "1.1.0")]);
    let first = sync_notifications(&pool, &v, 10).await.unwrap();
    assert_eq!(rows(&first), [("a", "1.1.0", false)]);
    assert_eq!(first[0].from_version.as_deref(), Some("1.0.0"));

    mark_notifications_read(&pool, &[key("a", "1.1.0")], 11)
        .await
        .unwrap();
    pool.close().await;
    let pool = init_pool(&dir.path().join("t.db")).await.unwrap();
    let again = sync_notifications(&pool, &v, 20).await.unwrap();
    assert_eq!(rows(&again), [("a", "1.1.0", true)]);
    assert_eq!(again[0].created_at, 10, "giữ lúc thấy lần đầu");
}

#[tokio::test]
async fn a_newer_version_is_unread_and_retires_the_old_one() {
    let (pool, _dir) = pool().await;
    let old = with_hub(view(vec![app("a", "1.0.0", "1.1.0")]), "98.0.0");
    sync_notifications(&pool, &old, 10).await.unwrap();
    let new = with_hub(view(vec![app("a", "1.0.0", "1.2.0")]), "99.0.0");
    let list = sync_notifications(&pool, &new, 20).await.unwrap();
    // Mới nhất trước, cùng lúc thì Hub trước.
    assert_eq!(
        rows(&list),
        [
            (HUB_PRODUCT_ID, "99.0.0", false),
            ("a", "1.2.0", false),
            (HUB_PRODUCT_ID, "98.0.0", true),
            ("a", "1.1.0", true),
        ]
    );
    let status: Vec<_> = list.iter().map(|n| (n.status, n.can_update)).collect();
    assert_eq!(
        status,
        [
            (Available, true),
            (Available, true),
            (Superseded, false),
            (Superseded, false)
        ]
    );
}

#[tokio::test]
async fn only_the_newest_fifty_are_kept() {
    let (pool, _dir) = pool().await;
    for i in 1..=55 {
        let v = view(vec![app("a", "0.0.0", &format!("1.0.{i}"))]);
        sync_notifications(&pool, &v, i).await.unwrap();
    }
    let v = view(vec![app("a", "0.0.0", "1.0.55")]);
    let list = sync_notifications(&pool, &v, 99).await.unwrap();
    assert_eq!(list.len(), 50);
    assert_eq!(list[0].version, "1.0.55");
    assert_eq!(list[49].version, "1.0.6");
}

#[tokio::test]
async fn apps_show_only_to_a_signed_in_account_with_permission() {
    let (pool, _dir) = pool().await;
    let both = with_hub(view(vec![app("a", "1.0.0", "1.1.0")]), "99.0.0");
    assert_eq!(sync_notifications(&pool, &both, 1).await.unwrap().len(), 2);

    let mut signed_out = both.clone();
    signed_out.signed_in = false;
    let mut no_permission = both.clone();
    no_permission.products[0].allowed = false;
    let mut not_in_catalog = both.clone();
    not_in_catalog.products.clear();
    for v in [signed_out, no_permission, not_in_catalog] {
        let list = sync_notifications(&pool, &v, 2).await.unwrap();
        assert_eq!(rows(&list), [(HUB_PRODUCT_ID, "99.0.0", false)]);
    }
}

#[tokio::test]
async fn status_follows_what_is_installed_now() {
    let (pool, _dir) = pool().await;
    let offered = view(vec![app("a", "1.0.0", "1.1.0")]);
    sync_notifications(&pool, &offered, 1).await.unwrap();

    let mut removed = app("a", "1.0.0", "1.1.0");
    removed.installed_version = None;
    removed.can_update = false;
    for (product, status, can_update, read) in [
        (app("a", "1.0.0", "1.1.0"), Available, true, false),
        (app("a", "1.1.0", "1.1.0"), Installed, false, true),
        (app("a", "1.10.0", "1.10.0"), Installed, false, true),
        // Gỡ ra sau khi đã cài: vẫn là đã đọc.
        (removed, NotInstalled, false, true),
    ] {
        let list = sync_notifications(&pool, &view(vec![product]), 2)
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].status, list[0].can_update, list[0].read),
            (status, can_update, read)
        );
    }
}

#[tokio::test]
async fn an_update_that_cannot_be_checked_is_not_called_available() {
    let (pool, _dir) = pool().await;
    let offered = with_hub(view(vec![app("a", "1.0.0", "1.1.0")]), "99.0.0");
    sync_notifications(&pool, &offered, 1).await.unwrap();
    // Mở Hub khi mất mạng: chưa biết bản mới nhất.
    let mut offline = app("a", "1.0.0", "1.1.0");
    offline.latest_version = None;
    offline.can_update = false;
    // Manifest không có bộ cài.
    let mut no_installer = app("a", "1.0.0", "1.1.0");
    no_installer.can_update = false;
    for product in [offline, no_installer] {
        let list = sync_notifications(&pool, &view(vec![product]), 2)
            .await
            .unwrap();
        let got: Vec<_> = list
            .iter()
            .map(|n| (n.status, n.can_update, n.read))
            .collect();
        assert_eq!(got, [(Unknown, false, false); 2]);
    }
}

#[tokio::test]
async fn hub_is_done_once_the_running_version_reaches_it() {
    let (pool, _dir) = pool().await;
    sync_notifications(&pool, &with_hub(view(vec![]), CURRENT), 1)
        .await
        .unwrap();
    let list = sync_notifications(&pool, &view(vec![]), 2).await.unwrap();
    assert_eq!((list[0].status, list[0].read), (Installed, true));
}
