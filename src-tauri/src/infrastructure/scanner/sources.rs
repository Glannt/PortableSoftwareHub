use crate::domain::scanning::{normalize_name, normalize_path, ScanEvidence};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use walkdir::WalkDir;
use winreg::{enums::HKEY_CURRENT_USER, enums::HKEY_LOCAL_MACHINE, RegKey};

#[derive(Debug, Clone)]
pub struct RawFinding {
    pub source: &'static str,
    pub name: String,
    pub path: Option<String>,
    pub evidence: ScanEvidence,
    pub install_type: &'static str,
}

/// Kết quả deep walk. `files_by_drive` là số file THỰC tế đếm được trên từng
/// volume được walk — không phải số finding, cũng không phải tổng cộng dồn vào
/// volume đầu tiên như trước đây.
#[derive(Debug, Default)]
pub struct DeepScanResult {
    pub findings: Vec<RawFinding>,
    pub files_seen: i64,
    pub files_by_drive: BTreeMap<String, i64>,
    pub errors: BTreeMap<String, i64>,
    pub last_path: Option<String>,
}

fn drive_of(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut chars = raw.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(':')) if first.is_ascii_alphabetic() => {
            format!("{}:", first.to_ascii_uppercase())
        }
        _ => "system".to_string(),
    }
}

fn optional_string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn add_error(errors: &mut BTreeMap<String, i64>, source: &str) {
    *errors.entry(source.to_string()).or_default() += 1;
}

/// Uninstall registry có hàng trăm component runtime (Microsoft.NET/ASP.NET/Maui…)
/// chỉ có `MsiExec.exe /X{GUID}` và không có InstallLocation — không phải app độc lập.
fn is_pathless_msi_component(uninstall: Option<&str>) -> bool {
    let Some(value) = uninstall else {
        return false;
    };
    let lower = value.trim().to_ascii_lowercase();
    lower.starts_with("msiexec") && lower.contains("/x")
}

fn directory_has_executable(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|entries| {
        entries.flatten().any(|child| {
            child.file_type().is_ok_and(|kind| kind.is_file())
                && child
                    .path()
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case("exe"))
        })
    })
}

/// Shortcut của OS (Accessories/System Tools/…) và shortcut help/uninstall không phải app độc lập.
fn is_noise_shortcut(root: &Path, path: &Path) -> bool {
    const NAME_TOKENS: [&str; 6] = [
        "uninstall",
        "help",
        "manual",
        "module docs",
        "what is new",
        "readme",
    ];
    const FOLDERS: [&str; 5] = [
        "accessibility",
        "administrative tools",
        "system tools",
        "accessories",
        "windows powershell",
    ];
    let name = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if NAME_TOKENS.iter().any(|token| name.contains(token)) {
        return true;
    }
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .any(|component| {
            component
                .as_os_str()
                .to_str()
                .is_some_and(|part| FOLDERS.contains(&part.to_ascii_lowercase().as_str()))
        })
}

fn uninstall_registry(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let locations = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    let mut findings = Vec::new();

    for (root, location) in locations {
        let Ok(parent) = RegKey::predef(root).open_subkey(location) else {
            add_error(errors, "registry");
            continue;
        };
        for name in parent.enum_keys().map_while(Result::ok) {
            let Ok(subkey) = parent.open_subkey(&name) else {
                add_error(errors, "registry");
                continue;
            };
            let Some(display) = optional_string(&subkey, "DisplayName") else {
                continue;
            };
            let publisher = optional_string(&subkey, "Publisher");
            let version = optional_string(&subkey, "DisplayVersion");
            let install_path = optional_string(&subkey, "InstallLocation");
            let uninstall_string = optional_string(&subkey, "UninstallString");
            let system_component = subkey
                .get_value::<u32, _>("SystemComponent")
                .unwrap_or_default()
                == 1;
            if system_component
                || (install_path.is_none()
                    && is_pathless_msi_component(uninstall_string.as_deref()))
            {
                continue;
            }

            let mut evidence = ScanEvidence {
                source: "registry".into(),
                publisher,
                product_name: Some(display.clone()),
                version,
                executable: uninstall_string,
                ..ScanEvidence::default()
            };
            evidence.publisher_product_version_match = evidence.publisher.is_some()
                && evidence.product_name.is_some()
                && evidence.version.is_some();
            evidence.signature_or_path_match = install_path
                .as_deref()
                .is_some_and(|path| path.to_lowercase().contains("program files"));

            findings.push(RawFinding {
                source: "registry",
                name: display,
                path: install_path,
                evidence,
                install_type: "installer",
            });
        }
    }
    findings
}

