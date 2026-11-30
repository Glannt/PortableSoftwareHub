# Milestones & Gates

| Milestone | Gate (phải pass trước khi sang M+1) | Deliverable |
|---|---|---|
| M1 | DB migrate sạch; IPC round-trip; shell chạy; CI xanh | Foundation |
| M2 | AC-02/03/10/11; dedup & no-data-loss test | Inventory toàn máy có confidence |
| M3 | AC-05/06/12/14; 4 provider (GitHub, WinGet, Scoop, Chocolatey) + CLI boundary | Adopt & version check |
| M4 | AC-07/15 (đang mở); checksum + staging + silent install có consent/grant; backup policy vẫn hoãn | Install engine (đường installer) + auto inventory |
| M5 | AC-08/09; rollback + history đầy đủ | Update Center |
| M6 | AC-16/17/18; import preview, ArtCraft/DBX | Store & integrations |
| M7 | 15/15 release gate items; security + perf baseline | MVP release (installer + portable) |

Chi tiết nội dung & ước lượng: [`../product/ROADMAP.md`](../product/ROADMAP.md).

## Nguyên tắc lập lịch

- Mỗi milestone có sản phẩm chạy được + test + điều kiện nghiệm thu riêng.
- Không trễ gate để "đợi Store": Store là lớp trải nghiệm trên inventory đáng tin.
- Rủi ro phát sinh thường gặp: Windows installer integration, app yêu cầu quyền cao, test đa môi trường, sửa lỗi update — cập nhật roadmap khi phát hiện, không giấu trong estimate.
