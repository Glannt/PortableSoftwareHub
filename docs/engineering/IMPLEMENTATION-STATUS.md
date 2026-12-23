# Implementation Status — M1 Foundation, M2 Inventory & Scanner, M3 Provider Framework

> Cập nhật: 2026-12-16 (xem mục 6c: giao diện đã chuyển sang Slint). Gốc: 2026-11-30. Trạng thái: **M1 + M2 + M3 hoàn thành + UX patch**, đang mở gate M4 theo yêu cầu user: **inventory tự động (registry/AppX) + pipeline preview → consent → tải/verify → silent install**. GUI M3 vẫn chờ user ký biên bản.

> **Gỡ bỏ 2026-12-16 (owner):** bỏ Inventory, Scanner, Update Center và Discover, gồm cả UI lẫn logic: các view, lệnh `inventory_*`, `scanner_*`, `catalog_*`, `update_*`, `adoption_*`, `version_check*`, `provider_check_capability`, `provider_strategies`, `provider_set_web_urls`, `provider_run_cli`, `provider_cancel_cli`, cùng các module `application/{scanner,update,catalog}`, `infrastructure/scanner`, `infrastructure/provider/web.rs`, `domain/{scanning,catalog,installation,adoption,version}` và các event `scan://*`. Còn lại 3 route (Dashboard, Ứng dụng, Settings) và 16 lệnh: `system_health`, `storage_get_roots`, `storage_set_roots`, `analytics_usage_stats`, `analytics_set_tracking`, `provider_list`, `provider_get_config`, `provider_set_grant`, `provider_revoke_grants`, `provider_validate_manifest`, `portal_*` (6). Migration 0001–0008 vẫn giữ (CSDL đã áp dụng thì không được thiếu); các bảng của phần đã gỡ không còn được đọc hay ghi. Các mục bên dưới là lịch sử trước khi gỡ.

## 1. Phạm vi đã implement

| Thành phần | Vị trí | Ghi chú |
|---|---|---|
| Desktop shell | `app/ui/app.slint`, `app/ui/components/`, `app/ui/pages/` | Slint (trước đây Vue; xem mục 6c) |
| Design system | `app/ui/theme.slint` | Slint (trước đây Tailwind/shadcn-vue; xem mục 6c) |
| State/IPC client | `src/stores/app.ts`, `src/lib/ipc.ts`, `src/lib/types.ts` | Error envelope `ok/data` / `ok/error`, Tauri scan/provider events |
| Config | `app/src/config.rs` | `config.toml`; privacy tracking **mặc định tắt**; `ProviderConfig` (allowlist gồm `choco.exe`, file URL flag, timeout, `webUrls` do user nhập); `ScanConfig.targets` lưu danh sách thư mục quét; `load_or_init` tự bổ sung entry allowlist mới cho config.toml cũ |
| Database | `app/migrations/0001…0008_*.sql` | 8 migrations; `provider_capability_grants`, audit append-only, `0008` bổ sung field consent/hash/command cho `update_jobs` |
| DB init | `app/src/infrastructure/database/mod.rs` | SQLx pool, WAL, FK on, busy timeout 5s; assert 8 migrations |
| Logging | `app/src/infrastructure/logging.rs` | tracing + daily rolling file trong `StorageRoots.logs` |
| Domain contracts | `app/src/domain/` | Analytics, catalog, installation, provider, adoption, scanning, update, version |
| Scanner | `domain/scanning.rs`, `infrastructure/scanner/`, `application/scanner.rs` | Multi-stage scan, PE/registry/AppX/WinGet/Scoop adapter, dedup/confidence, checkpoint/resume |
| Provider domain | `domain/provider.rs`, `domain/adoption.rs` | 9 capability, trust policy, DTO grant/strategy/adoption/version |
| Provider infra | `infrastructure/provider/{builtin,manifest,process}.rs` | 3 builtin provider, manifest validator, CLI boundary |
| Provider service | `application/provider.rs` | Seed, grant, strategy ranking, adoption preview/adopt/revoke/list, version check local-only, process audit |
| IPC commands | `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs` (Lịch sử; nay `app/src/services.rs`, xem mục 6c) | 41 command snake_case (16 M1/M2 + 14 M3 + 4 UX patch + 2 web lookup + 5 M4 inventory/pipeline) |
| Error model | `app/src/error.rs` | `E-PROV-*`, `E-PROC-*`, `E-ADP-*`; `AppErrorDto` có `details?` |
| Identity | `app/src/domain/ids.rs`, `time.rs` | `new_id()`, millis → ISO UTC |
| CI | `.github/workflows/ci.yml` | cargo fmt/clippy/test --locked trong `app/` |

