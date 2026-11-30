# Domain Model

## 1. Ubiquitous language

| Thuật ngữ | Nghĩa chính xác |
|---|---|
| **Application** | Định danh sản phẩm phần mềm (canonical identity), không phải bản cài cụ thể |
| **Installation** | Một bản cài thực tế trên một đường dẫn; `applicationId` **không** phải unique key |
| **Finding** | Kết quả thô của scanner, chưa chắc đã map vào application/installation |
| **Adoption** | Nghiệp vụ có xác nhận, cấp capability cụ thể cho một installation bên ngoài |
| **Package** | Metadata phân phối từ một provider (khác với Application) |
| **Release / Asset** | Phiên bản cụ thể và file tải về tương ứng |
| **Strategy** | Cách cài/update cụ thể (portable archive, installer, launcher, manual, …) |
| **Capability** | Khả năng được phép thực hiện; unsupported phải ẩn khỏi UI |
| **Confidence** | Mức tin cậy của việc nhận diện: high / medium / low |
| **Usage** | Metadata tối thiểu về lần mở/thời gian active; opt-in, local-only |

## 2. Phân rã ownership theo bounded context

| Context | Entity sở hữu | Ghi chú |
|---|---|---|
| Intelligence | `Application`, `Installation`, `ApplicationIdentifier`, `DiscoveryFinding`, `ScanSession`, `ScanCheckpoint`, `UsageSession`, `UsageDailyStats`, `PopularitySnapshot` | Installation là nguồn sự thật về inventory |
| Discovery | `PackageSource`, `Repository`, `Package`, `Release`, `Asset`, `InstallationStrategy`, `CatalogEntry` | Provider chỉ khai báo capability |
| Lifecycle | `AdoptionRecord`, `UpdateJob`, `BackupPolicy`, `Backup`, `StorageLocation`, `ExportProfile`, `MigrationPlan` | Mọi side-effect đi qua context này |

Shared kernel: `Id` (UUIDv7), `Version`, `Confidence`, `Checksum`, `TimeRange`, `CapabilitySet`, `Money`? (không dùng cho MVP).

## 3. Entity & value object chính

### 3.1 Application

| Field | Type | Rule |
|---|---|---|
| id | Id | PK, UUIDv7 |
| canonical_name | String | Tên hiển thị chính thức |
| normalized_name | String | lowercase/trim, dùng để match |
| publisher | Option\<String\> | Có thể null; reconciliation xử lý |
| category | Option\<Category\> | `DatabaseTools`, `IDE`, `Creative3D`, … |
| homepage_url / icon_path / description | Option | Metadata |
| created_at / updated_at | Timestamp | unix millis |

### 3.2 Installation (entity quan trọng nhất)

```ts
interface Installation {
  id: string;
  applicationId: string;          // FK, KHÔNG phải unique key
  installPath: string;
  executablePath?: string;
  installType: "portable" | "installer" | "msix" | "package_manager" | "unknown";
  managementStatus: "discovered" | "pending_adoption" | "managed" | "external" | "unmanaged";
  installedVersion?: string;
  versionConfidence: "high" | "medium" | "low" | "unknown";
  providerId?: string;
  packageId?: string;
  updateCapability: "supported" | "conditional" | "unsupported" | "unknown";
  lastScannedAt?: string;
}
```

**Invariant:** `UNIQUE(application_id, normalized_install_path)`. Một application có thể có nhiều installation (nhiều ổ / portable + installer).

### 3.3 Các entity còn lại (tóm tắt)

