//! Hàm thuần phục vụ xác thực artifact. Không chạy lệnh ở module này.
//! Việc chạy PowerShell/Authenticode vẫn đi qua provider::run_cli để có
//! allowlist, audit, timeout và cancellation.

use crate::{domain::update::InstallerKind, infrastructure::provider::process::ProcessRequest};
use sha2::{Digest, Sha256};

/// SHA-256 của toàn bộ file đã tải.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// So sánh hash không phân biệt hoa thường, cho phép prefix `0x`.
pub fn hash_matches(actual: &str, expected: &str) -> bool {
    let normalize = |value: &str| {
        value
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .to_ascii_lowercase()
    };
    let actual = normalize(actual);
    let expected = normalize(expected);
    !actual.is_empty() && actual.len() == 64 && actual == expected
}

/// Đọc trạng thái từ output của `Get-AuthenticodeSignature`.
pub fn parse_authenticode_output(stdout: &str) -> &'static str {
    let output = stdout.trim();
    if output.eq_ignore_ascii_case("VALID") {
        "verified"
    } else if output.eq_ignore_ascii_case("NOTSIGNED") {
        "unsigned"
    } else if !output.is_empty() {
        "unverified"
    } else {
        "unknown"
    }
}

/// Chính sách Authenticode: `verified` luôn qua; `unsigned` chỉ qua khi tài sản lấy từ manifest đã
/// kiểm chữ ký khóa phát hành (ADR-0010). Chữ ký hỏng hoặc không đọc được luôn chặn.
pub fn signature_allowed(status: &str, release_signed: bool) -> bool {
    status == "verified" || (release_signed && status == "unsigned")
}

/// Lệnh cố định do Rust dựng — path là file đã tải xuống staging, không phải
/// script hay arg lấy từ manifest từ xa.
pub fn signature_probe_request(path: &str, timeout_ms: u64) -> ProcessRequest {
    let escaped = path.replace('\'', "''");
    // Nạp module từ $PSHOME: mở Hub từ PowerShell 7 thì `PSModulePath` có module của PS7 đứng trước,
    // Windows PowerShell 5.1 nạp nhầm bản đó và `Get-AuthenticodeSignature` lỗi (exit 1, stdout rỗng).
    let script = format!(
        "Import-Module -Name (Join-Path $PSHOME 'Modules\\Microsoft.PowerShell.Security'); $s = Get-AuthenticodeSignature -LiteralPath '{escaped}'; if ($s.Status -eq 'Valid') {{ 'VALID' }} elseif ($s.Status -eq 'NotSigned') {{ 'NOTSIGNED' }} else {{ $s.Status.ToString() }}"
    );
    ProcessRequest {
        executable: "powershell.exe".into(),
        args: vec![
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            script,
        ],
        working_directory: None,
        timeout_ms,
        requires_elevation: false,
        nsis_install_dir: None,
    }
}

/// Argv silent cố định theo từng bộ đóng gói. Không nhận switch từ manifest.
pub fn silent_argv(kind: InstallerKind, staged_file: &str) -> Vec<String> {
    match kind {
        InstallerKind::Msi => vec![
            "msiexec.exe".into(),
            "/i".into(),
            staged_file.into(),
            "/qn".into(),
            "/norestart".into(),
        ],
        InstallerKind::Inno => vec![
            staged_file.into(),
            "/VERYSILENT".into(),
            "/NORESTART".into(),
            "/SP-".into(),
        ],
        InstallerKind::Nsis => vec![staged_file.into(), "/S".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_compare_case_insensitively_and_reject_short_values() {
        let digest = sha256_hex(b"PortableSoftwareHub");
        assert_eq!(digest.len(), 64);
        assert!(hash_matches(&digest.to_uppercase(), &format!("0x{digest}")));
        assert!(!hash_matches(&digest, "deadbeef"));
        assert!(!hash_matches("", &digest));
    }

    #[test]
    fn authenticode_output_maps_to_status() {
        assert_eq!(parse_authenticode_output("VALID\n"), "verified");
        assert_eq!(parse_authenticode_output("NOTSIGNED"), "unsigned");
        assert_eq!(parse_authenticode_output("HashMismatch"), "unverified");
        assert_eq!(parse_authenticode_output(""), "unknown");
    }

    #[test]
    fn notsigned_passes_only_for_release_signed_assets() {
        assert!(signature_allowed("verified", false));
        assert!(!signature_allowed("unsigned", false));
        assert!(signature_allowed("unsigned", true));
        assert!(!signature_allowed("unverified", true));
        assert!(!signature_allowed("unknown", true));
    }

    #[test]
    fn silent_argv_uses_only_fixed_switches() {
        let file = r"C:\Users\me\PortableHub\Downloads\staging\job\setup.exe";
        assert_eq!(
            silent_argv(InstallerKind::Msi, file),
            vec!["msiexec.exe", "/i", file, "/qn", "/norestart"]
        );
        assert_eq!(silent_argv(InstallerKind::Nsis, file), vec![file, "/S"]);
        assert_eq!(
            silent_argv(InstallerKind::Inno, file),
            vec![file, "/VERYSILENT", "/NORESTART", "/SP-"]
        );
    }

    #[test]
    fn signature_probe_does_not_elevate_or_use_a_shell_string() {
        let request = signature_probe_request(r"D:\staging\app.exe", 30_000);
        assert_eq!(request.executable, "powershell.exe");
        assert_eq!(request.args.len(), 4);
        assert!(!request.requires_elevation);
        assert!(request.args[3].contains("Get-AuthenticodeSignature"));
    }

    #[tokio::test]
    async fn signature_probe_reads_a_signed_system_file() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let exe = std::path::Path::new(&windir).join("explorer.exe");
        let request = signature_probe_request(&exe.to_string_lossy(), 30_000);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let out = crate::infrastructure::provider::process::execute(
            &request,
            &["powershell.exe".to_string()],
            false,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(
            parse_authenticode_output(&out.stdout),
            "verified",
            "{}",
            out.stderr
        );
    }
}
