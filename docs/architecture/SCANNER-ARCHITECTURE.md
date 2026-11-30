# Scanner Architecture

Scanner là nền tảng của sản phẩm: không chỉ lấy tên app mà phải dựng được quan hệ **Application ↔ Installation ↔ Package ↔ Provider**.

## 1. Pipeline

```mermaid
flowchart LR
    A[Stage 1<br/>Fast Inventory] --> B[Stage 2<br/>Deep Discovery]
    B --> C[Stage 3<br/>Enrichment]
    C --> D[Reconciliation]
    D --> E[(Inventory)]
    A -.checkpoint.-> F[(ScanCheckpoint)]
    B -.checkpoint.-> F
    F -.resume.-> B
```

Mỗi stage có thể chạy độc lập; Deep Scan chạy sau Quick Scan nhưng không bắt buộc phải có Quick Scan trong cùng session.

## 2. Stage 1 — Fast Inventory (P0)

Ưu tiên nguồn metadata có cấu trúc, **không duyệt toàn bộ nội dung ổ**.

| Source | Dữ liệu lấy | Ghi chú |
|---|---|---|
| Windows Uninstall Registry | DisplayName, Publisher, DisplayVersion, InstallLocation, UninstallString | HKLM + HKCU, cả 32/64-bit view |
| MSIX / AppX packages | PackageFamilyName,_display name, version, install path | Package identity → confidence high |
| WinGet installed inventory | package id, version, source | Qua CLI capability, có timeout |
| Scoop installed inventory | app name, version, install path | Đọc manifest/local apps |
| Start Menu shortcuts | name, target exe, icon | Dữ liệu yếu, dùng enrichment |
| Known installation directories | `Program Files`, `Program Files (x86)`, `%LOCALAPPDATA%\Programs` | Chỉ quét 1 cấp sâu |

## 3. Stage 2 — Deep Discovery (P0)

- Duyệt executable theo ổ/thư mục được chọn, **asynchronous traversal**, concurrency `min(8, cpus/2)` (cấu hình được).
- Chỉ đọc PE version resources: `ProductName`, `FileDescription`, `CompanyName`, `FileVersion`, `ProductVersion`, `OriginalFilename`, signature info nếu có.
- Không đọc toàn bộ file; không index nội dung; bỏ qua symlink/junction hoặc xử lý theo policy chống vòng lặp.
- Phát hiện portable directory: có exe chính + cấu trúc `versions/`, `current/`, `*.ini`, `portable marker`, không có Uninstall registry entry.
- Inspect known application structures (VD: Electron app, JetBrains toolbox, ArtCraft launcher).
- Phân loại lỗi: `AccessDenied`, `FileNotFound`, `FileLocked`, `Unsupported` — không gộp chung.

## 4. Stage 3 — Enrichment (P0)

| Bước | Hành vi |
|---|---|
| Resolve package ID | Khớp `application_identifiers` + provider inventory |
| Match provider | Dùng capability `list_installed` / `resolve_version` |
| Detect version | Ưu tiên package metadata > PE version > filename heuristic |
| Match official release | `ReleaseProvider.list_releases` có cache + timestamp |
| Resolve update capability | Dựa trên strategy tồn tại + trust + adapter; không suy diễn từ tên |

Kết quả enrichment là `DiscoveryFinding.evidence_json` + `confidence_score`.

## 5. Confidence scoring (heuristic ban đầu, cần calibrate)

| Signal | Weight |
|---|---|
| Package ID match từ provider | +0.45 |
| Publisher + Product + Version match | +0.25 |
| PE `ProductName`/`CompanyName` match | +0.15 |
| Signature / path convention match | +0.10 |
| Start Menu shortcut match | +0.05 |

Bands:

| Confidence | Score | Hành vi |
|---|---|---|
| High | ≥ 0.80 **và** có package ID hoặc metadata rõ | Tự động link finding → installation |
| Medium | 0.45 – 0.79 | Đề xuất user xác nhận; nếu conflict → `needs_review` |
| Low | < 0.45 | Unknown Applications; **không tự Adopt** (INV-02) |

**Tách identity nguồn khỏi confidence version:** finding từ `registry`/`appx`/`winget`/`scoop`/`known_dir`
có identity + path rõ được đánh `Linked` ngay (confidence ≥ 0.80) dù chỉ đạt 0.25–0.35 signal scoring.
Đây là nguồn inventory authoritative của OS, không phải suy luận PE. `start_menu` và `pe_file` vẫn đi
theo band scoring. `version_confidence` trên `installations` riêng: `unknown` nếu không có version —
không gắn nhầm "confidence thấp" vào identity đã chắc chắn.

Không được tự động Adopt chỉ vì tên trùng catalog (AC-11). Việc tạo installation ở trạng thái
`discovered` **không phải Adopt** — adopt vẫn cần consent + grant riêng. User có thể sửa mapping →
ghi `application_identifiers` mới + audit. Trường hợp AppX/Start Menu không có `InstallLocation` thì
dùng identity path `<provider>://<packageId>` thay vì bỏ finding.

