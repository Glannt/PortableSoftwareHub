# ADR-0001 — Chia domain thành 3 bounded contexts

- Status: Accepted
- Date: 2026-11-30

## Context

Sản phẩm có ba nhiệm vụ: nhận diện/kiểm kê phần mềm, quản lý vòng đời, và khám phá/catalog. Thiết kế theo trang UI sẽ làm logic update/scanner dính vào component Vue và khó test.

## Decision

Chia thành **Software Intelligence**, **Lifecycle Management**, **Software Discovery**, dùng chung Shared Infrastructure. Các context gọi nhau qua application service / domain event, không import implementation nội bộ.

## Consequences

- Tách được test unit cho từng context; provider lỗi không kéo sập scanner.
- Cần định nghĩa DTO/application service rõ (xem `DOMAIN-MODEL.md` §6) — chi phí ban đầu cao hơn.
- Một số entity (Installation) được nhiều context đọc nhưng chỉ Intelligence sở hữu ghi inventory.

## Alternatives

- Monolith theo feature/page: nhanh lúc đầu nhưng khó đáp ứng D05/D08 về sau.
- Microservice: quá mức cho ứng dụng desktop local-first.
