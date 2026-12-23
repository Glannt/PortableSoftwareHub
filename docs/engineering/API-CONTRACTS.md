# API Contracts (Tauri IPC)


> **Gỡ bỏ 2026-12-16 (owner):** bỏ Inventory, Scanner, Update Center và Discover, gồm cả UI lẫn logic: các view, lệnh `inventory_*`, `scanner_*`, `catalog_*`, `update_*`, `adoption_*`, `version_check*`, `provider_check_capability`, `provider_strategies`, `provider_set_web_urls`, `provider_run_cli`, `provider_cancel_cli`, cùng các module `application/{scanner,update,catalog}`, `infrastructure/scanner`, `infrastructure/provider/web.rs`, `domain/{scanning,catalog,installation,adoption,version}` và các event `scan://*`. Còn lại 3 route (Dashboard, Ứng dụng, Settings) và 16 lệnh: `system_health`, `storage_get_roots`, `storage_set_roots`, `analytics_usage_stats`, `analytics_set_tracking`, `provider_list`, `provider_get_config`, `provider_set_grant`, `provider_revoke_grants`, `provider_validate_manifest`, `portal_*` (6). Migration 0001–0008 vẫn giữ (CSDL đã áp dụng thì không được thiếu); các bảng của phần đã gỡ không còn được đọc hay ghi. Các lệnh đã gỡ ở bảng bên dưới không còn tồn tại.

## 1. Envelope

```ts
type Result<T> = { ok: true; data: T } | { ok: false; error: AppErrorDto };

interface AppErrorDto {
  code: string;                 // xem ERROR-CATALOG.md
  message: string;              // thân thiện với user, không chứa secret
  retryable: boolean;
  details?: Record<string, unknown>;
}
```

Mọi command trả `Result<T>`; UI không được `throw` raw string từ Rust. Event payload không dùng envelope mà là DTO event cụ thể.

## 2. Commands

Implementation dùng **snake_case** cho Tauri command name. Tên dotted trong design docs là tên logic; ánh xạ cơ học `scanner.startScan` → `scanner_start_scan`.

### 2.1 Đã implement (M1–M3)

| Command | Input | Output | Context |
|---|---|---|---|
| `system_health` | — | `HealthDto` | System |
| `inventory_list` | — | `InstallationDto[]` | Intelligence |
| `inventory_get_installation` | `id: string` | `InstallationDto` | Intelligence |
| `scanner_sessions` | — | `ScanSessionDto[]` | Intelligence |
| `scanner_get_scan_config` | — | `ScanConfig` (`quickOnStartup`…) | Intelligence |
| `scanner_get_targets` | — | `string[]` | Intelligence |
| `scanner_set_targets` | `targets: string[]` | `string[]` (normalized, dedup) | Intelligence |
| `scanner_start_scan` | `request: StartScanRequest` | `sessionId: string` | Intelligence |
| `scanner_cancel_scan` | `sessionId: string` | `void` | Intelligence |
| `scanner_resume_scan` | `sessionId: string` | `void` | Intelligence |
| `scanner_get_report` | `sessionId: string` | `ScanReportDto` | Intelligence |
| `scanner_list_findings` | `sessionId: string` | `FindingDto[]` | Intelligence |
| `scanner_set_mapping` | `request: ScanMappingRequest` | `void` | Intelligence |
| `scanner_suggest_mapping` | `findingId: string` | `MappingSuggestionDto[]` | Intelligence |
| `catalog_storage_profile` | `name: string` | `StorageProfileDto \| null` | Discovery |
| `catalog_repositories` | — | `RepositoryDto[]` | Discovery |
| `update_history` | — | `UpdateJobDto[]` | Lifecycle |
| `storage_get_roots` | — | `StorageRoots` | Nay là `storage_roots`: đường dẫn và ổ đĩa có vắng mặt không |
| `storage_set_roots` | `roots: StorageRoots` | `void` | Gỡ bỏ 2026-12-23: thay bằng `storage_preview` và `storage_move` (ADR-0014) |
| `analytics_usage_stats` | — | `UsageStatsDto` | Intelligence |
| `analytics_set_tracking` | `enabled: boolean` | `void` | Intelligence |
| `provider_list` | — | `ProviderDescriptor[]` | Discovery |
| `provider_get_config` | — | `ProviderConfig` | Discovery |
| `provider_set_web_urls` | `mappings: WebUrlMapping[]` | `WebUrlMapping[]` | Discovery |
| `provider_check_capability` | `providerId, capability` | `CapabilityCheck` | Discovery |
| `provider_set_grant` | `request: ProviderGrantRequest` | `void` | Discovery |
| `provider_revoke_grants` | `providerId: string` | `void` | Discovery |
| `provider_strategies` | `installationId, capability` | `ProviderStrategy[]` | Discovery |
| `provider_validate_manifest` | `manifest: object` | `void` | Discovery |
| `provider_run_cli` | `request: ProcessRequest, elevationConfirmed: boolean` | `CliRun` | Platform boundary |
| `provider_cancel_cli` | `operationId: string` | `void` | Platform boundary |
| `adoption_preview` | `installationId: string` | `AdoptionPreview` | Lifecycle |
| `adoption_list` | — | `AdoptionRecord[]` (active) | Lifecycle |
| `adoption_adopt` | `request: AdoptRequest` | `AdoptionRecord` | Lifecycle |
| `adoption_revoke` | `recordId: string` | `void` | Lifecycle |
| `version_check` | `installationId: string` | `VersionCheck` | Lifecycle |
| `version_check_web` | `installationId: string` | `VersionCheck` | Lifecycle |
| `update_preview` | `installationId: string, installerKind: string` | `UpdatePreview` | Lifecycle |
| `update_prepare` | `request: UpdatePrepareRequest` | `UpdateJob` | Lifecycle |
| `update_execute` | `request: UpdateExecuteRequest` | `UpdateJob` | Lifecycle |
| `update_cancel` | `jobId: string` | `UpdateJob` | Lifecycle |

