# ADR-0012 — Hub tự cập nhật qua danh mục ký

- Status: Accepted — owner duyệt thiết kế 2026-12-22
- Date: 2026-12-22
- Liên quan: ADR-0010 (portal, tài liệu ký), ADR-0007 (ranh giới chạy lệnh)

## Context

Trước đây muốn lên bản Hub mới phải tự tìm và chạy bộ cài. Hub đã có sẵn danh mục ký, manifest ký và đường tải có kiểm tra cho app first-party, nhưng Hub không thể cài đè lên chính nó khi đang chạy.

## Decision

- Hub là một mục trong danh mục ký, id cố định `portable-software-hub`. Khóa phát hành và URL manifest lấy từ mục đó; không có mục thì tính năng tắt. Không thêm nơi gọi mạng nào ngoài ADR-0010.
- Id này không phải app của người dùng: không hiện trong danh sách, không cài/mở/gỡ theo id, không giao vé, không có quyền để cấp. Trang Quản trị > Sản phẩm vẫn thấy.
- Chỉ nhận manifest kênh `stable`, phiên bản `a.b.c` **mới hơn hẳn** bản đang chạy (manifest cũ vẫn có chữ ký hợp lệ, nên đây là chỗ chống quay lui), tài sản tên đúng `portable-software-hub_<phiên bản>_x64-setup.exe`. Kiểm khi báo cho người dùng và kiểm lại trước khi tải.
- Người dùng luôn phải bấm nút. SHA-256 và Authenticode theo đúng quy tắc của ADR-0010.
- Ngoại lệ của ADR-0007: bộ cài Hub chạy tách rời bằng `std::process::Command` với argv cố định `/S /RELAUNCH`, không qua `run_cli`, vì lệnh ở đó bị giết khi Hub thoát. Sau 1 giây mà bộ cài đã thoát thì coi là lỗi và Hub ở lại.
- Bộ cài không bao giờ tắt Hub: nó chờ Hub tự đóng tối đa 60 giây, hết giờ thì thoát 2 và không đổi gì. Cài xong, hoặc cài lỗi sau khi Hub đã đóng, thì mở lại Hub.
- Lớp application không tự thoát Hub. Giao diện khóa Portal và Admin trong lúc tải, từ chối khi còn key kích hoạt chưa ẩn, rồi mới thoát.
- Có bản mới thì báo ở chuông trên thanh tiêu đề, cả khi chưa đăng nhập.
- Bản portable chỉ mở trang tải bằng trình duyệt.
- Audit `portal.hub_update`: phiên bản cũ/mới, SHA-256, trạng thái chữ ký, mã lỗi. Không đổi schema.

## Consequences

- Mỗi release phải có `manifest.json` ký bằng khóa phát hành của Hub (`RELEASE-PROCESS.md` §4).
- Audit `success` nghĩa là bộ cài đã chạy và Hub sắp thoát, không phải đã cài xong; bản đang chạy ở lần mở sau mới cho biết kết quả.
- Hub chưa từng đăng nhập thì chưa có danh mục nên không có thông báo.
- Mở hai Hub cùng lúc: bộ cài hết giờ chờ và không đổi gì.

## Alternatives

- Hỏi thẳng GitHub API: thêm nguồn tin không ký và một nơi gọi mạng mới; từ chối.
- Tự cài không hỏi, hoặc để bộ cài tắt Hub: có thể cắt ngang việc đang chạy; từ chối.
