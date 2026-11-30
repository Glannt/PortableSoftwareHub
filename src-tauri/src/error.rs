use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("config error: {0}")]
    Config(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Validation(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("provider error: {0}")]
    Provider(String),
    #[error("manifest sai schema: {0}")]
    Manifest(String),
    #[error("trust policy từ chối: {0}")]
    Trust(String),
    #[error("lệnh nằm ngoài allowlist: {0}")]
    ProcessDenied(String),
    #[error("lệnh vượt quá thời gian chờ")]
    ProcessTimeout,
    #[error("yêu cầu quyền Administrator chưa được xác nhận")]
    ElevationDenied,
    #[error("executable bị chính sách bảo mật từ chối: {0}")]
    ProcessPolicy(String),
    #[error("chưa có xác nhận người dùng")]
    AdoptionConsent,
    #[error("capability không được provider hỗ trợ: {0}")]
    AdoptionCapability(String),
    #[error("confidence thấp, không thể Adopt: {0}")]
    AdoptionConfidence(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config(_) => "E-CFG-001",
            Self::Database(_) => "E-DB-001",
            Self::Migration(_) => "E-DB-002",
            Self::Io(_) => "E-IO-001",
            Self::NotFound(_) => "E-NF-001",
            Self::Validation(_) => "E-VAL-001",
            Self::Cancelled => "E-SCAN-005",
            Self::Provider(_) => "E-PROV-001",
            Self::Manifest(_) => "E-PROV-003",
            Self::Trust(_) => "E-PROV-004",
            Self::ProcessDenied(_) => "E-PROC-001",
            Self::ProcessTimeout => "E-PROC-002",
            Self::ElevationDenied => "E-PROC-003",
            Self::ProcessPolicy(_) => "E-PROC-004",
            Self::AdoptionConsent => "E-ADP-004",
            Self::AdoptionCapability(_) => "E-ADP-003",
            Self::AdoptionConfidence(_) => "E-ADP-001",
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Database(_) | Self::Io(_) | Self::Provider(_) | Self::ProcessTimeout
        )
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppErrorDto {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl From<AppError> for AppErrorDto {
    fn from(error: AppError) -> Self {
        Self {
            code: error.code().to_string(),
            message: error.to_string(),
            retryable: error.retryable(),
            details: None,
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
pub type CommandResult<T> = Result<T, AppErrorDto>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codes_and_retryable_flags() {
        let dto: AppErrorDto = AppError::Config("bad".into()).into();
        assert_eq!(dto.code, "E-CFG-001");
        assert!(!dto.retryable);

        let io: AppErrorDto = AppError::Io(std::io::Error::other("disk")).into();
        assert_eq!(io.code, "E-IO-001");
        assert!(io.retryable);
    }
}
