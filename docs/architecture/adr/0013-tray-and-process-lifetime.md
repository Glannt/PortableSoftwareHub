# ADR-0013 — Icon khay và vòng đời tiến trình

- Status: Accepted
- Date: 2026-12-22
- Liên quan: ADR-0011 (Slint), ADR-0012 (Hub tự cập nhật)

## Context

Trước đây đóng cửa sổ là thoát Hub. Owner muốn thu Hub xuống khay hệ thống để mở lại nhanh, và được hỏi mỗi lần đóng cho tới khi chọn "Ghi nhớ".

## Decision

- **Đóng cửa sổ không còn đồng nghĩa với thoát.** `[ui] close_action = "ask" | "tray" | "quit"` trong `config.toml` (mặc định `ask`, tệp cũ vẫn đọc được). Hộp thoại vẽ trong cửa sổ chính, chỉ tạo khi cần.
- **Thoát** vẫn bị chặn khi portal đang chạy; **thu xuống khay** thì không. Hub tự cập nhật thoát thẳng, không hỏi. Tắt máy hoặc đăng xuất Windows không đi qua đường này nên không bị chặn.
- Icon khay dùng `SystemTrayIcon` của Slint 1.19.1 (feature `system-tray`): tự đặt lại khi Explorer khởi động lại, tự gỡ khi thoát. Slint không báo khi tạo icon thất bại, nên trước mỗi lần ẩn Hub hỏi thẳng Windows (`infrastructure/tray.rs`). **Không có icon thì không bao giờ ẩn cửa sổ.**
- Lúc ẩn: không làm mới định kỳ, không vẽ. Hiện lại thì làm mới nếu lần thành công gần nhất cũ hơn `REFRESH_INTERVAL`.
- **Một Hub mỗi phiên đăng nhập Windows** (`infrastructure/single_instance.rs`): event có tên `Local\PortableSoftwareHub.Show`. Mở Hub lần nữa thì Hub đang chạy hiện lên và lần mở mới thoát trước khi đụng tới config hay database. Tiến trình chết thì Windows tự xóa event. Hub đang chạy bằng quyền quản trị viên thì lần mở thường không báo cho nó được: hiện hộp thoại nói rõ rồi thoát.
- Lúc thoát, runtime được chờ tối đa 2 giây, để Hub đang thoát không nuốt lần mở tiếp theo lâu hơn thế. Tệp cấu hình ghi bản tạm rồi đổi tên nên không bị ghi dở.
- Không tự mở cùng Windows, không tác vụ định kỳ, không toast của Windows.

## Consequences

- Thêm `ksni` và ba crate phụ vào `Cargo.lock`; chúng chỉ dành cho Linux, không được biên dịch trên Windows.
- `infrastructure/tray.rs` dựa vào tên lớp cửa sổ và `uID` nội bộ của Slint: nâng Slint thì kiểm lại. Sai thì hỏng về phía an toàn (không ẩn được, chỉ hỏi thoát).
- Bộ cài có thể gặp Hub đang ẩn: thông báo "đang chạy" chỉ cách thoát từ khay.
- Đóng mọi popup trước khi hỏi dùng `WindowInner` trong API riêng của Slint: nâng Slint thì kiểm lại.
- Cửa sổ ẩn được giữ lại, không hủy, để hiện lại ngay; đổi lại không trả hết RAM của phần vẽ.

## Alternatives

- Tự viết icon khay bằng `windows-sys`, hoặc crate `tray-icon`: thêm mã unsafe hay phụ thuộc cho thứ Slint đã có; từ chối.
- Hộp thoại là cửa sổ riêng: tốn thêm một cửa sổ và bộ đệm vẽ; từ chối.
- Hủy cửa sổ khi ẩn (`SLINT_DESTROY_WINDOW_ON_HIDE`): đỡ RAM hơn nhưng phải dựng lại Mica, bo góc và trạng thái; chưa làm.