`update_preview` **không gọi network và không thực thi**: chỉ trả argv cố định (`commandPreview`) và `blockers`. `update_prepare` bắt `consent=true` trong request; tải xuống staging + verify SHA-256/Authenticode. `update_execute` bắt `consent=true` lần hai, kiểm tra lại provider grant và adoption record active, rồi mới chạy installer; `operation_id` được đăng ký vào `cli_flags`. `update_cancel` huỷ `queued/staging/verifying` hoặc bật cancel flag của installer đang `applying`. `provider_run_cli` (IPC công khai) từ chối `msiexec.exe`/`powershell.exe` — installer chỉ đi qua pipeline có consent.

### 2.1b Portal (CR-020, ADR-0010)

| Command | Input | Output | Context |
|---|---|---|---|
| `portal_status` | — | `PortalView` | Portal |
| `portal_login` | `accountId: string, password: string` | `PortalView` | Portal |
| `portal_logout` | — | `PortalView` | Portal |
| `portal_refresh` | — | `PortalView` | Portal |
| `portal_install` | `productId: string` | `PortalView` | Portal |
| `portal_open` | `productId: string` | — | Portal |
| `portal_uninstall` | `productId: string` | `PortalView` | Portal |

`PortalView = { accountId?, displayName?, expiresAt?, products: ProductView[] }`; `ProductView = { id, displayName, installedVersion?, latestVersion?, canInstall, canUpdate, canOpen, canUninstall, iconPath? }`. `portal_login`/`portal_refresh` gọi mạng tới URL Worker cố định rồi ghi vé vào hộp thư app đã cài; `portal_logout` chỉ xóa phiên PSH (không xóa vé đã giao). `portal_install` cài mới hoặc cập nhật: tải manifest (URL trong danh mục ký, kiểm khóa phát hành), tài sản đầu tiên tên `*-setup.exe`, SHA-256 phải khớp trước khi ghi đĩa, Authenticode `NOTSIGNED` được (tài sản cổng) nhưng chữ ký hỏng thì chặn, chạy `<tệp> /S` qua `run_cli` (cài mới thêm `/D=<storage.apps>\<displayName>`, bỏ ký tự Windows cấm; cập nhật không có `/D`, giữ thư mục cũ; thư mục Ứng dụng không dùng được thì báo lỗi trước khi tải), rồi khóa `HKCU\…\Uninstall\<displayName>` phải có `DisplayVersion` = bản manifest và tệp chạy (`DisplayIcon`) tồn tại, cài mới thì nằm trong thư mục đã yêu cầu; xong thì giao vé cho sản phẩm đó. `portal_open` chạy `DisplayIcon` của khóa đó, không đối số, không cần phiên. Khóa Uninstall được tìm theo tên trùng khớp, nếu không có thì theo tên khóa hoặc `DisplayName` giống khi bỏ dấu, không phân biệt hoa thường (bộ cài ghi `So Cai` cho `Sổ Cái`). `portal_uninstall` chạy `<UninstallString> /S` qua `run_cli`, không cần phiên, xong khi khóa Uninstall mất (chờ tối đa 60 giây), ghi audit `portal.uninstall`. Khóa Uninstall mà tệp chạy đã mất (không có `DisplayIcon` thì xét bộ gỡ) coi là chưa cài: không có `installedVersion`, cài lại được. `canUninstall` khi tệp bộ gỡ tồn tại; `iconPath` là `DisplayIcon` khi tệp tồn tại, UI lấy icon của tệp đó làm ảnh thẻ. `latestVersion` chỉ có sau đăng nhập/làm mới (giữ trong bộ nhớ); `canInstall`/`canUpdate` cần vé có permission sản phẩm và manifest có bộ cài; `canUpdate` khi chuỗi phiên bản khác (không suy luận mới/cũ). Lỗi trả mã `PORTAL_*` (xem ERROR-CATALOG §8).

