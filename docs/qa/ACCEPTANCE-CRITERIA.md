# Acceptance Criteria

## 1. Tổng hợp AC và User Story liên quan

| AC | Tiêu chí | US |
|---|---|---|
| AC-01 | Ứng dụng chạy được ở installer và portable build | — |
| AC-02 | Quick Scan và Deep Scan hoạt động trên ổ được chọn | US-601/602 |
| AC-03 | Inventory không tạo duplicate installations | — |
| AC-04 | Version Resolver phân biệt Unknown và Update Available | — |
| AC-05 | Adopt có kiểm soát, hiển thị capability | US-606/607/608 |
| AC-06 | Có GitHub, WinGet, Scoop, Chocolatey provider hoạt động | — |
| AC-07 | Cài được ứng dụng portable từ catalog | — |
| AC-08 | Update sau khi người dùng xác nhận | M4: consent ở `update_prepare` + `update_execute`, grant provider + adoption record active được kiểm tra lại lúc chạy; chưa có history đầy đủ (M5) |
| AC-09 | Có staging, verification, rollback cho strategy hỗ trợ | M4: staging + SHA-256 + Authenticode có; rollback chưa có (không hứa cho installer tùy ý) |
| AC-10 | Multi-stage Scan: Quick không traverse toàn ổ; Deep chạy độc lập; progress/trạng thái từng ổ; cancellation; checkpoint; không duplicate; không mất inventory khi fail | US-601–604 |
| AC-11 | Confidence: mỗi finding có confidence; High auto-link; Medium conflict cần check; Low không auto-adopt; user sửa mapping | US-605 |
| AC-12 | Adoption: chỉ khi confirm; hiện provider/capability; không tự uninstall/move/thay updater; không adapter → Unsupported/Manual; Managed → Unmanaged không xóa app | US-606–608 |
| AC-13 | Usage: có thể tắt; không thu nội dung; không gửi mạng; chỉ foreground/active; xóa history; background không tính active | US-701–703 |
| AC-14 | Provider: khai báo capability; unsupported không hiện như action; lỗi không crash; CLI timeout/cancel; không lệnh tùy ý từ repo | — |
| AC-15 | Backup: policy per installation; retention configurable; không xóa backup đang dùng; backup fail chặn update nếu required; restore preview+confirm | US-801 |
| AC-16 | Import/Export: schemaVersion; validate; reject sai schema; import không tự cài; không export secret; preview app thiếu | US-802–804 |
| AC-17 | ArtCraft: launcher ≠ app; không duplicate; dùng launcher capability; không update trực tiếp app do launcher quản lý; không báo success khi mới mở launcher | US-901/902 |
| AC-18 | DBX: nhận diện đúng client; đọc path/version khi có metadata; resolve release đáng tin; không ghi đè connection config; không migration khi rõ user data = unknown | US-903/904 |

### AC-01: bộ cài và bản portable

Cách build, lệnh kiểm tra và cài im lặng (`/S`): [`../engineering/RELEASE-PROCESS.md`](../engineering/RELEASE-PROCESS.md) §3.

| Cách kiểm | Tiêu chí |
|---|---|
| Tự động (`scripts/test-installer.ps1`) | Cài `/S` thoát `0`; đúng exe và 3 DLL runtime, phiên bản, mục trong Apps, shortcut Start Menu và Desktop |
| Tự động | Nâng cấp thay exe, không tạo lại shortcut Desktop đã xóa |
| Tự động | Exe đang chạy: cài và gỡ `/S` thoát `2`, không đổi gì, tiến trình vẫn sống |
| Tự động | Gỡ xóa hết những gì đã cài, giữ tệp lạ trong thư mục cài; hai thư mục dữ liệu không đổi |
| Tự động | Zip portable chứa đúng exe và 3 DLL runtime; `.sha256` khớp |
| Tay | Tài khoản Windows thường cài được, không hiện UAC; SmartScreen: **More info > Run anyway** |
| Tay | Chữ trên bộ cài và trình gỡ là tiếng Việt, không lỗi dấu, không bị cắt; trang gỡ nói rõ dữ liệu được giữ |
| Tay | Hub đang chạy: hiện thông báo; Retry hiện lại, đóng Hub rồi Retry thì tiếp tục, Cancel không đổi gì |
| Tay | Ô "Chạy Portable Software Hub" được chọn sẵn và mở Hub; bỏ chọn thì không mở |
| Tay | Máy Windows 10 chưa có runtime Visual C++: bản cài và bản portable đều mở được |

## 2. Mapping sang docs thiết kế

| AC | Doc |
|---|---|
| AC-02/03/10/11 | `../architecture/SCANNER-ARCHITECTURE.md`, `../architecture/adr/0006-multi-stage-scanning.md` |
| AC-05/12 | `../architecture/DOMAIN-MODEL.md` §5.2, `../architecture/adr/0004-adoption-explicit-consent.md` |
| AC-08/09/15 | `../architecture/UPDATE-ENGINE.md`, `../architecture/STORAGE-ARCHITECTURE.md` §4 |
| AC-06/14/17/18 | `../architecture/PROVIDER-ARCHITECTURE.md`, `../architecture/adr/0003-*.md`, `0007-*.md` |
| AC-13 | `../architecture/SECURITY.md` §4, `../architecture/adr/0005-*.md` |
| AC-16 | `../architecture/STORAGE-ARCHITECTURE.md` §6 |

## 3. Product Release Gate (15 items — copy từ PRD v1.1)

| # | Item | Pass? |
|---|---|---|
| 1 | Ứng dụng chạy được ở dạng installer và portable build | ☐ |
| 2 | Quick Scan và Deep Scan hoạt động trên các ổ được chọn | ☐ |
| 3 | Inventory không tạo duplicate installations | ☐ |
| 4 | Version Resolver phân biệt rõ Unknown và Update Available | ☐ |
| 5 | Adopt có kiểm soát và hiển thị capability | ☐ |
| 6 | Có ít nhất GitHub, WinGet và Scoop provider hoạt động | ☐ |
| 7 | Có thể cài một ứng dụng portable từ catalog | ☐ |
| 8 | Có thể cập nhật ứng dụng được hỗ trợ sau khi xác nhận | ☐ |
| 9 | Có staging, verification và rollback cho strategy được hỗ trợ | ☐ |
| 10 | Backup policy hoạt động theo từng ứng dụng | ☐ |
| 11 | Storage Manager hỗ trợ cấu hình Apps, Downloads, Cache, Backup | ☐ |
| 12 | Export/import JSON có validation và preview | ☐ |
| 13 | Có automated unit, integration và E2E tests cho luồng cốt lõi | ☐ |
| 14 | Không thực thi arbitrary commands từ remote manifests | ☐ |
| 15 | Có tài liệu cài đặt, khôi phục lỗi và bảo mật | ☐ |

> MVP **không** đánh giá bằng số lượng ứng dụng trong catalog. Release khi 15/15 pass.
>
> Trạng thái implementation (2026-11-30): item 2/3/10/11 đã có code + test ở M2; item 5/6/14 đã có code + test ở M3. Các ô vẫn giữ `☐` vì đây là release gate cần nghiệm thu bởi user, không phải tự đánh giá. Chi tiết xem `../engineering/IMPLEMENTATION-STATUS.md`.