fn appx_registry(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let Ok(parent) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Appx\\AppxAllUserStore\\Applications",
    ) else {
        add_error(errors, "appx");
        return Vec::new();
    };

    let mut findings = Vec::new();
    for full_name in parent.enum_keys().map_while(Result::ok) {
        let parts: Vec<&str> = full_name.split('_').collect();
        if parts.len() < 2 {
            continue;
        }
        let family = parts[0].to_string();
        let version = parts[1].to_string();
        let Ok(subkey) = parent.open_subkey(&full_name) else {
            add_error(errors, "appx");
            continue;
        };
        let display = optional_string(&subkey, "DisplayName").unwrap_or_else(|| family.clone());
        let install_path = optional_string(&subkey, "InstallLocation");
        findings.push(RawFinding {
            source: "appx",
            name: display,
            path: install_path,
            evidence: ScanEvidence {
                source: "appx".into(),
                product_name: Some(family.clone()),
                version: crate::domain::version::Version::parse(&version).map(|v| v.normalized()),
                package_id: Some(family),
                publisher_product_version_match: true,
                signature_or_path_match: true,
                ..ScanEvidence::default()
            },
            install_type: "msix",
        });
    }
    findings
}

fn winget_local(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("AppData\\Local"));
    let packages = local.join("Microsoft\\WinGet\\Packages");
    let Ok(entries) = fs::read_dir(&packages) else {
        add_error(errors, "winget");
        return Vec::new();
    };

    let mut findings = Vec::new();
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let package_id = entry.file_name().to_string_lossy().into_owned();
        let name = package_id
            .rsplit('.')
            .next()
            .unwrap_or(&package_id)
            .to_string();
        let versions = fs::read_dir(entry.path())
            .map(|list| {
                list.flatten()
                    .filter(|v| v.file_type().is_ok_and(|t| t.is_dir()))
                    .filter_map(|v| v.file_name().into_string().ok())
                    .filter_map(|v| {
                        crate::domain::version::Version::parse(&v).map(|p| (v, p.normalized()))
                    })
                    .max_by(|a, b| {
                        crate::domain::version::compare(&a.1, &b.1)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            })
            .ok();

        let (raw_version, version) = match versions.flatten() {
            Some((raw, normalized)) => (raw, Some(normalized)),
            None => {
                add_error(errors, "winget");
                (String::new(), None)
            }
        };
        let path = entry.path().join(&raw_version);
        findings.push(RawFinding {
            source: "winget",
            name,
            path: path.to_str().map(str::to_string),
            evidence: ScanEvidence {
                source: "winget".into(),
                product_name: Some(package_id.clone()),
                version,
                package_id: Some(package_id),
                provider_id: Some("winget".into()),
                package_id_match: true,
                ..ScanEvidence::default()
            },
            install_type: "package_manager",
        });
    }
    findings
}

fn scoop_local(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let home = dirs::home_dir().unwrap_or_default();
    let root = std::env::var_os("SCOOP")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("scoop"))
        .join("apps");
    let Ok(entries) = fs::read_dir(&root) else {
        add_error(errors, "scoop");
        return Vec::new();
    };

    let mut findings = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let manifest = fs::read_to_string(entry.path().join("current\\manifest.json"))
            .or_else(|_| fs::read_to_string(entry.path().join("manifest.json")))
            .ok();
        let version = manifest
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|value| value.get("version")?.as_str().map(str::to_string));
        findings.push(RawFinding {
            source: "scoop",
            name: name.clone(),
            path: entry.path().join("current").to_str().map(str::to_string),
            evidence: ScanEvidence {
                source: "scoop".into(),
                product_name: Some(name.clone()),
                version,
                package_id: Some(name),
                provider_id: Some("scoop".into()),
                package_id_match: true,
                ..ScanEvidence::default()
            },
            install_type: "package_manager",
        });
    }
    findings
}

