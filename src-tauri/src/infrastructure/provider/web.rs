//! Read-only web lookup cho version mới nhất. Chỉ được gọi khi user bấm nút
//! "Kiểm tra trên web" — không auto chạy, không tải file, không cài đặt gì.

use crate::error::{AppError, AppResult};
use serde_json::Value;
use std::time::Duration;

const USER_AGENT: &str = "PortableSoftwareHub/0.1 (local-first desktop)";
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BODY_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRelease {
    pub version: String,
    pub changelog: Option<String>,
    pub source_url: String,
    /// Nhãn nguồn cụ thể để UI không gộp chung "web": GitHub API, HTML page, ...
    pub source_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebReleaseSource {
    GitHub {
        owner: String,
        repo: String,
    },
    JetBrains {
        code: String,
    },
    /// URL do người dùng cung cấp (trang web, releases API hoặc file download).
    CustomUrl {
        url: String,
    },
}

fn client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| AppError::Provider(format!("Không tạo được HTTP client: {e}")))
}

fn clean_version(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

/// Parse GitHub `/releases/latest`. Trả `None` khi repo chưa có release nào.
pub fn parse_github_release(json: &Value) -> Option<WebRelease> {
    let tag = json.get("tag_name").and_then(Value::as_str)?;
    let version = clean_version(tag);
    if version.is_empty() {
        return None;
    }
    Some(WebRelease {
        version,
        changelog: json
            .get("body")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        source_url: json
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or("https://github.com/")
            .to_string(),
        source_label: "GitHub releases API".into(),
    })
}

/// Parse JetBrains product releases API (`?latest=true&type=release`).
pub fn parse_jetbrains_release(json: &Value) -> Option<WebRelease> {
    let first = json.as_array()?.first()?;
    let version = first
        .get("version")
        .or_else(|| first.get("tag"))
        .and_then(Value::as_str)
        .map(clean_version)?;
    if version.is_empty() {
        return None;
    }
    Some(WebRelease {
        version,
        changelog: None,
        source_url: "https://www.jetbrains.com/".to_string(),
        source_label: "JetBrains releases API".into(),
    })
}

/// Chỉ chấp nhận http/https do user nhập — không cho `file://` hay scheme lạ.
pub fn validate_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|e| AppError::Validation(format!("URL không hợp lệ: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::Validation(
            "URL phải dùng http hoặc https.".into(),
        ));
    }
    Ok(parsed.to_string())
}

/// Tìm số version dạng `1.2` / `v1.2.3` trong text. Không khớp `x64`, date `2026-11-30`.
pub fn find_version_in_text(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let mut start = index;
        let mut had_prefix = false;
        if matches!(bytes[start], b'v' | b'V')
            && start + 1 < bytes.len()
            && bytes[start + 1].is_ascii_digit()
            && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric())
        {
            start += 1;
            had_prefix = true;
        }
        if !bytes[start].is_ascii_digit() {
            index += 1;
            continue;
        }
        if !had_prefix
            && start > 0
            && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'.')
        {
            index += 1;
            continue;
        }
        let mut end = start;
        let mut components = 0usize;
        loop {
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            components += 1;
            if end + 1 < bytes.len()
                && bytes[end] == b'.'
                && bytes[end + 1].is_ascii_digit()
                && components < 5
            {
                end += 1;
                continue;
            }
            break;
        }
        if components >= 2 && (end >= bytes.len() || !bytes[end].is_ascii_alphanumeric()) {
            return Some(text[start..end].to_string());
        }
        index += 1;
    }
    None
}

fn release_from_object(json: &Value, source_url: &str, label: &str) -> Option<WebRelease> {
    let version = json
        .get("tag_name")
        .or_else(|| json.get("version"))
        .or_else(|| json.get("Version"))
        .and_then(Value::as_str)
        .map(clean_version)
        .filter(|value| !value.is_empty())?;
    Some(WebRelease {
        version,
        changelog: json
            .get("body")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        source_url: json
            .get("html_url")
            .and_then(Value::as_str)
            .unwrap_or(source_url)
            .to_string(),
        source_label: label.into(),
    })
}

/// JSON releases API (object hoặc array) do user cung cấp.
pub fn parse_json_releases(body: &str, source_url: &str) -> Option<WebRelease> {
    let json: Value = serde_json::from_str(body.trim()).ok()?;
    if let Some(array) = json.as_array() {
        return array
            .iter()
            .find_map(|item| release_from_object(item, source_url, "JSON releases API"));
    }
    if let Some(array) = json.get("releases").and_then(Value::as_array) {
        return array
            .iter()
            .find_map(|item| release_from_object(item, source_url, "JSON releases API"));
    }
    release_from_object(&json, source_url, "JSON releases API")
}

fn release_from_text(version: String, source_url: &str, label: &str) -> WebRelease {
    WebRelease {
        version,
        changelog: None,
        source_url: source_url.to_string(),
        source_label: label.into(),
    }
}

/// Thử lần lượt: JSON API → số version trong filename URL → HTML trang web.
pub fn parse_custom_document(body: &str, url: &str) -> Option<WebRelease> {
    if let Some(release) = parse_json_releases(body, url) {
        return Some(release);
    }
    let parsed_url = reqwest::Url::parse(url).ok();
    let path = parsed_url
        .as_ref()
        .map(|value| value.path().to_string())
        .unwrap_or_else(|| url.to_string());
    if let Some(version) = find_version_in_text(&path) {
        return Some(release_from_text(
            version,
            url,
            "Filename trong URL download",
        ));
    }
    let title = body
        .split_once("<title>")
        .and_then(|(_, rest)| rest.split_once("</title>"))
        .map(|(title, _)| title)
        .unwrap_or(body);
    if let Some(version) = find_version_in_text(title) {
        return Some(release_from_text(version, url, "HTML page"));
    }
    find_version_in_text(body).map(|version| release_from_text(version, url, "HTML page"))
}

