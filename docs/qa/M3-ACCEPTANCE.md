# Nghiệm thu M3 — Provider Framework

> Ngày: 2026-11-30. Gate: **AC-05 / AC-06 / AC-12 / AC-14** + 4 provider (GitHub, WinGet, Scoop, Chocolatey) + CLI boundary (xem `../backlog/MILESTONES.md`).
> Cách dùng: mỗi tiêu chí có (1) bằng chứng tự động đã chạy, (2) bước kiểm tra thủ công trên GUI. Đánh dấu `☑` sau khi bạn tự xác nhận; nếu phát hiện lỗi, ghi vào ô "Kết quả" rồi quay lại code.

## 1. Tổng hợp gate

| Tiêu chí | Yêu cầu | Bằng chứng tự động | Kết quả nghiệm thu |
|---|---|---|---|
| AC-05 | Adopt có kiểm soát, hiển thị capability | `adopt_requires_consent_and_revoke_keeps_installation`, `capabilities_default_to_closed`, store test `refuses adoption without explicit consent…` | ☐ |
| AC-06 | GitHub, WinGet, Scoop, Chocolatey provider hoạt động | `seeds_builtin_providers_including_chocolatey`, `builtin_matrix_matches_design` | ☐ |
| AC-12 | Chỉ adopt khi confirm; không tự uninstall/move/thay updater; Managed→Unmanaged không xóa app | `adopt_requires_consent_and_revoke_keeps_installation`, `side_effect_capability_requires_explicit_grant` | ☐ |
| AC-14 | Capability khai báo; unsupported không hiện thành action; CLI timeout/cancel; không lệnh tùy ý từ manifest | `validation_denies_unlisted_executable_and_elevation`, `validation_rejects_shell_like_args_and_timeout`, `rejects_shell_field_and_unknown_placeholder`, `rejects_http_url_bad_schema_and_unlisted_absolute_path`, `descriptor_gates_read_only_and_granted_capabilities` | ☐ |
| Phụ | Version check phân biệt Unknown / Update Available (local-only) | `version_check_distinguishes_unknown_and_update_available` | ☐ |

## 2. Kết quả chạy lệnh (đã thực thi 2026-11-30)

```
cargo test --all-targets                     → 69 passed, 0 failed
  ├─ application::provider                  →  seeds/grant/consent/version + PM CLI parse/request + custom URL mapping
  ├─ infrastructure::provider               →  4 builtin (GitHub/WinGet/Scoop/Chocolatey) + process/manifest + web parser
  ├─ domain::provider                       →  4 passed (capability/trust/consent)
  └─ application::scanner                   →  target scope, drive attribution, EXE gom folder, legacy rescan, suggestion
npm test                                    → 29 passed (IPC/provider/UX/window/display/version/web/suggestion/URL config)
npm run typecheck / build                   → pass
npm run tauri -- build                      → pass (MSI 6.45 MiB + NSIS 4.55 MiB)
cargo fmt --check / clippy -D warnings      → pass
npm audit --omit=dev                        → 0 vulnerability
```

## 3. Checklist thủ công trên GUI (bạn tự chạy `npm run tauri -- dev`)

### 3.1 AC-06 · Providers (tab Discover)
- [ ] Discover hiển thị đúng 4 provider: GitHub, WinGet, Scoop, Chocolatey.
- [ ] GitHub có badge capability `search/resolveVersion/listReleases/download`, **không** có `install/update/uninstall`; chip hiển thị trạng thái grant.
- [ ] WinGet/Scoop/Chocolatey có `install/update/uninstall` với chip "cần grant".
- [ ] Nhấn Homepage mở đúng URL (nếu có).

### 3.2 AC-05 / AC-12 · Adopt (tab Inventory)
- [ ] Chọn một installation → panel Adopt hiện: provider, package, updater, instances, capability list, warnings.
- [ ] Checkbox "Tôi xác nhận…" **chưa tick** → nút Adopt bị disable; không có record mới.
- [ ] Tick capability side-effect + tick consent → Adopt thành công; status chuyển `Managed`, badge hiện capability đã cấp.
- [ ] Provider chưa có grant → capability side-effect không xuất hiện trong consent options (phải vào Settings cấp grant trước).
- [ ] Confidence `low` → từ chối `E-ADP-001`; capability không supported → `E-ADP-003`.
- [ ] Revoke → status `Unmanaged`, **installation vẫn còn** trong bảng, record active biến mất.
- [ ] Quan sát: Hub **không** di chuyển file, **không** gỡ cài đặt, **không** thay updater của app ngoài.

