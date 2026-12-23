# Error Catalog

## 1. Format

Mọi lỗi qua IPC có `code`, `message`, `retryable`, `details?`. Code dạng `E-<DOMAIN>-<NNN>`. Không trả raw OS error/secret cho UI.

## 2. Scanner

| Code | Message (gợi ý) | Retryable | Recovery |
|---|---|---|---|
| `E-SCAN-001` | Không truy cập được đường dẫn | Có | Classify `AccessDenied`, ghi `error_summary_json`, tiếp tục đường khác |
| `E-SCAN-002` | File đang bị khóa | Có | `FileLocked`, bỏ qua finding, thử lại ở incremental |
| `E-SCAN-003` | Đường dẫn không tồn tại | Không | `FileNotFound`, cập nhật checkpoint |
| `E-SCAN-004` | Định dạng file không hỗ trợ | Không | `Unsupported`, không đọc tiếp |
| `E-SCAN-005` | Scan đã bị hủy | Không | Giữ checkpoint, không ghi đè inventory |
| `E-SCAN-006` | Checkpoint không còn hợp lệ | Có | Bắt đầu lại stage, cảnh báo exclusions thay đổi |

## 3. Adoption & inventory

| Code | Message | Retryable | Recovery |
|---|---|---|---|
| `E-ADP-001` | Confidence thấp, không thể Adopt | Không | Hiển thị Unknown, cho user sửa mapping |
| `E-ADP-002` | Finding đang xung đột | Có | `needs_review`, user xác nhận |
| `E-ADP-003` | Capability không được provider hỗ trợ | Không | Ẩn action, cập nhật preview |
| `E-ADP-004` | Chưa có xác nhận người dùng | Không | Quay lại wizard consent; UI chặn trước IPC, backend vẫn audit `adoption.consent.denied` |
| `E-NF-001` | Installation/adoption record không tồn tại | Không | Refresh inventory (NotFound dùng chung) |
| `E-VAL-001` | Adoption đang active hoặc state không hợp lệ | Không | Revoke trước khi adopt lại; reload record |

## 4. Provider & CLI

| Code | Message | Retryable | Recovery |
|---|---|---|---|
| `E-PROV-001` | Provider không phản hồi | Có | Timeout policy + retry backoff, event `provider://error` |
| `E-PROV-002` | API provider thay đổi | Không | Degrade capability, log adapter_version |
| `E-PROV-003` | Manifest sai schema | Không | Reject package/repository, không apply một phần |
| `E-PROV-004` | Trust policy từ chối capability | Không | Yêu cầu provider đạt trust tối thiểu; audit denied |
| `E-PROC-001` | Lệnh nằm ngoài allowlist | Không | Deny + audit, không thực thi |
| `E-PROC-002` | Lệnh vượt quá thời gian chờ | Có | Cancel child process, `failed`, capture log có giới hạn |
| `E-PROC-003` | Yêu cầu quyền Administrator | Không | Confirm riêng; nếu từ chối → hủy operation |
| `E-PROC-004` | Executable bị từ chối bởi chính sách bảo mật | Không | Deny + audit |

## 5. Update & backup

| Code | Message | Retryable | Recovery |
|---|---|---|---|
| `E-UPD-001` | Không có strategy an toàn | Không | `unsupported`/`manual`, mở release page |
| `E-UPD-002` | Trạng thái job bị thay đổi đồng thời | Có | compare-and-set thất bại → reload state |
| `E-UPD-003` | Kiểm tra checksum thất bại | Có | Hủy staging, giữ bản cũ + backup |
| `E-UPD-004` | Cài đặt thất bại | Có | Rollback nếu hỗ trợ, nếu không → `failed` + hướng dẫn |
| `E-UPD-005` | Xác minh sau update thất bại | Có | Rescan, giữ backup |
| `E-BAK-001` | Backup thất bại (bắt buộc) | Có | Chặn update (INV-07) |
| `E-BAK-002` | Backup đang được dùng | Không | Chặn xóa (INV-08) |
| `E-BAK-003` | Không xác định được user data | Không | Giảm `backup_mode`, hiển thị cảnh báo |

## 6. Storage, export, config

