# Personas

| Persona | Mục tiêu chính | Công việc điển hình | Tín hiệu thành công |
|---|---|---|---|
| **Developer** | Quản lý IDE, database client, API tool, DevOps & AI tools | Cài nhanh tool từ GitHub/WinGet, giữ nhiều phiên bản, đồng bộ profile máy mới | Có inventory đầy đủ tool dev, update có kiểm soát, export/import profile tái tạo được môi trường |
| **Power User** | Quản lý toàn bộ ứng dụng và dung lượng | Deep Scan nhiều ổ, xem app portable rời, cấu hình storage roots, backup theo app | Không sót app, biết app nào chiếm bao nhiêu, backup đúng chỗ cần thiết |
| **System-oriented User** | Theo dõi inventory, version, usage, update | Xem version confidence, release, update queue, audit log, policy retention | Phân biệt Unknown / Update Available / Unsupported; có log cho mọi thao tác |

## Hành vi thiết kế cần lưu ý

- Developer: cần nhiều installation cùng application → schema phải cho phép; không dedup sai.
- Power User: scan toàn đĩa → tốc độ, exclusion, checkpoint, cancellation là ưu tiên hàng đầu.
- System-oriented User: confidence và capability phải hiển thị rõ; không được "Ẩn unsupported".

## Không phải persona

- User muốn Hub tự gỡ app dựa trên usage score → không phải mục tiêu MVP.
- Admin quản lý fleet doanh nghiệp → ngoài scope.
