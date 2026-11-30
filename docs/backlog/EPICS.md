# Epics (EP01–EP23)

| ID | Epic | Priority | Milestone | Ghi chú |
|---|---|---|---|---|
| EP01 | Desktop Shell & Design System | P0 | M1 | Vue 3 + Tauri + Tailwind/shadcn-vue |
| EP02 | Local Database & Configuration | P0 | M1 | SQLite migrations, SQLx, config.toml |
| EP03 | Storage Manager | P0 | M2/M4 | Roots Apps/Downloads/Cache/Backups/Repository/Logs |
| EP04 | Multi-stage Scanner | P0 | M2 | Quick/Deep/Incremental/Targeted/Removable |
| EP05 | Application Identification | P0 | M2 | Confidence, identifiers, user mapping |
| EP06 | Version Resolver | P0 | M2 | Unknown vs Update Available |
| EP07 | Inventory & Adoption | P0 | M2/M3 | Installation identity, wizard, capability |
| EP08 | Provider Framework | P0 | M3 | Capability model, registry, manifest schema |
| EP09 | WinGet Integration | P0 | M3 | Search/inventory/install/update/uninstall |
| EP10 | Scoop Integration | P0 | M3 | Search/inventory/install/update/uninstall |
| EP11 | GitHub Integration | P0 | M3 | Releases/assets, signature status |
| EP12 | Install Engine | P0 | M4 | Download, extract, checksum, strategies |
| EP13 | Transactional Update | P0 | M5 | State machine, confirmation, rollback |
| EP14 | Backup & Restore | P0 | M4 | Policy per installation, staging, preview |
| EP15 | Update Center | P0 | M5 | Queue, history, changelog, error recovery |
| EP16 | Popularity Catalog | P1 | M6 | Snapshot có source + timestamp |
| EP17 | Personal Usage | P1 | M7 | Opt-in, local-only, clear history |
| EP18 | ArtCraft Integration | P1 | M6 | 1 provider, launcher + 17 apps |
| EP19 | DBX Integration | P1 | M6 | Manifest + adapter xác minh |
| EP20 | Custom Repository | P1 | M6 | JSON manifest, HTTPS, trust policy |
| EP21 | Import / Export | P1 | M6 | Environment profile + config backup |
| EP22 | Storage Migration | P1 | M7 | Preview, copy-verify-switch |
| EP23 | Linux Platform | P2 | Sau MVP | platform/shared abstraction |

## Dependency highlights

- EP04/05/06 trước EP07/08: scanner là nền tảng.
- EP12 trước EP13: không làm Update Center trước installation strategies.
- EP18/19 là P1: manifest thử nghiệm có thể tạo từ M3 nhưng adapter hoàn chỉnh để M6.
