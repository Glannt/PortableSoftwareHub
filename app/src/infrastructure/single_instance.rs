//! Mỗi phiên đăng nhập Windows chỉ một Hub. Hub đầu tiên giữ một event có tên; Hub mở sau thấy event đã
//! có thì báo qua nó rồi thoát. Tiến trình chết kiểu gì thì Windows cũng tự xóa event.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE},
    UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY},
};

/// `Local\`: riêng từng phiên đăng nhập.
pub const HUB: &str = r"Local\PortableSoftwareHub.Show";

pub enum Launch {
    /// Chạy bình thường và nghe tín hiệu của các lần mở sau.
    First(ShowSignal),
    /// Đã có Hub đang chạy và đã báo cho nó: thoát ngay.
    AlreadyRunning,
    /// Không tạo được event: cứ chạy, thà có hai Hub còn hơn không mở được.
    Unguarded,
}

pub struct ShowSignal(OwnedHandle);

impl ShowSignal {
    /// Chờ tới khi có người mở Hub lần nữa. `false` khi chờ lỗi, đừng gọi lại.
    pub fn wait(&self) -> bool {
        // SAFETY: handle còn mở vì `self` giữ nó.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) == WAIT_OBJECT_0 }
    }
}

// shortcut: mở Hub đúng lúc Hub cũ đang thoát thì lần mở đó mất (vài chục mili giây);
// thêm bước xác nhận từ Hub cũ nếu có người gặp.
pub fn claim(name: &str) -> Launch {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: `name` kết thúc bằng NUL và sống qua lời gọi. GetLastError đọc ngay sau đó.
    let (handle, error) = unsafe {
        let handle = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        (handle, GetLastError())
    };
    if handle.is_null() {
        return Launch::Unguarded;
    }
    // SAFETY: handle vừa tạo, chưa ai khác giữ.
    let event = unsafe { OwnedHandle::from_raw_handle(handle) };
    if error != ERROR_ALREADY_EXISTS {
        return Launch::First(ShowSignal(event));
    }
    // SAFETY: handle còn mở. Nhường quyền lên trước cho Hub kia: Windows chỉ cho tiến trình
    // người dùng vừa mở làm việc này.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event.as_raw_handle());
    }
    Launch::AlreadyRunning
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_signals_the_first_and_a_dead_one_blocks_nobody() {
        let name = format!(r"Local\psh-test-{}", std::process::id());
        let Launch::First(signal) = claim(&name) else {
            panic!("lần đầu phải được chạy");
        };
        // Tín hiệu tới trước khi bắt đầu chờ vẫn được giữ lại.
        assert!(matches!(claim(&name), Launch::AlreadyRunning));
        assert!(signal.wait());

        drop(signal);
        assert!(matches!(claim(&name), Launch::First(_)));
    }

    #[test]
    fn a_name_that_cannot_be_created_does_not_stop_the_hub() {
        assert!(matches!(claim(r"Local\a\b"), Launch::Unguarded));
    }
}
