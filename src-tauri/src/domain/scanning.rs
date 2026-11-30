use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanMode {
    Quick,
    Deep,
    Incremental,
    Targeted,
    Removable,
}

impl ScanMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Deep => "deep",
            Self::Incremental => "incremental",
            Self::Targeted => "targeted",
            Self::Removable => "removable",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "quick" => Some(Self::Quick),
            "deep" => Some(Self::Deep),
            "incremental" => Some(Self::Incremental),
            "targeted" => Some(Self::Targeted),
            "removable" => Some(Self::Removable),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartScanRequest {
    pub mode: ScanMode,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub exclusions: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanMappingRequest {
    pub finding_id: String,
    pub application_id: Option<String>,
    pub installation_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    Inventory,
    Deep,
    Enrichment,
    Reconciliation,
}

impl ScanStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inventory => "inventory",
            Self::Deep => "deep",
            Self::Enrichment => "enrichment",
            Self::Reconciliation => "reconciliation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
    Unknown,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingStatus {
    Unresolved,
    Linked,
    Rejected,
    NeedsReview,
}

impl FindingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unresolved => "unresolved",
            Self::Linked => "linked",
            Self::Rejected => "rejected",
            Self::NeedsReview => "needs_review",
        }
    }
}

/// Bằng chứng thô do các source thu thập. Các flag signal là kết quả đối chiếu,
/// không phải dữ liệu lấy trực tiếp từ registry/file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScanEvidence {
    pub source: String,
    pub publisher: Option<String>,
    pub product_name: Option<String>,
    pub version: Option<String>,
    pub executable: Option<String>,
    pub package_id: Option<String>,
    pub provider_id: Option<String>,
    pub original_filename: Option<String>,
    pub file_size: Option<u64>,
    pub signature_thumbprint: Option<String>,
    /// Thư mục chứa app (VD `D:\Dev\IDEs\Antigravity`) — dùng để gom finding.
    pub app_folder: Option<String>,
    /// Nhãn folder lớn: ide | browser | tool | unknown.
    pub category: Option<String>,
    pub portable_marker: bool,
    pub package_id_match: bool,
    pub publisher_product_version_match: bool,
    pub pe_match: bool,
    pub signature_or_path_match: bool,
    pub shortcut_match: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub session_id: String,
    pub source: String,
    pub raw_name: String,
    pub raw_path: Option<String>,
    pub evidence: ScanEvidence,
    pub confidence: Confidence,
    pub confidence_score: f64,
    pub status: FindingStatus,
    pub application_id: Option<String>,
    pub installation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingDto {
    pub id: String,
    pub session_id: String,
    pub source: String,
    pub raw_name: String,
    pub raw_path: Option<String>,
    pub confidence: String,
    pub confidence_score: f64,
    pub status: String,
    pub application_id: Option<String>,
    pub installation_id: Option<String>,
    pub version: Option<String>,
    pub evidence: serde_json::Value,
}

impl From<&Finding> for FindingDto {
    fn from(f: &Finding) -> Self {
        Self {
            id: f.id.clone(),
            session_id: f.session_id.clone(),
            source: f.source.clone(),
            raw_name: f.raw_name.clone(),
            raw_path: f.raw_path.clone(),
            confidence: f.confidence.as_str().to_string(),
            confidence_score: f.confidence_score,
            status: f.status.as_str().to_string(),
            application_id: f.application_id.clone(),
            installation_id: f.installation_id.clone(),
            version: f.evidence.version.clone(),
            evidence: serde_json::to_value(&f.evidence).unwrap_or_default(),
        }
    }
}