### 2.2 Còn lại (M4–M7, chưa đăng ký command)

`catalog.search`, `catalog.getPackage`, `catalog.listReleases`, `catalog.addRepository`, `storage.previewMigration`, `analytics.clearHistory`, `profile.export/previewImport/import`. `updater.check` được thay bằng `version_check`; `updater.queue/confirm/cancel` được thay bằng `update_preview/prepare/execute/cancel` ở M4. Chưa có `update://progress` (hiện UI chạy prepare/execute đồng bộ và cập nhật job qua kết quả trả về).

`scanner_suggest_mapping` hiện chỉ dùng dữ liệu local: `application_identifiers`, `installations` và catalog nội bộ (VS Code / Antigravity / JetBrains). Command này **không** gọi Google hay provider API/network; `catalog_storage_profile` cũng là dữ liệu local. Khi M4 bật `catalog.search` qua provider, suggestion sẽ được bổ sung nguồn provider nhưng vẫn giữ nguyên nguyên tắc không tự động gán (AC-11).

## 3. Core DTO

```ts
interface InstallationDTO {
  id: string;
  applicationId: string;
  applicationName: string;
  category?: "ide" | "browser" | "tool" | "unknown";  // từ folder chứa / catalog
  installPath: string;                    // thư mục app, không phải từng EXE phụ
  executablePath?: string;                // 1 EXE chính được chọn
  installType: "portable" | "installer" | "msix" | "package_manager" | "unknown";
  managementStatus: "discovered" | "pending_adoption" | "managed" | "external" | "unmanaged";
  installedVersion?: string;
  versionConfidence: "high" | "medium" | "low" | "unknown";
  providerId?: string;
  packageId?: string;
  updateCapability: "supported" | "conditional" | "unsupported" | "unknown";
  lastScannedAt?: string;      // ISO-8601
}

interface ScanProgress {
  sessionId: string;
  stage: "inventory" | "deep" | "enrichment" | "reconciliation";
  target?: string;
  status: "running" | "paused" | "cancelled" | "failed";
  filesSeen: number;
  findings: number;
}

interface AdoptionPreviewDTO {
  installationId: string;
  applicationId: string;
  applicationName: string;
  installPath: string;
  identityConfidence: "high" | "medium" | "low";
  instances: string[];
  providerId?: string;
  packageId?: string;
  detectedUpdater?: string;
  userDataPaths: string[];
  grantedCapabilities: ProviderCapability[];
  availableCapabilities: ProviderCapability[];
  requiresElevation: boolean;
  warnings: string[];
}

interface UpdateCheckDTO {
  state: "unknown" | "up_to_date" | "update_available" | "unsupported" | "manual";
  currentVersion?: string;
  latestVersion?: string;
  changelog?: string;
  strategyIds: string[];           // rỗng nếu unsupported
}
```

### 3.1 M3 DTO bổ sung

