use crate::{
    domain::{catalog::StorageProfileDto, scanning::normalize_name},
    infrastructure::provider::web::WebReleaseSource,
};
use std::path::PathBuf;

struct CatalogEntry {
    app_key: &'static str,
    display_name: &'static str,
    identifiers: &'static [&'static str],
    installed: &'static [&'static str],
    portable: &'static [&'static str],
    note: &'static str,
}

const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        app_key: "vscode",
        display_name: "Visual Studio Code",
        identifiers: &[
            "code",
            "code.exe",
            "visual studio code",
            "microsoft.visualstudiocode",
        ],
        installed: &[
            "%APPDATA%\\Code\\User\\",
            "%USERPROFILE%\\.vscode\\extensions\\",
        ],
        portable: &[
            "<APP>\\data\\user-data\\User\\",
            "<APP>\\data\\extensions\\",
        ],
        note: "Portable cần tạo thủ công thư mục data cạnh Code.exe trước lần chạy đầu;\
               nếu không VS Code vẫn ghi vào AppData.",
    },
    CatalogEntry {
        app_key: "antigravity",
        display_name: "Google Antigravity",
        identifiers: &["antigravity", "antigravity.exe", "google antigravity"],
        installed: &[
            "%APPDATA%\\Antigravity\\User\\",
            "%USERPROFILE%\\.antigravity\\extensions\\",
            "%USERPROFILE%\\.gemini\\",
        ],
        portable: &[
            "<APP>\\data\\user-data\\User\\",
            "<APP>\\data\\extensions\\",
            "%USERPROFILE%\\.gemini\\",
        ],
        note: "Cấu hình CLI/Agent vẫn ưu tiên %USERPROFILE%\\.gemini\\ trừ khi đặt\
               GEMINI_CLI_HOME trỏ vào thư mục portable.",
    },
    CatalogEntry {
        app_key: "jetbrains",
        display_name: "JetBrains IDE",
        identifiers: &[
            "idea",
            "idea64",
            "idea.exe",
            "idea64.exe",
            "pycharm",
            "pycharm64",
            "webstorm",
            "webstorm64",
            "intellij idea",
            "jetbrains",
        ],
        installed: &[
            "%APPDATA%\\JetBrains\\<Product><Version>\\",
            "%LOCALAPPDATA%\\JetBrains\\<Product><Version>\\",
        ],
        portable: &[
            "<APP>\\config\\",
            "<APP>\\system\\",
            "<APP>\\plugins\\",
            "<APP>\\log\\",
        ],
        note: "Zip không tự portable: bỏ comment 4 dòng idea.config.path, idea.system.path,\
               idea.plugins.path, idea.log.path trong bin\\idea.properties (${idea.home.path}).",
    },
];

fn env_or(raw: &str, key: &str, fallback: Option<PathBuf>) -> String {
    std::env::var(key).unwrap_or_else(|_| {
        fallback
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| raw.to_string())
    })
}

fn expand(template: &str, app_dir: &str) -> String {
    template
        .replace(
            "%APPDATA%",
            &env_or("%APPDATA%", "APPDATA", dirs::config_dir()),
        )
        .replace(
            "%LOCALAPPDATA%",
            &env_or("%LOCALAPPDATA%", "LOCALAPPDATA", dirs::cache_dir()),
        )
        .replace(
            "%USERPROFILE%",
            &env_or("%USERPROFILE%", "USERPROFILE", dirs::home_dir()),
        )
        .replace("<APP>", app_dir)
}

fn profile_for(entry: &CatalogEntry, app_dir: &str) -> StorageProfileDto {
    StorageProfileDto {
        app_key: entry.app_key.into(),
        display_name: entry.display_name.into(),
        installed_paths: entry.installed.iter().map(|p| expand(p, app_dir)).collect(),
        portable_paths: entry.portable.iter().map(|p| expand(p, app_dir)).collect(),
        note: entry.note.into(),
    }
}

fn find_entry(raw_name: &str) -> Option<&'static CatalogEntry> {
    let needle = normalize_name(raw_name);
    if needle.is_empty() {
        return None;
    }
    CATALOG.iter().find(|entry| {
        entry
            .identifiers
            .iter()
            .any(|id| normalize_name(id) == needle || needle.contains(&normalize_name(id)))
    })
}

/// Nhận diện app theo tên/executable/package id đã normalize.
pub fn match_profile(raw_name: &str) -> Option<StorageProfileDto> {
    find_entry(raw_name).map(|entry| profile_for(entry, "<thư mục app>"))
}

/// Trả profile kèm đường dẫn portable thực tế khi đã biết thư mục cài.
pub fn match_profile_at(raw_name: &str, app_dir: &str) -> Option<StorageProfileDto> {
    find_entry(raw_name).map(|entry| profile_for(entry, app_dir))
}

