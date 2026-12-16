use crate::{
    config::{save, AppConfig, StorageRoots},
    domain::time::now_millis,
    error::AppResult,
    infrastructure::database::validation,
};
use sqlx::SqlitePool;
use std::{path::Path, path::PathBuf};

fn entries(roots: &StorageRoots) -> [(&'static str, &Path); 6] {
    [
        ("apps", &roots.apps),
        ("downloads", &roots.downloads),
        ("cache", &roots.cache),
        ("backups", &roots.backups),
        ("repository", &roots.repository),
        ("logs", &roots.logs),
    ]
}

pub async fn ensure_roots(pool: &SqlitePool, roots: &StorageRoots) -> AppResult<()> {
    let now = now_millis();
    for (key, path) in entries(roots) {
        sqlx::query(
            "INSERT INTO storage_locations (key, path, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(key) DO UPDATE SET path = excluded.path, updated_at = excluded.updated_at",
        )
        .bind(key)
        .bind(path.to_string_lossy().into_owned())
        .bind(now)
        .bind(now)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn set_roots(
    pool: &SqlitePool,
    config_path: &Path,
    config: &mut AppConfig,
    roots: StorageRoots,
) -> AppResult<()> {
    for (_, path) in entries(&roots) {
        if path.as_os_str().is_empty() {
            return Err(validation("Đường dẫn storage không được để trống."));
        }
        if !path.is_absolute() {
            return Err(validation("Storage root phải là đường dẫn tuyệt đối."));
        }
    }

    config.storage = roots.clone();
    save(config_path, config)?;
    ensure_roots(pool, &roots).await
}

pub fn default_db_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("portable-hub.sqlite3")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::load_or_init, infrastructure::database::init_pool};

    fn roots_at(base: &Path) -> StorageRoots {
        StorageRoots {
            apps: base.join("Apps"),
            downloads: base.join("Downloads"),
            cache: base.join("Cache"),
            backups: base.join("Backups"),
            repository: base.join("Repository"),
            logs: base.join("Logs"),
        }
    }

    #[tokio::test]
    async fn set_roots_persists_config_and_database_rows() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("hub.sqlite3");
        let config_path = dir.path().join("config.toml");
        let pool = init_pool(&db_path).await.unwrap();
        let mut config = AppConfig::default();

        let roots = roots_at(dir.path());
        set_roots(&pool, &config_path, &mut config, roots.clone())
            .await
            .unwrap();

        let persisted = load_or_init(&config_path).unwrap();
        assert_eq!(persisted.storage, roots);

        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM storage_locations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count.0, 6);

        let apps: (String,) =
            sqlx::query_as("SELECT path FROM storage_locations WHERE key = 'apps'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(apps.0, roots.apps.to_string_lossy());
    }

    #[tokio::test]
    async fn set_roots_rejects_invalid_paths_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let pool = init_pool(&dir.path().join("hub.sqlite3")).await.unwrap();
        let mut config = AppConfig::default();

        let mut roots = roots_at(dir.path());
        roots.apps = PathBuf::from("relative/Apps");
        let err = set_roots(&pool, &config_path, &mut config, roots)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "E-VAL-001");
        assert!(!config_path.exists());

        let mut roots = roots_at(dir.path());
        roots.logs = PathBuf::new();
        assert!(set_roots(&pool, &config_path, &mut config, roots)
            .await
            .is_err());
    }
}
