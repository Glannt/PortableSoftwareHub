# ADR-0014 — Chuyển thư mục lưu trữ

- Status: Accepted
- Date: 2026-12-23
- Liên quan: ADR-0010 (cài app từ portal), ADR-0011 (Slint), ADR-0013 (vòng đời tiến trình)

## Context

Trang Cài đặt trước đây cho sửa đường dẫn sáu thư mục lưu trữ nhưng không chuyển tệp. Người dùng phải tự cắt dán, dễ mất dữ liệu, và app đã cài hỏng vì shortcut, khóa registry và bộ gỡ trỏ theo đường dẫn cũ. Owner muốn chọn thư mục mới rồi để Hub tự chuyển.

## Decision

- **Không mất dữ liệu là ưu tiên số một.** Mọi điều kiện được kiểm trước khi đụng vào đĩa; không bao giờ ghi đè hay trộn tệp; liên kết nằm trong thư mục nguồn thì từ chối.
- **Điểm chốt là lần lưu `config.toml`** (ghi tạm, đẩy xuống đĩa, đổi tên). Trước đó Hub ghi ý định vào `move-journal.json` cạnh config. Lúc khởi động, trước nhật ký và trước khi tạo thư mục: config chưa mang giá trị mới thì trả lại hết, đã mang thì làm nốt. Cả hai việc nhìn trạng thái thật trên đĩa nên chạy lại được nhiều lần.
- **Trước điểm chốt, chỗ mới và mọi junction chưa bị đụng tới.** Thư mục mới nằm cạnh đích với tên `<tên>.psh-new`; đưa nó vào chỗ và đặt junction là việc sau điểm chốt, mất điện thì lần mở sau làm nốt. Nhờ vậy không app nào ghi được dữ liệu mới vào một bản mà Hub sẽ bỏ khi trả lại, kể cả khi chuyển về đúng chỗ đang là junction. Việc trả lại chỉ xóa bản chép `.psh-new` do Hub tạo, không bao giờ xóa gì ở chỗ mới.
- **Cùng ổ đĩa** thì đổi tên. **Khác ổ đĩa** thì chép, đẩy xuống đĩa, so SHA-256 (cả luồng phụ), đổi tên bản cũ thành `<tên>.psh-moving` rồi kiểm lại cả hai bản. Bản cũ chỉ bị xóa sau điểm chốt, khi bản mới có đủ mọi tệp đúng cỡ, và chỉ những tệp có trong danh sách và chưa bị sửa; còn sót thì báo cho người dùng.
- **App đã cài (v0.1.3): để junction ở chỗ cũ của thư mục Ứng dụng** trỏ sang chỗ mới. Hub nhớ junction trong `[moved] appsLinks` của `config.toml`, lưu cùng lúc với đường dẫn mới. Chuyển tiếp thì trỏ lại junction, không nối chuỗi; chuyển về chỗ cũ thì gỡ junction của mình trước. v0.1.4 sửa đường dẫn của app rồi bỏ junction: [`PLAN-0.1.4-MOVED-APPS.md`](../../engineering/PLAN-0.1.4-MOVED-APPS.md).
- **Không đổi tên lại được** (có tệp đang mở) thì Hub để tạm một junction ở đường dẫn cần có, trỏ tới nơi thư mục đang nằm, nên app vẫn chạy và ghi vào đúng bản gốc. Lần thử sau Hub gỡ junction rồi đổi tên.
- **Còn dở thì chặn** cài, cập nhật, gỡ app, cập nhật Hub và chuyển tiếp. Mỗi lần người dùng thử lại, Hub làm nốt trước, không cần mở lại Hub. Có tệp mới ở cả hai chỗ thì Hub không chọn bên nào mà nêu tên thư mục cần dời đi (`E-STO-015`). Nhật ký chuyển hỏng hoặc của cấu hình khác thì Hub không đổi gì, nêu tên tệp và các thư mục chuyển dở tìm thấy để người dùng chuyển về đường dẫn trong Cài đặt trước khi bỏ nhật ký (`E-STO-016`). Không thấy bản gốc thì không coi là đã trả lại: giữ bản chép và nhật ký. Đã chốt mà ổ mới vắng thì giữ bản cũ và nói rõ (`E-STO-018`).
- Đã trả lại xong nhưng ổ mới vắng nên chưa dọn bản chép: giữ nhật ký chuyển, không chặn gì. Lần chuyển mới mang theo danh sách bản chép còn chờ, và Hub dọn khi ổ đó quay lại.
- Tệp chỉ nằm trên đám mây (OneDrive và tương tự) thì từ chối. Liên kết cứng được chép thành tệp riêng, nội dung giữ nguyên.
- Junction người dùng đã trỏ đi nơi khác thì không bao giờ bị ghi đè.
- Thư mục nguồn là gốc ổ đĩa, thư mục của người dùng, hoặc chứa thứ khác của Hub thì chỉ đổi cài đặt, tệp ở nguyên chỗ cũ và hộp thoại nói rõ.
- **Nhật ký** đang mở nên chỉ đổi cài đặt; tệp cũ được chuyển ở lần mở sau. Ổ chứa nhật ký vắng mặt thì ghi vào thư mục mặc định, Hub vẫn mở được.
- Từ chối ổ mạng và ổ tháo rời.
- Chọn thư mục bằng `IFileOpenDialog` qua crate `windows`, đúng phiên bản Slint đã kéo vào `Cargo.lock`. Xác nhận, tiến độ và kết quả nằm trong một hộp thoại vẽ trong cửa sổ chính.
- Đang chuyển thì Portal và Admin bận: không cài app, không thoát Hub được; thu xuống khay thì được.

## Consequences

- App đã cài chỉ chạy khi có mặt ổ đĩa mới, và hỏng nếu người dùng xóa junction. Hộp thoại nói rõ cả hai điều.
- Khác ổ đĩa thì cần đủ chỗ cho cả bản chép, và mỗi tệp được đọc lại một lần để so.
- Mất điện trước hoặc ngay sau điểm chốt thì đường dẫn cũ của app chưa dùng được cho tới khi mở Hub.
- Việc trả lại hay làm nốt lúc khởi động chạy trước khi có cửa sổ. Với thư mục lớn, xóa bản cũ có thể lâu mà người dùng không thấy gì.
- Ổ đích không giữ được luồng phụ (FAT, exFAT) mà tệp có luồng phụ thì việc chuyển dừng và trả lại như cũ.
- Bản Hub cũ hơn đọc được `config.toml` mới nhưng bỏ mục `[moved]` khi lưu lại.

## Alternatives

- Chép đè bằng `robocopy` hoặc shell: không có điểm chốt và không trả lại được; từ chối.
- Sửa ngay shortcut, registry và bộ gỡ của từng app: rủi ro lớn hơn, để v0.1.4.
- Giữ ô nhập đường dẫn: người dùng lại phải tự chuyển tệp; bỏ.
