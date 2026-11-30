use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateJobDto {
    pub id: String,
    pub installation_id: String,
    pub state: String,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    pub error_code: Option<String>,
    pub created_at: i64,
    /// verification result — install bị chặn nếu không phải verified.
    pub signature_status: String,
    pub actual_sha256: Option<String>,
    pub staging_path: Option<String>,
    pub command_preview: Vec<String>,
}

/// Bộ đóng gói silent được phép. Không nhận switch tuỳ ý từ manifest từ xa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallerKind {
    Msi,
    Inno,
    Nsis,
}

impl InstallerKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "msi" => Some(Self::Msi),
            "inno" | "innosetup" => Some(Self::Inno),
            "nsis" => Some(Self::Nsis),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Msi => "msi",
            Self::Inno => "inno",
            Self::Nsis => "nsis",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreviewDto {
    pub installation_id: String,
    pub application_name: String,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub download_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub installer_kind: InstallerKind,
    /// Argv chính xác sẽ chạy; chỉ là preview, không thực thi.
    pub command_preview: Vec<String>,
    /// Lý do không thể cài đặt (thiếu URL/hash/signature/grant/consent...).
    pub blockers: Vec<String>,
    pub can_install: bool,
    pub provider_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePrepareRequest {
    pub installation_id: String,
    /// Bắt buộc true — không có auto download.
    pub consent: bool,
    pub installer_kind: String,
    /// Hash do user dán từ nguồn chính thức nếu manifest không có.
    #[serde(default)]
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExecuteRequest {
    pub job_id: String,
    /// Xác nhận lại ngay trước khi spawn installer.
    pub consent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationResultDto {
    pub sha256: Option<String>,
    pub sha256_matches: bool,
    pub signature_status: String,
    pub verified: bool,
}
