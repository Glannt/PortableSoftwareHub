use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryDto {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub url: String,
    pub kind: String,
    pub trust_level: String,
    pub enabled: bool,
}

/// Bản đồ lưu trữ installed/portable của một app (dữ liệu local, không network).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageProfileDto {
    pub app_key: String,
    pub display_name: String,
    pub installed_paths: Vec<String>,
    pub portable_paths: Vec<String>,
    pub note: String,
}
