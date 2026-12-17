# Provider Architecture

## 1. Nguyên tắc

- Provider **khai báo capability**, không ép application layer dùng một trait tổng hợp.
- Provider **không phụ thuộc `platform/windows`**; platform cung cấp khả năng thực thi cho Application Layer.
- Capability `unsupported` phải bị ẩn khỏi UI thay vì báo lỗi khi user bấm (INV-06).
- Lỗi provider bị isolate, không crash Hub (INV-16).
- Không thực thi lệnh tùy ý từ repository/manifest (INV-17).

## 2. Capability model

```rust
pub struct ProviderCapabilities {
    pub search: bool,
    pub list_installed: bool,
    pub resolve_version: bool,
    pub list_releases: bool,
    pub download: bool,
    pub install: bool,
    pub update: bool,
    pub uninstall: bool,
    pub verify_signature: bool,
}
```

Interface tách riêng:

```rust
// Discovery
pub trait PackageSource: Send + Sync {
    fn id(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    fn trust_level(&self) -> TrustLevel;
}
pub trait SearchProvider { async fn search(&self, q: &str) -> Result<Vec<PackageCandidate>>; }
pub trait InstalledInventoryProvider { async fn list_installed(&self) -> Result<Vec<InstalledCandidate>>; }
pub trait ReleaseProvider { async fn list_releases(&self, id: &str) -> Result<Vec<Release>>; }
pub trait AssetProvider { async fn resolve_asset(&self, r: &Release, t: &Target) -> Result<Asset>; }

// Lifecycle
pub trait InstallProvider { async fn install(&self, plan: &InstallPlan) -> Result<InstallOutcome>; }
pub trait UpdateProvider { async fn update(&self, plan: &UpdatePlan) -> Result<UpdateOutcome>; }
pub trait UninstallProvider { async fn uninstall(&self, plan: &UninstallPlan) -> Result<()>; }
```

`ProviderRegistry` chỉ trả `Arc<dyn ...>` nếu capability tương ứng = `true`.

## 3. Provider registry & strategy resolution

```
request(packageId, installType, desiredOperation)
   │
   ├─ filter providers: enabled && capability(operation) && trust >= policy
   ├─ score = trust_weight + adapter_confidence + user_preference + install_type_match
   ├─ tie-break: builtin > custom; official > community; newest adapter_version
   └─ return ranked strategies; UI chỉ hiển thị strategy khả thi
```

Nếu không có strategy thỏa mãn → `update_capability = unsupported | manual`; không hiển thị nút Update/Install.

## 4. Capability matrix (target design — chưa xác nhận mọi endpoint/API)

| Provider | Search | Release | Install | Update | Uninstall | Ghi chú |
|---|---|---|---|---|---|---|
| GitHub | Có | Có | Conditional | Conditional | Không | Phụ thuộc asset/signature do release cung cấp |
| WinGet | Có | Có/Metadata | Có | Có | Có | CLI inventory là nguồn Stage 1 |
| Scoop | Có | Có | Có | Có | Có | CLI inventory là nguồn Stage 1 |
| Chocolatey | Có | Có | Có | Có | Có | P1 adapter, capability check runtime |
| ArtCraft | Catalog | Theo launcher | Conditional | Official launcher | Conditional | **Một** provider cho 17 app |
| DBX | Catalog | Cần xác minh | Conditional | Conditional | Conditional | Release từ nguồn chính thức |
| Custom | Theo manifest | Theo manifest | Theo manifest | Theo manifest | Theo manifest | Trust mặc định `untrusted` |

## 5. Package manifest schema (custom repository)

```json
{
  "schemaVersion": 1,
  "provider": "custom:my-tools",
  "packageId": "dbx",
  "displayName": "DBX",
  "category": "DatabaseTools",
  "homepageUrl": "https://example.org/dbx",
  "releasesUrl": "https://example.org/dbx/releases.json",
  "checksum": { "algorithm": "sha256", "value": "..." },
  "strategy": {
    "kind": "portable_archive",
    "commands": [
      { "op": "extract", "archive": "{asset}", "destination": "{staging}" },
      { "op": "copy", "from": "{staging}/dbx", "to": "{installDir}/{version}" }
    ]
  },
  "userDataPaths": ["%APPDATA%/DBX"]
}
```

**Validation bắt buộc:**

1. `schemaVersion` phải khớp; sai → reject (INV-14).
2. URL phải HTTPS (trừ `file://` cho local test có cờ dev).
3. `commands` là danh sách operation có `args` dạng **array**; không có field `shell`, `cmd`, `script`, `commandLine`.
4. Placeholder chỉ được là `{asset}`, `{staging}`, `{installDir}`, `{version}`, `{cache}`; mọi giá trị khác reject.
5. Executable chỉ lấy từ allowlist provider đã cấu hình / đã verify; path tuyệt đối phải nằm trong allowlist.
6. Mỗi command có `timeoutMs` (mặc định 120000, max 600000) và `requiresElevation` (mặc định false).
7. `userDataPaths` chỉ dùng để hiển thị/preview; không tự xóa hay ghi đè.
8. Trust level mặc định `untrusted`; user phải confirm trước khi enable.

## 6. CLI execution service (boundary với OS)

Hợp đồng IPC/DTO:

```ts
interface ProcessRequest {
  executable: string;
  args: string[];
  workingDirectory?: string;
  timeoutMs: number;
  requiresElevation: boolean;
}
interface ProcessResult {
  exitCode: number | null;
  stdout: string;
  stderr: string;
  durationMs: number;
}
```

