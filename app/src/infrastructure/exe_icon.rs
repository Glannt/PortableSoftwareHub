//! Icon nhúng trong tệp chạy (.exe) thành ảnh RGBA, để làm ảnh thẻ app đã cài.

use std::{os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    },
    UI::{
        Shell::SHDefExtractIconW,
        WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
    },
};

/// Ảnh RGBA 8 bit mỗi kênh, hàng trên cùng trước.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Icon đầu tiên của `exe` ở cỡ `size` px (Windows chọn ảnh gần nhất trong tệp rồi co giãn).
/// `None` nếu tệp không có icon hoặc đọc lỗi.
pub fn extract(exe: &Path, size: u32) -> Option<Rgba> {
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut icon: HICON = std::ptr::null_mut();
    // SAFETY: `wide` kết thúc bằng NUL; chỉ xin icon lớn, con trỏ icon nhỏ là null.
    let hr = unsafe {
        SHDefExtractIconW(
            wide.as_ptr(),
            0,
            0,
            &mut icon,
            std::ptr::null_mut(),
            size & 0xFFFF,
        )
    };
    if hr != 0 || icon.is_null() {
        return None;
    }
    // SAFETY: `icon` là HICON hợp lệ vừa nhận; hủy đúng một lần sau khi đọc.
    let image = unsafe { icon_pixels(icon) };
    unsafe { DestroyIcon(icon) };
    image
}

/// # Safety
/// `icon` phải là HICON hợp lệ.
unsafe fn icon_pixels(icon: HICON) -> Option<Rgba> {
    let mut info = ICONINFO::default();
    if GetIconInfo(icon, &mut info) == 0 {
        return None;
    }
    let image = color_pixels(&info);
    // GetIconInfo tạo bản sao hai bitmap; người gọi phải xóa.
    DeleteObject(info.hbmColor);
    DeleteObject(info.hbmMask);
    image
}

/// # Safety
/// `info` lấy từ `GetIconInfo` thành công.
unsafe fn color_pixels(info: &ICONINFO) -> Option<Rgba> {
    // Icon đơn sắc (không có bitmap màu) hiếm gặp với app hiện đại: bỏ, dùng chữ viết tắt.
    if info.hbmColor.is_null() {
        return None;
    }
    let mut bitmap = BITMAP::default();
    let wrote = GetObjectW(
        info.hbmColor,
        size_of::<BITMAP>() as i32,
        (&mut bitmap as *mut BITMAP).cast(),
    );
    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    if wrote == 0 || width <= 0 || height <= 0 || width > 512 || height > 512 {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Âm: hàng trên cùng trước.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    if dc.is_null() {
        return None;
    }
    let lines = GetDIBits(
        dc,
        info.hbmColor,
        0,
        height as u32,
        pixels.as_mut_ptr().cast(),
        &mut header,
        DIB_RGB_COLORS,
    );
    DeleteDC(dc);
    if lines != height {
        return None;
    }
    // Windows trả BGRA. Icon cũ không có kênh alpha (toàn 0): coi là đục hết.
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if !has_alpha {
            p[3] = 255;
        }
    }
    Some(Rgba {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_exe_icon_is_read_and_missing_file_is_none() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let icon = extract(&Path::new(&windir).join("explorer.exe"), 64).expect("explorer icon");
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.pixels.len(), (icon.width * icon.height * 4) as usize);
        assert!(icon.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0));

        assert!(extract(Path::new(r"C:\khong-co\app.exe"), 64).is_none());
    }
}
