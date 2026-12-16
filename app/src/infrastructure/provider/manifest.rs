use crate::{
    error::{AppError, AppResult},
    infrastructure::provider::process::is_allowed,
};
use serde_json::Value;

const SCHEMA_VERSION: u64 = 1;
const ALLOWED_PLACEHOLDERS: [&str; 5] = ["asset", "staging", "installDir", "version", "cache"];
const FORBIDDEN_FIELDS: [&str; 4] = ["shell", "cmd", "script", "commandLine"];
const ALLOWED_KINDS: [&str; 7] = [
    "portable_archive",
    "installer_silent",
    "winget",
    "scoop",
    "choco",
    "official_launcher",
    "manual",
];
const ALLOWED_OPS: [&str; 5] = ["extract", "copy", "exec", "verify", "checksum"];

fn reject(message: impl Into<String>) -> AppError {
    AppError::Manifest(message.into())
}

fn require_string<'a>(object: &'a Value, key: &str) -> AppResult<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| reject(format!("thiếu hoặc sai kiểu: {key}")))
}

fn check_url(value: &str, key: &str, allow_file_url: bool) -> AppResult<()> {
    if value.starts_with("https://") || (allow_file_url && value.starts_with("file://")) {
        Ok(())
    } else {
        Err(reject(format!(
            "{key} phải dùng HTTPS (file:// chỉ khi bật dev flag)"
        )))
    }
}

