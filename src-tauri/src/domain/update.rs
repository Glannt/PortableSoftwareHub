use serde::{Deserialize, Serialize};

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