| Entity | Trách nhiệm | Field đáng chú ý |
|---|---|---|
| `ApplicationIdentifier` | Map package ID / exe name / publisher-product / MSIX family → application | `kind`, `normalizedValue`, `providerId?`, `confidence` |
| `DiscoveryFinding` | Kết quả scan thô | `source`, `rawName`, `rawPath`, `evidenceJson`, `confidence`, `status` |
| `ScanSession` / `ScanCheckpoint` | Lịch sử + resume | `mode`, `status`, `lastPath`, counters |
| `PackageSource` | Provider + capability | `code`, `trustLevel`, `capabilities`, `adapterVersion` |
| `Repository` | Nguồn manifest | `url`, `kind`, `trustLevel`, `enabled` |
| `Package` / `Release` / `Asset` | Catalog phân phối | `externalPackageId`, `version`, `sha256`, `arch`, `signatureStatus` |
| `InstallationStrategy` | Cách cài/update | `kind`, `steps`, `requiresElevation`, `supportsBackup`, `supportsRollback` |
| `AdoptionRecord` | Lịch sử Adopt | `fromStatus`, `toStatus`, `state`, `grantedCapabilities`, `consentedAt` |
| `UpdateJob` | Transaction update | `state`, `fromVersion`, `toVersion`, `errorCode` |
| `BackupPolicy` / `Backup` | Retention per installation | `retentionCount`, `mode`, `includePaths`, `versionBefore` |
| `UsageSession` / `UsageDailyStats` | Personal usage opt-in | `source`, `activeDurationMs`, `isBackground`, `score` |
| `PopularitySnapshot` | Global popularity | `source`, `score`, `capturedAt` — **không** dùng làm usage thực tế |
| `ExportProfile` | Environment / config export | `schemaVersion`, `payloadJson` (scrub secret) |
| `AuditEvent` | Append-only audit | `actor`, `action`, `targetId`, `metadataJson` |

Schema vật lý: [`DATABASE-DESIGN.md`](DATABASE-DESIGN.md).

## 4. Value objects & enums

| Value object | Giá trị |
|---|---|
| `Confidence` | `high` \| `medium` \| `low` \| `unknown` (kèm `score: f64`) |
| `InstallType` | `portable` \| `installer` \| `msix` \| `package_manager` \| `unknown` |
| `ManagementStatus` | `discovered` \| `pending_adoption` \| `managed` \| `external` \| `unmanaged` |
| `UpdateCapability` | `supported` \| `conditional` \| `unsupported` \| `unknown` |
| `ScanMode` | `quick` \| `deep` \| `incremental` \| `targeted` \| `removable` |
| `ProviderCapability` | `search`, `list_installed`, `resolve_version`, `list_releases`, `download`, `install`, `update`, `uninstall`, `verify_signature` |
| `StrategyKind` | `portable_archive` \| `installer_silent` \| `winget` \| `scoop` \| `choco` \| `official_launcher` \| `manual` |
| `BackupMode` | `app_only` \| `app_and_config` \| `config_only` \| `provider_managed` \| `none` |

## 5. State machines

### 5.1 Management status (Installation)

```mermaid
stateDiagram-v2
    [*] --> Discovered: scanner finding
    Discovered --> Identified: confidence high/medium resolved
    Identified --> PendingAdoption: user sees app
    PendingAdoption --> Managed: user adopts capabilities
    PendingAdoption --> External: user chooses watch-only
    Managed --> Unmanaged: user revokes
    External --> Unmanaged: user revokes
    Unmanaged --> PendingAdoption: new scan / user re-adopts
    Managed --> UpdateAvailable: release resolver
    UpdateAvailable --> Updating: confirmed job
    Updating --> Managed: job completed
    Updating --> UpdateFailed: job failed
    UpdateFailed --> UpdateAvailable: retry
```

`UpdateAvailable`, `Updating`, `UpdateFailed` là **trạng thái update**, lưu trong `UpdateJob`, không ghi đè `management_status`.

### 5.2 Adoption record

```
draft → validated → awaiting_consent → active
                                    ↘ rejected
active → revoked
```

Chỉ `active` mới cho phép capability đã granted. Không tự động chuyển `draft → active`.

### 5.3 Update job

