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
    #[error("capability không được provider hỗ trợ: {0}")]
    AdoptionCapability(String),
    #[error(transparent)]
    Portal(#[from] PortalError),
    #[error(transparent)]
    Storage(#[from] StorageError),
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
            Self::AdoptionCapability(_) => "E-ADP-003",
            Self::Portal(e) => e.code(),
            Self::Storage(e) => e.reason.code(),
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Database(_)
                | Self::Io(_)
                | Self::Provider(_)
                | Self::ProcessTimeout
                | Self::Portal(PortalError::NetworkUnavailable)
        )
    }
}

/// Từ chối hoặc hỏng khi chuyển thư mục lưu trữ (ADR-0014); `item` là thư mục, tệp hay app liên quan.
#[derive(Debug, Error)]
#[error("storage move: {reason:?}: {item}")]
pub struct StorageError {
    pub reason: StorageReason,
    pub item: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageReason {
    NoSpace,
    BadPath,
    BadDrive,
    Protected,
    Overlap,
    NotEmpty,
    NotWritable,
    LinkInside,
    AppRunning,
    TooLong,
    /// Hỏng giữa chừng, mọi thứ đã về như cũ.
    MoveFailed,
    /// Còn dở; lần thử sau hoặc lần mở Hub sau làm tiếp.
    NotRestored,
    Unchanged,
    /// Còn dở: có tệp mới ở chỗ mà thư mục đã chuyển phải về.
    Conflict,
    /// Nhật ký chuyển hỏng hoặc không phải của cấu hình này.
    BadJournal,
    CloudFile,
    /// Đã đổi cài đặt nhưng không thấy bản mới: bản cũ phải được giữ.
    KeepOld,
}

impl StorageReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoSpace => "E-STO-002",
            Self::BadPath => "E-STO-003",
            Self::BadDrive => "E-STO-004",
            Self::Protected => "E-STO-005",
            Self::Overlap => "E-STO-006",
            Self::NotEmpty => "E-STO-007",
            Self::NotWritable => "E-STO-008",
            Self::LinkInside => "E-STO-009",
            Self::AppRunning => "E-STO-010",
            Self::TooLong => "E-STO-011",
            Self::MoveFailed => "E-STO-012",
            Self::NotRestored => "E-STO-013",
            Self::Unchanged => "E-STO-014",
            Self::Conflict => "E-STO-015",
            Self::BadJournal => "E-STO-016",
            Self::CloudFile => "E-STO-017",
            Self::KeepOld => "E-STO-018",
        }
    }
}

/// Lỗi của cổng Worker (ADR-0010). Thông điệp trung tính, không chứa vé/mật khẩu.
#[derive(Debug, Error)]
pub enum PortalError {
    #[error("Sai tài khoản hoặc mật khẩu.")]
    LoginFailed,
    #[error("Đăng nhập tạm thời bị khóa. Hãy thử lại sau.")]
    LoginLocked,
    #[error("Tài khoản đã bị chặn.")]
    AccountBlocked,
    #[error("Không kết nối được máy chủ cấp phép.")]
    NetworkUnavailable,
    #[error("Tài liệu từ máy chủ không hợp lệ: {0}")]
    DocumentInvalid(String),
    #[error("Chưa đăng nhập.")]
    SignedOut,
    #[error("Cài đặt không hoàn tất.")]
    InstallFailed,
    #[error("Không dùng được thư mục Ứng dụng để cài.")]
    AppsDirUnusable,
    #[error("Gỡ cài đặt không hoàn tất.")]
    UninstallFailed,
    #[error("Hub chưa được cập nhật.")]
    HubUpdateFailed,
    #[error("Key kích hoạt không đúng, đã dùng hoặc đã hết hạn.")]
    ActivationFailed,
    #[error("Dữ liệu gửi lên không hợp lệ.")]
    BadRequest,
    #[error("Tài khoản không có quyền làm việc này.")]
    Forbidden,
    #[error("Máy chủ cấp phép chưa có chức năng này.")]
    ServerOutdated,
}

impl PortalError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::LoginFailed => "PORTAL_LOGIN_FAILED",
            Self::LoginLocked => "PORTAL_LOGIN_LOCKED",
            Self::AccountBlocked => "PORTAL_ACCOUNT_BLOCKED",
            Self::NetworkUnavailable => "PORTAL_NETWORK_UNAVAILABLE",
            Self::DocumentInvalid(_) => "PORTAL_DOCUMENT_INVALID",
            Self::SignedOut => "PORTAL_SIGNED_OUT",
            Self::InstallFailed => "PORTAL_INSTALL_FAILED",
            Self::AppsDirUnusable => "PORTAL_APPS_DIR_UNUSABLE",
            Self::UninstallFailed => "PORTAL_UNINSTALL_FAILED",
            Self::HubUpdateFailed => "PORTAL_HUB_UPDATE_FAILED",
            Self::ActivationFailed => "PORTAL_ACTIVATION_FAILED",
            Self::BadRequest => "PORTAL_BAD_REQUEST",
            Self::Forbidden => "PORTAL_FORBIDDEN",
            Self::ServerOutdated => "PORTAL_SERVER_OUTDATED",
        }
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
        let details = match &error {
            AppError::Storage(e) => Some(serde_json::json!({ "item": e.item })),
            _ => None,
        };
        Self {
            code: error.code().to_string(),
            message: error.to_string(),
            retryable: error.retryable(),
            details,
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
