# ADR-0004 — Adopt là nghiệp vụ có xác nhận và cấp capability riêng

- Status: Accepted
- Date: 2026-11-30

## Context

Người dùng đã có sẵn ứng dụng bên ngoài. Hub phải quản lý từng bước mà không di chuyển/uninstall/thay updter. Trùng tên catalog không đủ để tự Adopt (D07, INV-02/05).

## Decision

Adopt là state machine riêng: `draft → validated → awaiting_consent → active | rejected`, `active → revoked`. Mỗi `adoption_records` lưu `granted_capabilities_json`, `user_data_paths_json`, `requires_elevation`, `consented_at`. Chỉ capability được cấp mới khả dụng; có thể revoke về `unmanaged` mà không xóa application.

## Consequences

- Wizard Adopt phải hiển thị identity, provider, updater hiện có, user data, quyền cần (US-606/607/608).
- Tăng số bước UI nhưng đáp ứng "không tự thay đổi phần mềm bên ngoài".
- Audit trail đầy đủ cho mỗi lần cấp/thu hồi.

## Alternatives

- Toggle `is_managed: boolean`: không biểu diễn được capability và consent.
- Auto-adopt mọi finding confidence high: vi phạm INV-02/03, rủi ro pháp lý/niềm tin.