## 2. Tauri commands

Bảng đầy đủ xem [`API-CONTRACTS.md`](API-CONTRACTS.md) §2.1. Tóm tắt theo milestone:

- **M1/M2 (16):** `system_health`, `inventory_list`, `inventory_get_installation`, `scanner_sessions`, `scanner_start_scan`, `scanner_cancel_scan`, `scanner_resume_scan`, `scanner_get_report`, `scanner_list_findings`, `scanner_set_mapping`, `catalog_repositories`, `update_history`, `storage_get_roots`, `storage_set_roots`, `analytics_usage_stats`, `analytics_set_tracking`.
- **M3 (14):** `provider_list`, `provider_get_config`, `provider_check_capability`, `provider_set_grant`, `provider_revoke_grants`, `provider_strategies`, `provider_validate_manifest`, `provider_run_cli`, `provider_cancel_cli`, `adoption_preview`, `adoption_list`, `adoption_adopt`, `adoption_revoke`, `version_check`.
- **UX patch (4):** `scanner_get_targets`, `scanner_set_targets`, `scanner_suggest_mapping`, `catalog_storage_profile`.
- **Web lookup (2):** `provider_set_web_urls`, `version_check_web`.
- **M4 inventory + pipeline (5):** `scanner_get_scan_config`, `update_preview`, `update_prepare`, `update_execute`, `update_cancel`.
- **Portal CR-020 (6):** `portal_status`, `portal_login`, `portal_logout`, `portal_refresh`, `portal_install`, `portal_open` (ADR-0010).

Events đã emit: `scan://progress`, `scan://completed`, `scan://cancelled`, `scan://failed`, `provider://error`.

## 3. Hành vi Scanner (M2, giữ nguyên)

- Quick: registry uninstall + AppX + WinGet/Scoop package + Start Menu; không traverse toàn ổ.
- Deep/Targeted/Removable: walkdir theo target, PE metadata, portable marker; cancel hợp tác.
- Incremental: resume từ checkpoint nếu `exclusionsHash` khớp; config đổi → scan lại từ đầu.
- Reconciliation: dedup, confidence; chỉ finding `linked` upsert inventory; `needs_review` chờ user map.
- Safety: target phải absolute + tồn tại; không chạy executable từ manifest.
- **Inventory mặc định (M4):** `App.vue` đọc `scanner_get_scan_config` (`quickOnStartup`, mặc định `true`) rồi chạy Quick scan ngay sau `refresh()`: registry HKLM/HKCU (kể cả `WOW6432Node`) đọc `DisplayName`/`DisplayVersion`/`UninstallString`, AppX/MSIX (version 4 cụm), WinGet/Scoop, Start Menu. Listener `scan://*` được đăng ký **trước** khi scan chạy; `scan://completed` refresh lại inventory. Guard session `quick + running` chặn scan trùng khi HMR/remount.
- **UX patch:** UI Scanner có folder picker (`@tauri-apps/plugin-dialog`), danh sách thư mục lưu trong `config.toml`, thêm/xoá từng thư mục; target vẫn được validate absolute + tồn tại ở backend. Từ M4 picker **chỉ dùng để nhận diện app portable** (mode mặc định `targeted`); registry/AppX không còn là thao tác thủ công.
- **Mapping suggestion:** `scanner_suggest_mapping` đối chiếu `application_identifiers` + `installations` + catalog nội bộ; UI tự gợi ý khi tải findings, user bấm "Áp dụng gợi ý" hoặc gán tay. Không tự động gán (AC-11). Sửa lỗi insert finding bind nhầm `application_id` vào `installation_id`.
- **Catalog local:** `catalog_storage_profile` chứa bản đồ đường dẫn installed/portable của VS Code, Antigravity, JetBrains (theo mô tả user); không network, không Google API. Provider search API vẫn nằm M4.
- **Window:** `visible: false` + `currentMonitor/scaleFactor` → `computeWindowSize()` (80%, clamp 900–1440 × 600–900, đồng thời clamp theo monitor trừ 32px để không tràn viền) → `setSize()` → `center()` → `show()`; fallback `show()` sau 2s từ Rust nếu JS lỗi. IPC guard trả `E-UI-000` có hướng dẫn thay vì `TypeError` khi mở bằng trình duyệt thường. Logic sizing có unit test trong `src/lib/window.test.ts`.

