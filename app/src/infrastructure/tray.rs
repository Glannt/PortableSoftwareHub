//! Kiểm icon khay hệ thống bằng Win32; việc tạo icon do Slint lo.

use windows_sys::{
    w,
    Win32::{
        System::Threading::GetCurrentProcessId,
        UI::{
            Shell::{Shell_NotifyIconW, NIM_MODIFY, NOTIFYICONDATAW},
            WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId},
        },
    },
};

/// Explorer có đang giữ icon của tiến trình này không. Slint không báo khi tạo icon thất bại nên phải
/// hỏi thẳng: sửa một icon không tồn tại thì Windows trả lỗi, `uFlags` 0 thì không đổi gì.
/// Tên lớp cửa sổ và `uID` lấy từ `i-slint-core` 1.19.1 (`items/system_tray/windows.rs`); Slint đã
/// ghim phiên bản, nâng bản thì kiểm lại.
pub fn icon_present() -> bool {
    let mut hwnd = std::ptr::null_mut();
    loop {
        // SAFETY: chỉ truyền chuỗi hằng kết thúc bằng NUL và handle do chính hàm này trả về.
        hwnd = unsafe {
            FindWindowExW(
                std::ptr::null_mut(),
                hwnd,
                w!("SlintSystemTrayWindow"),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0;
        // SAFETY: `pid` sống qua lời gọi.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // SAFETY: không có điều kiện.
        if pid == unsafe { GetCurrentProcessId() } {
            let data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                ..Default::default()
            };
            // SAFETY: `data` hợp lệ và sống qua lời gọi.
            return unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } != 0;
        }
    }
}

/// Thanh tác vụ đang dùng màu sáng (khác với màu của app). Không đọc được thì coi là tối, mặc định
/// của Windows 10 và 11 bản cũ.
pub fn taskbar_is_light() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|light| light == 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_icon_means_not_present() {
        assert!(!super::icon_present());
    }
}
