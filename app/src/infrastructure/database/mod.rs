use crate::error::{AppError, AppResult};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
    SqlitePool,
};
use std::{path::Path, time::Duration};

pub async fn init_pool(path: &Path) -> AppResult<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_millis(5000));

    let pool = SqlitePool::connect_with(options).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

pub async fn migration_count(pool: &SqlitePool) -> AppResult<i64> {
    let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1")
        .fetch_one(pool)
        .await?;
    Ok(row.0)
}

pub fn validation(message: impl Into<String>) -> AppError {
    AppError::Validation(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::new_id;

    async fn insert_app(pool: &SqlitePool, name: &str) -> String {
        let id = new_id();
        let now = chrono::Utc::now().timestamp_millis();
        sqlx::query(
            "INSERT INTO applications (id, canonical_name, normalized_name, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(&id)
        .bind(name)
        .bind(name.to_lowercase())
        .bind(now)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();
        id
    }

    async fn insert_installation(
        pool: &SqlitePool,
        app_id: &str,
        path: &str,
    ) -> Result<(), sqlx::Error> {
        let now = chrono::Utc::now().timestamp_millis();
        sqlx::query(
            "INSERT INTO installations \
             (id, application_id, normalized_install_path, install_path, install_type, \
              management_status, version_confidence, update_capability, first_seen_at, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, 'installer', 'discovered', 'unknown', 'unknown', ?5, ?5, ?5)",
        )
        .bind(new_id())
        .bind(app_id)
        .bind(path.to_lowercase())
        .bind(path)
        .bind(now)
        .execute(pool)
        .await
        .map(|_| ())
    }

    #[tokio::test]
    async fn migrations_run_and_installation_identity_is_unique() {
        let dir = tempfile::tempdir().unwrap();
        let pool = init_pool(&dir.path().join("test.sqlite3")).await.unwrap();
        assert_eq!(migration_count(&pool).await.unwrap(), 10);

        let app = insert_app(&pool, "VS Code").await;
        insert_installation(&pool, &app, "C:\\Apps\\VSCode")
            .await
            .unwrap();

        let duplicate = insert_installation(&pool, &app, "c:\\apps\\vscode").await;
        assert!(
            duplicate.is_err(),
            "normalized duplicate path must be rejected"
        );

        let second_path = insert_installation(&pool, &app, "D:\\Portable\\VSCode").await;
        assert!(
            second_path.is_ok(),
            "one app may have multiple installations"
        );
    }

    #[tokio::test]
    async fn audit_events_are_append_only() {
        let dir = tempfile::tempdir().unwrap();
        let pool = init_pool(&dir.path().join("audit.sqlite3")).await.unwrap();
        let id = new_id();
        sqlx::query(
            "INSERT INTO audit_events (id, event_type, actor, target_type, action, status, created_at) \
             VALUES (?1, 'test', 'system', 'test', 'create', 'success', 1)",
        )
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

        let deleted = sqlx::query("DELETE FROM audit_events WHERE id = ?1")
            .bind(&id)
            .execute(&pool)
            .await;
        assert!(deleted.is_err());
    }
}