## 4. Hành vi Provider Framework (M3)

- **Capability gate:** read-only được phép khi provider bật; `download/install/update/uninstall` cần grant riêng. `uninstall` yêu cầu trust ≥ `trusted`; capability còn lại yêu cầu ≥ `community`.
- **Builtin matrix:** GitHub (search, resolveVersion, listReleases, download, verifySignature), WinGet (search, listInstalled, resolveVersion, listReleases, install, update, uninstall, verifySignature), Scoop (search, listInstalled, resolveVersion, listReleases, install, update, uninstall), Chocolatey (search, listInstalled, resolveVersion, listReleases, install, update, uninstall). Seed idempotent vào `package_sources`; adapter conditional của GitHub để `false` nên UI hiện Manual/Unsupported. Allowlist mặc định có `choco.exe`.
- **Grant audit:** mỗi cấp/thu hồi ghi `provider.capability.granted/revoked`; `provider_revoke_grants` xóa toàn bộ grant của provider.
- **Strategy ranking:** trust weight + builtin bonus + current provider bonus + granted bonus; filter theo `allows(capability)`; không trả strategy unsupported.
- **CLI boundary:** `executable` + mảng `args`; deny nếu ngoài allowlist, arg rỗng/control, >64 args, timeout ngoài 1–600s, `workingDirectory` không absolute. `elevationConfirmed` mặc định `false`; mọi request (kể cả denied) ghi `process.denied/executed/failed`; stdout/stderr cap 1 MiB; cancel qua `provider_cancel_cli`.
- **Manifest validator:** reject `schemaVersion != 1`, URL không HTTPS, field `shell/cmd/script/commandLine`, placeholder lạ, `strategy.kind/op` không hợp lệ, checksum không phải sha256 hex 64, absolute path ngoài allowlist. Validate trước khi lưu; không apply một phần.
- **Adoption:** preview hiển thị provider/package/updater/instances/userDataPaths/capability/warnings. `consent: false` bị chặn cả UI lẫn backend và vẫn audit `adoption.consent.denied`. Confidence `low` → `E-ADP-001`; capability không khả dụng → `E-ADP-003`. Revoke chuyển `managed → unmanaged`, giữ nguyên installation/application.
- **Version check:** hai chế độ tách bạch. `version_check` chỉ đọc release cache local (`latestSource: "local"`). `version_check_web` (user duyệt mở gate M4 riêng cho tính năng này) thứ tự ưu tiên: (1) URL do user nhập trong Settings (`provider_set_web_urls`, chỉ http/https), (2) endpoint xác nhận: VS Code → GitHub Releases, IntelliJ/PyCharm/WebStorm → JetBrains releases API, (3) CLI package manager read-only: `winget show` / `choco list` / `scoop info` với args do Rust dựng cố định, có audit/timeout/cancel, không elevation. Kết quả lưu vào `releases`, trả `latestSource: "web"` kèm `reason` nêu rõ nhãn nguồn cụ thể (`GitHub releases API`, `JSON releases API`, `Filename trong URL download`, `HTML page`, `WinGet CLI (winget show)`, …) và URL/package id. Parser URL thử JSON releases API → số version trong filename URL → HTML; bỏ arch (`x64`) và date (`2026-11-30`). Không có nguồn thì trả `unknown` thay vì đoán (Antigravity không có repo mặc định). Read-only, không tự tải/cài/cập nhật. Trả rõ `unknown`, `manual`, `unsupported`, `up_to_date`, `update_available` kèm reason.
- **Scanner gom app:** mỗi thư mục app chỉ giữ 1 EXE chính (ưu tiên PE product name trùng tên folder, rồi tên file trùng folder, rồi kích thước); loại EXE phụ `uninstall/unins/updater/update/helper/crash/repair/cleanup/elevate/server/tunnel/clink/copilot/odoo/cef/shim/uac/service/daemon/remote/loader` và EXE trong thư mục internal (`bin/`, `jbr/`, `resources/`, `extensions/`, `extras/`, `data/`, `_/`, …). Finding PE lưu `install_path` = thư mục app, `executable_path` = EXE chính, kèm `category` suy từ token path (`IDEs`/`Tools`/`Browsers`) rồi đến catalog/name (`ide`/`browser`/`tool`/`unknown`). Quét lại bản cũ (install_path trỏ EXE) cập nhật tại chỗ theo `executable_path`, không trùng dòng. `app_folder`/`category` được trả qua `installation_list`/`installation_get`.
- **Inventory authoritative:** finding `registry`/`appx`/`winget`/`scoop`/`known_dir` có identity + path rõ → `Linked`/High ngay (không cần đủ 5 signal PE), tạo installation `discovered` — **không phải Adopt**. `start_menu`/`pe_file` vẫn theo band scoring. `version_confidence` riêng, `unknown` khi thiếu version (`high` nếu có metadata registry/AppX, `medium` nếu từ PE). AppX không có `InstallLocation` dùng identity path `<provider>://<packageId>`. Dedup identity high gồm cả normalized path (INV-01). Quick scan lặp lại không tạo duplicate.
- **Lọc nhiễu quick scan:** bỏ registry entry `SystemComponent=1` và component MSI chỉ có `MsiExec.exe /X{GUID}` mà không có `InstallLocation` (hàng trăm runtime .NET/ASP.NET/Maui…). `known_dir` chỉ nhận folder có EXE ngay bên trong (loại vendor folder như `C:\Program Files\AMD`); folder dưới `AppData\Local\Programs` là `portable`, còn Program Files là `installer`. Shortcut Start Menu trùng tên app đã Linked hoặc trùng tên shortcut khác bị suppressed; shortcut OS (`Accessories`, `System Tools`, `Accessibility`, `Administrative Tools`, `Windows PowerShell`) và help/uninstall/manual bị bỏ ngay từ source. Kết quả quick scan thực tế: 737 → 230 findings (186 application / 207 installation).
- **UI:** Discover hiển thị capability chips + trạng thái grant (4 provider); Settings có grant toggle theo từng capability, allowlist CLI, manifest validator, và form quản lý URL version do user cung cấp; Inventory có wizard Adopt với checkbox capability + consent riêng, Revoke, bảng kèm cột Folder app + nhóm, và kết quả version check với nguồn cụ thể.
- **Pipeline M4 (gated):** `update_preview` chỉ đọc release cache + URL do user nhập, trả `commandPreview` (argv cố định do Rust dựng) và `blockers`, **không network/không thực thi**. `update_prepare` bắt `consent=true`, tải installer (tối đa 512 MiB, timeout 120s) vào `Downloads/staging/<jobId>`, so SHA-256 rồi hỏi `Get-AuthenticodeSignature` qua CLI boundary (allowlist + audit + cancel); sai hash/chữ ký → `failed`, xoá staging. `update_execute` hỏi lại consent, kiểm tra lại provider grant **và** adoption record active có capability `update`, CAS `verifying → applying`, chạy silent argv cố định (`msiexec /i … /qn /norestart`, `/VERYSILENT /NORESTART /SP-`, `/S`), không elevation, ghi audit. `operation_id` của job được đăng ký đồng thời vào `cli_flags`, `update_cancel` bật cancel flag theo `jobId` để kill installer đang `applying` (ghi `cancelled`, không ghi `failed`). `provider_run_cli` (IPC công khai) từ chối `msiexec.exe`/`powershell.exe` để không bypass pipeline. `UpdateView.vue` tự chạy preview chỉ đọc khi chọn app/installer, hiện dry-run + 2 checkbox consent riêng + huỷ job kể cả lúc `applying`. Chưa có backup/rollback/portable atomic swap/PM-driven install (xem §6).

