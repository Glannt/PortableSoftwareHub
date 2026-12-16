# Architecture

## 1. Context map & dependency rule

```
┌─────────────────────────── UI (Vue 3 + Pinia) ───────────────────────────┐
│  pages: Inventory · Scan · Adopt · Update Center · Discover · Settings    │
└────────────────────────────── Tauri IPC (commands + events) ──────────────┘
                                      │
┌───────────────────────── Application Layer (Rust) ────────────────────────┐
│ scanner · inventory · catalog · adoption · installer · updater · backup    │
│ storage · analytics                                                       │
└───────────────────────────────────────────────────────────────────────────┘
        │                    │                     │
┌───────▼──────┐   ┌─────────▼────────┐   ┌────────▼─────────┐
│ Intelligence │   │ Lifecycle Mgmt   │   │ Discovery        │
│ domain/      │   │ domain/          │   │ domain/          │
└───────┬──────┘   └─────────┬────────┘   └────────┬─────────┘
        └────────────────────┼─────────────────────┘
                   ┌─────────▼─────────┐
                   │ Shared Infra      │
                   │ SQLite · FS · HTTP│
                   │ Process · Events  │
                   │ Security · Config │
                   └─────────┬─────────┘
                   ┌─────────▼─────────┐
                   │ platform/windows  │
                   │ registry · PE ·   │
                   │ AppX · process    │
                   └───────────────────┘
```

**Dependency rules (bắt buộc):**

1. UI chỉ gọi `commands/*`; commands chỉ gọi application services, không gọi domain/infrastructure trực tiếp.
2. Domain định nghĩa port (trait); infrastructure implement port. Domain **không** import `sqlx`, `reqwest`, `std::fs`, `platform::windows`.
3. Ba bounded context gọi nhau qua application service / domain event, **không** import module nội bộ của nhau (xem `DOMAIN-MODEL.md` §6).
4. `providers/*` chỉ khai báo capability và adapter logic; **không** phụ thuộc `platform/windows`. Application Layer chọn provider + strategy + platform capability.
5. `platform/windows/*` là nơi duy nhất đọc Registry, PE resource, process foreground; `platform/shared` chứa contract chung để sau này thêm Linux.

## 2. Cấu trúc source (M1)

```
app/src/
├── main.rs, lib.rs
├── commands/         scanner_commands.rs, inventory_commands.rs, catalog_commands.rs,
│                     update_commands.rs, storage_commands.rs, adoption_commands.rs,
│                     analytics_commands.rs
├── domain/           application/, installation/, package/, release/, provider/, update/,
│                     storage/, scanning/, adoption/, usage/
├── application/      scanner/, inventory/, catalog/, adoption/, installer/, updater/,
│                     backup/, storage/, analytics/
├── infrastructure/   database/, filesystem/, http/, archive/, process/, security/, logging/
├── providers/        mod.rs, github/, winget/, scoop/, chocolatey/, artcraft/, dbx/, custom/
├── platform/         mod.rs, windows/{registry,installed_apps,executable_metadata,filesystem,process,usage}, shared/
├── events/, config/, errors/
src/
├── pages/, components/, stores/ (Pinia), lib/ipc.ts, lib/dto.ts
```

## 3. Runtime & concurrency

- Tokio multi-thread runtime; scan/update chạy task nền, UI subscribe event thay vì polling.
- Mọi tác vụ dài có `CancellationToken`; progress gửi qua event bus subscribe bởi Tauri.
- Giới hạn concurrency traversal: `min(8, num_cpus/2)` (cấu hình được). Không đọc toàn bộ nội dung file; chỉ metadata PE.
- Scan không yêu cầu Administrator; elevation chỉ từng operation và cần confirm riêng.

## 4. Event bus

| Event | Payload (tóm tắt) | Producer |
|---|---|---|
| `scan://progress` | `{sessionId, stage, target, filesSeen, findings, status}` | scanner |
| `scan://finding` | `{findingId, confidence, rawName, path}` | scanner |
| `scan://completed` / `scan://failed` / `scan://cancelled` | `{sessionId, summary}` | scanner |
| `update://progress` | `{jobId, state, fromVersion, toVersion}` | updater |
| `inventory://changed` | `{installationId, reason}` | inventory |
| `provider://error` | `{providerId, code, operation}` | provider adapter |

Chi tiết DTO & error envelope: [`../engineering/API-CONTRACTS.md`](../engineering/API-CONTRACTS.md).

## 5. Configuration

File `%APPDATA%\PortableSoftwareHub\config.toml` (portable build: `./PortableHub/config.toml`) gồm:

```toml
[storage]
apps = "D:\\PortableHub\\Apps"
downloads = "D:\\PortableHub\\Downloads"
cache = "D:\\PortableHub\\Cache"
backups = "D:\\PortableHub\\Backups"
repository = "D:\\PortableHub\\Repository"
logs = "D:\\PortableHub\\Logs"

[scan]
quick_on_startup = true   # App.vue đọc qua scanner_get_scan_config → inventory registry/AppX lúc mở app
deep_schedule = "manual"
max_concurrency = 8
exclusions = ["**/node_modules/**", "**/.venv/**", "**/target/**"]

[privacy]
usage_tracking = false          # opt-in (O05)

[backup]
default_retention = 2            # O07

[update]
require_confirmation = true
```

Config thay đổi → invalidate checkpoint scan (xem `SCANNER-ARCHITECTURE.md` §7).

## 6. Error & logging

- `errors/AppError` dùng chung: `Domain`, `Infrastructure`, `Provider`, `Process`, `Config`, `Security`, `Cancelled`.
- Mọi lỗi map sang mã trong [`../engineering/ERROR-CATALOG.md`](../engineering/ERROR-CATALOG.md) trước khi qua IPC.
- `tracing` spans cho scan session, update job, process request; log xoay vòng theo `Logs\`, không ghi secret.
- Provider lỗi được isolate: adapter trả `ProviderError`, application layer ghi event + continue; không panic toàn Hub.

## 7. Build & distribution

- Installer build (WiX/NSIS do M7 quyết định) và portable build từ cùng codebase; config path khác nhau như §5.
- CI GitHub Actions (job `rust`, chạy trong `app/`): `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --locked`.

## 8. Docs liên quan

Domain & invariant: [`DOMAIN-MODEL.md`](DOMAIN-MODEL.md) · Schema: [`DATABASE-DESIGN.md`](DATABASE-DESIGN.md) · Provider: [`PROVIDER-ARCHITECTURE.md`](PROVIDER-ARCHITECTURE.md) · Scanner: [`SCANNER-ARCHITECTURE.md`](SCANNER-ARCHITECTURE.md) · Security: [`SECURITY.md`](SECURITY.md).
