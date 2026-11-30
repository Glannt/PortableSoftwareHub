# ADR-0003 — Provider capability-based

- Status: Accepted
- Date: 2026-11-30

## Context

GitHub có release nhưng không uninstall; WinGet có install/update/uninstall; ArtCraft có launcher quản lý update; DBX cần xác minh release. Một trait `Provider` chứa mọi method sẽ ép provider giả capability hoặc panic.

## Decision

Dùng `ProviderCapabilities` + các trait nhỏ (`SearchProvider`, `InstalledInventoryProvider`, `ReleaseProvider`, `AssetProvider`, `InstallProvider`, `UpdateProvider`, `UninstallProvider`). Registry chỉ trả capability đã khai báo; UI ẩn thao tác unsupported. ArtCraft là **một** provider cho 17 app.

## Consequences

- Capability missing → degraded gracefully, không crash (AC-14).
- Cần validation strategy resolution kỹ; provider phải khai báo adapter_version.
- Provider không được import `platform/windows` (dependency rule).

## Alternatives

- Một trait tổng hợp với `unimplemented!()`: vi phạm INV-06, dễ lộ action không hoạt động.
- 17 provider riêng cho ArtCraft: duplicate logic, dễ xung đột launcher.
