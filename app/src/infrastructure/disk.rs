//! Ổ đĩa, junction, thuộc tính tệp và tiến trình đang chạy: phần Windows của việc chuyển thư mục
//! lưu trữ (ADR-0014).

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, GetDiskFreeSpaceExW,
        GetDriveTypeW, GetVolumePathNameW, SetFileAttributesW, FILE_ATTRIBUTE_OFFLINE,
        FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        WIN32_FIND_STREAM_DATA,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Ioctl::FSCTL_SET_REPARSE_POINT,
        SystemServices::IO_REPARSE_TAG_MOUNT_POINT,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
        IO::DeviceIoControl,
    },
};

/// Dài nhất mà Windows cho một đường dẫn, dạng `\\?\`.
const MAX_WIDE: usize = 32_768;
/// `DRIVE_FIXED` của GetDriveTypeW.
const FIXED: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub id: String,
    /// Ổ cố định trong máy; không phải ổ mạng, USB hay đĩa quang.
    pub fixed: bool,
    pub free: u64,
}

/// Ổ chứa `path`; phần chưa tồn tại thì tính theo thư mục cha gần nhất. Lỗi khi ổ không có.
pub fn volume_of(path: &Path) -> io::Result<Volume> {
    let real = path
        .ancestors()
        .find_map(|p| p.canonicalize().ok())
        .ok_or(io::ErrorKind::NotFound)?;
    let real = wide(real.as_os_str());
    let mut root = vec![0u16; MAX_WIDE];
    let mut free = 0;
    // SAFETY: các chuỗi kết thúc bằng NUL, bộ đệm đúng cỡ đã khai và sống qua các lời gọi.
    unsafe {
        if GetVolumePathNameW(real.as_ptr(), root.as_mut_ptr(), root.len() as u32) == 0
            || GetDiskFreeSpaceExW(
                root.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Volume {
            fixed: GetDriveTypeW(root.as_ptr()) == FIXED,
            id: from_wide(&root).to_string_lossy().to_lowercase(),
            free,
        })
    }
}

/// Tệp chạy của mọi tiến trình đọc được.
pub fn running_programs() -> Vec<PathBuf> {
    let mut programs = Vec::new();
    // SAFETY: `entry` khai đúng cỡ; handle hợp lệ được giao cho OwnedHandle đóng đúng một lần.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return programs;
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            programs.extend(program_of(entry.th32ProcessID));
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
    }
    programs
}

fn program_of(pid: u32) -> Option<PathBuf> {
    let mut name = vec![0u16; MAX_WIDE];
    let mut length = name.len() as u32;
    // SAFETY: handle chỉ dùng khi khác null và được đóng đúng một lần; `length` là cỡ của `name`.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        let read =
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, name.as_mut_ptr(), &mut length);
        (read != 0).then(|| OsString::from_wide(&name[..length as usize]).into())
    }
}

/// Đích của liên kết ở `path`; `None` nếu ở đó không có liên kết.
pub fn link_target(path: &Path) -> Option<PathBuf> {
    fs::read_link(path).ok()
}

/// Tạo junction `path` → `target`, hoặc trỏ lại junction đang có. Junction không cần quyền quản trị
/// như symlink. `target` là đường dẫn tuyệt đối.
pub fn set_junction(path: &Path, target: &Path) -> io::Result<()> {
    let created = match fs::create_dir(path) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    let set = write_mount_point(path, target);
    if set.is_err() && created {
        // Thư mục rỗng vừa tạo, không để lại.
        let _ = fs::remove_dir(path);
    }
    set
}

