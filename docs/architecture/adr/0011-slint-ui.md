# ADR-0011 — Chuyển giao diện từ Tauri + Vue sang Slint

- Status: Proposed — chờ owner
- Date: 2026-12-16
- Thay thế một phần: ADR-0002 (phần Tauri + Vue)
- Liên quan: ADR-0005 (local-first)

## Context

PSH là launcher Windows. Tauri + Vue kéo theo WebView2, Node và hai bộ công cụ build. Owner (2026-12-16) muốn một chương trình Rust thuần, một tệp exe, khung theo bố cục Microsoft Store, nền kính mờ (glassmorphism), hai theme ice-cream (sáng) và charcoal (tối), link bằng `rust-lld`, icon SVG.

## Decision

- **Bỏ Tauri, WebView, Node, Vue.** Giao diện là các tệp `.slint` biên dịch lúc build bằng `slint-build`. Các tầng `application/`, `domain/`, `infrastructure/` giữ nguyên; `commands/mod.rs` thành `services.rs` (hàm async thuần nhận `&AppState`).
- **Slint 1.19.1, ghim chính xác (`=1.19.1`)** cho `slint`, `slint-build`, `i-slint-backend-testing`. `rust-version = "1.95"` (MSRV của Slint 1.19). Features: `compat-1-18`, `std`, `accessibility`, `backend-winit`, `renderer-skia`, `renderer-software`, `unstable-winit-030` (tên đã kiểm khớp với bản 1.19.1).
- **Renderer Skia**, dự phòng software. `Rectangle.backdrop-blur` (Slint 1.19) chỉ vẽ được bằng Skia/FemtoVG; 1.19 đã sửa lỗi cửa sổ trong suốt của Skia trên Windows. Renderer software không vẽ blur: panel dùng nền đặc `Theme.glass-fill-opaque`.
- **Kính mờ hai lớp:** (1) nền cửa sổ trong suốt + Acrylic Windows 11 qua winit `set_system_backdrop(BackdropType::TransientWindow)` (`slint::winit_030::WinitWindowAccessor`); (2) panel `backdrop-blur: 24px` trên nền đốm màu loang vẽ bằng `@radial-gradient` (`Backdrop` trong `ui/app.slint`; trước đây là ảnh SVG có `feGaussianBlur`, bỏ vì Slint rasterize lại mỗi lần đổi kích thước, treo vài giây ở 1080p), để hiệu ứng vẫn thấy trên Windows 10.
- **Cửa sổ không viền** (`no-frame`), thanh tiêu đề tự vẽ: kéo bằng `drag_window()`, nhấp đúp để phóng to/thu về, 6 px mép đổi kích thước bằng `drag_resize_window`, Windows 11 bo góc bằng `set_corner_preference(Round)`.
- **Theme:** bảng màu ice-cream/charcoal định nghĩa trong global `Theme`; chế độ lưu ở `config.toml` `[ui] theme = "system" | "light" | "dark"` (mặc định `system`, `#[serde(default)]` để config cũ vẫn đọc được).
- **Điều hướng:** Trang chủ, Ứng dụng, Cài đặt (cuối thanh trái), Giới thiệu (dưới Cài đặt). Ô tìm kiếm lọc sản phẩm theo tên, không phân biệt hoa thường và dấu tiếng Việt.
- **Icon:** SVG Lucide (ISC), chép vào `ui/icons/` kèm LICENSE.
- **License Slint: Royalty-free 2.0.** Điều kiện: widget `AboutSlint` phải hiện trong màn "Giới thiệu" mở được từ menu cấp cao nhất (Cài đặt → Giới thiệu, có mục riêng trên thanh trái).
- **API winit là `unstable-winit-030`**, không có cam kết semver; vì vậy ghim Slint chính xác và chỉ nâng bản có chủ đích.

**Sửa đổi 2026-12-22 (owner: tối ưu tốc độ, RAM):** thay "Kính mờ hai lớp" bằng một lớp Mica Alt (`BackdropType::TabbedWindow`) do Windows vẽ, phủ `Theme.window-fill` bán trong suốt. Bỏ đốm gradient và `backdrop-blur`. Windows trước 11 22H2 (build 22621) hoặc renderer software: nền đặc. Cửa sổ nhận theme của app (`sync_window_theme`) để Mica sáng/tối khớp chữ.

## Consequences

- Một tệp exe, không WebView2/Node; build lần đầu lâu (Skia prebuilt + biên dịch Slint).
- Không còn tái dùng được mã Vue; mọi màn hình viết lại bằng Slint (Task 3–6). Logic hiển thị là hàm Rust thuần có unit test.
- Phụ thuộc API winit không ổn định: nâng Slint có thể phải sửa mã cửa sổ.
- Máy không GPU/Remote Desktop rơi về renderer software: mất blur, giữ nguyên chức năng và độ tương phản.
- Link bằng `rust-lld` (đi kèm toolchain) qua `.cargo/config.toml`.

## Alternatives

- Giữ Tauri + Vue: không đạt mục tiêu bỏ WebView/Node.
- egui/eframe: không có backdrop blur và widget theo mẫu Store.
- FemtoVG thay Skia: vẽ được blur nhưng Skia là renderer chính thức được ưu tiên cho cửa sổ trong suốt trên Windows.