fn start_menu(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join("Microsoft\\Windows\\Start Menu\\Programs"));
    } else {
        roots.push(home.join("AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(program_data).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }

    let mut findings = Vec::new();
    for root in roots {
        let walker = WalkDir::new(&root)
            .max_depth(3)
            .follow_links(false)
            .into_iter();
        for entry in walker.filter_map(Result::ok) {
            if !entry.file_type().is_file()
                || entry.path().extension().and_then(|s| s.to_str()) != Some("lnk")
            {
                continue;
            }
            let Some(name) = entry.path().file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_noise_shortcut(&root, entry.path()) {
                continue;
            }
            findings.push(RawFinding {
                source: "start_menu",
                name: name.to_string(),
                path: entry.path().to_str().map(str::to_string),
                evidence: ScanEvidence {
                    source: "start_menu".into(),
                    product_name: Some(name.to_string()),
                    shortcut_match: true,
                    ..ScanEvidence::default()
                },
                install_type: "unknown",
            });
        }
    }
    if findings.is_empty() {
        add_error(errors, "start_menu");
    }
    findings
}

fn known_directories(errors: &mut BTreeMap<String, i64>) -> Vec<RawFinding> {
    let home = dirs::home_dir().unwrap_or_default();
    let candidates = [
        PathBuf::from("C:\\Program Files"),
        PathBuf::from("C:\\Program Files (x86)"),
        home.join("AppData\\Local\\Programs"),
    ];
    let mut findings = Vec::new();
    for root in candidates {
        let is_user_programs = root == home.join("AppData\\Local\\Programs");
        let Ok(entries) = fs::read_dir(&root) else {
            add_error(errors, "known_dir");
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            // Thư mục vendor (VD `C:\Program Files\AMD`) không phải app — chỉ nhận
            // folder có EXE ngay bên trong làm app root.
            if !directory_has_executable(&entry.path()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            findings.push(RawFinding {
                source: "known_dir",
                name,
                path: entry.path().to_str().map(str::to_string),
                evidence: ScanEvidence {
                    source: "known_dir".into(),
                    product_name: None,
                    signature_or_path_match: true,
                    ..ScanEvidence::default()
                },
                install_type: if is_user_programs {
                    "portable"
                } else {
                    "installer"
                },
            });
        }
    }
    findings
}

pub fn collect_quick() -> (Vec<RawFinding>, serde_json::Value) {
    let mut errors = BTreeMap::new();
    let mut findings = Vec::new();
    findings.extend(uninstall_registry(&mut errors));
    findings.extend(appx_registry(&mut errors));
    findings.extend(winget_local(&mut errors));
    findings.extend(scoop_local(&mut errors));
    findings.extend(start_menu(&mut errors));
    findings.extend(known_directories(&mut errors));

    let errors = serde_json::to_value(errors).unwrap_or_else(|_| serde_json::json!({}));
    (findings, errors)
}

const BUILTIN_EXCLUSIONS: [&str; 6] = [
    "windows",
    "winsxs",
    "componentstore",
    "node_modules",
    ".venv",
    "target",
];

/// Pattern dạng `**/node_modules/**` hoặc tên thư mục trực tiếp.
/// Không loại bỏ cả ổ vì có chứa project dir (AC-10).
pub fn is_excluded(path: &Path, patterns: &[String]) -> bool {
    let lower = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let components: Vec<&str> = lower.split('\\').filter(|part| !part.is_empty()).collect();
    let configured = patterns.iter().map(|pattern| {
        pattern
            .trim()
            .trim_matches('*')
            .trim_matches('/')
            .trim_matches('\\')
            .to_lowercase()
    });

    BUILTIN_EXCLUSIONS
        .iter()
        .map(|value| value.to_string())
        .chain(configured)
        .any(|token| !token.is_empty() && components.iter().any(|part| *part == token))
}

pub fn exclusions_hash(patterns: &[String], max_depth: usize, concurrency: usize) -> String {
    let mut normalized = patterns.to_vec();
    normalized.sort();
    normalized.dedup();
    let digest = Sha256::digest(
        format!("{}|{}|{}", normalized.join(","), max_depth, concurrency).as_bytes(),
    );
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

fn portable_marker(directory: &Path) -> bool {
    ["versions", "current", ".portable", "portable"]
        .iter()
        .any(|name| directory.join(name).exists())
        || fs::read_dir(directory)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
                })
            })
            .unwrap_or(false)
}