fn scan_placeholders(value: &Value) -> AppResult<()> {
    match value {
        Value::String(text) => {
            let mut rest = text.as_str();
            while let Some(start) = rest.find('{') {
                let after = &rest[start + 1..];
                let Some(end) = after.find('}') else {
                    return Err(reject("placeholder không đóng: '}'"));
                };
                let token = &after[..end];
                if !ALLOWED_PLACEHOLDERS.contains(&token) {
                    return Err(reject(format!("placeholder không được phép: {{{token}}}")));
                }
                rest = &after[end + 1..];
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                scan_placeholders(item)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (key, item) in map {
                if FORBIDDEN_FIELDS.contains(&key.as_str()) {
                    return Err(reject(format!("field bị cấm trong manifest: {key}")));
                }
                scan_placeholders(item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn looks_like_windows_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
}

fn check_absolute_paths(value: &Value, allowlist: &[String]) -> AppResult<()> {
    match value {
        Value::String(text) if looks_like_windows_path(text) => {
            if is_allowed(text, allowlist) {
                Ok(())
            } else {
                Err(AppError::ProcessPolicy(format!(
                    "đường dẫn tuyệt đối không nằm trong allowlist: {text}"
                )))
            }
        }
        Value::Array(items) => {
            for item in items {
                check_absolute_paths(item, allowlist)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for item in map.values() {
                check_absolute_paths(item, allowlist)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Validate package manifest trước khi lưu repository. Không apply một phần khi có lỗi.
pub fn validate_manifest(
    value: &Value,
    allowlist: &[String],
    allow_file_url: bool,
) -> AppResult<()> {
    let object = value
        .as_object()
        .ok_or_else(|| reject("manifest phải là object"))?;

    match object.get("schemaVersion").and_then(Value::as_u64) {
        Some(version) if version == SCHEMA_VERSION => {}
        _ => return Err(reject("schemaVersion phải bằng 1")),
    }
    for key in ["provider", "packageId", "displayName"] {
        require_string(value, key)?;
    }
    if let Some(url) = object.get("homepageUrl").and_then(Value::as_str) {
        check_url(url, "homepageUrl", allow_file_url)?;
    }
    if let Some(url) = object.get("releasesUrl").and_then(Value::as_str) {
        check_url(url, "releasesUrl", allow_file_url)?;
    }

    if let Some(checksum) = object.get("checksum") {
        let checksum = checksum
            .as_object()
            .ok_or_else(|| reject("checksum phải là object"))?;
        let algorithm = checksum
            .get("algorithm")
            .and_then(Value::as_str)
            .ok_or_else(|| reject("thiếu checksum.algorithm"))?;
        let digest = checksum
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| reject("thiếu checksum.value"))?;
        if algorithm != "sha256"
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(reject("checksum phải là sha256 hex 64 ký tự"));
        }
    }
    if let Some(paths) = object.get("userDataPaths") {
        let paths = paths
            .as_array()
            .ok_or_else(|| reject("userDataPaths phải là array"))?;
        for path in paths {
            if !path.is_string() {
                return Err(reject("userDataPath phải là string"));
            }
        }
    }

    let strategy = object
        .get("strategy")
        .and_then(Value::as_object)
        .ok_or_else(|| reject("thiếu strategy object"))?;
    let kind = strategy
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| reject("thiếu strategy.kind"))?;
    if !ALLOWED_KINDS.contains(&kind) {
        return Err(reject(format!("strategy.kind không được hỗ trợ: {kind}")));
    }
    // Khai báo elevation được phép, nhưng thực thi luôn cần xác nhận riêng.
    if let Some(elevation) = strategy.get("requiresElevation") {
        if !elevation.is_boolean() {
            return Err(reject("requiresElevation phải là boolean"));
        }
    }
    let commands = strategy
        .get("commands")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .ok_or_else(|| reject("strategy.commands phải là array không rỗng"))?;
    for command in commands {
        let command = command
            .as_object()
            .ok_or_else(|| reject("command phải là object"))?;
        let op = command
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| reject("thiếu command.op"))?;
        if !ALLOWED_OPS.contains(&op) {
            return Err(reject(format!("command.op không được hỗ trợ: {op}")));
        }
        let args = command
            .get("args")
            .and_then(Value::as_array)
            .ok_or_else(|| reject("command.args phải là array"))?;
        if !args.iter().all(Value::is_string) {
            return Err(reject("command.args chỉ chứa string"));
        }
        if let Some(timeout) = command.get("timeoutMs").and_then(Value::as_u64) {
            if !(1_000..=600_000).contains(&timeout) {
                return Err(reject("timeoutMs nằm ngoài 1s–600s"));
            }
        }
        if let Some(elevation) = command.get("requiresElevation") {
            if !elevation.is_boolean() {
                return Err(reject("requiresElevation phải là boolean"));
            }
        }
    }

    scan_placeholders(value)?;
    check_absolute_paths(value, allowlist)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Value {
        serde_json::json!({
            "schemaVersion": 1,
            "provider": "custom:my-tools",
            "packageId": "dbx",
            "displayName": "DBX",
            "homepageUrl": "https://example.org/dbx",
            "releasesUrl": "https://example.org/dbx/releases.json",
            "strategy": {
                "kind": "portable_archive",
                "commands": [
                    { "op": "extract", "args": ["{asset}", "{staging}"], "timeoutMs": 120000 },
                    { "op": "copy", "args": ["{staging}/dbx", "{installDir}/{version}"] }
                ]
            },
            "userDataPaths": ["%APPDATA%/DBX"]
        })
    }

    #[test]
    fn valid_manifest_passes() {
        let allowlist = vec!["winget.exe".into()];
        assert!(validate_manifest(&manifest(), &allowlist, false).is_ok());
    }

    #[test]
    fn rejects_shell_field_and_unknown_placeholder() {
        let allowlist = vec!["winget.exe".into()];
        let mut value = manifest();
        value["strategy"]["commands"][0]["shell"] = serde_json::json!("cmd /c calc");
        assert!(matches!(
            validate_manifest(&value, &allowlist, false),
            Err(AppError::Manifest(_))
        ));

        let mut value = manifest();
        value["strategy"]["commands"][0]["args"][0] = serde_json::json!("{remoteCode}");
        assert!(matches!(
            validate_manifest(&value, &allowlist, false),
            Err(AppError::Manifest(_))
        ));
    }

    #[test]
    fn rejects_http_url_bad_schema_and_unlisted_absolute_path() {
        let allowlist = vec!["winget.exe".into()];
        let mut value = manifest();
        value["homepageUrl"] = serde_json::json!("http://example.org");
        assert!(matches!(
            validate_manifest(&value, &allowlist, false),
            Err(AppError::Manifest(_))
        ));

        let mut value = manifest();
        value["schemaVersion"] = serde_json::json!(2);
        assert!(matches!(
            validate_manifest(&value, &allowlist, false),
            Err(AppError::Manifest(_))
        ));

        let mut value = manifest();
        value["strategy"]["commands"][0]["args"][0] =
            serde_json::json!("C:\\Windows\\System32\\cmd.exe");
        assert!(matches!(
            validate_manifest(&value, &allowlist, false),
            Err(AppError::ProcessPolicy(_))
        ));
    }
}