```ts
type ProviderCapability =
  | "search" | "listInstalled" | "resolveVersion" | "listReleases"
  | "download" | "install" | "update" | "uninstall" | "verifySignature";
type TrustLevel = "untrusted" | "community" | "trusted" | "official";

interface ProviderDescriptor {
  id: string;
  code: string;
  displayName: string;
  kind: string;
  trustLevel: TrustLevel;
  enabled: boolean;
  capabilities: Record<ProviderCapability, boolean>;
  grantedCapabilities: ProviderCapability[];
  adapterVersion: string;
  homepageUrl?: string;
}

interface WebUrlMapping {
  appName: string;
  url: string;                         // chỉ http/https; lưu local, không tải file
}

interface ProviderConfig {
  allowlist: string[];                 // gồm winget.exe / scoop.cmd / scoop.ps1 / choco.exe / msiexec.exe / powershell.exe (hai cái sau chỉ dùng nội bộ pipeline)
  allowFileUrlManifest: boolean;
  defaultTimeoutMs: number;
  webUrls: WebUrlMapping[];            // URL do người dùng nhập cho app portable
}

interface CapabilityCheck {
  providerId: string;
  capability: ProviderCapability;
  allowed: boolean;
  reason:
    | "allowed" | "provider_disabled" | "unsupported" | "trust_policy"
    | "consent_required" | "provider_not_found";
}

interface ProviderStrategy {
  providerId: string;
  providerName: string;
  capability: ProviderCapability;
  score: number;
  reason: string;
  requiresElevation: boolean;
}

interface AdoptRequest {
  installationId: string;
  capabilities: ProviderCapability[];
  consent: boolean;                 // bắt buộc true; UI không gửi ngầm
}

interface AdoptionRecord {
  id: string;
  installationId: string;
  state: string;
  grantedCapabilities: ProviderCapability[];
  consentedAt?: number | null;
  managementStatus: string;
}

interface VersionCheck {
  installationId: string;
  state: "unknown" | "up_to_date" | "update_available" | "unsupported" | "manual";
  currentVersion?: string;
  latestVersion?: string;
  latestSource: "none" | "local" | "web";
  changelog?: string;
  strategyIds: string[];
  providerId?: string;
  reason: string;                   // nguồn cụ thể: GitHub API / JSON / filename / HTML / CLI
}

interface ProcessRequest {
  executable: string;               // phải nằm trong allowlist
  args: string[];                   // array, không phải shell string
  workingDirectory?: string;        // absolute + tồn tại
  timeoutMs: number;                // 1_000..600_000
  requiresElevation: boolean;       // cần elevationConfirmed=true
}

interface ProcessResult {
  exitCode: number | null;
  stdout: string;                   // cap 1 MiB
  stderr: string;                   // cap 1 MiB
  durationMs: number;
}

interface CliRun { operationId: string; result: ProcessResult; }
```

### 3.2 M4 DTO bổ sung (pipeline có kiểm soát)

```ts
interface ScanConfig {
  quickOnStartup: boolean;             // mặc định true → inventory registry/AppX lúc mở app
  deepSchedule: string;
  maxConcurrency: number;
  exclusions: string[];
  targets: string[];                   // folder picker chỉ cho app portable
}

type InstallerKind = "msi" | "inno" | "nsis";

interface UpdatePreview {
  installationId: string;
  applicationName: string;
  currentVersion?: string;
  latestVersion?: string;
  downloadUrl?: string;
  expectedSha256?: string;
  installerKind: InstallerKind;
  commandPreview: string[];            // argv cố định do Rust dựng; KHÔNG nhận từ manifest
  blockers: string[];                  // thiếu URL/hash/release/cache, chưa grant/adopt…
  canInstall: boolean;
  providerId?: string;
}

interface UpdatePrepareRequest {
  installationId: string;
  consent: boolean;                    // bắt buộc true
  installerKind: InstallerKind;
  expectedSha256?: string;             // do user dán nếu asset không có
}

interface UpdateExecuteRequest {
  jobId: string;
  consent: boolean;                    // xác nhận lại lần hai
}

interface UpdateJob {
  id: string;
  installationId: string;
  state: "queued" | "staging" | "verifying" | "applying" | "completed" | "failed" | "cancelled" | …;
  fromVersion?: string;
  toVersion?: string;
  errorCode?: string;
  createdAt: number;
  signatureStatus?: "verified" | "unverified" | "unsigned" | "unknown";
  actualSha256?: string;
  stagingPath?: string;
  commandPreview?: string[];
}
```

## 4. Events

| Event | Payload | Status |
|---|---|---|
| `scan://progress` | `ScanProgress` | M2 |
| `scan://completed` | `{ sessionId }` | M2 |
| `scan://cancelled` | `{ sessionId }` | M2 |
| `scan://failed` | `{ sessionId, error: AppErrorDto }` | M2 |
| `provider://error` | `{ providerId, code, operation }` | M3 |
| `scan://finding` | `{ findingId, confidence, rawName, path }` | Design (M4+) |
| `update://progress` | `{ jobId, state, fromVersion?, toVersion? }` | Design (M4+) |
| `inventory://changed` | `{ installationId, reason }` | Design (M4+) |

## 5. Versioning

- Event/command name là ổn định; field mới chỉ thêm optional, không đổi type cũ.
- `schemaVersion` trong export profile starts at `1`; import chấp nhận `<= current` có migration, reject `> current`.
- Thay đổi breaking phải cập nhật ADR + docs này trong cùng PR.
