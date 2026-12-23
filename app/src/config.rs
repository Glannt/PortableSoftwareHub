use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRoots {
    pub apps: PathBuf,
    pub downloads: PathBuf,
    pub cache: PathBuf,
    pub backups: PathBuf,
    pub repository: PathBuf,
    pub logs: PathBuf,
}

impl StorageRoots {
    /// Theo thứ tự khai báo, cũng là thứ tự các dòng ở trang Cài đặt.
    pub fn paths(&self) -> [&PathBuf; 6] {
        [
            &self.apps,
            &self.downloads,
            &self.cache,
            &self.backups,
            &self.repository,
            &self.logs,
        ]
    }

    pub fn from_paths(paths: [PathBuf; 6]) -> Self {
        let [apps, downloads, cache, backups, repository, logs] = paths;
        Self {
            apps,
            downloads,
            cache,
            backups,
            repository,
            logs,
        }
    }
}

impl Default for StorageRoots {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"));
        let base = home.join("PortableHub");
        Self {
            apps: base.join("Apps"),
            downloads: base.join("Downloads"),
            cache: base.join("Cache"),
            backups: base.join("Backups"),
            repository: base.join("Repository"),
            logs: base.join("Logs"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanConfig {
    pub quick_on_startup: bool,
    pub deep_schedule: String,
    pub max_concurrency: usize,
    pub exclusions: Vec<String>,
    /// Thư mục quét đã lưu, dùng lại cho các lần scan sau. `default` để tương thích config cũ.
    #[serde(default)]
    pub targets: Vec<String>,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            quick_on_startup: true,
            deep_schedule: "manual".into(),
            max_concurrency: 8,
            exclusions: vec![
                "**/node_modules/**".into(),
                "**/.venv/**".into(),
                "**/target/**".into(),
            ],
            targets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyConfig {
    pub usage_tracking: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupConfig {
    pub default_retention: usize,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            default_retention: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConfig {
    pub require_confirmation: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            require_confirmation: true,
        }
    }
}

/// URL do người dùng cung cấp cho app portable. Hub chỉ đọc, không tải/cài.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebUrlMapping {
    /// Tên app hoặc packageId để đối chiếu (không phân biệt hoa thường).
    pub app_name: String,
    /// URL trang web, trang releases hoặc file download. Chỉ http/https.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    /// Chỉ executable có tên/đường dẫn nằm trong allowlist này được phép chạy.
    pub allowlist: Vec<String>,
    pub allow_file_url_manifest: bool,
    pub default_timeout_ms: u64,
    /// Mapping URL do user nhập; dùng khi catalog không có endpoint xác nhận.
    #[serde(default)]
    pub web_urls: Vec<WebUrlMapping>,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            allowlist: vec![
                "winget.exe".into(),
                "scoop.cmd".into(),
                "scoop.ps1".into(),
                "choco.exe".into(),
                "msiexec.exe".into(),
                "powershell.exe".into(),
                "git.exe".into(),
                "7z.exe".into(),
            ],
            allow_file_url_manifest: false,
            default_timeout_ms: 120_000,
            web_urls: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub storage: StorageRoots,
    pub scan: ScanConfig,
    pub privacy: PrivacyConfig,
    pub backup: BackupConfig,
    pub update: UpdateConfig,
    /// Field mới có default để config.toml của M1/M2 vẫn load được.
    #[serde(default)]
    pub provider: ProviderConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub moved: MovedConfig,
}

/// Dấu vết của các lần chuyển thư mục lưu trữ. Nằm trong config để ghi cùng một lần với `storage`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MovedConfig {
    /// Junction do Hub tạo ở các chỗ cũ của thư mục Ứng dụng (ADR-0014).
    pub apps_links: Vec<AppsLink>,
    /// Thư mục nhật ký cũ, chuyển nốt ở lần mở Hub sau.
    pub old_logs: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppsLink {
    pub path: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Việc làm khi đóng cửa sổ chính.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    #[default]
    Ask,
    Tray,
    Quit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub close_action: CloseAction,
}

pub fn config_dir() -> AppResult<PathBuf> {
    dirs::config_dir()
        .map(|dir| dir.join("PortableSoftwareHub"))
        .ok_or_else(|| AppError::Config("Không xác định được config directory.".into()))
}

pub fn config_path() -> AppResult<PathBuf> {
    let dir = config_dir()?;
    fs::create_dir_all(&dir)?;
    Ok(dir.join("config.toml"))
}

pub fn load_or_init(path: &Path) -> AppResult<AppConfig> {
    if path.exists() {
        let content = fs::read_to_string(path)?;
        let mut config: AppConfig = toml::from_str(&content)
            .map_err(|e| AppError::Config(format!("config.toml invalid: {e}")))?;
        // Config từ bản trước có thể thiếu executable allowlist mới (choco.exe).
        // Bổ sung default và ghi lại để tra cứu version qua Chocolatey không bị deny.
        let defaults = ProviderConfig::default();
        let mut changed = false;
        for entry in defaults.allowlist {
            if !config
                .provider
                .allowlist
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&entry))
            {
                config.provider.allowlist.push(entry);
                changed = true;
            }
        }
        if changed {
            save(path, &config)?;
        }
        Ok(config)
    } else {
        let config = AppConfig::default();
        save(path, &config)?;
        Ok(config)
    }
}

pub fn save(path: &Path, config: &AppConfig) -> AppResult<()> {
    let content = toml::to_string_pretty(config)
        .map_err(|e| AppError::Config(format!("serialize config failed: {e}")))?;
    Ok(crate::window_state::write_whole(path, &content)?)
}

/// Sửa `config` (bản đang dùng trong bộ nhớ) và ghi xuống `path`. Ghi lỗi thì `config` giữ giá trị
/// cũ, khớp với tệp.
pub fn update(
    path: &Path,
    config: &mut AppConfig,
    change: impl FnOnce(&mut AppConfig),
) -> AppResult<()> {
    let mut changed = config.clone();
    change(&mut changed);
    save(path, &changed)?;
    *config = changed;
    Ok(())
}

pub fn save_theme(path: &Path, config: &mut AppConfig, mode: ThemeMode) -> AppResult<()> {
    update(path, config, |c| c.ui.theme = mode)
}

pub fn save_close_action(
    path: &Path,
    config: &mut AppConfig,
    action: CloseAction,
) -> AppResult<()> {
    update(path, config, |c| c.ui.close_action = action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_through_toml() {
        let config = AppConfig::default();
        let encoded = toml::to_string_pretty(&config).unwrap();
        let decoded: AppConfig = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, config);
    }

    #[test]
    fn defaults_respect_privacy_and_backup_decisions() {
        assert!(!AppConfig::default().privacy.usage_tracking);
        assert_eq!(AppConfig::default().backup.default_retention, 2);
    }

    #[test]
    fn ui_theme_defaults_to_system_and_parses_lowercase() {
        let legacy = toml::to_string_pretty(&AppConfig::default())
            .unwrap()
            .replace("[ui]", "")
            .replace("theme = \"system\"", "");
        let decoded: AppConfig = toml::from_str(&legacy).unwrap();
        assert_eq!(decoded.ui.theme, ThemeMode::System);
        let dark: UiConfig = toml::from_str("theme = \"dark\"").unwrap();
        assert_eq!(dark.theme, ThemeMode::Dark);
    }

    #[test]
    fn theme_round_trips_and_old_config_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let legacy = toml::to_string_pretty(&AppConfig::default())
            .unwrap()
            .replace("[ui]", "")
            .replace("theme = \"system\"", "");
        fs::write(&path, legacy).unwrap();

        let mut config = load_or_init(&path).unwrap();
        assert_eq!(config.ui.theme, ThemeMode::System);

        save_theme(&path, &mut config, ThemeMode::Dark).unwrap();
        assert_eq!(config.ui.theme, ThemeMode::Dark);
        assert_eq!(load_or_init(&path).unwrap().ui.theme, ThemeMode::Dark);
    }

