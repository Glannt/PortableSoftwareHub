# Storage Architecture

## 1. Cấu trúc mặc định

```
D:\PortableHub\
├── Apps\
│   ├── VSCode\
│   │   ├── versions\
│   │   │   └── 1.95.0\
│   │   └── current\            # junction tới versions\<version>
│   ├── DBX\
│   └── Bruno\
├── Downloads\
│   ├── staging\                # theo jobId, xóa sau verify
│   └── completed\
├── Cache\
│   ├── metadata\               # response provider, có timestamp
│   ├── packages\
│   └── icons\
├── Backups\
│   ├── VSCode\
│   ├── DBX\
│   └── Bruno\
├── Repository\
│   └── manifests\              # custom repository, HTTPS-only khi sync
└── Logs\
```

Root được cấu hình qua `config.toml` / `storage_locations`, không hardcode. Bản cài và bản portable dùng chung `%APPDATA%\PortableSoftwareHub` và `%USERPROFILE%\PortableHub`.

## 2. Managed vs Adopted

| Trường hợp | Hành vi |
|---|---|
| App do Hub cài (managed) | Dùng cấu trúc `Apps\<App>\versions\<v>` + `current`; Hub toàn quyền theo capability |
| App first-party cài từ portal (ADR-0010) | Cài mới: bộ cài NSIS ghi thẳng vào `Apps\<tên app>`, không có `versions`/`current`. Cập nhật: giữ thư mục đang cài. Đổi root thì Hub chuyển cả app và để junction ở chỗ cũ (ADR-0014) |
| App được Adopt từ bên ngoài | **Giữ nguyên đường dẫn gốc**; không move; backup theo adapter; update chỉ khi có strategy an toàn |
| App external/unmanaged | Chỉ inventory; không ghi vào thư mục cài |

`current` là junctionWindows tới `versions\<version>`; scanner phải xử lý junction theo policy chống vòng lặp (xem `SCANNER-ARCHITECTURE.md` §3).

## 3. Path safety

- Mọi path từ manifest/user phải được canonicalize + kiểm tra nằm trong root được phép; chặn `..`, absolute path lạ, UNC không tin cậy.
- Tên thư mục app/package được slugify; không dùng raw name từ remote làm path.
- Download → staging → verify → chỉ sau đó mới cập nhật `current`.
- Không xóa thư mục đang được update job tham chiếu (INV-08).

## 4. Backup policy per installation

Ví dụ (tham khảo, phải cấu hình được):

| Application | Retention | Backup mode |
|---|---|---|
| VS Code | 3 versions | App + settings policy |
| DBX | 2 versions | App config + supported backup |
| Bruno | 3 versions | App config + supported backup |
| Docker Desktop | Custom | Installer/provider-specific |

- Mặc định O07: giữ 2 phiên bản nếu strategy hỗ trợ.
- **Không** copy nguyên application directory và gọi đó là backup đầy đủ: AppData, Registry, services, database riêng cần adapter xác định phạm vi (INV-09).
- Nếu không xác định được user data location → `BackupMode.config_only` hoặc `none`, hiển thị rõ cho user.

## 5. Storage migration (EP22, ADR-0014)

```
1. validate: đủ dung lượng, path hợp lệ, không trùng, đích trống, không app nào đang chạy
2. preview: thư mục cũ, thư mục mới, số tệp, dung lượng → user xác nhận
3. ghi move-journal.json → đổi tên (cùng ổ) hoặc copy + SHA-256 (khác ổ) sang `<đích>.psh-new`, giữ nguồn
4. lưu config.toml (điểm chốt) → đưa vào chỗ mới, đặt junction → dọn nguồn → cập nhật storage_locations
```

Lỗi hoặc mất điện trước bước 4 thì trả lại như cũ; sau bước 4 thì làm nốt.

Không xóa nguồn trước khi verify; không di chuyển app adopted bên ngoài root.

## 6. Import/Export (P1, EP21)

- **Environment Profile**: `schemaVersion`, `profileName`, `applications[{applicationId, providerId, packageId, versionPolicy}]`.
- **Configuration Backup**: preferences, repositories, storage settings, scan exclusions, backup policies, usage preferences.
- Không export API token/credential/password/secret plaintext (INV-15).
- Import: validate schema → preview (missing/conflict apps) → xác nhận → áp dụng config; **không tự cài đặt** (INV-14).

## 7. Acceptance mapping

AC-09 (storage roots configurable), AC-15 (backup policy), AC-16 (export/import). Xem [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md).
