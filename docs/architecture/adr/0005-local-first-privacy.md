# ADR-0005 — Local-first, usage opt-in, không telemetry

- Status: Accepted
- Date: 2026-11-30

## Context

Personal Usage và Global Popularity là hai tín hiệu khác nhau (D06). Người dùng cần ranking nhưng không muốn bị theo dõi nội dung hay gửi dữ liệu ra ngoài.

## Decision

- Mọi dữ liệu lưu SQLite local; export JSON do user chủ động.
- Usage tracking opt-in, mặc định tắt; chỉ metadata tối thiểu; không file content/keystroke/window content/network.
- Background process không tính active time; có trang giải thích và nút xóa lịch sử.
- Popularity snapshot có `source` + `captured_at`, không dùng làm bằng chứng sử dụng thực tế.

## Consequences

- Cần UI privacy rõ ràng và test scrub/delete history (AC-13).
- Không có telemetry sản phẩm → phải dựa trên test/người dùng tình nguyện để calibrate heuristic usage.

## Alternatives

- Opt-out tracking + server telemetry: tiện analytics nhưng vi phạm local-first và làm người dùng nghi ngờ.
- Dùng popularity thay personal usage: sai ý nghĩa, có thể đề xuất gỡ app nhầm.