Rust tương đương: `struct ProcessRequest { executable: PathBuf, args: Vec<String>, working_directory: Option<PathBuf>, timeout: Duration, requires_elevation: bool, cancellation_token: CancellationToken }`.

**Quy tắc (INV-17):**

- Không thực thi shell string tùy ý; `Command::new(exe).args(args)` với array riêng biệt.
- Không cho remote manifest truyền lệnh tùy ý để chạy.
- Chỉ chạy executable từ provider allowlist hoặc đường dẫn đã verify.
- Timeout + cancellation cho mọi operation; capture stdout/stderr có giới hạn (VD 1 MiB mỗi stream).
- Ghi `AuditEvent` cho mọi request (kể cả bị deny).
- Không mặc định elevated; elevation yêu cầu xác nhận riêng và chỉ khi `requiresElevation = true`.
- Không plan được biết trước (`--dry-run`) thì không chạy thật.

## 7. ArtCraft ecosystem provider (P1)

```
ArtCraftProvider
├── Launcher Integration
│   ├── Detect Launcher
│   ├── Read Installed Apps
│   ├── Check Updates
│   └── Invoke Official Update Flow
└── App Catalog (17 apps, 1 provider)
    Image        : PhotoCraft, LightCraft
    Design       : VectorCraft, FigCraft, DesignCraft
    Video/Motion : FilmCraft, EffectCraft, AniCraft
    Documents    : PdfCraft, WordCraft, DeckCraft, GridCraft
    Creative 3D  : TextureCraft, MaterialCraft
    Audio        : SoundCraft
    CAD          : CADCraft
    AI/Creation  : Craft Anything
```

- Không tạo 17 provider riêng; app là entry trong catalog của launcher.
- Nếu launcher có API/CLI update chính thức → dùng capability đó; không cạnh tranh/thay file app (INV-12).
- Không báo update thành công nếu **chỉ mở launcher** mà chưa verify kết quả từ launcher/provider.
- Phân biệt `launcher installation` và `Craft App installation` để tránh duplicate (AC-17).

## 8. DBX provider (P1)

| Thuộc tính | Thiết kế |
|---|---|
| Category | Database Tools |
| Package ID | Lấy từ repository chính thức (cần xác minh trước khi ship) |
| Source | GitHub Releases / Official |
| Install type | Installer hoặc package thực tế được phát hành |
| Update | Ưu tiên release adapter |
| User data | Giữ riêng database connections + config được mã hóa |
| Adoption | External → Managed nếu có adapter an toàn |

- DBX là **database management client** (giống DBeaver), không phải database engine (INV-13).
- Không nhầm update DBX với update các database server nó kết nối tới.
- Không xác định được user data location → không migration/backup đầy đủ (AC-18).

## 9. Error isolation

| Lỗi | Hành vi |
|---|---|
| Provider HTTP timeout | Trả `ProviderError::Timeout`, ghi event, retry theo policy; Hub chạy tiếp |
| Manifest invalid | Reject repository/package, không apply một phần |
| Signature unverified | Hiển thị cảnh báo, chặn install nếu policy yêu cầu verify |
| CLI exit != 0 | Map `ProcessError`, giữ state job, audit log |
| Provider disable/remove | Installation giữ `provider_id = NULL`, capability → unknown |

## 10. Tests bắt buộc

- Unit: capability gating, manifest validation (repo malicious fixtures), strategy ranking.
- Integration: CLI timeout/cancel, stdout/stderr cap, elevation deny path.
- Contract: mock ReleaseProvider trả lỗi → UI không crash, unsupported action ẩn.
- P1: ArtCraft launcher detection không duplicate; DBX identity không nhầm database engine.

## 11. Trạng thái implement M3

| Thành phần | Implement | Ghi chú |
|---|---|---|
| Capability model | `app/src/domain/provider.rs` | 9 capability, trust policy, `allows()` gate |
| Grant storage | `migrations/0006_provider_grants.sql` | PK `(provider_id, capability)`, audit riêng |
| Builtin matrix | `app/src/infrastructure/provider/builtin.rs` | GitHub, WinGet, Scoop, Chocolatey seed idempotent |
| CLI boundary | `app/src/infrastructure/provider/process.rs` | allowlist, args array, timeout/cancel, cap 1 MiB, `CREATE_NO_WINDOW` |
| Manifest validator | `app/src/infrastructure/provider/manifest.rs` | chặn shell fields, placeholder lạ, HTTP URL, absolute path ngoài allowlist |
| Adoption | `app/src/application/provider.rs` | preview/adopt/revoke/list; consent=true bắt buộc; revoke không xóa app |
| Version check | `app/src/application/provider.rs` | **local-only**, đọc `releases` đã lưu; không gọi network |
| IPC | `src-tauri/src/commands/mod.rs` (Lịch sử; nay `app/src/services.rs`) | 14 command snake_case, event `provider://error` |
| UI | `src/views/{Discover,Inventory,Settings}View.vue` | capability chips, grant toggles, Adopt wizard, version result |

**Giới hạn cố ý:** chưa có adapter network/search/download thật; capability conditional của GitHub vẫn `false` nên UI hiển thị Manual/Unsupported thay vì action. Strategy ranking M3 chỉ dùng trust + builtin + current provider + grant. M4 sẽ thay bằng adapter runtime có staging/verification/rollback.