## 5. Kết quả verification

| Gate | Kết quả |
|---|---|
| `cargo fmt --manifest-path src-tauri/Cargo.toml --check` | pass |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | pass |
| `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` | 87 passed, 0 failed |
| `npm run typecheck` | pass |
| `npm test` | 34 passed (IPC + provider store + UX patch + window/display + version/web + suggestion + URL config + auto inventory config + gated pipeline store) |
| `npm run build` | pass (`dist/`) |
| `npm run tauri -- build` | pass — MSI (6.60 MiB) + NSIS (4.63 MiB), artifact mới sau M4 pipeline |
| `npm audit --omit=dev` | 0 vulnerability |
| Smoke test M1 `portable-software-hub.exe` | Chạy 6s không exit; tạo config + SQLite đúng `%APPDATA%\PortableSoftwareHub` |

### Dependency alignment (UX patch)

- `Cargo.toml`: `rust-version = "1.92"` (toolchain đang dùng là 1.100). Cargo resolver theo MSRV đã khóa `tauri` 2.12.7 trong khi npm `@tauri-apps/api` là 2.13.0 → `tauri build` báo version mismatch. Nâng MSRV cho phép lockfile dùng `tauri` 2.13.0 / `tauri-build` 2.8.0 / `tauri-plugin` 2.8.0 / `tauri-utils` 2.11.0, khớp npm.
- `tauri-plugin-dialog = { version = "2.8.4", default-features = false }`: tắt feature `gtk3` (chỉ cần trên Linux) để tránh xung đột `links = "gtk-3"` giữa `rfd 0.17` (gtk-sys 0.18) và `tauri 2.13` (gtk-sys 0.19). Windows dùng API native của `rfd`, nên không bị ảnh hưởng.
- Clippy 1.100 báo `manual_is_multiple_of` tại `infrastructure/scanner/pe.rs`; đã đổi sang `is_multiple_of(4)`.
- `npm run tauri -- dev` khởi động lại sau khi dọn process stale gây `EBUSY`; cần user xác nhận cửa sổ hiển thị đúng kích thước/vị trí.

