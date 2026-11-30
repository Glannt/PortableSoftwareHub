use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationDto {
    pub id: String,
    pub application_id: String,
    pub application_name: String,
    /// Nhóm folder lớn: ide | browser | tool | unknown.
    pub category: Option<String>,
    pub install_path: String,
    pub executable_path: Option<String>,
    pub install_type: String,
    pub management_status: String,
    pub installed_version: Option<String>,
    pub version_confidence: String,
    pub provider_id: Option<String>,
    pub package_id: Option<String>,
    pub update_capability: String,
    pub last_scanned_at: Option<String>,
}