```
queued → awaiting_consent → backup → staging → verifying → applying → validating → completed
                                  ↘ failed ↘ rolled_back ↘ cancelled
```

- `backup` là bắt buộc nếu strategy yêu cầu; backup fail → `failed`, **không** sang `staging`.
- `rolled_back` chỉ hợp lệ nếu `InstallationStrategy.supports_rollback = true`.
- Mọi transition ghi `AuditEvent`.

## 6. Cross-context contracts (application services)

```rust
// Intelligence → Discovery / Lifecycle
pub trait InventoryService {
    async fn upsert_findings(&self, session_id: Id, findings: Vec<DiscoveryFinding>) -> Result<ReconcileReport>;
    async fn get_installation(&self, id: Id) -> Result<Installation>;
    async fn list_by_application(&self, application_id: Id) -> Result<Vec<Installation>>;
}

// Discovery → Intelligence / Lifecycle (chỉ qua id + DTO)
pub trait CatalogService {
    async fn resolve_release(&self, package_id: &str, current: Option<&Version>) -> Result<Option<Release>>;
    async fn recommend_strategy(&self, package_id: &str, install_type: InstallType) -> Result<InstallationStrategy>;
}

// Lifecycle → Intelligence (cập nhật state, không import domain nội bộ)
pub trait AdoptionService {
    async fn preview(&self, installation_id: Id) -> Result<AdoptionPreview>;
    async fn adopt(&self, installation_id: Id, granted: CapabilitySet, consent: Consent) -> Result<AdoptionRecord>;
    async fn revoke(&self, record_id: Id) -> Result<()>;
}
```

Nguyên tắc: input/output là DTO + Id, không phải entity internals.

## 7. Domain events

| Event | Ý nghĩa |
|---|---|
| `FindingLinked` | Finding được link vào installation/application |
| `InstallationDiscovered` | Installation mới (dedup xong) |
| `AdoptionGranted` / `AdoptionRevoked` | Thay đổi capability |
| `ReleaseResolved` | Có release mới cho package |
| `UpdateJobStateChanged` | Chuyển trạng thái job |
| `BackupCompleted` / `BackupRestored` | Backup lifecycle |
| `UsageRecorded` | Ghi session usage (opt-in) |

## 8. Invariants (mã INV dùng lại trong AC & ADR)

| ID | Invariant |
|---|---|
| INV-01 | `applicationId` không phải unique key của installation |
| INV-02 | Finding `low` confidence không được tự động Adopt |
| INV-03 | Finding `medium` có xung đột phải yêu cầu người dùng xác nhận |
| INV-04 | Adopt chỉ khi có consent; capability granted không vượt quá capability provider |
| INV-05 | Không move / uninstall / thay updater của app `external` hoặc chưa adopt |
| INV-06 | `unsupported` capability không hiển thị như thao tác thực hiện được |
| INV-07 | Update job phải có backup nếu strategy yêu cầu |
| INV-08 | Không xóa backup đang được update job tham chiếu |
| INV-09 | Backup phải do adapter xác định phạm vi; không copy nguyên application directory làm backup đầy đủ |
| INV-10 | Usage tracking opt-in; không network; không nội dung file/phím/cửa sổ; xóa được lịch sử |
| INV-11 | Personal Usage ≠ Global Popularity; không dùng popularity để khuyến nghị gỡ app |
| INV-12 | ArtCraft: launcher ≠ 17 app; update qua launcher capability nếu có |
| INV-13 | DBX: không nhầm với database engine; không ghi đè connection config |
| INV-14 | Import JSON validate schema + preview; không tự cài phần mềm |
| INV-15 | Không export secret plaintext |
| INV-16 | Provider error isolation: không panic Hub |
| INV-17 | CLI: executable allowlist + args array + timeout + cancel + audit; không shell string |
| INV-18 | Scan fail không làm mất inventory đã có; checkpoint cho phép resume |