## 6. Giới hạn cố ý sau M3

- Đã có adapter web read-only cho latest version (GitHub/JetBrains) và download/verify/silent install có xác nhận cho installer MSI/Inno/NSIS. Chưa có catalog search, PM-driven install, hay auto-update nền (cố ý không làm).
- Chưa có backup/restore, rollback engine, portable `current` atomic swap; `update_jobs` có state đầy đủ nhưng pipeline M4 mới đi `queued → verifying → applying → completed/failed/cancelled` (bỏ qua `backup/validating/rolled_back`). Không hứa rollback cho installer tùy ý.
- Chưa có import/export profile, ArtCraft, DBX, usage tracking ghi dữ liệu (M6).
- Icon launcher: brand asset `app/ui/icons/app.svg` (cửa sổ, taskbar); `app/icons/*` tạo bằng `npx tauri icon app/ui/icons/app.svg`, `icon.ico` nhúng vào exe qua `build.rs` (winresource).
- Có bộ cài NSIS và zip portable, build bằng `scripts/build-installer.ps1` (xem `RELEASE-PROCESS.md` §3); chưa ký số, chưa phát hành.
- Dev dependencies có advisory từ chain `vitest`/`vite`; prod deps sạch. Review trước M7.
- Performance baseline là giả thuyết, chưa đo thực tế (M7).

