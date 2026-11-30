# Performance Baseline

> Trạng thái: **target ban đầu là giả thuyết, chưa đo thực tế**. M7 phải chạy benchmark trên ít nhất 2 máy (SSD/NVMe + HDD) và cập nhật bảng này với số đo thật. Không dùng các con số dưới làm cam kết.

## 1. Chỉ số cần đo

| Metric | Cách đo | Target giả thuyết |
|---|---|---|
| Quick Scan duration | Từ `startScan` đến `scan://completed` (mode quick) | p95 < 60s trên máy có ~200 app |
| Deep Scan duration (1TB NVMe) | Exclusions mặc định bật | p95 < 10 phút |
| Files scanned/s | `files_seen / duration` | ≥ 5.000/s NVMe, ≥ 1.000/s HDD |
| Memory peak | RSS của process Hub trong Deep Scan | < 400 MB |
| UI responsiveness | Frame time / time-to-interaction trong scan | Không block > 100ms; progress mỗi ≤ 500ms |
| DB reconciliation | Transaction upsert 10k findings | < 3s |
| Verify asset (SHA-256 100MB) | Time | < 2s |
| CLI timeout adherence | Process bị kill đúng `timeoutMs` | ± 10% |

## 2. Phương pháp

- Script benchmark nằm trong `tools/bench/` (tạo ở M7), chạy 3 lần, lấy median + p95.
- Fixture: ổ có `node_modules`, `.venv`, `target`, Docker data, junction loop; registry fixture ~200 entry.
- Đo cả hai chế độ: exclusions mặc định và exclusions tùy chỉnh không có project dirs.
- Ghi cấu hình máy (CPU/RAM/ổ/OS) vào kết quả; không so sánh máy khác nhau.

## 3. Điều chỉnh hiệu năng

| Vấn đề | Hành vi |
|---|---|
| Deep Scan quá chậm | Giảm concurrency, tăng exclusions, cache metadata PE theo path+mtime |
| UI lag | Đổi progress batching (gửi event mỗi N finding), đưa PE parsing vào `spawn_blocking` |
| Memory tăng | Stream findings thay vì giữ Vec lớn; flush checkpoint định kỳ |
| Provider chậm | Cache response `Cache\metadata` + timestamp; timeout ngắn hơn cho metadata |

## 4. Regression guard

- Nếu p95 tăng > 30% so với baseline đã đo → block release cho đến khi có giải thích + waiver.
- Mọi thay đổi traversal/concurrency phải thêm benchmark case tương ứng.
