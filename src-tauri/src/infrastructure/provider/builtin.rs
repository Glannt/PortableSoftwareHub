use crate::domain::provider::{
    BuiltinProvider, ProviderCapabilities, ProviderCapability, TrustLevel,
};

/// Capability matrix cho 3 provider MVP. Endpoint/API chưa xác nhận được thể hiện bằng
/// `install/update = false` trên GitHub (conditional → UI hiện Manual/Unsupported).
pub fn builtin_providers() -> Vec<BuiltinProvider> {
    vec![
        BuiltinProvider {
            id: "winget".into(),
            code: "winget".into(),
            display_name: "WinGet".into(),
            capabilities: ProviderCapabilities::from_enabled(&[
                ProviderCapability::Search,
                ProviderCapability::ListInstalled,
                ProviderCapability::ResolveVersion,
                ProviderCapability::ListReleases,
                ProviderCapability::Install,
                ProviderCapability::Update,
                ProviderCapability::Uninstall,
                ProviderCapability::VerifySignature,
            ]),
            trust_level: TrustLevel::Official,
            homepage_url: Some("https://learn.microsoft.com/windows/package-manager/".into()),
        },
        BuiltinProvider {
            id: "scoop".into(),
            code: "scoop".into(),
            display_name: "Scoop".into(),
            capabilities: ProviderCapabilities::from_enabled(&[
                ProviderCapability::Search,
                ProviderCapability::ListInstalled,
                ProviderCapability::ResolveVersion,
                ProviderCapability::ListReleases,
                ProviderCapability::Install,
                ProviderCapability::Update,
                ProviderCapability::Uninstall,
            ]),
            trust_level: TrustLevel::Trusted,
            homepage_url: Some("https://scoop.sh/".into()),
        },
        BuiltinProvider {
            id: "chocolatey".into(),
            code: "chocolatey".into(),
            display_name: "Chocolatey".into(),
            capabilities: ProviderCapabilities::from_enabled(&[
                ProviderCapability::Search,
                ProviderCapability::ListInstalled,
                ProviderCapability::ResolveVersion,
                ProviderCapability::ListReleases,
                ProviderCapability::Install,
                ProviderCapability::Update,
                ProviderCapability::Uninstall,
            ]),
            trust_level: TrustLevel::Trusted,
            homepage_url: Some("https://community.chocolatey.org/".into()),
        },
        BuiltinProvider {
            id: "github".into(),
            code: "github".into(),
            display_name: "GitHub Releases".into(),
            capabilities: ProviderCapabilities::from_enabled(&[
                ProviderCapability::Search,
                ProviderCapability::ResolveVersion,
                ProviderCapability::ListReleases,
                ProviderCapability::Download,
                ProviderCapability::VerifySignature,
            ]),
            trust_level: TrustLevel::Trusted,
            homepage_url: Some("https://github.com/".into()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_matrix_matches_design() {
        let providers = builtin_providers();
        assert_eq!(providers.len(), 4);
        assert!(providers.iter().any(|p| p.id == "chocolatey"));
        let github = providers.iter().find(|p| p.id == "github").unwrap();
        assert!(github.capabilities.list_releases && github.capabilities.download);
        assert!(!github.capabilities.install && !github.capabilities.uninstall);
        let winget = providers.iter().find(|p| p.id == "winget").unwrap();
        assert!(winget.capabilities.list_installed && winget.capabilities.update);
    }
}
