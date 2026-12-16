use crate::{error::AppResult, infrastructure::database, state::AppState};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthDto {
    pub ok: bool,
    pub version: String,
    pub database: String,
    pub config_path: String,
    pub migrations: i64,
}

pub async fn read(
    pool: &sqlx::SqlitePool,
    config_path: &Path,
    db_path: &Path,
) -> AppResult<HealthDto> {
    Ok(HealthDto {
        ok: true,
        version: env!("CARGO_PKG_VERSION").to_string(),
        database: db_path.to_string_lossy().into_owned(),
        config_path: config_path.to_string_lossy().into_owned(),
        migrations: database::migration_count(pool).await?,
    })
}

pub async fn from_state(state: &AppState) -> AppResult<HealthDto> {
    read(&state.pool, &state.config_path, &state.db_path).await
}