fn write_mount_point(path: &Path, target: &Path) -> io::Result<()> {
    let shown: Vec<u16> = target.as_os_str().encode_wide().collect();
    let real: Vec<u16> = OsStr::new(r"\??\")
        .encode_wide()
        .chain(shown.iter().copied())
        .collect();
    let (real_bytes, shown_bytes) = (real.len() * 2, shown.len() * 2);
    // REPARSE_DATA_BUFFER dạng mount point: thẻ, cỡ phần sau, dự trữ, rồi vị trí và cỡ (byte) của
    // hai chuỗi, rồi chính hai chuỗi, mỗi chuỗi kèm NUL.
    let too_long = |_| io::Error::from(io::ErrorKind::InvalidInput);
    let data_bytes = u16::try_from(8 + real_bytes + 2 + shown_bytes + 2).map_err(too_long)?;
    let mut buffer: Vec<u16> = vec![
        IO_REPARSE_TAG_MOUNT_POINT as u16,
        (IO_REPARSE_TAG_MOUNT_POINT >> 16) as u16,
        data_bytes,
        0,
        0,
        real_bytes as u16,
        real_bytes as u16 + 2,
        shown_bytes as u16,
    ];
    buffer.extend(real);
    buffer.push(0);
    buffer.extend(shown);
    buffer.push(0);

    let folder = fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut returned = 0;
    // SAFETY: handle còn mở, `buffer` đúng cỡ đã khai và sống qua lời gọi.
    let done = unsafe {
        DeviceIoControl(
            folder.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            (buffer.len() * 2) as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Tệp giữ chỗ của OneDrive và tương tự: nội dung chưa có trên máy, đọc là tải về.
pub fn is_in_the_cloud(attributes: u32) -> bool {
    attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
}

/// Các luồng phụ (alternate data stream) của tệp hay thư mục, dạng `:tên:$DATA`, đã xếp thứ tự. Ổ không có
/// luồng phụ (FAT) thì rỗng.
pub fn streams(path: &Path) -> io::Result<Vec<OsString>> {
    let real = wide(path.canonicalize()?.as_os_str());
    let mut names = Vec::new();
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let into = (&raw mut data).cast();
    // SAFETY: chuỗi kết thúc bằng NUL, `data` đúng kiểu của FindStreamInfoStandard và sống qua mọi lời gọi;
    // handle chỉ dùng khi hợp lệ và được đóng đúng một lần.
    let error = unsafe {
        let find = FindFirstStreamW(real.as_ptr(), FindStreamInfoStandard, into, 0);
        if find == INVALID_HANDLE_VALUE {
            io::Error::last_os_error()
        } else {
            loop {
                names.push(from_wide(
                    &(*into.cast::<WIN32_FIND_STREAM_DATA>()).cStreamName,
                ));
                if FindNextStreamW(find, into) == 0 {
                    break;
                }
            }
            let error = io::Error::last_os_error();
            FindClose(find);
            error
        }
    };
    let end = [ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER].map(|code| Some(code as i32));
    if !end.contains(&error.raw_os_error()) {
        return Err(error);
    }
    // Nội dung chính của tệp.
    names.retain(|name| name != "::$DATA");
    names.sort();
    Ok(names)
}

/// Đặt thuộc tính (chỉ đọc, ẩn, ...) của tệp hay thư mục đang có.
pub fn set_attributes(path: &Path, attributes: u32) -> io::Result<()> {
    // Dạng `\\?\` để đường dẫn dài hơn 260 ký tự vẫn dùng được.
    let real = wide(path.canonicalize()?.as_os_str());
    // SAFETY: chuỗi kết thúc bằng NUL và sống qua lời gọi.
    if unsafe { SetFileAttributesW(real.as_ptr(), attributes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Bỏ thuộc tính chỉ đọc, thứ chặn cả ghi lẫn xóa.
pub fn clear_read_only(path: &Path) -> io::Result<()> {
    let attributes = path.symlink_metadata()?.file_attributes();
    if attributes & FILE_ATTRIBUTE_READONLY != 0 {
        set_attributes(path, attributes & !FILE_ATTRIBUTE_READONLY)?;
    }
    Ok(())
}

/// Thư mục của Windows và của người dùng: không bao giờ được coi là thư mục riêng của Hub.
pub fn user_folders() -> Vec<PathBuf> {
    [
        dirs::home_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::audio_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::public_dir(),
        dirs::template_dir(),
        dirs::data_dir(),
        dirs::data_local_dir(),
        env_folder("ProgramData"),
        env_folder("OneDrive"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn system_folders() -> Vec<PathBuf> {
    [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
    ]
    .into_iter()
    .filter_map(env_folder)
    .collect()
}

fn env_folder(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn from_wide(text: &[u16]) -> OsString {
    OsString::from_wide(text.split(|&c| c == 0).next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_temp_folder_is_on_a_drive_and_a_missing_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let volume = volume_of(dir.path()).unwrap();
        assert!(volume.fixed && volume.free > 0, "{volume:?}");
        assert_eq!(
            volume_of(&dir.path().join("chưa có/tầng dưới")).unwrap().id,
            volume.id
        );
        assert!(volume_of(Path::new(r"\\.\không-có\x")).is_err());
    }

    #[test]
    fn this_process_is_listed_with_its_program() {
        let me = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert!(running_programs()
            .iter()
            .any(|p| p.canonicalize().is_ok_and(|p| p == me)));
    }

    #[test]
    fn a_junction_opens_the_target_can_be_repointed_and_removed_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("Một"), dir.path().join("Hai"));
        for (folder, text) in [(&one, "1"), (&two, "2")] {
            fs::create_dir(folder).unwrap();
            fs::write(folder.join("a.txt"), text).unwrap();
        }
        let link = dir.path().join("liên kết");
        set_junction(&link, &one).unwrap();
        assert_eq!(fs::read_to_string(link.join("a.txt")).unwrap(), "1");
        assert_eq!(link_target(&link).unwrap(), one);
        set_junction(&link, &two).unwrap();
        assert_eq!(fs::read_to_string(link.join("a.txt")).unwrap(), "2");
        assert_eq!(link_target(&link).unwrap(), two);
        assert!(link.symlink_metadata().unwrap().is_symlink());

        fs::remove_dir(&link).unwrap();
        assert!(!link.exists() && two.join("a.txt").is_file());
        // Thư mục có tệp thì không bị biến thành liên kết.
        assert!(set_junction(&one, &two).is_err());
        assert_eq!(fs::read_to_string(one.join("a.txt")).unwrap(), "1");
    }
}
