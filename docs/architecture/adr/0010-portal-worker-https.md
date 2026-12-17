# ADR-0010 — PSH gọi HTTPS tới Worker cấp phép và tải tài liệu ký

- Status: Accepted — owner chấp nhận 2026-12-15
- Date: 2026-12-14
- Liên quan: ADR-0005 (local-first), CR-020, ADR-015 của acc-soft (portal licensing)

## Context

CR-020 biến PSH thành launcher: đăng nhập Worker một lần, giữ phiên, lấy danh mục sản phẩm đã ký và giao vé cấp phép vào hộp thư của app đã cài. ADR-0005 cấm PSH gọi mạng ngoài các nguồn người dùng chủ động cấu hình; luồng này cần mạng nên phải được cho phép có giới hạn.

## Decision

- PSH chỉ gọi HTTPS tới **URL Worker cố định trong mã** (`POST /v1/login`, `POST /v1/refresh`, `GET /v1/catalog`) và tới các URL `https://` nằm trong **danh mục/manifest đã kiểm chữ ký** (manifest, bộ cài). Không HTTP thường; redirect tới Worker bị chặn; redirect của tải tài liệu chỉ sang `https://`.
- Không gửi dữ liệu máy, không telemetry. Body gửi đi chỉ gồm `accountId` + mật khẩu (đăng nhập) hoặc vé (làm mới).
- Mật khẩu không lưu, không log. Vé không vào log/audit/màn hình; `audit_events` (`portal.login`, `portal.refresh`, `portal.deliver`) chỉ chứa id tài khoản, id sản phẩm và số tệp.
- Mọi tài liệu (danh mục ≤ 4 MiB, manifest ≤ 4 MiB, vé ≤ 64 KiB) được kiểm bằng `license-format` với khóa công khai gốc nhúng trong mã; tài liệu không qua kiểm bị bỏ, bản lưu trước đó được giữ.
- Phiên (vé) và danh mục đã kiểm lưu trong SQLite (`portal_session`, `portal_catalog`) để mở được khi mất mạng. Đăng xuất chỉ xóa phiên PSH, không xóa vé đã giao cho app.
- ADR-0005 vẫn áp dụng cho mọi thứ khác (usage tracking opt-in, không gửi dữ liệu).

### Quyết định đi kèm (owner xác nhận 2026-12-15)

- Authenticode: bộ cài lấy từ manifest đã kiểm chữ ký khóa phát hành chỉ bắt buộc SHA-256 khớp; `NOTSIGNED` không chặn, chữ ký hỏng vẫn chặn. Pipeline cài phần mềm bên thứ ba giữ yêu cầu Authenticode hợp lệ.
- Bản đã cài và đường dẫn chạy: đọc khóa `HKCU\...\Uninstall\<displayName sản phẩm>`.
- Giao vé: sau đăng nhập/làm mới, ghi vé vào `%APPDATA%\<appDataId>\licenses\inbox\` của sản phẩm đã cài mà vé có permission; ghi `<uuid>.tmp` rồi đổi tên thành tên cố định `psh-portal.key` (mỗi lần làm mới ghi đè, hộp thư không dồn tệp). `appDataId` chỉ nhận `[A-Za-z0-9._-]`, không `..`, không tên thiết bị Windows (`CON`, `COM1`, …); thư mục `<appDataId>`, `licenses` hoặc `inbox` là symlink/junction thì bỏ qua.
- Làm mới vé lúc khởi động (nền) và mỗi 6 giờ. Worker trả 403 → xóa phiên PSH (`PORTAL_ACCOUNT_BLOCKED`); 401 → xóa phiên PSH (`PORTAL_SIGNED_OUT`), người dùng đăng nhập lại.
- Ghi phiên khi làm mới chỉ áp dụng nếu vé đã gửi vẫn là vé hiện tại: đăng xuất hoặc đăng nhập tài khoản khác trong lúc chờ Worker không bị ghi đè. Vé từ đăng nhập phải thuộc đúng `accountId` đã gõ.

## Consequences

- Lần đầu PSH có lưu lượng mạng ngoài kênh người dùng cấu hình; phải nêu rõ trong UI và hướng dẫn (PSH-105).
- Phụ thuộc `license-format` (repo riêng `portal-kit`, tag cố định); build cần git credentials.
- Khóa gốc nằm trong mã: đổi khóa cần phát hành bản PSH mới.

## Alternatives

- Cấu hình URL Worker: tiện nhưng cho phép đổi nơi nhận mật khẩu; từ chối.
- Chỉ nhập vé thủ công, không có mạng: không đạt mục tiêu đăng nhập một lần.
