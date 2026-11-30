# Update Engine

## 1. Nguyên tắc

- Update là **transaction có kiểm soát**, không phải "tải file rồi ghi đè".
- Capability model quyết định có được update hay không (INV-06): `unsupported` → ẩn thao tác.
- Mỗi lần update cần xác nhận người dùng; changelog + strategy + elevation requirement hiển thị trước.
- Backup fail → chặn update nếu strategy yêu cầu backup (INV-07).
- Rollback chỉ khi `InstallationStrategy.supports_rollback = true`; không hứa rollback cho installer tùy ý.

## 2. State machine

```mermaid
stateDiagram-v2
    [*] --> Queued: release resolved
    Queued --> AwaitingConsent
    AwaitingConsent --> Backup: user confirms
    AwaitingConsent --> Cancelled: user cancels
    Backup --> Staging: backup completed
    Backup --> Failed: backup required but failed
    Staging --> Verifying
    Verifying --> Applying: checksum/signature OK
    Verifying --> Failed: verify failed
    Applying --> Validating
    Validating --> Completed: version/path verified
    Validating --> RolledBack: strategy supports rollback
    Validating --> Failed: no rollback available
    Failed --> Queued: retry
```

Mọi transition: compare-and-set trong DB transaction + `AuditEvent` (xem `DATABASE-DESIGN.md` §8).

## 3. Strategy selection

```
input: installation, release, user preferences
1. providers với capability.update = true
2. lọc trust_level >= policy
3. lọc strategy khớp install_type & arch/os asset
4. score: supports_backup + supports_rollback + signature verified + user preference
5. nếu rỗng => update_capability = unsupported | manual
```

| Strategy kind | Backup | Rollback | Elevation | Ghi chú |
|---|---|---|---|---|
| `portable_archive` | Có | Có | Không | Staging + atomic `current` swap |
| `installer_silent` | Conditional | Không (thường) | Conditional | Do installer quyết định |
| `winget` / `scoop` / `choco` | Provider-managed | Conditional | Conditional | Dùng CLI service |
| `official_launcher` | Conditional | Theo launcher | Không | ArtCraft; verify qua launcher |
| `manual` | Không | Không | Không | Chỉ mở trang release, không tự đổi file |

## 4. Transaction flow (strategy portable_archive)

1. `UpdateJob` → `backup`: tạo backup theo `BackupPolicy` của **installation này** (INV-07/09); scope do adapter xác định.
2. → `staging`: download asset vào `Downloads\staging\<jobId>`, verify `sha256` / signature.
3. → `verifying`: extract vào staging, kiểm tra exe chính + version resource.
4. → `applying`: cài vào `Apps\<App>\versions\<version>`, atomic swap `current`.
5. → `validating`: đọc version mới, path, executable; cập nhật `installations.installed_version` + `version_confidence = high`.
6. → `completed`: ghi history, chạy retention cleanup, ghi audit.
7. Lỗi: `rolled_back` nếu hỗ trợ, ngược lại `failed` + giữ backup để user tự khôi phục.

**Không** chạy download/extract/CLI bên trong DB transaction; dùng `job_id` làm idempotency key.

## 5. Version resolution

| Trạng thái | Ý nghĩa |
|---|---|
| `Unknown` | Không đọc được version hoặc không có release đối chiếu được |
| `Up-to-date` | Version hiện tại ≥ latest stable |
| `Update Available` | Có release mới hơn, asset phù hợp arch/os, strategy khả thi |
| `Unsupported` | Có release nhưng không có strategy an toàn |
| `Manual` | Chỉ dẫn người dùng tới release page |

So sánh version dùng normalized version (semver khi có thể); prerelease bị loại trừ mặc định. Không bao giờ auto-update.

## 6. Error recovery

| Lỗi | Recovery |
|---|---|
| Download fail | retry có backoff, job vẫn `staging`, audit |
| Checksum mismatch | `failed`, xóa staging, giữ bản cũ + backup |
| Backup fail (required) | `failed`, **không** apply update |
| CLI timeout | cancel process, `failed`, log stdout/stderr đã capture (có giới hạn) |
| App tự update ngoài Hub | rescan → reconciliation lại `installed_version` (risk R2) |
| Rollback fail | giữ backup, hiển thị hướng dẫn khôi phục thủ công |

## 7. Trường hợp đặc biệt

- **ArtCraft:** nếu launcher quản lý app, gọi official update flow; không sửa file app trực tiếp; chỉ báo thành công sau verify từ launcher capability (AC-17).
- **DBX:** update client DBX; không đụng vào database server hay connection config (AC-18).
- **External/Unmanaged installation:** mặc định không update; nếu user Adopt capability `update`, vẫn cần strategy xác thực.

## 8. Trạng thái triển khai M4 (2026-11-30)

Đã implement đường **installer_silent** có kiểm soát; các strategy khác vẫn là thiết kế:

- `update_preview`: đọc release cache + URL do user nhập, trả `commandPreview` cố định và `blockers`. Không network, không thực thi.
- `update_prepare`: `consent=true` → tải tối đa 512 MiB vào `Downloads/staging/<jobId>` (timeout 120s) → SHA-256 → `Get-AuthenticodeSignature` qua CLI boundary. Sai hash hoặc chữ ký không `Valid` → `failed`, xoá staging, giữ bản cũ.
- `update_execute`: consent lần hai + provider grant còn hiệu lực + adoption record `active` có capability `update` → CAS `verifying → applying` → argv cố định (`msiexec /i … /qn /norestart`, `/VERYSILENT /NORESTART /SP-`, `/S`) → `completed`/`failed`. Không elevation, timeout/cancel/audit đầy đủ.
- `update_cancel`: huỷ `queued/staging/verifying` (xoá staging) hoặc `applying` (bật cancel flag đã đăng ký theo `jobId`, kill installer, ghi `cancelled`). `operation_id` của lệnh cũng được đăng ký trong `cli_flags` để `provider_cancel_cli` huỷ được cùng process; thiếu flag thì từ chối huỷ `applying`.
- `0008_update_pipeline.sql` lưu `consent_at`, `expected_sha256`, `actual_sha256`, `signature_status`, `staging_path`, `command_preview_json`, `operation_id`, `provider_id`, `installer_kind` trên `update_jobs`.
- `provider_run_cli` từ chối `msiexec.exe`/`powershell.exe` để không bypass pipeline bằng IPC công khai.

Chưa implement: backup/restore, rollback, `validating` sau install, portable atomic swap, PM-driven install, `update://progress`. Không tự update nền.

## 9. Acceptance mapping

AC-08 (centralized update), AC-13 (confirmation + history), AC-14 (capability/CLI), AC-15 (backup gating/restore), AC-17, AC-18. Xem [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md).
