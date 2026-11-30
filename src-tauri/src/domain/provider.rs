use serde::{Deserialize, Serialize};

/// Mọi capability provider có thể khai báo. UI ẩn action khi capability không được phép.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderCapability {
    Search,
    ListInstalled,
    ResolveVersion,
    ListReleases,
    Download,
    Install,
    Update,
    Uninstall,
    VerifySignature,
}

impl ProviderCapability {
    pub const ALL: [Self; 9] = [
        Self::Search,
        Self::ListInstalled,
        Self::ResolveVersion,
        Self::ListReleases,
        Self::Download,
        Self::Install,
        Self::Update,
        Self::Uninstall,
        Self::VerifySignature,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::ListInstalled => "listInstalled",
            Self::ResolveVersion => "resolveVersion",
            Self::ListReleases => "listReleases",
            Self::Download => "download",
            Self::Install => "install",
            Self::Update => "update",
            Self::Uninstall => "uninstall",
            Self::VerifySignature => "verifySignature",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cap| cap.as_str() == raw)
    }

    /// Capability có side-effect phải có consent riêng từ user (ADR-0004).
    pub fn requires_consent(self) -> bool {
        matches!(
            self,
            Self::Download | Self::Install | Self::Update | Self::Uninstall
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilities {
    pub search: bool,
    pub list_installed: bool,
    pub resolve_version: bool,
    pub list_releases: bool,
    pub download: bool,
    pub install: bool,
    pub update: bool,
    pub uninstall: bool,
    pub verify_signature: bool,
}

impl ProviderCapabilities {
    pub fn from_enabled(enabled: &[ProviderCapability]) -> Self {
        let mut caps = Self::default();
        for cap in enabled {
            caps.set(*cap, true);
        }
        caps
    }

    pub fn set(&mut self, cap: ProviderCapability, enabled: bool) {
        match cap {
            ProviderCapability::Search => self.search = enabled,
            ProviderCapability::ListInstalled => self.list_installed = enabled,
            ProviderCapability::ResolveVersion => self.resolve_version = enabled,
            ProviderCapability::ListReleases => self.list_releases = enabled,
            ProviderCapability::Download => self.download = enabled,
            ProviderCapability::Install => self.install = enabled,
            ProviderCapability::Update => self.update = enabled,
            ProviderCapability::Uninstall => self.uninstall = enabled,
            ProviderCapability::VerifySignature => self.verify_signature = enabled,
        }
    }

    pub fn has(self, cap: ProviderCapability) -> bool {
        match cap {
            ProviderCapability::Search => self.search,
            ProviderCapability::ListInstalled => self.list_installed,
            ProviderCapability::ResolveVersion => self.resolve_version,
            ProviderCapability::ListReleases => self.list_releases,
            ProviderCapability::Download => self.download,
            ProviderCapability::Install => self.install,
            ProviderCapability::Update => self.update,
            ProviderCapability::Uninstall => self.uninstall,
            ProviderCapability::VerifySignature => self.verify_signature,
        }
    }

    pub fn enabled(self) -> Vec<ProviderCapability> {
        ProviderCapability::ALL
            .into_iter()
            .filter(|cap| self.has(*cap))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrustLevel {
    Untrusted,
    Community,
    Trusted,
    Official,
}

impl TrustLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Untrusted => "untrusted",
            Self::Community => "community",
            Self::Trusted => "trusted",
            Self::Official => "official",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "untrusted" => Some(Self::Untrusted),
            "community" => Some(Self::Community),
            "trusted" => Some(Self::Trusted),
            "official" => Some(Self::Official),
            _ => None,
        }
    }

    pub fn meets(self, minimum: Self) -> bool {
        self >= minimum
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDescriptor {
    pub id: String,
    pub code: String,
    pub display_name: String,
    pub kind: String,
    pub trust_level: TrustLevel,
    pub enabled: bool,
    pub capabilities: ProviderCapabilities,
    pub granted_capabilities: Vec<ProviderCapability>,
    pub adapter_version: String,
    pub homepage_url: Option<String>,
}

impl ProviderDescriptor {
    /// Read-only capability được phép khi provider bật; capability có side-effect cần grant + trust.
    pub fn allows(&self, cap: ProviderCapability) -> bool {
        if !self.enabled || !self.capabilities.has(cap) {
            return false;
        }
        if cap.requires_consent() {
            let min_trust = if matches!(cap, ProviderCapability::Uninstall) {
                TrustLevel::Trusted
            } else {
                TrustLevel::Community
            };
            self.trust_level.meets(min_trust) && self.granted_capabilities.contains(&cap)
        } else {
            true
        }
    }

    pub fn effective_capabilities(&self) -> Vec<ProviderCapability> {
        ProviderCapability::ALL
            .into_iter()
            .filter(|cap| self.allows(*cap))
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderGrantRequest {
    pub provider_id: String,
    pub capability: ProviderCapability,
    pub allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityCheckDto {
    pub provider_id: String,
    pub capability: ProviderCapability,
    pub allowed: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStrategyDto {
    pub provider_id: String,
    pub provider_name: String,
    pub capability: ProviderCapability,
    pub score: i64,
    pub reason: String,
    pub requires_elevation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinProvider {
    pub id: String,
    pub code: String,
    pub display_name: String,
    pub capabilities: ProviderCapabilities,
    pub trust_level: TrustLevel,
    pub homepage_url: Option<String>,
}

/// Provider chỉ khai báo metadata/capability; application layer quyết định strategy.
pub trait PackageSource: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    fn trust_level(&self) -> TrustLevel;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_default_to_closed() {
        let caps = ProviderCapabilities::default();
        assert!(!caps.update && !caps.install && !caps.uninstall);
        assert!(caps.enabled().is_empty());
    }

    #[test]
    fn capability_serde_uses_camel_case() {
        let cap = ProviderCapability::ListInstalled;
        assert_eq!(cap.as_str(), "listInstalled");
        assert_eq!(
            serde_json::to_string(&cap).unwrap(),
            "\"listInstalled\"".to_string()
        );
        assert_eq!(
            ProviderCapability::parse("verifySignature"),
            Some(ProviderCapability::VerifySignature)
        );
    }

    #[test]
    fn consent_required_for_side_effects_only() {
        assert!(ProviderCapability::Install.requires_consent());
        assert!(ProviderCapability::Uninstall.requires_consent());
        assert!(!ProviderCapability::Search.requires_consent());
        assert!(!ProviderCapability::ResolveVersion.requires_consent());
    }

    #[test]
    fn descriptor_gates_read_only_and_granted_capabilities() {
        let caps = ProviderCapabilities::from_enabled(&[
            ProviderCapability::Search,
            ProviderCapability::Install,
            ProviderCapability::Uninstall,
        ]);
        let mut provider = ProviderDescriptor {
            id: "winget".into(),
            code: "winget".into(),
            display_name: "WinGet".into(),
            kind: "builtin".into(),
            trust_level: TrustLevel::Official,
            enabled: true,
            capabilities: caps,
            granted_capabilities: vec![ProviderCapability::Install],
            adapter_version: "1".into(),
            homepage_url: None,
        };
        assert!(provider.allows(ProviderCapability::Search));
        assert!(provider.allows(ProviderCapability::Install));
        assert!(!provider.allows(ProviderCapability::Uninstall));
        assert!(!provider.allows(ProviderCapability::Update));

        provider.trust_level = TrustLevel::Untrusted;
        assert!(!provider.allows(ProviderCapability::Install));
    }
}