### 3.3 AC-14 · Grant & CLI boundary (tab Settings)
- [ ] Mỗi provider có toggle riêng từng capability; capability đọc không hiện toggle.
- [ ] `uninstall` bị disable khi trust < `trusted` (GitHub/Scoop community → bị chặn).
- [ ] Thu hồi một toggle → check capability lập tức từ chối `consent_required` (quan sát lại ở Inventory).
- [ ] Allowlist CLI chỉ hiện entry cấu hình; không có ô nhập lệnh tự do nào trong UI.
- [ ] Manifest validator: dán JSON có `"shell": "..."`, URL `http://`, hoặc placeholder `{evil}` → hiện `E-PROV-003`, không apply.
- [ ] Manifest hợp lệ (`schemaVersion: 1`) → hiện "Manifest hợp lệ", không side-effect.

### 3.4 Version check (tab Inventory)
- [ ] Installation chưa có version → state `unknown`, kèm reason.
- [ ] Có release local mới hơn → `update_available`, hiện version; UI chỉ dẫn sang Update Center, **không** tự cập nhật từ trang Inventory.
- [ ] Không có adapter → `manual`/`unsupported`, không hiện action giả.

### 3.5 UX patch (ngoài gate M3, nhưng cần xác nhận trước khi sang M4)
- [ ] Cửa sổ hiển thị ngay, căn giữa, ~80% chiều rộng work area và cao hơn nhưng **ngắn hơn màn hình** (tỷ lệ 16:9, min 900×600, max 1440×900 logical), scale Windows 125%/200% đúng physical pixel, không tràn viền/taskbar, không giật khung.
- [ ] Không còn lỗi `E-UI-000`; nếu mở bằng trình duyệt thường thì hiện error envelope có hướng dẫn thay vì `TypeError`.
- [ ] Tab Scan: nút "Chọn thư mục…" mở native picker, chọn nhiều folder; danh sách hiện ra và lưu lại sau khi tắt/mở app.
- [ ] Nút xóa (🗑) ở từng dòng xóa đúng folder đó; target tương đối/không tồn tại bị backend từ chối.
- [ ] Sau khi scan, finding chưa map có phần gợi ý tự động (identifier / installation / catalog local), hiện lý do + score; bấm "Áp dụng gợi ý" mới gán — app **không** tự gán.
- [ ] Với VS Code / Antigravity / JetBrains, "Tất cả gợi ý & bản đồ lưu trữ" hiện installed/portable path theo catalog local.
- [ ] Khi không có gợi ý, dòng finding hiện "Không có application/installation trùng khớp — chỉ nhận diện" thay vì "Đang tìm gợi ý…" vĩnh viễn.

### 3.6 Scan có target & thông tin version (bổ sung sau khi user báo lỗi)
- [ ] Chọn `D:\Dev\IDEs` rồi chạy Deep/Targeted → report chỉ có finding từ folder đó; **không** có registry/AppX/WinGet/Scoop/Start Menu/`C:\Program Files`.
- [ ] Dòng "volumes" trong report: số file hiện đúng tại ổ đã walk (VD `D:`), không dồn nhầm vào `C:`; tổng file vẫn hiện ở session.
- [ ] Deep/Targeted không chọn target thì vẫn là full scan (default roots + inventory) — đây là hành vi cố ý, không phải lỗi.
- [ ] Cancel/checkpoint/reconciliation vẫn ghi inventory trong transaction (test `per_drive_files_seen_belongs_to_the_scanned_drive` + `targeted_scan_does_not_merge_machine_wide_inventory`).
- [ ] Bảng Inventory có cột "Version trên máy" (kèm độ tin cậy), "Loại cài đặt" (Portable / Installer / MSIX / EXE chưa phân loại) + cột "Folder app" và nhóm (IDE / Browser / Tool / Không rõ).
- [ ] Panel Version check hiện rõ: version hiện tại, folder app + nhóm, loại cài đặt, EXE, version mới nhất, **nguồn version mới nhất cụ thể** (VD `GitHub releases API — https://…`, `WinGet CLI (winget show) — winget:…`).
- [ ] Nút "Kiểm tra cache" chỉ đọc local, nguồn hiện `Release cache trên máy (không gọi web)`.
- [ ] Nút "Kiểm tra trên web" chỉ chạy khi bấm, read-only, timeout 8s, cache lại vào `releases`; ưu tiên URL người dùng nhập → endpoint xác nhận → CLI package manager.

