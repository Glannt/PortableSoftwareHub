//! Mỗi phiên đăng nhập Windows chỉ một Hub. Hub đầu tiên giữ một event có tên; Hub mở sau thấy event đã
//! có thì báo qua nó rồi thoát. Tiến trình chết kiểu gì thì Windows cũng tự xóa event.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE},
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, MessageBoxW, ASFW_ANY, MB_ICONINFORMATION, MB_OK,
        MB_SETFOREGROUND,
    },
};

/// `Local\`: riêng từng phiên đăng nhập.
pub const HUB: &str = r"Local\PortableSoftwareHub.Show";

pub enum Launch {
    /// Chạy bình thường và nghe tín hiệu của các lần mở sau.
    First(ShowSignal),
    /// Đã có Hub đang chạy và đã báo cho nó: thoát ngay.
    AlreadyRunning,
    /// Đã có Hub chạy với quyền cao hơn nên không báo cho nó được: nói với người dùng rồi thoát.
    OutOfReach,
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

// shortcut: mở Hub đúng lúc Hub cũ đang thoát thì lần mở đó mất (tối đa vài giây);
// thêm bước xác nhận từ Hub cũ nếu có người gặp.
pub fn claim(name: &str) -> Launch {
    let name = wide(name);
    // SAFETY: `name` kết thúc bằng NUL và sống qua lời gọi. GetLastError đọc ngay sau đó.
    let (handle, error) = unsafe {
        let handle = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        (handle, GetLastError())
    };
    if handle.is_null() {
        // Chỉ bị từ chối khi event đã có và thuộc về người khác.
        return if error == ERROR_ACCESS_DENIED {
            Launch::OutOfReach
        } else {
            Launch::Unguarded
        };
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

/// Hộp thoại của Windows, vì lần mở này không có cửa sổ nào. Chờ tới khi người dùng đóng nó.
pub fn explain_out_of_reach() {
    let text = wide(
        "Hub đang chạy với quyền quản trị viên nên không mở lại được từ đây.\n\n\
         Hãy mở nó từ icon ở khay hệ thống, hoặc thoát nó rồi mở lại Hub.",
    );
    let title = wide("Portable Software Hub");
    // SAFETY: hai chuỗi kết thúc bằng NUL và sống qua lời gọi; không có cửa sổ cha.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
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

    /// Event không cho ai mở, giống event của Hub chạy bằng quyền quản trị viên.
    #[test]
    fn a_hub_with_higher_rights_counts_as_running() {
        use windows_sys::Win32::Security::{
            InitializeAcl, InitializeSecurityDescriptor, SetSecurityDescriptorDacl, ACL,
            ACL_REVISION, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
        };
        let name = format!(r"Local\psh-test-denied-{}", std::process::id());
        // SAFETY: các cấu trúc nằm trên stack và sống qua lời gọi CreateEventW.
        let _locked = unsafe {
            let mut nobody: ACL = std::mem::zeroed();
            assert_ne!(
                InitializeAcl(&mut nobody, size_of::<ACL>() as u32, ACL_REVISION),
                0
            );
            let mut descriptor: SECURITY_DESCRIPTOR = std::mem::zeroed();
            let descriptor = std::ptr::from_mut(&mut descriptor).cast();
            assert_ne!(InitializeSecurityDescriptor(descriptor, 1), 0);
            assert_ne!(SetSecurityDescriptorDacl(descriptor, 1, &nobody, 0), 0);
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let handle = CreateEventW(&attributes, 0, 0, wide(&name).as_ptr());
            assert!(!handle.is_null());
            OwnedHandle::from_raw_handle(handle)
        };
        assert!(matches!(claim(&name), Launch::OutOfReach));
    }

    #[test]
    fn a_name_that_cannot_be_created_does_not_stop_the_hub() {
        assert!(matches!(claim(r"Local\a\b"), Launch::Unguarded));
    }
}