## 6. Reconciliation & dedup

Thứ tự ưu tiên khóa (dừng ở khóa đầu trùng):

1. `(provider_id, package_id, normalized_install_path)` — mạnh nhất.
2. `(application_id, normalized_install_path)` — INV-01 cho phép nhiều path cho cùng app.
3. Executable identity: path + PE `OriginalFilename` + file size + signature thumbprint.
4. `(normalized_name, publisher, normalized_install_path)` cho identity confidence high — INV-01:
   cùng app nhưng khác path vẫn là hai installation, không được gộp.
5. Trùng medium → tạo finding `needs_review`, không ghi đè bản cũ.
6. Low → giữ `unresolved`.

Sau dedup:

- Link finding → installation/application; cập nhật `last_scanned_at`, version + confidence.
- `pe_file` được gom theo **app root**, bỏ EXE phụ trợ (`uninstall`, `updater`, `crashpad`, `server`,
  `tunnel`, `cef`, `clink`, `copilot`, `odoo`, …) và EXE trong thư mục internal (`bin/`, `jbr/bin/`,
  `data/extensions/`, `resources/extras/`, `_/`, …) — tránh hàng chục finding cho một app.
- Registry component (`SystemComponent=1`, `MsiExec.exe /X{GUID}` không có `InstallLocation`) và folder
  vendor `known_dir` không có EXE ở root bị bỏ ngay từ source; shortcut Start Menu của OS hoặc help/
  uninstall bị bỏ, shortcut trùng tên app đã `Linked` hoặc trùng tên shortcut khác bị suppressed —
  giữ Findings gọn mà không mất installation.
- **Không làm mất inventory cũ** nếu scan fail giữa chừng: mọi ghi DB nằm trong transaction; checkpoint riêng (INV-18).
- Sinh `scan_report`: files_seen, findings_count, error_summary_json, per-drive status.

## 7. Scan modes & exclusions

| Mode | Mục tiêu | Khi nào |
|---|---|---|
| Quick | Inventory hệ thống (registry HKLM/HKCU + WOW6432Node, AppX/MSIX, WinGet/Scoop) | **Tự động lúc mở app** khi `quickOnStartup=true` (mặc định); picker thư mục không còn dùng cho Quick |
| Deep | App chưa đăng ký | User yêu cầu / theo lịch (O04) |
| Incremental | Thay đổi từ checkpoint | Lịch hoặc thủ công |
| Targeted | Ổ/thư mục cụ thể | User chọn |
| Removable | Ổ rời | Khi ổ được kết nối |

Exclusions mặc định: Windows system dirs, component stores, app caches, project dirs, `node_modules`, `.venv`, `target/`, Docker data, backup dirs. **Có thể tùy chỉnh; không bỏ qua cả một ổ chỉ vì nó chứa project dev** (AC-10). Thay đổi exclusions/config → invalidate checkpoint.

Checkpoint (`scan_checkpoints.state_json`):

```json
{
  "stage": "deep",
  "volume": "E:",
  "lastPath": "E:\\Apps\\Bruno",
  "filesSeen": 18422,
  "exclusionsHash": "sha256:...",
  "concurrency": 8
}
```

Resume chỉ hợp lệ khi `exclusionsHash` và config scan còn giữ nguyên.

## 8. Progress events & IPC

```ts
type ScanProgress = {
  sessionId: string;
  stage: "inventory" | "deep" | "enrichment" | "reconciliation";
  target?: string;
  status: "running" | "paused" | "cancelled" | "failed";
  filesSeen: number;
  findings: number;
};
// commands: scanner.startScan(mode, targets?), scanner.cancelScan(sessionId),
//          scanner.resumeScan(sessionId), scanner.listSessions()
```

Events: `scan://progress`, `scan://finding`, `scan://completed`, `scan://failed`, `scan://cancelled` (xem `ARCHITECTURE.md` §4).

## 9. Performance rules

- Asynchronous traversal, bounded concurrency, no full file reads.
- Ưu tiên PE metadata; cache provider responses trong `Cache\metadata`.
- Checkpoint cho tác vụ dài; cancellation qua `CancellationToken`.
- Không yêu cầu Administrator cho scan thông thường.
- Phân biệt rõ `AccessDenied` / `FileNotFound` / `FileLocked` / `Unsupported` trong `error_summary_json`.
- Baseline đo đạc trong [`../qa/PERFORMANCE-BASELINE.md`](../qa/PERFORMANCE-BASELINE.md) (target ban đầu là giả thuyết, phải đo thực tế).

## 10. Acceptance mapping

AC-10 (multi-stage, progress, cancel, checkpoint, no duplicate, no data loss) · AC-11 (confidence, user mapping) · US-601…605. Chi tiết: [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md).