## 6a. Hub tự cập nhật (ADR-0012) — `IN_REVIEW`

- Code: `application/portal/hub_update.rs`, `AppHost::run_detached`, `/RELAUNCH` trong `installer/hub.nsi`, `scripts/sign-release.ps1`.
- Thông báo: `application/portal/notifications.rs`, bảng `notifications` (migration `0011`, giữ 50 dòng mới nhất), chuông `ui/components/notification-bell.slint` (hai tab Chưa đọc/Đã đọc) và trang chi tiết `ui/pages/notification.slint`. Báo cả Hub lẫn app; lỗi lưu thông báo chỉ ghi log. Chưa có thông báo của Windows.
- Tự cập nhật tắt cho tới khi danh mục có mục `portable-software-hub` (thêm lúc nào: `RELEASE-PROCESS.md` §4).
- Phần `/RELAUNCH` của bộ cài chỉ được kiểm bằng `scripts/test-installer.ps1` trên CI. Chưa thử trọn vòng tải, thoát, cài, mở lại với một release thật.

## 6a-2. Icon khay và hỏi khi đóng (ADR-0013) — `IN_REVIEW`

- Code: `ui/tray.slint`, `ui/components/close-dialog.slint`, `ui_bridge/shell.rs` (`close_step`), `infrastructure/tray.rs`, `infrastructure/single_instance.rs`, mục "Khi đóng cửa sổ" ở trang Cài đặt.
- Icon khay thật, đưa cửa sổ lên trước, Explorer khởi động lại và RAM lúc ẩn chưa có test tự động: phải thử tay trên Windows.

## 6a-3. Chuyển thư mục lưu trữ (ADR-0014) — `IN_REVIEW`

- Code: `application/storage/{plan,moving,old_logs}.rs`, `infrastructure/{disk,folder_dialog}.rs`, `ui_bridge/storage.rs`, `ui/components/{dialog,move-dialog}.slint`, mục "Thư mục lưu trữ" ở trang Cài đặt.
- Test dùng thư mục tạm: lỗi và mất điện ở từng bước rồi khởi động lại, cả cùng ổ lẫn khác ổ (khác ổ được giả lập, tệp vẫn được chép thật). Thêm một lần chuyển giữa thư mục tạm và thư mục build, là hai ổ thật nếu chúng nằm ở hai ổ.
- Chưa có test tự động, phải thử tay: hộp thoại chọn thư mục của Windows, rút ổ đĩa giữa chừng, ổ gần đầy, app thật cập nhật và gỡ qua junction.
- Bước sau (v0.1.4): [`PLAN-0.1.4-MOVED-APPS.md`](PLAN-0.1.4-MOVED-APPS.md).

## 6b. Portal first-party (CR-020: PSH-100, PSH-101) — `IN_REVIEW`

