use crate::domain::provider::ProviderCapability;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionPreviewDto {
    pub installation_id: String,
    pub application_id: String,
    pub application_name: String,
    pub install_path: String,
    pub identity_confidence: String,
    pub provider_id: Option<String>,
    pub package_id: Option<String>,
    pub detected_updater: Option<String>,
    pub instances: Vec<String>,
    pub user_data_paths: Vec<String>,
    pub granted_capabilities: Vec<ProviderCapability>,
    pub available_capabilities: Vec<ProviderCapability>,
    pub requires_elevation: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptRequest {
    pub installation_id: String,
    pub capabilities: Vec<ProviderCapability>,
    /// Bắt buộc `true`; UI không được gửi ngầm.
    pub consent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptionRecordDto {
    pub id: String,
    pub installation_id: String,
    pub state: String,
    pub granted_capabilities: Vec<ProviderCapability>,
    pub consented_at: Option<i64>,
    pub management_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionCheckDto {
    pub installation_id: String,
    pub state: String,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    /// Nguồn của latest_version: `none` | `local` | `web`.
    /// UI dùng field này để không bao giờ ghi "trên web" khi chỉ đọc cache local.
    pub latest_source: String,
    pub changelog: Option<String>,
    pub strategy_ids: Vec<String>,
    pub provider_id: Option<String>,
    pub reason: String,
}
