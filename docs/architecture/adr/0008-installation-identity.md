# ADR-0008 — Installation identity là application + normalized path

- Status: Accepted
- Date: 2026-11-30

## Context

Một application có thể hiện diện nhiều bản: installer trong Program Files, portable trên D:, nhiều bản `versions\<v>`. Dùng `applicationId` làm unique key sẽ gộp nhầm hoặc ghi đè.

## Decision

`Installation` có id riêng; identity = `(application_id, normalized_install_path)` với UNIQUE constraint. Reconciliation dùng thêm executable identity (PE OriginalFilename + size + signature) để dedup. `applicationId` chỉ là FK (INV-01).

## Consequences

- UI phải hiển thị danh sách installation, không chỉ danh sách application.
- Backup policy/update job gắn ở installation, không gắn ở application (AC-15).
- Path canonicalization nhất quán giữa Windows case-insensitive và junction là yêu cầu bắt buộc.

## Alternatives

- Unique theo `application_id`: mất bản portable thứ hai — vi phạm persona Developer/Power User.
- Unique theo đường dẫn tuyệt đối thuần túy: trùng khi đổi chữ hoa/thường hoặc junction.
