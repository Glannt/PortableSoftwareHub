//! Logic hiển thị thuần cho giao diện: nút nào hiện, câu lỗi, lọc tìm kiếm, chữ viết tắt.

use crate::{
    application::{
        portal::{Notification, NotificationStatus, ProductView},
        storage::{Action, MovePreview, RootPreview},
    },
    error::AppErrorDto,
};
use std::path::{Path, PathBuf};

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
        "E-STO-002" => "Ổ đĩa đích không đủ chỗ trống.".into(),
        "E-STO-003" => "Không dùng được đường dẫn này. Hãy chọn một thư mục trên ổ đĩa trong máy.".into(),
        "E-STO-004" => "Chỉ chuyển được sang ổ đĩa gắn cố định trong máy và đang có mặt, không dùng ổ mạng hay ổ USB.".into(),
        "E-STO-005" => "Không đặt được ở đây: đây là thư mục của Windows, của người dùng hoặc của chính Hub. Hãy chọn thư mục khác.".into(),
        "E-STO-006" => "Các thư mục lưu trữ không được trùng hay nằm trong nhau. Hãy chọn thư mục khác.".into(),
        "E-STO-007" => "Thư mục đích đã có tệp. Hub không ghi đè hay trộn tệp, hãy chọn thư mục khác.".into(),
        "E-STO-008" => "Không ghi được vào thư mục đã chọn.".into(),
        "E-STO-009" => "Đây là liên kết (junction hoặc symlink) nên Hub không chuyển, để không đụng nhầm tệp ở nơi khác.".into(),
        "E-STO-010" => "Có app đang chạy từ thư mục cần chuyển. Hãy đóng nó rồi thử lại.".into(),
        "E-STO-011" => "Đường dẫn mới quá dài với bộ cài và các app. Hãy chọn thư mục gần gốc ổ đĩa hơn.".into(),
        "E-STO-012" => "Có lỗi giữa chừng, có thể do một tệp đang được mở. Thư mục và cài đặt vẫn như cũ. Hãy đóng các app rồi thử lại.".into(),
        "E-STO-013" => "Lần chuyển thư mục trước chưa dọn xong. Đừng xóa hay sửa các thư mục lưu trữ. Hãy đóng các app, cắm lại ổ đĩa nếu nó đang vắng, rồi thử lại.".into(),
        "E-STO-014" => "Thư mục đã ở đúng chỗ này rồi.".into(),
        "E-STO-015" => "Lần chuyển thư mục trước chưa xong vì có tệp mới ở thư mục dưới đây, và Hub không trộn hai bản. Hãy dời thư mục đó sang nơi khác, đừng xóa, rồi thử lại.".into(),
        "E-STO-016" => "Không đọc được ghi chép (move-journal.json) của lần chuyển thư mục trước nên Hub chưa đổi gì. Trước hết hãy thử lại. Nếu vẫn lỗi, tìm ở cả chỗ cũ lẫn chỗ mới các thư mục có đuôi .psh-moving hoặc .psh-new và đừng xóa: đó có thể là bản duy nhất. Chuyển từng thư mục về đúng đường dẫn của nó trong trang Cài đặt; có cả hai thì dùng bản .psh-moving. Nếu ở đó đã có thư mục cùng tên thì giữ cả hai, đừng gộp hay thay thế. Sau cùng mới đổi tên tệp move-journal.json.".into(),
        "E-STO-017" => "Tệp này chỉ nằm trên đám mây (như OneDrive). Hãy tải nó về máy rồi thử lại.".into(),
        "E-STO-018" => "Đã đổi sang thư mục mới nhưng không thấy tệp ở đó, có thể vì ổ đĩa mới vừa bị rút. Hãy giữ nguyên các thư mục dưới đây, đó là bản còn lại. Cắm lại ổ đĩa rồi mở lại Hub để Hub làm nốt.".into(),
        _ => format!("Đã có lỗi ({code}). Hãy thử lại."),
    }
}

/// `error_message`, kèm thư mục, tệp hay app gây ra lỗi khi chuyển thư mục lưu trữ.
pub fn storage_error(e: &AppErrorDto) -> String {
    let item = e
        .details
        .as_ref()
        .and_then(|d| d["item"].as_str())
        .filter(|item| !item.is_empty());
    let text = error_message(&e.code);
    match item {
        Some(item) => format!("{text}\n\n{item}"),
        None => text,
    }
}

/// Tách đường dẫn để phần cuối (chỗ các đường dẫn khác nhau) luôn hiện, phần đầu thì rút gọn được.
pub fn split_path(path: &Path) -> (String, String) {
    const LONGEST_TAIL: usize = 60;
    let full = path.display().to_string();
    let cut = |parts: usize| {
        let tail = full.rmatch_indices('\\').nth(parts - 1).map(|(at, _)| at);
        tail.filter(|&at| full[at..].chars().count() <= LONGEST_TAIL)
    };
    match cut(2).or_else(|| cut(1)) {
        Some(at) => (full[..at].into(), full[at..].into()),
        None => (full, String::new()),
    }
}

