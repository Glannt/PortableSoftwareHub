# Roadmap M1–M7

Ước lượng cho 1 developer có AI Coding Agent hỗ trợ; **không phải cam kết thời gian**. Tổng: 48–73 ngày.

| Milestone | Critical content | Ước lượng | Deliverable | Epic |
|---|---|---|---|---|
| **M1 Foundation & Architecture** | Vue+Tauri scaffolding, SQLite migrations, domain contracts, Tauri IPC, design system, logging/error handling, CI baseline | 5–7 ngày | Desktop shell chạy được, DB hoạt động | EP01, EP02 |
| **M2 Scanner & Inventory** | Registry scanner, Windows package inventory, filesystem traversal, PE metadata, Quick/Deep Scan, identification, dedup, progress/cancel | 8–12 ngày | Inventory toàn máy có confidence + installation paths | EP03–EP07 |
| **M3 Adoption & Provider Framework** | Adoption workflow, provider registry, capability model, GitHub/WinGet/Scoop, CLI execution service, manifest schema | 7–10 ngày | Nhận diện, Adopt, kiểm tra version | EP08–EP11 |
| **M4 Storage & Installation Engine** | Storage roots, installation strategies, download manager, archive extraction, checksum, backup policy, staging/rollback | 8–12 ngày | Cài & bảo vệ portable app được quản lý | EP12, EP14 |
| **M5 Update Center** | Version compare, update discovery, changelog, confirmation, queue, transactional update, history, error recovery | 7–10 ngày | Update an toàn sau xác nhận | EP13, EP15 |
| **M6 Store & Integrations** | Discover page, detail, search/category, DBX manifest, ArtCraft, custom repository, JSON export/import | 6–10 ngày | Store với catalog nhiều nguồn | EP16, EP18–EP21 |
| **M7 Analytics, QA & Release** | Popularity, personal usage (opt-in), E2E, security test, performance benchmark, installer + portable build, docs | 7–12 ngày | MVP phát hành được | EP17, EP22, EP23 (P2) |

## Dependency

```
M1 ──> M2 ──> M3 ──> M4 ──> M5 ──> M6 ──> M7
```

- Không triển khai Update Center (M5) trước khi có installation strategies cơ bản (M4).
- Scanner (M2) là nền tảng: không bắt đầu Store bằng UI trước khi có inventory đáng tin.
- ArtCraft/DBX adapter là P1 (M6); có thể tạo manifest thử nghiệm từ M3.

## Epic priority (P0/P1/P2)

EP01–EP15 = P0 · EP16–EP22 = P1 · EP23 (Linux) = P2. Danh sách đầy đủ: [`../backlog/EPICS.md`](../backlog/EPICS.md).

## Release gate

M7 chỉ đóng khi 15 item trong [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md) pass. Không chấm điểm theo số app trong catalog.