> Cập nhật 2026-12-15, nhánh `feature/portal-first-party` (PR #1). ADR-0010 Accepted.

- Migration `0010_portal.sql`: `portal_session`, `portal_catalog` (một dòng mỗi bảng). Module `application/portal/` (đăng nhập, phiên, danh mục, giao vé; `install.rs`: manifest, cài/cập nhật, mở), `infrastructure/portal_http.rs`.
- Đăng nhập Worker URL cố định; làm mới lúc khởi động và mỗi 6 giờ (từ 2026-12-16 do `ui_bridge/apps.rs` lên lịch để kết quả hiện ngay trên thẻ; trước đó vòng nền `run_background` làm mới nhưng UI không đọc lại); vé giao vào `%APPDATA%\<appDataId>\licenses\inbox\psh-portal.key`.
- Cài/cập nhật từ manifest ký: SHA-256 khớp trước khi ghi đĩa, Authenticode `NOTSIGNED` được cho tài sản cổng (pipeline M4 bên thứ ba vẫn bắt `VALID`), `/S`, kiểm `DisplayVersion` ở `HKCU\…\Uninstall\<displayName>`. Mở app không cần phiên.
- Màn "Ứng dụng" (`src/views/AppsView.vue`, store `src/stores/portal.ts`).
- `license-format` lấy từ repo private `Glannt/portal-kit`: CI cần secret `PORTAL_KIT_TOKEN` (hoặc repo public).
- Chưa làm: ghim app, PSH-104 (quản lý tài khoản), PSH-105 (hướng dẫn vận hành), chống quay lui bản phát hành. Chưa thử tay với Worker và bộ cài thật; đường `reqwest` thật và `WindowsHost` (chạy bộ cài, Authenticode) không có unit test.

## 6c. Chuyển giao diện sang Slint (2026-12-16) — `IN_REVIEW`

> Nhánh `feature/slint-ui`, PR về `dev`. ADR-0011 vẫn **Proposed**. Từ mục này trở xuống, các mô tả Tauri/Vue/npm ở trên là lịch sử.

- **Gỡ web:** xóa `src/` (Vue), `index.html`, `package*.json`, cấu hình Vite/TS/Tailwind, `components.json`, `tools/generate_icons.mjs`; job CI `frontend` bỏ. Không còn Tauri, WebView, Node.
- **Crate ở `app/`** (đổi từ `src-tauri/`): Rust thuần, `slint`/`slint-build`/`i-slint-backend-testing` ghim `=1.19.1`, `rust-version = "1.95"`. `app/.cargo/config.toml`: linker `rust-lld.exe` cho `x86_64-pc-windows-msvc`, `git-fetch-with-cli`. CI chạy trong `app/` (`defaults.run.working-directory`) để đọc file này.
- **Tầng giữ nguyên:** `application/`, `domain/`, `infrastructure/`, `config.rs`, `error.rs`, migration 0001–0010. `commands/mod.rs` thành `services.rs`: 16 hàm async thuần nhận `&AppState`, không còn `#[tauri::command]`.
- **`ui_bridge/`** (`shell`, `home`, `apps`, `settings`): nối callback Slint với `services` qua tokio runtime nền; kết quả về luồng UI bằng `Weak::upgrade_in_event_loop`. `view_model.rs`: hàm thuần có unit test (nút theo ưu tiên Cập nhật > Cài > Mở, câu lỗi tiếng Việt, tìm không phân biệt hoa thường và dấu, chữ viết tắt, màu ô = FNV-1a của `id` mod 6, hạn vé).
- **Giao diện** (`app/ui/`): cửa sổ không viền, thanh tiêu đề tự vẽ (kéo, nhấp đúp phóng to, 6 px mép đổi kích thước), thanh icon trái, ô tìm kiếm giữa, avatar/đăng nhập phải. Trang Trang chủ (tình trạng backend), Ứng dụng (đăng nhập portal, lưới thẻ, Cài/Cập nhật/Mở, Làm mới, Đăng xuất), Cài đặt (thư mục lưu trữ, quyền riêng tư, quyền provider, kiểm manifest), Giới thiệu (có `AboutSlint`, điều kiện giấy phép Royalty-free 2.0). Icon Lucide SVG kèm `ui/icons/LICENSE` (ISC).
- **Nền cửa sổ:** Mica Alt của Windows 11 (`set_system_backdrop(TabbedWindow)`, từ build 22621) dưới lớp phủ `Theme.window-fill`, bo góc Round. Windows cũ hơn hoặc `SLINT_BACKEND=winit-software` dùng nền đặc. Không dùng `backdrop-blur`. Theme ice-cream (sáng) / charcoal (tối); `config.toml` mục `[ui] theme = "system" | "light" | "dark"` (mặc định `system`, `#[serde(default)]`).
- **Cửa sổ:** `window_state.rs` lưu `%APPDATA%\PortableSoftwareHub\window.toml` (width, height, x, y, maximized) khi đóng; khôi phục khi mở, vị trí ngoài mọi màn hình thì đặt giữa, kích thước giới hạn trong màn hình, tối thiểu 900x600; lần đầu theo `window_layout::compute_window_size`.
- **Kiểm tra:** `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (lib + `tests/ui_smoke.rs` bằng testing backend), `cargo build --release` pass. `build.rs` bật debug info của Slint ngoài bản release (cần cho `ui_smoke`).
- **Sửa sau review tay (2026-12-16, nhánh `fix/apps-page-ui`):** nền cửa sổ vẽ bằng gradient thay SVG blur (phóng to / đổi kích thước bị "Not Responding"); khởi động hiện bản lưu rồi làm mới vé + manifest không báo lỗi, lặp mỗi 6 giờ; `portal_refresh` coi chưa đăng nhập như mất mạng; tìm khóa Uninstall theo tên bỏ dấu (thẻ "Sổ Cái" trước đó không thấy bản đã cài nên không có nút Mở / Cập nhật). Thẻ: nút Gỡ (thùng rác, góc trên phải, hỏi xác nhận) → `portal_uninstall`; Cập nhật là nút tròn chỉ icon; Cài và Mở có icon kèm chữ; ảnh thẻ là icon của tệp chạy (`infrastructure/exe_icon.rs`, `windows-sys` Shell + GDI), chưa cài thì chữ viết tắt. Thanh tiêu đề: nút làm mới gọi cả `system_health` và portal, icon xoay khi đang chạy; avatar chữ thay bằng icon sliders, menu tài khoản mở có hiệu ứng phóng và hiện dần. Lỗi portal hiện bằng toast thay banner đầu trang. Bấm thẻ mở trang chi tiết (`ui/components/app-detail.slint`): ảnh lớn, trạng thái, Cài / Cập nhật / Mở / Gỡ (hỏi xác nhận), bảng phiên bản đã cài, bản mới nhất, thư mục cài, mã sản phẩm; quay lại bằng nút "Tất cả ứng dụng", đổi trang hoặc gõ tìm kiếm cũng đóng chi tiết. Kiểm Authenticode nạp `Microsoft.PowerShell.Security` từ `$PSHOME`: mở Hub từ PowerShell 7 thì `PSModulePath` kế thừa làm `Get-AuthenticodeSignature` lỗi, cài/cập nhật báo `PORTAL_DOCUMENT_INVALID`.
- **Chưa kiểm tay (owner):** kính mờ ở cả hai theme, `SLINT_BACKEND=winit-software`, đăng nhập portal thật, cài/cập nhật/mở "Sổ Cái", đóng rồi mở lại để kiểm vị trí cửa sổ. Chưa nhúng `.ico` vào exe; chưa có installer.

## 7. Gate sang M4

- [x] Migration 0006 chạy sạch từ `0001`; assert 6 migrations
- [x] 14 command M3 đăng ký và trả error envelope snake_case
- [x] 3 builtin provider seeding idempotent
- [x] Capability grant/consent có test + audit
- [x] CLI deny/timeout/cancel/manifest validator có unit test
- [x] Adopt/Revoke giữ nguyên installation; version check phân biệt unknown/update_available
- [x] CI xanh (fmt/clippy/cargo test/typecheck/Vitest/build)
- [ ] Nghiệm thu AC-05/06/12/14 bởi user

## 8. Hướng dẫn chạy

```powershell
cd D:/WorkSpace/project/PortableSoftwareHub
cd app
cargo run
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release
```

Config và DB nằm ở `%APPDATA%\PortableSoftwareHub\`; xóa thư mục này để reset sạch.
