//! Logic hiển thị thuần cho giao diện: nút nào hiện, câu lỗi, lọc tìm kiếm, chữ viết tắt.

use crate::application::portal::{Notification, NotificationStatus, ProductView};

/// Các nguyên âm có dấu (chữ thường, dựng sẵn) theo chữ gốc.
const FOLD_TABLE: [(char, &str); 6] = [
    ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
    ('e', "èéẻẽẹêềếểễệ"),
    ('i', "ìíỉĩị"),
    ('o', "òóỏõọôồốổỗộơờớởỡợ"),
    ('u', "ùúủũụưừứửữự"),
    ('y', "ỳýỷỹỵ"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductAction {
    Install,
    Update,
    Open,
}

/// Nút cho một sản phẩm, thứ tự Update, Install, Open, theo đúng cờ `can_*`.
pub fn product_actions(p: &ProductView) -> Vec<ProductAction> {
    [
        (p.can_update, ProductAction::Update),
        (p.can_install, ProductAction::Install),
        (p.can_open, ProductAction::Open),
    ]
    .into_iter()
    .filter_map(|(on, action)| on.then_some(action))
    .collect()
}

/// Câu tiếng Việt theo mã lỗi (chép từ giao diện Vue cũ).
pub fn error_message(code: &str) -> String {
    match code {
        "PORTAL_LOGIN_FAILED" => "Sai tài khoản hoặc mật khẩu.".into(),
        "PORTAL_LOGIN_LOCKED" => "Đăng nhập tạm thời bị khóa. Hãy thử lại sau.".into(),
        "PORTAL_ACCOUNT_BLOCKED" => "Tài khoản đã bị chặn. Hãy liên hệ quản trị viên.".into(),
        "PORTAL_NETWORK_UNAVAILABLE" => {
            "Không kết nối được máy chủ cấp phép. Hãy thử lại sau.".into()
        }
        "PORTAL_DOCUMENT_INVALID" => "Dữ liệu tải về không hợp lệ nên đã bị bỏ qua.".into(),
        "PORTAL_SIGNED_OUT" => "Bạn chưa đăng nhập.".into(),
        "PORTAL_INSTALL_FAILED" => "Cài đặt không hoàn tất. Kiểm tra mạng rồi thử lại: bộ cài có thể phải tải thêm thành phần Windows còn thiếu.".into(),
        "PORTAL_APPS_DIR_UNUSABLE" => {
            "Không ghi được vào thư mục Ứng dụng nên chưa cài gì. Hãy kiểm tra ổ đĩa, hoặc chọn thư mục khác trong Cài đặt > Thư mục lưu trữ.".into()
        }
        "PORTAL_UNINSTALL_FAILED" => "Gỡ cài đặt không hoàn tất. Hãy thử lại.".into(),
        "PORTAL_HUB_UPDATE_FAILED" => {
            "Không chạy được bộ cài nên Hub chưa được cập nhật. Hãy thử lại.".into()
        }
        "PORTAL_ACTIVATION_FAILED" => {
            "Key kích hoạt không đúng, đã dùng hoặc đã hết hạn. Hãy hỏi quản trị viên key mới."
                .into()
        }
        "PORTAL_BAD_REQUEST" => {
            "Thông tin chưa hợp lệ hoặc đã tồn tại. Kiểm tra lại các ô (mật khẩu cần ít nhất 8 ký tự).".into()
        }
        "PORTAL_FORBIDDEN" => "Tài khoản của bạn không có quyền làm việc này.".into(),
        "PORTAL_SERVER_OUTDATED" => {
            "Máy chủ cấp phép chưa được cập nhật nên chưa quản trị được ở Hub. Hãy cập nhật Worker (portal-kit) rồi thử lại.".into()
        }
        _ => format!("Đã có lỗi ({code}). Hãy thử lại."),
    }
}

/// Chữ thường, bỏ dấu tiếng Việt, đ → d.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        // Dấu dạng tổ hợp (NFD) bị bỏ; chữ dựng sẵn tra bảng.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| {
            if c == 'đ' {
                return 'd';
            }
            FOLD_TABLE
                .iter()
                .find(|(_, marked)| marked.contains(c))
                .map_or(c, |&(base, _)| base)
        })
        .collect()
}