/// Việc sẽ làm với một thư mục lưu trữ.
pub fn move_note(root: &RootPreview) -> String {
    match root.action {
        Action::Unchanged => "Không đổi".into(),
        Action::Stay => "Chỉ đổi cài đặt, tệp cũ ở nguyên chỗ cũ".into(),
        Action::Empty => "Đang trống, chỉ đổi cài đặt".into(),
        Action::Logs => "Tệp cũ chuyển ở lần mở Hub sau".into(),
        Action::Move { .. } => format!("{} tệp, {}", root.files, format_size(root.bytes)),
    }
}

pub fn move_summary(preview: &MovePreview) -> String {
    let files: usize = preview.roots.iter().map(|r| r.files).sum();
    let bytes = preview.roots.iter().map(|r| r.bytes).sum();
    format!(
        "Chuyển {files} tệp, {}. Ổ đích còn trống {}.",
        format_size(bytes),
        format_size(preview.free)
    )
}

/// Điều người dùng cần biết, cả trước lẫn sau khi chuyển.
pub fn move_warnings(preview: &MovePreview) -> String {
    let link = preview.leaves_link.then_some(
        "Chỗ cũ của thư mục Ứng dụng là một liên kết sang chỗ mới, để app đã cài vẫn chạy. Đừng xóa liên kết đó. Các app chỉ mở được khi ổ đĩa mới có mặt.",
    );
    let restart = preview
        .needs_restart
        .then_some("Nhật ký dùng chỗ mới sau khi bạn thoát và mở lại Hub.");
    let lines: Vec<&str> = [link, restart].into_iter().flatten().collect();
    lines.join("\n")
}

/// Các bản cũ Hub không xóa hết được.
pub fn leftovers(left: &[PathBuf]) -> Option<String> {
    let paths: Vec<String> = left.iter().map(|p| p.display().to_string()).collect();
    (!paths.is_empty()).then(|| {
        format!(
            "Các thư mục cũ dưới đây còn tệp mà Hub không xóa. Hãy xem lại, tệp nào không cần thì tự xóa:\n{}",
            paths.join("\n")
        )
    })
}

/// `1,2 GB`: một chữ số lẻ, dấu phẩy thập phân, đơn vị 1024 như Explorer.
pub fn format_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if size < 1024.0 {
            break;
        }
        size /= 1024.0;
        unit = next;
    }
    let text = if unit == "B" {
        format!("{size}")
    } else {
        format!("{size:.1}").replace('.', ",")
    };
    format!("{text} {unit}")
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
    fn storage_texts_name_the_item_and_every_reason_has_its_own_message() {
        use crate::error::{AppError, StorageError, StorageReason::*};
        let reasons = [
            NoSpace,
            BadPath,
            BadDrive,
            Protected,
            Overlap,
            NotEmpty,
            NotWritable,
            LinkInside,
            AppRunning,
            TooLong,
            MoveFailed,
            NotRestored,
            Unchanged,
            Conflict,
            BadJournal,
            CloudFile,
            KeepOld,
        ];
        for reason in reasons {
            let item = "Sổ Cái.exe".to_string();
            let dto = AppError::from(StorageError { reason, item }).into();
            let text = storage_error(&dto);
            assert!(text.ends_with("\n\nSổ Cái.exe"), "{text}");
            assert!(!text.contains("E-STO"), "{reason:?} chưa có câu riêng");
        }
        assert_eq!(leftovers(&[]), None);
        assert!(leftovers(&[r"C:\cũ".into()]).unwrap().ends_with(r"C:\cũ"));
    }

    #[test]
    fn a_split_path_keeps_its_end_and_loses_nothing() {
        for (path, tail) in [
            (r"D:\x\PortableHub\Apps", r"\PortableHub\Apps"),
            (r"D:\Apps", r"\Apps"),
            (r"D:\", r"\"),
            ("Apps", ""),
        ] {
            let (head, end) = split_path(Path::new(path));
            assert_eq!((head + &end, end.as_str()), (path.to_string(), tail));
        }
        let long = format!(r"D:\{}\Apps", "x".repeat(80));
        assert_eq!(split_path(Path::new(&long)).1, r"\Apps");
    }

    #[test]
    fn sizes_use_the_vietnamese_decimal_comma() {
        for (bytes, text) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1536, "1,5 KB"),
            (5 << 30, "5,0 GB"),
            (3 << 50, "3072,0 TB"),
        ] {
            assert_eq!(format_size(bytes), text);
        }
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
