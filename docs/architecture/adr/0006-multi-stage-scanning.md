# ADR-0006 — Multi-stage scan + confidence + reconciliation

- Status: Accepted
- Date: 2026-11-30

## Context

Full-disk scan rất tốn kém; nhiều app không có registry; metadata PE có thể thiếu; scan có thể bị gián đoạn. Cần vừa nhanh vừa không làm hỏng inventory đã có (D05, AC-10/11).

## Decision

Pipeline 3 stage (Fast Inventory → Deep Discovery → Enrichment) + Reconciliation riêng. Mỗi finding có confidence score và band high/medium/low. Dedup theo khóa ưu tiên; ghi DB trong transaction; checkpoint resume. Low confidence không tự Adopt, medium conflict cần user xác nhận.

## Consequences

- Scanner là module phức tạp nhất; cần đầu tư test và benchmark (M2).
- Heuristic ban đầu phải calibrate bằng dữ liệu thật; có thể tuning weights mà không đổi schema.
- Không bỏ qua cả ổ vì chứa project dirs — exclusions là danh sách path, không phải policy cả drive.

## Alternatives

- Một lần quét toàn diện: chậm, khó resume, dễ duplicate.
- Chỉ dùng Registry: sót portable app — vi phạm giá trị cốt lõi.