async fn fetch_custom(url: &str) -> AppResult<Option<WebRelease>> {
    let client = client()?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Provider(format!("Không đọc được URL do bạn cung cấp: {e}")))?;
    let status = response.status();
    if !status.is_success() {
        return Err(AppError::Provider(format!(
            "URL do bạn cung cấp trả HTTP {status}"
        )));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::Provider(format!("Không đọc được nội dung URL: {e}")))?;
    let body = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_BODY_BYTES)]);
    Ok(parse_custom_document(&body, url))
}

pub async fn fetch_latest(source: &WebReleaseSource) -> AppResult<Option<WebRelease>> {
    let client = client()?;
    match source {
        WebReleaseSource::GitHub { owner, repo } => {
            let url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
            let response = client
                .get(url)
                .header("Accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(|e| AppError::Provider(format!("GitHub API không phản hồi: {e}")))?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            let status = response.status();
            if !status.is_success() {
                return Err(AppError::Provider(format!("GitHub API trả HTTP {status}")));
            }
            let json: Value = response
                .json()
                .await
                .map_err(|e| AppError::Provider(format!("GitHub API JSON sai: {e}")))?;
            Ok(parse_github_release(&json))
        }
        WebReleaseSource::JetBrains { code } => {
            let url = format!(
                "https://data.services.jetbrains.com/products/releases?code={code}&latest=true&type=release"
            );
            let response =
                client.get(url).send().await.map_err(|e| {
                    AppError::Provider(format!("JetBrains API không phản hồi: {e}"))
                })?;
            let status = response.status();
            if !status.is_success() {
                return Err(AppError::Provider(format!(
                    "JetBrains API trả HTTP {status}"
                )));
            }
            let json: Value = response
                .json()
                .await
                .map_err(|e| AppError::Provider(format!("JetBrains API JSON sai: {e}")))?;
            Ok(parse_jetbrains_release(&json))
        }
        WebReleaseSource::CustomUrl { url } => fetch_custom(url).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn github_release_uses_tag_name_and_html_url() {
        let parsed = parse_github_release(&json!({
            "tag_name": "v1.104.0",
            "body": "Bug fixes",
            "html_url": "https://github.com/microsoft/vscode/releases/tag/1.104.0"
        }))
        .unwrap();
        assert_eq!(parsed.version, "1.104.0");
        assert_eq!(parsed.changelog.as_deref(), Some("Bug fixes"));
        assert!(parsed.source_url.contains("microsoft/vscode"));
        assert_eq!(parsed.source_label, "GitHub releases API");
    }

    #[test]
    fn github_release_without_tag_is_not_a_release() {
        assert!(parse_github_release(&json!({ "body": "draft" })).is_none());
        assert!(parse_github_release(&json!({ "tag_name": "  " })).is_none());
    }

    #[test]
    fn jetbrains_release_reads_first_latest_entry() {
        let parsed = parse_jetbrains_release(&json!([
            { "version": "2026.1.1", "build": "261.1", "date": "2026-11-01" }
        ]))
        .unwrap();
        assert_eq!(parsed.version, "2026.1.1");
        assert_eq!(parsed.source_url, "https://www.jetbrains.com/");
        assert_eq!(parsed.source_label, "JetBrains releases API");
    }

    #[test]
    fn find_version_ignores_arch_and_dates_but_reads_dotted_versions() {
        assert_eq!(
            find_version_in_text("App-2.4.1-x64-setup.exe"),
            Some("2.4.1".into())
        );
        assert_eq!(
            find_version_in_text("release_v10.20.zip"),
            Some("10.20".into())
        );
        assert_eq!(find_version_in_text("build-2026-11-30"), None);
        assert_eq!(find_version_in_text("portable64.exe"), None);
    }

    #[test]
    fn custom_source_tries_json_then_filename_then_html() {
        let json_body = r#"[{"tag_name":"v3.2.0","html_url":"https://example.com/releases"}]"#;
        let from_json =
            parse_custom_document(json_body, "https://example.com/releases.json").unwrap();
        assert_eq!(from_json.version, "3.2.0");
        assert_eq!(from_json.source_label, "JSON releases API");

        let from_url = parse_custom_document(
            "<html>no version here</html>",
            "https://example.com/downloads/Antigravity-Setup-1.8.2-x64.exe",
        )
        .unwrap();
        assert_eq!(from_url.version, "1.8.2");
        assert_eq!(from_url.source_label, "Filename trong URL download");

        let from_html = parse_custom_document(
            "<html><head><title>Some App v9.4.1 — official</title></head></html>",
            "https://example.com/app",
        )
        .unwrap();
        assert_eq!(from_html.version, "9.4.1");
        assert_eq!(from_html.source_label, "HTML page");
    }

    #[test]
    fn custom_url_rejects_non_http_schemes() {
        assert!(validate_url("https://example.com/app/1.2.3").is_ok());
        assert!(validate_url("file:///C:/app.exe").is_err());
        assert!(validate_url("not a url").is_err());
    }
}
