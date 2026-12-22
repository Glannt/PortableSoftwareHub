# Release Process

## 1. Versioning

Semantic version `MAJOR.MINOR.PATCH`. MVP sẽ là `0.1.x` cho đến khi 15 release gate item pass. Mỗi release có tag `vX.Y.Z` + GitHub Release note (changelog, known issues, checksum artifact).

## 2. CI pipeline (GitHub Actions)

1. Trong `app/`: `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`.
2. SQLx offline check (`SQLX_OFFLINE=true`) với `sqlx-data.json` committed.
3. Job `installer` (`windows-2022`): `scripts/build-installer.ps1` rồi `scripts/test-installer.ps1` (`windows-x86_64` P0, `windows-aarch64` P2); artifact là bộ cài và zip portable, xem §3.
4. E2E Playwright trên Windows runner cho J1/J2/J4/J6.
5. Security fixtures test (manifest độc hại, CLI deny, export scrub).
6. Upload artifact + checksum SHA-256 (job `installer` tải lên `app/target/installer/`, không tự publish).

## 3. Build modes

| Mode | Output | Config path |
|---|---|---|
| Installer (khuyên dùng) | `portable-software-hub_<version>_x64-setup.exe` (NSIS) | `%APPDATA%\PortableSoftwareHub\` |
| Portable | `portable-software-hub_<version>_x64-portable.zip` | như trên: hai bản dùng chung dữ liệu |

Cả hai chứa cùng 4 tệp: `portable-software-hub.exe` và runtime Visual C++ đặt cạnh exe (`msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`, từ 14.40 trở lên), nên máy người dùng không phải cài thêm runtime. **Không phát hành riêng tệp exe**: thiếu 3 DLL thì Hub có thể không mở được. Bản portable phải giải nén cả thư mục rồi mới chạy; bản này không tạo shortcut hay mục trong Settings > Apps.

### Build và kiểm tra

Cần NSIS 3 và Visual Studio / Build Tools bản ổn định (không phải Preview/Insiders) có C++. Chạy từ thư mục gốc repo:

```powershell
pwsh scripts/build-installer.ps1   # ra app/target/installer/: setup, zip và .sha256 của từng tệp
pwsh scripts/test-installer.ps1    # cài, nâng cấp, từ chối khi Hub đang chạy, gỡ
```

Phiên bản đọc từ `app/Cargo.toml`, không nhập lại ở đâu. Script kiểm tra cài vào thư mục tạm rồi tự dọn, và từ chối chạy nếu tài khoản Windows này đang cài Hub thật.

### Cách bộ cài hoạt động

- Cài cho riêng người dùng vào `%LOCALAPPDATA%\Programs\PortableSoftwareHub`, không cần quyền admin. Nâng cấp thì ghi vào đúng thư mục đã cài trước đó. Tạo shortcut Start Menu và Desktop, có mục trong Settings > Apps.
- Nâng cấp: chạy bộ cài mới đè lên bản cũ. Shortcut Desktop đã xóa sẽ không bị tạo lại.
- Hub (bản đã cài) đang chạy: bộ cài và trình gỡ yêu cầu đóng Hub, không tự tắt Hub. Thông báo hiện sau khoảng 5 giây, vì bộ cài thử lại trước để không nhầm với phần mềm diệt virus đang quét tệp.
- Cài im lặng: `<setup>.exe /S`; gỡ im lặng: `uninstall.exe /S`. Mã thoát của bộ cài: `0` là xong, `2` là từ chối hoặc lỗi (ví dụ Hub đang chạy). `uninstall.exe /S` tự chuyển sang tiến trình khác nên mã thoát không phản ánh kết quả; hãy kiểm tra khóa `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PortableSoftwareHub` đã mất.
- Gỡ cài đặt luôn giữ dữ liệu trong `%APPDATA%\PortableSoftwareHub` và `%USERPROFILE%\PortableHub` (thư mục sau có khóa phát hành riêng).
- Bộ cài chưa ký số nên SmartScreen có thể cảnh báo: chọn **More info > Run anyway** (**Thông tin thêm > Vẫn chạy**). Ghi bước này vào GitHub Release note.

## 4. Release gate

Không tag release nếu chưa pass 15 item trong [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md) §3. Người release phải điền checklist vào GitHub Release (link tới file AC).

## 5. Rollback release

- Giữ artifact 2 bản gần nhất; nếu lỗi nghiêm trọng, revert tag + publish note "known issue", không xóa release đã công bố.
- Lỗi update engine nghiêm trọng → remote kill-switch disable provider/strategy qua config bundled (không gỡ cài đặt tự động).

## 6. Post-release

- Theo dõi issue template: `scanner`, `provider`, `update`, `privacy`.
- Không có telemetry; thu thập log chỉ khi user chủ động đính kèm (đã redact).
- Cập nhật `PERFORMANCE-BASELINE.md` nếu đo trên môi trường mới.