pub fn collect_deep(
    roots: &[PathBuf],
    exclusions: &[String],
    cancel: &AtomicBool,
    max_depth: usize,
    resume_after: Option<&str>,
) -> DeepScanResult {
    let mut findings = Vec::new();
    let mut files_seen = 0i64;
    let mut files_by_drive: BTreeMap<String, i64> = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let mut last_path: Option<String> = None;
    let resume_normalized = resume_after.map(normalize_path);

    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let walker = WalkDir::new(root)
            .max_depth(max_depth)
            .follow_links(false)
            .into_iter();
        for entry in walker.filter_entry(|entry| !is_excluded(entry.path(), exclusions)) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    *errors.entry("AccessDenied".to_string()).or_default() += 1;
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            files_seen += 1;
            *files_by_drive.entry(drive_of(root)).or_default() += 1;
            let path = entry.path();
            last_path = Some(path.to_string_lossy().into_owned());
            if !path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            {
                continue;
            }
            let normalized = normalize_path(&path.to_string_lossy());
            if resume_normalized
                .as_deref()
                .is_some_and(|after| normalized.as_str() <= after)
            {
                continue;
            }

            let info = super::pe::read_info(path);
            let parent = path.parent().unwrap_or(path);
            let marker = portable_marker(parent);
            let name = info
                .as_ref()
                .and_then(|pe| pe.product_name.clone())
                .or_else(|| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }

            let mut evidence = ScanEvidence {
                source: "pe_file".into(),
                product_name: Some(name.clone()),
                publisher: info.as_ref().and_then(|pe| pe.company_name.clone()),
                version: info
                    .as_ref()
                    .and_then(|pe| pe.product_version.clone())
                    .or_else(|| info.as_ref().and_then(|pe| pe.file_version.clone())),
                executable: Some(path.to_string_lossy().into_owned()),
                original_filename: info.as_ref().and_then(|pe| pe.original_filename.clone()),
                file_size: fs::metadata(path).ok().map(|m| m.len()),
                portable_marker: marker,
                ..ScanEvidence::default()
            };
            evidence.pe_match = info.as_ref().is_some_and(|pe| {
                pe.product_name.is_some()
                    && (pe.product_version.is_some() || pe.file_version.is_some())
            });
            evidence.publisher_product_version_match = info.as_ref().is_some_and(|pe| {
                pe.company_name.is_some()
                    && pe.product_name.is_some()
                    && pe.product_version.is_some()
            });
            evidence.signature_or_path_match = marker;

            findings.push(RawFinding {
                source: "pe_file",
                name: normalize_name(&name),
                path: path.to_str().map(str::to_string),
                evidence,
                install_type: if marker { "portable" } else { "unknown" },
            });
        }
    }

    DeepScanResult {
        findings,
        files_seen,
        files_by_drive,
        errors,
        last_path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pathless_msi_components_are_filtered_but_real_apps_are_not() {
        assert!(is_pathless_msi_component(Some(
            r"MsiExec.exe /X{00BBCD50-F18B-4DE9-8C64-58DC18C2EFA8}"
        )));
        assert!(is_pathless_msi_component(Some(
            " msiexec.exe /x {GUID} /qn "
        )));
        assert!(!is_pathless_msi_component(Some(
            r"C:\Program Files\Bruno\uninstall.exe"
        )));
        assert!(!is_pathless_msi_component(None));
    }

    #[test]
    fn os_and_help_shortcuts_are_filtered() {
        let root = Path::new(r"C:\Start Menu\Programs");
        assert!(is_noise_shortcut(
            root,
            Path::new(r"C:\Start Menu\Programs\Accessories\Magnify.lnk")
        ));
        assert!(is_noise_shortcut(
            root,
            Path::new(r"C:\Start Menu\Programs\WinRAR\Uninstall WinRAR.lnk")
        ));
        assert!(!is_noise_shortcut(
            root,
            Path::new(r"C:\Start Menu\Programs\Cursor\Cursor.lnk")
        ));
    }

    #[test]
    fn known_dir_requires_exe_at_app_root() {
        let dir = tempfile::tempdir().unwrap();
        let vendor = dir.path().join("Vendor");
        let app = dir.path().join("Bruno");
        fs::create_dir_all(vendor.join("Bruno")).unwrap();
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("readme.txt"), b"doc").unwrap();

        assert!(!directory_has_executable(&vendor));
        assert!(!directory_has_executable(&app));
        fs::write(app.join("Bruno.EXE"), b"not a pe").unwrap();
        assert!(directory_has_executable(&app));
    }

    #[test]
    fn exclusions_skip_nested_project_dirs_not_whole_drive() {
        assert!(is_excluded(
            Path::new("E:\\src\\project\\node_modules\\pkg"),
            &[]
        ));
        assert!(is_excluded(
            Path::new("E:/Apps/Tool/.venv/lib"),
            &["**/.venv/**".to_string()]
        ));
        assert!(!is_excluded(Path::new("E:\\Apps\\Bruno\\app.exe"), &[]));
        assert!(!is_excluded(
            Path::new("E:\\Apps\\Bruno\\targeted.exe"),
            &[]
        ));
    }

    #[test]
    fn exclusion_hash_changes_with_configuration() {
        let base = exclusions_hash(&["**/node_modules/**".into()], 5, 8);
        let changed = exclusions_hash(&["**/other/**".into()], 5, 8);
        assert_ne!(base, changed);
        assert_eq!(base, exclusions_hash(&["**/node_modules/**".into()], 5, 8));
    }

    #[test]
    fn deep_scan_collects_exe_and_ignores_excluded_dirs() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("App")).unwrap();
        fs::create_dir_all(dir.path().join("node_modules")).unwrap();
        fs::write(dir.path().join("App\\tool.exe"), b"not a pe").unwrap();
        fs::write(dir.path().join("App\\readme.txt"), b"doc").unwrap();
        fs::write(dir.path().join("node_modules\\dep.exe"), b"not a pe").unwrap();

        let cancel = AtomicBool::new(false);
        let result = collect_deep(&[dir.path().to_path_buf()], &[], &cancel, 5, None);
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.files_seen, 2, "excluded exe should not be visited");
        assert_eq!(result.findings[0].source, "pe_file");
        assert_eq!(
            result.files_by_drive.values().sum::<i64>(),
            result.files_seen
        );
    }

    #[test]
    fn cancellation_stops_traversal() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..40 {
            fs::create_dir_all(dir.path().join(format!("d{index}"))).unwrap();
            fs::write(dir.path().join(format!("d{index}\\tool.exe")), b"x").unwrap();
        }
        let cancel = AtomicBool::new(true);
        let result = collect_deep(&[dir.path().to_path_buf()], &[], &cancel, 5, None);
        assert!(result.findings.is_empty());
        assert_eq!(result.files_seen, 0);
        assert!(result.files_by_drive.is_empty());
    }

    #[test]
    fn drive_of_groups_windows_volumes_and_system_events() {
        assert_eq!(drive_of(Path::new(r"D:\Dev\IDEs")), "D:");
        assert_eq!(drive_of(Path::new("C:/Program Files")), "C:");
        assert_eq!(drive_of(Path::new(r"\\server\share\app.exe")), "system");
    }
}