/// Gợi ý đối chiếu finding → application/installation đã có trong DB.
/// Không tự động áp dụng: UI luôn yêu cầu user xác nhận (AC-11).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingSuggestionDto {
    pub application_id: Option<String>,
    pub installation_id: Option<String>,
    pub display_name: String,
    pub reason: String,
    pub source: String,
    pub score: f64,
    pub storage_profile: Option<crate::domain::catalog::StorageProfileDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSessionDto {
    pub id: String,
    pub mode: String,
    pub status: String,
    pub target_path: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub files_seen: i64,
    pub findings_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub session_id: String,
    pub stage: String,
    pub target: Option<String>,
    pub status: String,
    pub files_seen: i64,
    pub findings: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReportDto {
    pub session_id: String,
    pub status: String,
    pub files_seen: i64,
    pub findings: i64,
    pub errors: serde_json::Value,
    pub per_drive: Vec<DriveStatusDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStatusDto {
    pub volume: String,
    pub status: String,
    pub files_seen: i64,
    pub findings: i64,
}

pub fn normalize_path(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string()
}

pub fn normalize_name(raw: &str) -> String {
    let collapsed = raw
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    collapsed
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

/// Trọng số theo SCANNER-ARCHITECTURE.md §5. Tổng có thể < 1 khi thiếu signal.
pub fn score(evidence: &ScanEvidence) -> f64 {
    let mut value: f64 = 0.0;
    if evidence.package_id_match {
        value += 0.45;
    }
    if evidence.publisher_product_version_match {
        value += 0.25;
    }
    if evidence.pe_match {
        value += 0.15;
    }
    if evidence.signature_or_path_match {
        value += 0.10;
    }
    if evidence.shortcut_match {
        value += 0.05;
    }
    value.clamp(0.0, 1.0)
}

/// High cần score ≥ 0.8 **và** identity rõ (package ID hoặc publisher+product+version).
/// Low không được tự adopt (INV-02).
pub fn classify(value: f64, evidence: &ScanEvidence) -> Confidence {
    if value >= 0.80 && (evidence.package_id_match || evidence.publisher_product_version_match) {
        Confidence::High
    } else if value >= 0.45 {
        Confidence::Medium
    } else if value > 0.0 {
        Confidence::Low
    } else {
        Confidence::Unknown
    }
}

/// Nguồn inventory có identity đáng tin (registry/AppX/package manager/known dir).
/// Khác với `pe_file`, các nguồn này không cần đủ 5 signal để đưa vào inventory.
/// Việc tạo installation ở trạng thái `discovered` KHÔNG phải adopt — adopt vẫn cần consent riêng.
pub fn is_authoritative_inventory_source(source: &str) -> bool {
    matches!(
        source,
        "registry" | "appx" | "winget" | "scoop" | "known_dir"
    )
}

pub fn build_finding(
    id: String,
    session_id: String,
    source: &str,
    raw_name: String,
    raw_path: Option<String>,
    evidence: ScanEvidence,
) -> Finding {
    let mut value = score(&evidence);
    let mut confidence = classify(value, &evidence);
    let mut status = match confidence {
        Confidence::High => FindingStatus::Linked,
        Confidence::Medium => FindingStatus::NeedsReview,
        Confidence::Low | Confidence::Unknown => FindingStatus::Unresolved,
    };
    if is_authoritative_inventory_source(source) && !raw_name.trim().is_empty() {
        value = value.max(0.80);
        confidence = Confidence::High;
        status = FindingStatus::Linked;
    }
    Finding {
        id,
        session_id,
        source: source.to_string(),
        raw_name,
        raw_path,
        evidence,
        confidence,
        confidence_score: value,
        status,
        application_id: None,
        installation_id: None,
    }
}

/// Dedup theo 6 bước trong SCANNER-ARCHITECTURE.md §6. Dừng ở khóa đầu trùng.
/// Finding medium trùng bị giữ lại với status `needs_review`, không ghi đè bản cũ.
pub fn deduplicate(findings: Vec<Finding>) -> Vec<Finding> {
    let mut strong = HashSet::new();
    let mut medium_pairs = HashSet::new();
    let mut result = Vec::with_capacity(findings.len());

    for mut finding in findings {
        let path = normalize_path(finding.raw_path.as_deref().unwrap_or_default());

        let key1 = finding
            .evidence
            .provider_id
            .as_deref()
            .zip(finding.evidence.package_id.as_deref())
            .filter(|_| !path.is_empty())
            .map(|(provider, package)| format!("p:{provider}|{package}|{path}"));

        let key2 = finding
            .application_id
            .as_deref()
            .filter(|_| !path.is_empty())
            .map(|app| format!("a:{app}|{path}"));

        let key3 = match (
            &finding.raw_path,
            finding.evidence.original_filename.as_deref(),
            finding.evidence.file_size,
            finding.evidence.signature_thumbprint.as_deref(),
        ) {
            (Some(p), Some(name), Some(size), Some(thumb)) => Some(format!(
                "e:{}|{}|{}|{}",
                normalize_path(p),
                name.to_lowercase(),
                size,
                thumb
            )),
            _ => None,
        };

        // Identity mạnh vẫn không được gộp hai installation cùng app nhưng khác path (INV-01).
        let key4 = if finding.confidence == Confidence::High {
            Some(format!(
                "i:{}|{}|{}",
                normalize_name(&finding.raw_name),
                normalize_name(finding.evidence.publisher.as_deref().unwrap_or_default()),
                path
            ))
        } else {
            None
        };

        let strong_duplicate = [key1, key2, key3, key4]
            .into_iter()
            .flatten()
            .any(|key| !strong.insert(key));

        if strong_duplicate {
            continue;
        }

        // Medium không có identity mạnh: giữ cả hai bản nhưng đánh dấu cần review.
        let medium_key = if finding.confidence == Confidence::Medium && !path.is_empty() {
            Some(format!("m:{}|{}", normalize_name(&finding.raw_name), path))
        } else {
            None
        };
        if medium_key
            .map(|key| !medium_pairs.insert(key))
            .unwrap_or(false)
        {
            finding.status = FindingStatus::NeedsReview;
            result.push(finding);
            continue;
        }

        if finding.confidence == Confidence::Low || finding.confidence == Confidence::Unknown {
            finding.status = FindingStatus::Unresolved;
        }
        result.push(finding);
    }

    // Shortcut Start Menu trùng tên app đã có inventory authoritative → chỉ là bản
    // chiếu của cùng một app; giữ lại sẽ làm Findings view nhiễu mà không thêm thông tin.
    let linked_names: HashSet<String> = result
        .iter()
        .filter(|finding| finding.status == FindingStatus::Linked)
        .map(|finding| normalize_name(&finding.raw_name))
        .collect();
    let mut seen_shortcut_names = HashSet::new();
    result.retain(|finding| {
        if finding.source != "start_menu" || finding.status != FindingStatus::Unresolved {
            return true;
        }
        let name = normalize_name(&finding.raw_name);
        // Trùng app đã Linked hoặc trùng shortcut khác (VD nested folder) → bỏ.
        !linked_names.contains(&name) && seen_shortcut_names.insert(name)
    });

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(package: bool, identity: bool) -> ScanEvidence {
        ScanEvidence {
            source: "registry".into(),
            package_id_match: package,
            publisher_product_version_match: identity,
            ..ScanEvidence::default()
        }
    }

    fn finding(id: &str, name: &str, path: Option<&str>, evidence: ScanEvidence) -> Finding {
        let source = evidence.source.clone();
        build_finding(
            id.into(),
            "session".into(),
            &source,
            name.into(),
            path.map(str::to_string),
            evidence,
        )
    }

    #[test]
    fn confidence_weights_follow_spec() {
        let mut e = ScanEvidence {
            package_id_match: true,
            publisher_product_version_match: true,
            pe_match: true,
            signature_or_path_match: true,
            shortcut_match: true,
            ..ScanEvidence::default()
        };
        assert!((score(&e) - 1.0).abs() < f64::EPSILON);
        assert_eq!(classify(score(&e), &e), Confidence::High);

        e.package_id_match = false;
        e.publisher_product_version_match = false;
        assert_eq!(score(&e), 0.30);
        assert_eq!(classify(score(&e), &e), Confidence::Low);
    }

    #[test]
    fn high_requires_strong_identity() {
        let e = ScanEvidence {
            pe_match: true,
            signature_or_path_match: true,
            shortcut_match: true,
            ..ScanEvidence::default()
        };
        assert!((score(&e) - 0.30).abs() < f64::EPSILON);
        // Dù tổng signal cao, không có package ID / publisher-product => không High.
        assert_eq!(classify(0.95, &e), Confidence::Medium);
    }

    #[test]
    fn dedup_keeps_two_paths_of_one_application() {
        let mut first = finding(
            "f1",
            "VS Code",
            Some("C:\\Apps\\VSCode"),
            evidence(true, false),
        );
        first.application_id = Some("app-1".into());
        let mut second = finding(
            "f2",
            "VS Code",
            Some("D:\\Portable\\VSCode"),
            evidence(true, false),
        );
        second.application_id = Some("app-1".into());

        let result = deduplicate(vec![first, second]);
        assert_eq!(
            result.len(),
            2,
            "INV-01: nhiều installation cùng app vẫn giữ lại"
        );
    }

    #[test]
    fn dedup_drops_same_provider_package_and_path() {
        let mut e = evidence(true, false);
        e.package_id = Some("microsoft.visualstudiocode".into());
        e.provider_id = Some("winget".into());
        let first = finding("f1", "VS Code", Some("C:\\Apps\\VSCode"), e.clone());
        let second = finding("f2", "VS Code", Some("c:/apps/vscode"), e);

        let result = deduplicate(vec![first, second]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "f1");
    }

    #[test]
    fn dedup_medium_collision_becomes_needs_review() {
        // pe_file không phải nguồn inventory authoritative → giữ Medium để test collision.
        let mut e = evidence(true, false);
        e.source = "pe_file".into();
        let first = finding("f1", "Unknown Tool", Some("C:\\Apps\\A"), e.clone());
        let second = finding("f2", "Unknown Tool", Some("C:\\Apps\\A"), e);
        let result = deduplicate(vec![first, second]);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].status, FindingStatus::NeedsReview);
        assert_eq!(result[1].status, FindingStatus::NeedsReview);
    }

    #[test]
    fn low_confidence_stays_unresolved() {
        let e = ScanEvidence {
            source: "pe_file".into(),
            shortcut_match: true,
            ..ScanEvidence::default()
        };
        let f = finding("f1", "Mystery", Some("C:\\Apps\\Mystery"), e);
        assert_eq!(f.confidence, Confidence::Low);
        let result = deduplicate(vec![f]);
        assert_eq!(result[0].status, FindingStatus::Unresolved);
    }

    #[test]
    fn duplicate_start_menu_shortcut_of_linked_app_is_suppressed() {
        let registry = finding(
            "f1",
            "Discord",
            Some(r"C:\Program Files\Discord"),
            ScanEvidence {
                source: "registry".into(),
                product_name: Some("Discord".into()),
                ..ScanEvidence::default()
            },
        );
        let shortcut = finding(
            "f2",
            "Discord",
            Some(r"C:\Start Menu\Discord.lnk"),
            ScanEvidence {
                source: "start_menu".into(),
                shortcut_match: true,
                ..ScanEvidence::default()
            },
        );
        assert_eq!(shortcut.status, FindingStatus::Unresolved);
        let duplicate_shortcut = finding(
            "f3",
            "Discord",
            Some(r"C:\Start Menu\Discord\Discord.lnk"),
            ScanEvidence {
                source: "start_menu".into(),
                shortcut_match: true,
                ..ScanEvidence::default()
            },
        );
        let result = deduplicate(vec![registry, shortcut, duplicate_shortcut]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].source, "registry");
    }

    #[test]
    fn authoritative_inventory_source_is_linked_without_full_signal() {
        let e = ScanEvidence {
            source: "registry".into(),
            product_name: Some("Discord".into()),
            version: Some("1.0.0".into()),
            ..ScanEvidence::default()
        };
        let f = finding("f1", "Discord", Some("C:\\Apps\\Discord"), e);
        assert_eq!(f.status, FindingStatus::Linked);
        assert_eq!(f.confidence, Confidence::High);

        let start_menu = build_finding(
            "f2".into(),
            "session".into(),
            "start_menu",
            "Discord".into(),
            Some("C:\\Start Menu\\Discord.lnk".into()),
            ScanEvidence {
                shortcut_match: true,
                ..ScanEvidence::default()
            },
        );
        assert_eq!(start_menu.status, FindingStatus::Unresolved);
    }
}
