# PRD v1.1 — Portable Software Hub

Trạng thái: **baseline đã chốt** (Windows-first, local-first). Tài liệu này là bản tóm tắt thực thi được trích từ PRD v1.1; chi tiết journey, AC và roadmap nằm trong các file riêng.

## 1. Định nghĩa sản phẩm

Portable Software Hub là nền tảng desktop giúp người dùng **khám phá, kiểm kê, quản lý và cập nhật phần mềm từ nhiều nguồn**, đồng thời kiểm soát vị trí lưu trữ và mức độ sử dụng ứng dụng. Đây là hệ quản lý vòng đời phần mềm cá nhân, không phải một ứng dụng cập nhật portable đơn thuần.

Ba nhiệm vụ:

1. **Software Intelligence** — quét, nhận diện, phân loại, thống kê, đánh giá mức độ sử dụng.
2. **Software Lifecycle Management** — adopt, install, update, uninstall, backup, migration.
3. **Software Discovery** — tìm kiếm, catalog, tích hợp nhiều nguồn phát hành.

## 2. Product decisions (locked)

| ID | Quyết định | Trạng thái |
|---|---|---|
| D01 | Windows-first, cross-platform architecture | Locked |
| D02 | Quản lý mọi loại phần mềm | Locked |
| D03 | GitHub, WinGet, Scoop, Chocolatey, custom sources | Locked |
| D04 | Tự chọn installation strategy theo ứng dụng | Locked |
| D05 | Multi-stage full-disk scanning | Locked |
| D06 | Popularity + Personal Usage (hai loại dữ liệu độc lập) | Locked |
| D07 | Adopt external applications | Locked |
| D08 | Centralized update với safe adapter | Locked |
| D09 | Provider metadata + CLI capability | Locked |
| D10 | Installer + Portable build cho chính Hub | Locked |
| D11 | Backup retention theo ứng dụng | Locked |
| D12 | Local storage + JSON export/import | Locked |

## 3. Non-goals / ranh giới

- Không thay thế hoàn toàn package manager hay launcher chính thức của bên thứ ba.
- Không tự động di chuyển, uninstall hoặc đổi updater của ứng dụng chưa được Adopt.
- Không dùng Global Popularity làm bằng chứng sử dụng thực tế trên máy người dùng.
- Không tracking toàn bộ process hệ thống ở MVP; không thu thập nội dung file/phím/cửa sổ.
- Không gửi usage data lên server; không export secret dạng plaintext.
- Không chạy lệnh tùy ý từ remote manifest; không mặc định elevate.

## 4. Giá trị cốt lõi

- Phát hiện cả phần mềm không đăng ký qua package manager (portable, EXE rời).
- Adopt từng bước: giữ nguyên cài đặt bên ngoài, chỉ cấp capability được xác nhận.
- Version resolver phân biệt rõ `Unknown` và `Update Available`.
- Update có capability model: unsupported không được hiển thị như thao tác khả dụng.
- Backup/restore theo policy từng installation, có staging & rollback khi strategy hỗ trợ.
- Profile JSON tái tạo được danh sách ứng dụng trên máy mới (có preview, không tự cài).

## 5. Bounded contexts

```
Software Intelligence ──application services──> Lifecycle Management
        │                                              │
        └──────────────> Software Discovery <───────────┘
                    Shared Infrastructure
        SQLite · Filesystem · HTTP · Process · Event Bus · Security · Config
```

Chi tiết: [`../architecture/ARCHITECTURE.md`](../architecture/ARCHITECTURE.md), [`../architecture/DOMAIN-MODEL.md`](../architecture/DOMAIN-MODEL.md).

## 6. Thông số còn mở (có default, không block kiến trúc)

| ID | Nội dung | Default đề xuất |
|---|---|---|
| O01 | Windows version | Windows 10/11 x64 |
| O02 | CPU architecture | x64 trước, ARM64 sau |
| O03 | Quick Scan frequency | Khi khởi động hoặc theo lịch cấu hình |
| O04 | Deep Scan frequency | Thủ công hoặc theo lịch |
| O05 | Usage tracking | Opt-in |
| O06 | Popularity source | Public metadata, có nguồn + timestamp |
| O07 | Backup default | Giữ 2 phiên bản nếu strategy hỗ trợ |
| O08 | Custom repository | JSON manifest, HTTPS |
| O09 | App catalog storage | Local cache + refresh |
| O10 | Admin permission | Chỉ yêu cầu khi operation thực sự cần |

## 7. Definition of Done (MVP)

Không đánh giá theo số ứng dụng trong catalog. MVP đạt khi 15 release gate item trong [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md) đều pass, nổi bật: installer + portable build chạy được; Quick/Deep Scan trên ổ chọn; không duplicate installation; GitHub/WinGet/Scoop hoạt động; cài được portable app; update có xác nhận + staging/verify/rollback; backup policy per-app; export/import có validation & preview; không arbitrary command từ remote manifest; có unit/integration/E2E; có tài liệu cài đặt/khôi phục/bảo mật.

## 8. Ước lượng roadmap

48–73 ngày cho 1 developer có AI Coding Agent hỗ trợ (M1 → M7). Chi tiết: [`ROADMAP.md`](ROADMAP.md).
