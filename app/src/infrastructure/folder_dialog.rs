//! Hộp thoại chọn thư mục của Windows (`IFileOpenDialog`).

use std::path::PathBuf;
use windows::{
    core::{Result, HRESULT},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    },
};

/// Chặn tới khi người dùng chọn xong; `None` khi hủy. `owner`: HWND của cửa sổ Hub, bị khóa trong lúc
/// hộp thoại mở. Gọi ngoài luồng giao diện.
pub fn pick(owner: Option<isize>) -> Result<Option<PathBuf>> {
    // SAFETY: mỗi lần khởi tạo COM thành công có đúng một lần hủy, trên cùng luồng.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let picked = show(owner);
        CoUninitialize();
        picked
    }
}

/// # Safety
/// COM đã được khởi tạo trên luồng này.
unsafe fn show(owner: Option<isize>) -> Result<Option<PathBuf>> {
    // SAFETY: COM còn sống qua cả hàm (điều kiện gọi). `owner` chỉ được Windows đọc; HWND đã chết thì
    // `Show` trả lỗi. Chuỗi từ GetDisplayName do bên gọi giải phóng, đúng một lần.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        // NOCHANGEDIR: đổi thư mục hiện hành sang chỗ vừa chọn thì chính Hub khóa thư mục đó.
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR,
        )?;
        match dialog.Show(owner.map(|hwnd| HWND(hwnd as *mut _))) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(Some(PathBuf::from(path?)))
    }
}