pub fn filter_products(items: &[ProductView], query: &str) -> Vec<ProductView> {
    let query = fold(query.trim());
    items
        .iter()
        .filter(|p| fold(&p.display_name).contains(&query))
        .cloned()
        .collect()
}

/// Tối đa 2 chữ cái đầu của 2 từ đầu, viết hoa; rỗng thì "?".
pub fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}

/// FNV-1a 32-bit của `id`, mod 6: chỉ số trong `Theme.tile-hues`.
pub fn tile_hue(id: &str) -> i32 {
    let hash = id.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    (hash % 6) as i32
}

/// `dd/MM/yyyy HH:mm` theo giờ máy; không đọc được thì trả nguyên chuỗi.
pub fn format_expiry(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map_or_else(|_| iso.to_string(), |t| format_time(t.to_utc()))
}

/// `dd/MM/yyyy HH:mm` theo giờ máy.
pub fn format_time(time: chrono::DateTime<chrono::Utc>) -> String {
    time.with_timezone(&chrono::Local)
        .format("%d/%m/%Y %H:%M")
        .to_string()
}

pub fn notification_status(status: NotificationStatus) -> &'static str {
    match status {
        NotificationStatus::Available => "Có thể cập nhật",
        NotificationStatus::Installed => "Đã cài",
        NotificationStatus::Superseded => "Đã có bản mới hơn",
        NotificationStatus::NotInstalled => "Chưa cài",
        NotificationStatus::Unknown => "Chưa kiểm tra được",
    }
}

/// Bản đang cài; app đã gỡ thì nói bản có lúc nhận thông báo.
pub fn notification_installed(n: &Notification) -> String {
    match (&n.installed, &n.from_version) {
        (Some(version), _) => version.clone(),
        (None, Some(before)) => format!("Chưa cài (trước đó {before})"),
        (None, None) => "Chưa cài".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(name: &str) -> ProductView {
        ProductView {
            id: name.to_lowercase(),
            display_name: name.into(),
            installed_version: None,
            latest_version: None,
            allowed: true,
            can_install: false,
            can_update: false,
            can_open: false,
            can_uninstall: false,
            icon_path: None,
        }
    }

    #[test]
    fn actions_follow_flags() {
        let mut p = product("A");
        p.can_update = true;
        p.can_open = true;
        assert_eq!(
            product_actions(&p),
            vec![ProductAction::Update, ProductAction::Open]
        );
        let mut p = product("A");
        p.can_install = true;
        assert_eq!(product_actions(&p), vec![ProductAction::Install]);
    }

    #[test]
    fn unknown_code_message() {
        assert_eq!(error_message("X_Y"), "Đã có lỗi (X_Y). Hãy thử lại.");
        assert_eq!(
            error_message("PORTAL_LOGIN_FAILED"),
            "Sai tài khoản hoặc mật khẩu."
        );
    }

    #[test]
    fn search_ignores_case_and_diacritics() {
        let items = vec![product("Sổ Cái"), product("Đồng hồ")];
        let names = |q: &str| -> Vec<String> {
            filter_products(&items, q)
                .into_iter()
                .map(|p| p.display_name)
                .collect()
        };
        assert_eq!(names("so cai"), vec!["Sổ Cái"]);
        assert_eq!(names("ĐỒNG"), vec!["Đồng hồ"]);
        assert_eq!(names(""), vec!["Sổ Cái", "Đồng hồ"]);
    }

    #[test]
    fn initials_two_words() {
        assert_eq!(initials("Sổ Cái"), "SC");
        assert_eq!(initials("acc"), "A");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn tile_hue_is_stable_and_in_range() {
        for id in ["so-cai", "dong-ho", "", "x"] {
            let hue = tile_hue(id);
            assert_eq!(hue, tile_hue(id));
            assert!((0..6).contains(&hue), "{id} -> {hue}");
        }
    }

    #[test]
    fn expiry_falls_back_to_raw_string() {
        assert_eq!(format_expiry("không phải ngày"), "không phải ngày");
        assert_eq!(format_expiry("2026-12-16T08:30:00Z").len(), 16);
    }
}
