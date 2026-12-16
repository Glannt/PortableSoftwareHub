# Portable Software Hub

Nền tảng desktop **Windows-first, local-first** để khám phá, kiểm kê, quản lý vòng đời và cập nhật phần mềm trên máy cá nhân.

> **Trạng thái repo:** đã triển khai **M1 — Foundation & Architecture**, **M2 — Inventory & Scanner** và **M3 — Provider Framework** (capability grants, 3 builtin providers, adoption consent, CLI boundary, manifest validation, version check local-only). Update/install engine là mục tiêu M4–M7. Ngày 2026-12-16 đã gỡ Inventory, Scanner, Update Center và Discover khỏi app; app còn Dashboard, Ứng dụng (portal) và Settings. Chi tiết xem [`docs/engineering/IMPLEMENTATION-STATUS.md`](docs/engineering/IMPLEMENTATION-STATUS.md).

## Ba nhiệm vụ độc lập nhưng liên kết

| Context | Trách nhiệm | Module chính |
|---|---|---|
| 01. Software Intelligence | Quét, nhận diện, phân loại, thống kê, đánh giá sử dụng | Multi-stage Scanner, Application Identification, Version Resolver, Inventory, Popularity, Usage |
| 02. Lifecycle Management | Adopt, install, update, uninstall, backup, migration | Adopt Manager, Installation Manager, Update Engine, Backup & Rollback, Storage, Migration |
| 03. Software Discovery | Tìm kiếm, catalog, nhiều nguồn phát hành | Catalog, Provider Registry, Repository Manager, Release Resolver, Package Manifest, Search |

Ba context giao tiếp qua **application services**, không phụ thuộc implementation nội bộ của nhau.

## Nguyên tắc sản phẩm (không được vi phạm khi implement)

1. Không bỏ sót phần mềm chỉ vì nó không cài qua package manager.
2. Không bắt người dùng di chuyển toàn bộ ứng dụng sang Hub.
3. Không tự động thay đổi phần mềm bên ngoài khi chưa Adopt.
4. Không bắt người dùng tự truy website để kiểm tra phiên bản.
5. Không mặc định ứng dụng nào cũng update/rollback an toàn.
6. Có thể tái tạo danh sách phần mềm qua JSON profile.

## Docs index

| Đường dẫn | Nội dung |
|---|---|
| [`docs/product/PRD.md`](docs/product/PRD.md) | Product baseline v1.1, 12 quyết định đã chốt, thông số mở |
| [`docs/product/PRODUCT-SCOPE.md`](docs/product/PRODUCT-SCOPE.md) | In/out scope, managed vs adopted |
| [`docs/product/PERSONAS.md`](docs/product/PERSONAS.md) | 3 persona chính |
| [`docs/product/USER-JOURNEYS.md`](docs/product/USER-JOURNEYS.md) | Journey trọng tâm và failure path |
| [`docs/product/ROADMAP.md`](docs/product/ROADMAP.md) | M1–M7, dependency, ước lượng |
| [`docs/architecture/ARCHITECTURE.md`](docs/architecture/ARCHITECTURE.md) | Context map, layer, dependency rule, cấu trúc source |
| [`docs/architecture/DOMAIN-MODEL.md`](docs/architecture/DOMAIN-MODEL.md) | Entity, value object, invariant, state machine |
| [`docs/architecture/DATABASE-DESIGN.md`](docs/architecture/DATABASE-DESIGN.md) | SQLite schema, migration SQLx, transaction boundary |
| [`docs/architecture/PROVIDER-ARCHITECTURE.md`](docs/architecture/PROVIDER-ARCHITECTURE.md) | Capability model, CLI boundary, ArtCraft/DBX |
| [`docs/architecture/SCANNER-ARCHITECTURE.md`](docs/architecture/SCANNER-ARCHITECTURE.md) | 3 stage scan, confidence, reconciliation, checkpoint |
| [`docs/architecture/UPDATE-ENGINE.md`](docs/architecture/UPDATE-ENGINE.md) | Transactional update, strategy, backup gating |
| [`docs/architecture/STORAGE-ARCHITECTURE.md`](docs/architecture/STORAGE-ARCHITECTURE.md) | Apps/Downloads/Cache/Backups roots, migration |
| [`docs/architecture/SECURITY.md`](docs/architecture/SECURITY.md) | Threat model, trust policy, secret handling |
| [`docs/architecture/adr/`](docs/architecture/adr/README.md) | ADR-0001 … ADR-0008 |
| [`docs/engineering/API-CONTRACTS.md`](docs/engineering/API-CONTRACTS.md) | Tauri IPC commands, events, DTO, error envelope |
| [`docs/engineering/ERROR-CATALOG.md`](docs/engineering/ERROR-CATALOG.md) | Mã lỗi, mapping, recovery |
| [`docs/engineering/CODING-STANDARDS.md`](docs/engineering/CODING-STANDARDS.md) | Rust/TypeScript/testing conventions |
| [`docs/engineering/RELEASE-PROCESS.md`](docs/engineering/RELEASE-PROCESS.md) | Installer + portable build, release gate |
| [`docs/engineering/IMPLEMENTATION-STATUS.md`](docs/engineering/IMPLEMENTATION-STATUS.md) | Trạng thái M1+M2+M3, command list, verification results |
| [`docs/qa/`](docs/qa/TEST-STRATEGY.md) | Test strategy, cases, AC, performance baseline |
| [`docs/backlog/`](docs/backlog/EPICS.md) | EP01–EP23, user stories, milestones |

## Stack đã chốt

Tauri 2 · Vue 3 · TypeScript · Pinia · Tailwind CSS + shadcn-vue · Rust (Tokio) · SQLite + SQLx · Serde · reqwest · zip + 7z · tracing · Vitest + cargo test · Playwright · GitHub Actions.

## Chạy locally

```bash
npm install
npm run dev            # Vite dev server (frontend only)
npm run tauri -- dev   # App đầy đủ (frontend + Rust core)
npm run build          # typecheck + bundle frontend
npm test               # Vitest
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run tauri -- build # MSI + NSIS installer
```

## Bước tiếp theo

Triển khai **M4 — Catalog & Strategy Runtime**: search/list releases, download staging, update strategy ranking có adapter thật. Xem [`docs/backlog/MILESTONES.md`](docs/backlog/MILESTONES.md) và [`docs/architecture/PROVIDER-ARCHITECTURE.md`](docs/architecture/PROVIDER-ARCHITECTURE.md).
