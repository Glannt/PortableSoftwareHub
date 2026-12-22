//! Thông báo có bản cập nhật: ghi lại mỗi bản mới một lần để nhớ đã đọc hay chưa. Trạng thái
//! (cài được, đã cài, …) không lưu mà suy ra từ `PortalView` mỗi lần đọc.
use super::{
    hub_update::{is_newer, CURRENT, HUB_PRODUCT_ID},
    PortalView,
};
use crate::error::AppResult;
use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};

const HUB_NAME: &str = "Portable Software Hub";
/// shortcut: bản còn cài được mà bị đẩy khỏi đây thì lần làm mới sau báo lại như mới;
/// chỉ xảy ra khi có hơn 50 bản mới hơn nó, lúc đó hãy giữ lại các dòng còn hiệu lực.
const KEEP: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationStatus {
    Available,
    Installed,
    Superseded,
    NotInstalled,
    /// Chưa biết bản mới nhất, hoặc bản đó không có bộ cài.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub product_id: String,
    pub version: String,
    pub display_name: String,
    /// Bản đã cài lúc thấy bản mới.
    pub from_version: Option<String>,
    pub installed: Option<String>,
    pub created_at: i64,
    pub read: bool,
    pub status: NotificationStatus,
    /// Đúng bản đang được mời cài.
    pub can_update: bool,
}

impl Notification {
    pub fn is_hub(&self) -> bool {
        self.product_id == HUB_PRODUCT_ID
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    product_id: String,
    version: String,
    display_name: String,
    from_version: Option<String>,
    created_at: i64,
    read_at: Option<i64>,
}

/// Ghi các bản mới có trong `view`, rồi trả các thông báo tài khoản này được thấy, mới nhất trước.
pub async fn sync_notifications(
    pool: &SqlitePool,
    view: &PortalView,
    now: i64,
) -> AppResult<Vec<Notification>> {
    let hub = view
        .hub_update
        .iter()
        .map(|u| (HUB_PRODUCT_ID, HUB_NAME, Some(CURRENT), u.version.as_str()));
    let apps = view
        .products
        .iter()
        .filter(|p| p.can_update)
        .filter_map(|p| {
            let latest = p.latest_version.as_deref()?;
            Some((
                p.id.as_str(),
                p.display_name.as_str(),
                p.installed_version.as_deref(),
                latest,
            ))
        });
    let mut tx = pool.begin().await?;
    for (id, name, from, version) in hub.chain(apps) {
        // Có rồi thì bỏ qua: làm mới hay mở lại Hub không biến thông báo đã đọc thành chưa đọc.
        sqlx::query(
            "INSERT OR IGNORE INTO notifications \
             (product_id, version, display_name, from_version, created_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(version)
        .bind(name)
        .bind(from)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE notifications SET read_at = ? \
             WHERE product_id = ? AND version <> ? AND read_at IS NULL",
        )
        .bind(now)
        .bind(id)
        .bind(version)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM notifications WHERE rowid NOT IN \
         (SELECT rowid FROM notifications ORDER BY created_at DESC, rowid DESC LIMIT ?)",
    )
    .bind(KEEP)
    .execute(&mut *tx)
    .await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT product_id, version, display_name, from_version, created_at, read_at \
         FROM notifications ORDER BY created_at DESC, product_id = ? DESC, display_name",
    )
    .bind(HUB_PRODUCT_ID)
    .fetch_all(&mut *tx)
    .await?;

    let mut shown: Vec<Notification> = Vec::new();
    for row in rows {
        let has_newer = shown.iter().any(|n| n.product_id == row.product_id);
        let Some(mut n) = resolve(row, view, has_newer) else {
            continue;
        };
        // Cài xong (kể cả bằng nút ở thẻ app) thì không còn gì để nhắc, gỡ ra sau đó cũng vậy.
        if !n.read && n.status == NotificationStatus::Installed {
            mark_read(&mut tx, &n.product_id, &n.version, now).await?;
            n.read = true;
        }
        shown.push(n);
    }
    tx.commit().await?;
    Ok(shown)
}

/// `None`: thông báo của app mà tài khoản hiện tại không được thấy.
fn resolve(row: Row, view: &PortalView, has_newer: bool) -> Option<Notification> {
    let (installed, latest, offered) = if row.product_id == HUB_PRODUCT_ID {
        let latest = view.hub_update.as_ref().map(|u| u.version.clone());
        (Some(CURRENT.to_owned()), latest, true)
    } else {
        let product = view
            .products
            .iter()
            .find(|p| view.signed_in && p.allowed && p.id == row.product_id)?;
        (
            product.installed_version.clone(),
            product.latest_version.clone(),
            product.can_update,
        )
    };
    let can_update = offered && latest.as_ref() == Some(&row.version);
    let status = match &installed {
        None => NotificationStatus::NotInstalled,
        Some(i) if *i == row.version || is_newer(i, &row.version) => NotificationStatus::Installed,
        _ if can_update => NotificationStatus::Available,
        _ if has_newer || latest.is_some_and(|l| l != row.version) => {
            NotificationStatus::Superseded
        }
        _ => NotificationStatus::Unknown,
    };
    Some(Notification {
        read: row.read_at.is_some(),
        product_id: row.product_id,
        version: row.version,
        display_name: row.display_name,
        from_version: row.from_version,
        installed,
        created_at: row.created_at,
        status,
        can_update,
    })
}

/// Đánh dấu đã đọc các cặp (id sản phẩm, phiên bản).
pub async fn mark_notifications_read(
    pool: &SqlitePool,
    keys: &[(String, String)],
    now: i64,
) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    for (id, version) in keys {
        mark_read(&mut tx, id, version, now).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn mark_read(
    conn: &mut SqliteConnection,
    id: &str,
    version: &str,
    now: i64,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE notifications SET read_at = ? \
         WHERE product_id = ? AND version = ? AND read_at IS NULL",
    )
    .bind(now)
    .bind(id)
    .bind(version)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