| Code | Message | Retryable | Recovery |
|---|---|---|---|
| `E-STO-001` | Đường dẫn nằm ngoài root cho phép | Không | Reject path traversal |
| `E-STO-002` | Không đủ dung lượng | Không | Hủy migration/cài đặt |
| `E-STO-003` | Đường dẫn không dùng được (không tuyệt đối, UNC, ký tự bộ cài không nhận) | Không | Chọn thư mục khác |
| `E-STO-004` | Ổ mạng, ổ tháo rời hoặc ổ đang vắng mặt | Không | Chọn ổ cố định trong máy |
| `E-STO-005` | Thư mục của Windows, của người dùng hoặc của chính Hub | Không | Chọn thư mục khác |
| `E-STO-006` | Các thư mục lưu trữ trùng hoặc nằm trong nhau | Không | Chọn thư mục khác |
| `E-STO-007` | Thư mục đích đã có tệp | Không | Chọn thư mục khác; không ghi đè, không trộn |
| `E-STO-008` | Không ghi được vào thư mục đích | Không | Chọn thư mục khác |
| `E-STO-009` | Có junction/symlink trong thư mục cần chuyển | Không | Gỡ liên kết được nêu tên |
| `E-STO-010` | Có app đang chạy từ thư mục Ứng dụng | Không | Đóng app được nêu tên |
| `E-STO-011` | Đường dẫn mới quá dài | Không | Chọn thư mục gần gốc ổ đĩa |
| `E-STO-012` | Lỗi giữa chừng, đã trả lại như cũ | Không | Đóng các app rồi thử lại |
| `E-STO-013` | Lần chuyển trước chưa dọn xong | Không | Đóng app, cắm lại ổ đĩa, thử lại |
| `E-STO-014` | Thư mục đã ở đúng chỗ được chọn | Không | Không cần làm gì |
| `E-STO-015` | Lần chuyển trước chưa xong: có tệp mới ở chỗ thư mục phải về | Không | Dời thư mục được nêu tên rồi thử lại |
| `E-STO-016` | Nhật ký chuyển hỏng hoặc của cấu hình khác | Không | Thử lại; chuyển `.psh-moving`, `.psh-new` về đường dẫn trong Cài đặt, không gộp hay thay thế; sau cùng mới đổi tên tệp nhật ký |
| `E-STO-017` | Tệp chỉ nằm trên đám mây | Không | Tải tệp về máy |
| `E-STO-018` | Đã đổi cài đặt nhưng không thấy bản mới (ổ vắng) | Không | Giữ thư mục được nêu tên, cắm lại ổ, mở lại Hub |
| `E-EXP-001` | Profile sai schema version | Không | Reject import (AC-16) |
| `E-EXP-002` | Profile chứa secret | Không | Reject/scrub, không import |
| `E-EXP-003` | Import validation thất bại | Không | Hiển thị lỗi từng entry, không apply một phần |
| `E-CFG-001` | Config không hợp lệ | Không | Giữ config cũ, log lỗi |
| `E-SEC-001` | Thao tác bị từ chối bởi trust policy | Không | Audit denied event |

`E-STO-002` đến `E-STO-018` kèm `details.item`: thư mục, tệp hay app gây ra lỗi (ADR-0014).

## 7. Logging rule

- `code` + `targetId` + `durationMs` + `actor` luôn có trong span; `message` user-facing.
- Details chỉ chứa giá trị đã redact; stdout/stderr bị cap 1 MiB mỗi stream.
- Mọi `E-PROC-*`, `E-SEC-*`, `E-ADP-004` phải có `AuditEvent` tương ứng.
- M3 bổ sung event audit: `provider.capability.granted/revoked`, `adoption.granted/revoked`, `adoption.consent.denied`, `process.denied/executed/failed`.
- `provider://error` chỉ mang `{ providerId, code, operation }`; UI map thành `AppErrorDto` để hiển thị, không lấy stdout/stderr từ event.

## 8. Portal (CR-020, ADR-0010)

Ngoại lệ về format: lỗi portal dùng mã chữ `PORTAL_*` (ổn định, khớp mã Worker/CR-020). Message trung tính, không chứa vé/mật khẩu.

| Code | Message (gợi ý) | Retryable | Recovery |
|---|---|---|---|
| `PORTAL_LOGIN_FAILED` | Sai tài khoản hoặc mật khẩu | Không | Nhập lại |
| `PORTAL_LOGIN_LOCKED` | Đăng nhập (hoặc làm mới, 429) tạm thời bị khóa | Không | Thử lại sau; làm mới 429 giữ phiên |
| `PORTAL_ACCOUNT_BLOCKED` | Tài khoản đã bị chặn | Không | Làm mới 403 → xóa phiên PSH; liên hệ quản trị |
| `PORTAL_NETWORK_UNAVAILABLE` | Không kết nối được máy chủ cấp phép | Có | Giữ phiên + danh mục đã lưu, thử lại sau |
| `PORTAL_DOCUMENT_INVALID` | Danh mục/manifest/vé không qua kiểm chữ ký hoặc quá lớn; bộ cài lệch SHA-256 hoặc chữ ký Authenticode hỏng | Không | Không lưu, giữ bản lưu cũ |
| `PORTAL_SIGNED_OUT` | Chưa đăng nhập (kể cả làm mới trả 401: phiên PSH bị xóa) | Không | Đăng nhập |
| `PORTAL_INSTALL_FAILED` | Cài đặt không hoàn tất (bộ cài thoát khác 0, hoặc sau khi cài không thấy đúng phiên bản trong khóa Uninstall, tệp chạy không có hoặc nằm ngoài thư mục đã yêu cầu) | Không | Thử lại; tệp tạm đã bị xóa |
| `PORTAL_APPS_DIR_UNUSABLE` | Thư mục Ứng dụng (`storage.apps`) không tuyệt đối, có ký tự cấm, thiếu ổ đĩa hoặc không ghi được, hoặc `<tên app>` trong đó đã là một tệp; chưa tải và chưa chạy gì | Không | Kiểm tra ổ đĩa hoặc đổi thư mục trong Cài đặt |
| `PORTAL_HUB_UPDATE_FAILED` | Bộ cài Hub không chạy được, thoát ngay trong 1 giây, hoặc Hub không chạy từ thư mục đã cài; Hub vẫn mở, chưa đổi gì | Không | Thử lại, hoặc tải bộ cài từ trang phát hành |
| `PORTAL_UNINSTALL_FAILED` | Gỡ cài đặt không hoàn tất (bộ gỡ thoát khác 0, hoặc sau 60 giây khóa Uninstall vẫn còn) | Không | Thử lại, hoặc gỡ trong Settings của Windows |