    #[test]
    fn close_action_defaults_to_ask_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // Tệp của bản trước: có [ui] nhưng chưa có close_action.
        let legacy = toml::to_string_pretty(&AppConfig::default())
            .unwrap()
            .replace("close_action = \"ask\"", "");
        assert!(!legacy.contains("close_action"));
        fs::write(&path, legacy).unwrap();
        let mut config = load_or_init(&path).unwrap();
        assert_eq!(config.ui.close_action, CloseAction::Ask);

        for action in [CloseAction::Tray, CloseAction::Quit, CloseAction::Ask] {
            save_close_action(&path, &mut config, action).unwrap();
            assert_eq!(load_or_init(&path).unwrap().ui.close_action, action);
        }

        let missing = dir.path().join("không có/config.toml");
        assert!(save_close_action(&missing, &mut config, CloseAction::Quit).is_err());
        assert_eq!(config.ui.close_action, CloseAction::Ask);
    }

    #[test]
    fn moved_folders_round_trip_and_old_files_have_none() {
        let mut config = AppConfig::default();
        config.moved.apps_links.push(AppsLink {
            path: r"C:\PortableHub\Apps".into(),
            target: r"D:\Kho dữ liệu\Apps".into(),
        });
        config.moved.old_logs.push(r"C:\PortableHub\Logs".into());
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<AppConfig>(&text).unwrap(), config);

        let old = text.split("[moved]").next().unwrap();
        assert!(!old.contains("old_logs") && !old.contains("oldLogs"));
        let loaded: AppConfig = toml::from_str(old).unwrap();
        assert_eq!(loaded.moved, MovedConfig::default());
        assert_eq!(loaded.storage, config.storage);
    }

    #[test]
    fn provider_defaults_include_chocolatey_and_empty_web_urls() {
        let provider = ProviderConfig::default();
        assert!(provider.allowlist.iter().any(|entry| entry == "choco.exe"));
        assert!(provider.web_urls.is_empty());
    }

    #[test]
    fn loading_legacy_config_adds_missing_allowlist_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut legacy = AppConfig::default();
        legacy
            .provider
            .allowlist
            .retain(|entry| entry != "choco.exe");
        fs::write(&path, toml::to_string_pretty(&legacy).unwrap()).unwrap();

        let loaded = load_or_init(&path).unwrap();

        assert!(loaded
            .provider
            .allowlist
            .iter()
            .any(|entry| entry == "choco.exe"));
        let persisted: AppConfig = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(persisted
            .provider
            .allowlist
            .iter()
            .any(|entry| entry == "choco.exe"));
    }
}