### 3.7 Nhận diện app theo folder & nguồn version mở rộng (bổ sung sau phản hồi UI)
- [ ] Quét `D:\Dev\IDEs\Antigravity`: inventory chỉ có **1** dòng `Antigravity` (nhóm `IDE`), folder app `D:\Dev\IDEs\Antigravity`, EXE chính `Antigravity.exe`.
- [ ] Các EXE phụ `uninstall.exe`, `crashpad_handler.exe`, `updater.exe`, `helper.exe` **không** xuất hiện trong inventory.
- [ ] App trong `C:\Tools\*` hiện nhóm `Tool`, `E:\Browsers\*` hiện nhóm `Browser`; folder lạ hiện `Không rõ nhóm`.
- [ ] Quét lại sau khi đã scan bằng bản cũ (install_path trỏ thẳng tới EXE) → **không** tạo dòng trùng; bản cũ được cập nhật tại chỗ thành folder app.
- [ ] Settings → "Nguồn version do bạn cung cấp": thêm `Antigravity` + URL trang web/releases/download → bấm "Lưu URL"; danh sách hiện lại sau khi tắt/mở app.
- [ ] Với URL do người dùng nhập, "Kiểm tra trên web" thử JSON releases API → số version trong filename URL → HTML trang web; reason hiện đúng nhãn nguồn + URL, **không tải/cài file**.
- [ ] App có packageId WinGet/Chocolatey/Scoop nhưng không có URL/endpoint xác nhận → "Kiểm tra trên web" hỏi CLI read-only (`winget show` / `choco list` / `scoop info`), reason hiện `WinGet CLI (winget show) — winget:…`; args do Rust dựng cố định, không elevation, có audit/timeout/cancel.
- [ ] URL `file://` hoặc scheme lạ bị từ chối (`E-PROV-*` tương ứng Validation); không có nguồn nào thì state `unknown` kèm reason giải thích, **không đoán repo** (Antigravity vẫn `unknown` nếu chưa nhập URL).
- [ ] Discover có thêm Chocolatey trong allowlist (`choco.exe`) nhưng **không** có ô nhập lệnh tự do nào.


### 3.8 Inventory tự động & pipeline có xác nhận (M4, sau khi user chốt 3 lựa chọn)
- [ ] Mở app → registry HKLM/HKCU (kể cả `WOW6432Node`) + AppX/MSIX tự động vào Inventory, không cần bấm "Start scan".
- [ ] Tab Scanner mặc định `targeted`; "Chọn thư mục portable…" chỉ nhận diện app portable, không gộp registry/AppX vào scan có target.
- [ ] Update Center: Preview hiện đúng version hiện tại/mới nhất, URL, SHA-256 và argv dry-run; **chưa** tải/chạy gì.
- [ ] Thiếu URL/hash/release hoặc chưa grant/adopt → `blockers` hiện rõ; nút "Tải & xác thực" bị disable.
- [ ] Tích consent riêng → tải về `Downloads/staging/<jobId>`; SHA-256 sai hoặc chữ ký không `Valid` → job `failed`, staging bị xoá, bản cũ nguyên vẹn.
- [ ] Job `verifying` → tích consent lần hai → chạy đúng argv đã preview (không elevate); cancellation/timeout có audit.
- [ ] Không có ô nhập lệnh tự do; `provider_run_cli` từ chối `msiexec.exe`/`powershell.exe`.

## 4. Không nằm trong gate M3 (để M4+)
Rollback, backup/restore, portable atomic swap, PM-driven install, import/export, ArtCraft/DBX, usage tracking ghi dữ liệu, portable build, signing. Không đánh dấu pass ở M3.

> Ngoại lệ đã được user duyệt: gate M4 mở riêng cho `version_check_web` (network read-only, cache local), sau đó user yêu cầu mở tiếp download/verify/silent install **vẫn có xác nhận từng app + grant**. Không có auto update nền. Mục 3.8 chờ user verify GUI trước khi đánh `☑`.

## 5. Biên bản nghiệm thu

| Người nghiệm thu | Ngày | Kết luận | Ghi chú lỗi (nếu có) |
|---|---|---|---|
| | | ☐ Đạt  ☐ Không đạt | |

> Sau khi bạn xác nhận "đạt", tôi sẽ đánh dấu `☑` item 5/6/14 trong `ACCEPTANCE-CRITERIA.md` và mở gate sang M4.