/// Nhãn folder lớn ("IDEs", "Tools", "Browsers") dùng để gom finding.
/// Ưu tiên từ khóa trong đường dẫn, sau đó đến tên app/catalog.
pub fn app_category(raw_name: &str, path: Option<&str>) -> &'static str {
    let lowered_path = path.unwrap_or_default().replace('/', "\\").to_lowercase();
    if contains_token(&lowered_path, &["ide", "ides", "jetbrains"]) {
        return "ide";
    }
    if contains_token(&lowered_path, &["browser", "browsers"]) {
        return "browser";
    }
    if contains_token(
        &lowered_path,
        &["tool", "tools", "util", "utils", "utility"],
    ) {
        return "tool";
    }

    let needle = normalize_name(raw_name);
    if needle.contains("visual studio code")
        || needle.contains("jetbrains")
        || needle.contains("intellij")
        || needle.contains("antigravity")
        || matches!(
            needle.as_str(),
            "code" | "idea" | "idea64" | "pycharm" | "webstorm"
        )
    {
        return "ide";
    }
    if ["chrome", "msedge", "firefox", "brave", "vivaldi"]
        .iter()
        .any(|name| needle.contains(name))
    {
        return "browser";
    }
    "unknown"
}

fn contains_token(haystack: &str, tokens: &[&str]) -> bool {
    haystack
        .split('\\')
        .any(|part| tokens.iter().any(|token| part.trim() == *token))
}

/// Nguồn web để lấy version mới nhất. Chỉ trả về khi có endpoint công khai,
/// đã xác nhận — không đoán repo/app khác (tránh hiển thị version sai).
pub fn web_release_source(raw_name: &str) -> Option<WebReleaseSource> {
    let needle = normalize_name(raw_name);
    if needle.is_empty() {
        return None;
    }

    // packageId dạng "owner/repo" được ưu tiên vì là mapping rõ ràng nhất.
    if let Some((owner, repo)) = raw_name.split_once('/') {
        if !owner.trim().is_empty() && !repo.trim().is_empty() {
            return Some(WebReleaseSource::GitHub {
                owner: owner.trim().to_string(),
                repo: repo.trim().to_string(),
            });
        }
    }

    if needle.contains("visual studio code")
        || needle == "code"
        || needle == "code.exe"
        || needle == "vscode"
    {
        return Some(WebReleaseSource::GitHub {
            owner: "microsoft".into(),
            repo: "vscode".into(),
        });
    }
    if needle.contains("intellij idea") || needle == "idea" || needle == "idea64" {
        return Some(WebReleaseSource::JetBrains { code: "IIU".into() });
    }
    if needle.contains("pycharm") {
        return Some(WebReleaseSource::JetBrains { code: "PCP".into() });
    }
    if needle.contains("webstorm") {
        return Some(WebReleaseSource::JetBrains { code: "WS".into() });
    }
    // Antigravity chưa có releases API công khai → không tự đoán.
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_three_documented_apps() {
        assert_eq!(match_profile("Code.exe").unwrap().app_key, "vscode");
        assert_eq!(match_profile("Antigravity").unwrap().app_key, "antigravity");
        assert_eq!(match_profile("WebStorm64").unwrap().app_key, "jetbrains");
        assert!(match_profile("notepad").is_none());
    }

    #[test]
    fn web_source_only_uses_confirmed_public_endpoints() {
        assert_eq!(
            web_release_source("Visual Studio Code"),
            Some(WebReleaseSource::GitHub {
                owner: "microsoft".into(),
                repo: "vscode".into()
            })
        );
        assert_eq!(
            web_release_source("IntelliJ IDEA 2026.1.1"),
            Some(WebReleaseSource::JetBrains { code: "IIU".into() })
        );
        assert_eq!(
            web_release_source("microsoft/vscode"),
            Some(WebReleaseSource::GitHub {
                owner: "microsoft".into(),
                repo: "vscode".into()
            })
        );
        assert!(web_release_source("Google Antigravity").is_none());
        assert!(web_release_source("notepad").is_none());
    }

    #[test]
    fn app_category_prefers_the_containing_folder_then_the_name() {
        assert_eq!(
            app_category("Antigravity", Some(r"D:\Dev\IDEs\Antigravity")),
            "ide"
        );
        assert_eq!(app_category("Bruno", Some(r"C:\Tools\Bruno")), "tool");
        assert_eq!(
            app_category("Firefox", Some(r"E:\Browsers\Firefox")),
            "browser"
        );
        assert_eq!(app_category("Visual Studio Code", None), "ide");
        assert_eq!(
            app_category("Some Random App", Some(r"D:\Stuff\Some Random App")),
            "unknown"
        );
    }

    #[test]
    fn portable_paths_are_relative_to_app_directory() {
        let profile = match_profile_at("Code.exe", "D:\\Tools\\VSCode").unwrap();
        assert!(profile.portable_paths[0].starts_with("D:\\Tools\\VSCode\\data\\"));
        assert!(profile.note.contains("data"));
    }
}
