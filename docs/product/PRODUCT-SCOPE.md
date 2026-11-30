# Product Scope

## Trạng thái quản lý của một ứng dụng

Hub không ép người dùng cài lại phần mềm. Mọi phần mềm trên máy rơi vào một trong các trạng thái:

| Trạng thái | Ý nghĩa | Hub được làm gì | Hub không được làm gì |
|---|---|---|---|
| `discovered` | Scanner thấy, chưa nhận diện chắc | Lưu finding, hiển thị confidence | Sửa file, adopt, update |
| `pending_adoption` | Đã nhận diện, chờ xác nhận | Hiển thị identity, provider, capability | Thay đổi cài đặt |
| `managed` | Người dùng đã Adopt capability cụ thể | Inventory, version, backup/update theo capability | Vượt quá capability đã cấp |
| `external` | Ứng dụng ngoài Hub, người dùng chọn chỉ theo dõi | Inventory, version detection | Move, uninstall, replace updater |
| `unmanaged` | Từng Managed nhưng người dùng thu hồi | Giữ lịch sử, không xóa application | Tự động cấp lại quyền |

Quy tắc vàng: **applicationId không phải unique key của installation**. Một application có thể có nhiều installation (VD: VS Code portable + installer, nhiều bản trên ổ khác nhau).

## Phạm vi MVP (P0)

- Desktop shell + design system, SQLite/config, storage roots.
- Multi-stage scan: Registry, AppX/MSIX, WinGet, Scoop, Start Menu, known dirs, PE metadata.
- Application identification có confidence; reconciliation/dedup; inventory không mất dữ liệu khi scan fail.
- Adoption wizard: identity, instances, package source, updater hiện có, user data, permissions, xác nhận.
- Provider framework capability-based; WinGet / Scoop / GitHub; CLI execution service an toàn.
- Install engine cho ứng dụng portable được quản lý; download/extract/checksum.
- Transactional update + backup/restore theo policy từng installation; Update Center.

## Phạm vi P1

- Popularity catalog, personal usage (opt-in), ArtCraft launcher + 17 Craft Apps, DBX, custom repository, JSON export/import, storage migration.

## Phạm vi P2

- Linux platform abstraction.

## Ngoài phạm vi

- Server/telemetry, multi-user, cloud sync.
- Tự động gỡ cài đặt ứng dụng dựa trên Personal Usage Score.
- Can thiệp vào database server mà DBX kết nối; tự thay thế launcher ArtCraft.
- Chạy script/lệnh từ repository chưa được xác minh.

## Platform

- Windows 10/11 x64 trước; ARM64 sau. Không yêu cầu Administrator cho scan thông thường.
- Cross-platform architecture: provider không phụ thuộc `platform/windows`; platform chỉ cung cấp capability cho Application Layer.

## Rủi ro cần quản lý

Xem bảng rủi ro trong [`../product/PRD.md`](PRD.md) và [`../architecture/SECURITY.md`](../architecture/SECURITY.md). Các rủi ro impact cao: nhận nhầm EXE, app tự update ngoài Hub, installer không rollback được, user data nằm ngoài thư mục cài, repository độc hại.
