# User Journeys

Mỗi journey gồm bước, module đảm nhận và failure path. Chi tiết AC tương ứng xem [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md).

## J1 — First run: Quick Scan

1. Mở Hub lần đầu → Storage Manager khởi tạo roots mặc định (`D:\PortableHub\...`, có thể đổi).
2. Chạy Quick Scan: Uninstall Registry → AppX/MSIX → WinGet → Scoop → Start Menu → known dirs.
3. Reconciliation: dedup, link finding vào installation, tính confidence, ghi `scan_sessions`.
4. Inventory hiển thị danh sách + confidence + version confidence.

**Failure path:** Registry thiếu metadata → filesystem enrichment; scan fail giữa chừng → giữ nguyên inventory cũ, có checkpoint.

## J2 — Adopt ứng dụng bên ngoài

1. Chọn installation `pending_adoption` → Adoption Wizard.
2. Wizard: identity → tất cả instance → package source → updater hiện có → khả năng update an toàn → user data path → quyền cần dùng.
3. Hiển thị capability: Inventory/Version luôn supported; Update/Backup/Rollback conditional; Không tự move/uninstall.
4. User xác nhận → `adoption_records` state = `active`, `management_status = managed` **chỉ với capability đã cấp**.
5. Nếu không có adapter update → `update_capability = unsupported | manual`.

**Failure path:** confidence low → không cho Adopt, đưa vào Unknown Applications; user sửa mapping rồi thử lại.

## J3 — Cài ứng dụng portable từ catalog

1. Discover → search/filter → chi tiết package + release + asset.
2. Chọn strategy do Hub đề xuất (portable archive / installer / launcher / manual).
3. Download → staging → verify checksum/signature → extract vào `Apps\<App>\versions\<v>` → `current`.
4. Ghi installation `managed`, backup policy mặc định (2 versions nếu strategy hỗ trợ).

**Failure path:** checksum sai → hủy, giữ bản cũ; strategy unsupported → ẩn nút Install.

## J4 — Update an toàn

1. Version Resolver: `Unknown` / `Up-to-date` / `Update Available`.
2. Update Center xác nhận từng lần, hiện changelog + strategy + quyền cần.
3. Job: `queued → backup → staging → verifying → applying → validating → completed`.
4. BackupPolicy required mà backup fail → **không update**.
5. Lỗi → `failed` → rollback nếu strategy hỗ trợ; ghi audit + update history.

**Failure path:** app tự update ngoài Hub → rescan, reconciliation lại version; provider lỗi → timeout/cancel, không crash Hub.

## J5 — Backup & Restore

1. Chọn installation → cấu hình retention/mode/pathsAdapter.
2. Backup record gắn với `update_job_id`, lưu version trước.
3. Restore → preview nội dung sẽ ghi đè → xác nhận → khôi phục.

**Failure path:** backup đang dùng trong transaction → không xóa; user data không xác định được → không backup/migrate đầy đủ (đặc biệt DBX).

## J6 — Export / Import profile

1. Export Environment Profile (`schemaVersion`) hoặc Configuration Backup (đã scrub secret).
2. Import → validate schema → preview app có trên máy đích / thiếu / conflict.
3. User xác nhận → áp dụng config; **không tự cài đặt phần mềm**.

**Failure path:** sai schema → từ chối; file có token/password → scrub hoặc reject.

## J7 — ArtCraft ecosystem

1. Phát hiện launcher → đọc danh sách app đã cài qua launcher.
2. Hiển thị 17 Craft Apps như catalog của **một** provider, không tạo 17 provider.
3. Update: ưu tiên official launcher capability/CLI; nếu launcher quản lý app → không tự thay file app.
4. Không báo update thành công nếu chỉ mở launcher mà chưa verify kết quả.

## J8 — DBX

1. Nhận diện DBX là **database management client**, không phải database engine.
2. Đọc install path/version từ metadata; resolve release từ nguồn đáng tin.
3. Connection config/encrypted export giữ riêng; không ghi đè.
4. Không xác định được user data location → không migration/backup đầy đủ.
