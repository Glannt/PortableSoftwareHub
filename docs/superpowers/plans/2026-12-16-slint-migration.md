# Chuyển PSH từ Tauri + Vue sang Slint — kế hoạch triển khai

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** PSH thành một chương trình Rust thuần, giao diện Slint. Không còn Tauri, WebView, Node hay Vue. Khung cửa sổ theo bố cục kiểu Microsoft Store, mặt kính mờ (glassmorphism), có hai theme ice-cream (sáng) và charcoal (tối). Link bằng `rust-lld`.

**Architecture:**
- Giữ nguyên các tầng `application/`, `domain/`, `infrastructure/`, `config.rs`, `error.rs`.
- `commands/mod.rs` đổi thành `services.rs`: các hàm async thuần nhận `&AppState`, bỏ `#[tauri::command]`.
- Giao diện là các tệp `.slint`, được `slint-build` biên dịch lúc build.
- `ui_bridge/` nối callback của Slint với `services` qua một tokio runtime chạy nền. Kết quả quay về luồng giao diện bằng `Weak::upgrade_in_event_loop`.
- Logic hiển thị (nút nào hiện, câu lỗi, lọc tìm kiếm, chữ viết tắt) là hàm Rust thuần trong `view_model.rs`, có unit test.

**Tech Stack:**
- Rust 1.95+ (máy dev đang có 1.100);
- Slint 1.19.x: backend winit, renderer Skia, renderer software làm dự phòng;
- `rust-lld` (đi kèm toolchain);
- SQLx, tokio, reqwest (giữ nguyên);
- icon SVG lấy từ Lucide (license ISC).

**Spec:** mục "Yêu cầu" ngay bên dưới. Không có tài liệu spec riêng; yêu cầu của owner ngày 16/12/2026 kèm ảnh chụp Microsoft Store làm mẫu khung.

## Yêu cầu (owner, 16/12/2026)

1. Chuyển toàn bộ giao diện sang Slint; link bằng `rust-lld`; icon dùng SVG.
2. Khung theo ảnh mẫu Microsoft Store:
   - thanh icon dọc bên trái, mục đang chọn được tô nổi;
   - thanh trên cùng có ô tìm kiếm ở giữa, avatar tài khoản bên phải, nút thu nhỏ / phóng to / đóng;
   - nội dung là các section có tiêu đề, bên trong là lưới thẻ ứng dụng: icon, tên, nút hành động dạng viên thuốc ở góc dưới phải.
3. Chỉ giữ các component giao diện thật sự cần.
4. Nền mờ dạng kính (glassmorphism). Theme sáng/tối: ice-cream / charcoal.
5. Giữ đủ chức năng hiện có:
   - Trang chủ: tình trạng backend;
   - Ứng dụng: đăng nhập portal, danh sách sản phẩm, Cài / Cập nhật / Mở, Làm mới, Đăng xuất;
   - Cài đặt: thư mục lưu trữ, quyền riêng tư, quyền provider, kiểm manifest.

## Global Constraints

- Nhánh `feature/slint-ui` tách từ `dev`, PR về `dev` (GIT-BRANCHING.md). Commit theo hook: `^(feat|fix|docs|refactor|test|chore|perf|build|ci|style)(\([a-z0-9._/-]+\))?!?: .{3,}$`.
- `slint`, `slint-build`, `i-slint-backend-testing` ghim cùng một bản 1.19.x. `rust-version = "1.95"` (MSRV của Slint 1.19).
- License Slint: dùng giấy phép Royalty-free 2.0. Điều kiện: widget `AboutSlint` phải hiện trong màn "Giới thiệu" mở được từ menu cấp cao nhất. Màn này đặt ở Cài đặt → Giới thiệu, có mục riêng trên thanh trái.
- Icon Lucide: chép các tệp SVG cần dùng vào `ui/icons/`, kèm `ui/icons/LICENSE` (ISC).
- Mọi chữ hiển thị bằng tiếng Việt; identifier bằng tiếng Anh.
- Mật khẩu: không lưu, không ghi log. Xóa khỏi ô nhập ngay khi gửi, thành công hay không (giống `AppsView.vue` hiện tại).
- Cửa sổ (quy tắc chung của owner):
  - Lần đầu mở: kích thước theo `window_layout::compute_window_size`, đặt giữa màn hình chính.
  - Khi đóng: lưu width, height, x, y, maximized vào `%APPDATA%\PortableSoftwareHub\window.toml` (cùng thư mục với `config.toml`).
  - Lần sau: khôi phục. Nếu vị trí đã lưu nằm ngoài mọi màn hình thì đặt giữa. Kích thước bị giới hạn trong màn hình; tối thiểu 900×600 (logical).
- Migration 0001–0010 giữ nguyên. Không đổi schema trong kế hoạch này.
- Không thêm dependency ngoài: `slint`, `slint-build`, `i-slint-backend-testing` (dev). Gỡ `tauri`, `tauri-build`, `tauri-plugin-dialog`.

## Quyết định thiết kế (tạm chốt, ghi vào ADR-0011 ở Task 1)

- **Renderer: Skia** (`renderer-skia`), dự phòng `renderer-software`.
  - Lý do: Slint 1.19 có `Rectangle.backdrop-blur`, nhưng chỉ Skia và FemtoVG vẽ được; bản 1.19 cũng đã sửa lỗi cửa sổ trong suốt của Skia trên Windows.
  - Renderer software không vẽ được blur. Khi rơi về software, panel dùng nền đặc của theme (xem `Theme.glass-fill-opaque`).
- **Kính mờ có hai lớp:**
  1. Nền cửa sổ trong suốt, cộng backdrop Acrylic của Windows 11: winit `set_system_backdrop(BackdropType::TransientWindow)`, gọi qua `slint::winit_030::WinitWindowAccessor`.
  2. Trong app, các panel là `Rectangle` có `backdrop-blur: 24px`, đặt trên một ảnh nền SVG có các mảng màu loang (`ui/images/backdrop-ice-cream.svg`, `backdrop-charcoal.svg`). Nhờ lớp này, hiệu ứng kính vẫn thấy được trên Windows 10, nơi không có Acrylic.
- **Cửa sổ không viền** (`no-frame: true`) với thanh tiêu đề tự vẽ:
  - kéo thanh tiêu đề để di chuyển: `drag_window()`;
  - nhấp đúp để phóng to hoặc thu về;
  - 6 px quanh mép để đổi kích thước: `drag_resize_window(ResizeDirection)`;
  - Windows 11: bo góc bằng `set_corner_preference(CornerPreference::Round)`.
- **Bảng màu theme:**

| Token | ice-cream (sáng) | charcoal (tối) |
|---|---|---|
| `bg` | `#FFF6EC` | `#1C1D21` |
| `glass-fill` | `#FFFFFF8C` | `#2A2C328C` |
| `glass-fill-opaque` | `#FFFDF8` | `#26272C` |
| `glass-border` | `#FFFFFFB3` | `#FFFFFF1F` |
| `text` | `#3A2E2A` | `#ECEAE6` |
| `text-muted` | `#7A6A62` | `#A3A09A` |
| `accent` (strawberry) | `#E9799F` | `#F29BBB` |
| `accent-text` | `#FFFFFF` | `#1C1D21` |
| `danger` | `#C2410C` | `#F59E7B` |
| `tile-hues[0..5]` | `#F8C8DC #BDE7D6 #D9CCF5 #FFE1A8 #BFD8F7 #F6D1C1` | cùng các màu, alpha `CC` |

- **Chế độ theme** lưu ở `config.toml`, mục `[ui] theme = "system" | "light" | "dark"`, mặc định `system`. Mục mới có `#[serde(default)]` để `config.toml` cũ vẫn đọc được. Chế độ `system` đọc `Palette.color-scheme` của `std-widgets`.
- **Đặt lại tên nav:**
  - Dashboard → "Trang chủ";
  - Ứng dụng giữ nguyên;
  - Settings → "Cài đặt", đặt ở cuối thanh trái;
  - "Giới thiệu" nằm dưới "Cài đặt".
- **Ô tìm kiếm** lọc sản phẩm theo tên:
  - không phân biệt hoa thường, không phân biệt dấu tiếng Việt: "so cai" khớp "Sổ Cái";
  - gõ chữ khi đang ở Trang chủ thì chuyển sang trang Ứng dụng.
- **Thẻ ứng dụng:**
  - không có ảnh icon (danh mục không có), nên hiện chữ viết tắt trên ô màu `tile-hues[hue]`, với `hue` = FNV-1a của `id` mod 6;
  - một nút chính theo thứ tự ưu tiên Cập nhật > Cài > Mở;
  - nếu có cả Cập nhật lẫn Mở, nút "Mở" hiện là nút phụ.
- **Avatar** hiện chữ viết tắt của `display_name`, nếu không có thì của `account_id`. Bấm vào mở menu: tên tài khoản, hạn vé, "Làm mới", "Đăng xuất". Khi chưa đăng nhập, chỗ avatar là nút "Đăng nhập", bấm vào thì chuyển sang trang Ứng dụng.

## File Structure (sau Task 6, crate nằm ở `app/`)

```
app/
  Cargo.toml, build.rs, .cargo/config.toml, migrations/ (giữ nguyên)
  src/main.rs                   khởi tạo backend, AppWindow, chạy event loop
  src/lib.rs                    pub mod …; run()
  src/services.rs               (từ commands/mod.rs) hàm async thuần, nhận &AppState
  src/view_model.rs             hàm thuần cho UI + test
  src/window_state.rs           lưu/khôi phục cửa sổ + test
  src/ui_bridge/mod.rs          wire(), run_async()
  src/ui_bridge/{shell,home,apps,settings}.rs
  ui/app.slint                  AppWindow: nền, TitleBar, NavRail, trang
  ui/theme.slint                global Theme
  ui/components/{glass-panel,title-bar,nav-rail,search-box,button,text-field,toggle,app-tile,section,error-banner}.slint
  ui/pages/{home,apps,settings,about}.slint
  ui/icons/*.svg + LICENSE      lucide: home, layout-grid, settings, info, search, refresh-cw, log-out, download, external-link, minus, square, copy, x, user
  ui/images/backdrop-{ice-cream,charcoal}.svg
  tests/ui_smoke.rs             i-slint-backend-testing
```

## Review Focus

1. **Vị trí cửa sổ đã lưu nằm trên một màn hình đã rút ra** → mở cửa sổ ở giữa màn hình chính, không mở ở chỗ không nhìn thấy. Test: `place_centers_when_saved_rect_is_off_every_monitor` (Task 2).
2. **Đóng app khi đang phóng to** → lần sau mở ở trạng thái phóng to; thu về thì về đúng kích thước thường lần trước, không phải kích thước toàn màn hình. Test: `maximized_close_keeps_last_normal_rect` (Task 2).
3. **Bấm "Cài" hai lần nhanh, hoặc bấm khi đang cài** → chỉ chạy một lần cài; trong lúc đó nút bị khóa. Test: `apps_ignores_second_install_while_busy` (Task 3).
4. **Mất mạng khi Làm mới** → giữ nguyên danh sách và phiên đã lưu, không hiện lỗi (giống `portal_refresh` hiện tại). Test: `refresh_offline_keeps_view_without_error` (Task 3).
5. **Máy không có GPU, hoặc chạy qua Remote Desktop** (rơi về renderer software, không có blur) → panel dùng nền đặc `glass-fill-opaque`, chữ vẫn đủ tương phản. Test: `ui_smoke` chạy bằng testing backend và kiểm `Theme.glass-fill` bằng nền đặc khi `Theme.blur-supported = false` (Task 2).

---

### Task 1: Bỏ Tauri, dựng khung Slint, `rust-lld`, ADR-0011

**Files:**
- Modify:
  - `src-tauri/Cargo.toml`: bỏ `tauri`, `tauri-build`, `tauri-plugin-dialog`; thêm slint;
  - `src-tauri/src/lib.rs`, `src-tauri/src/main.rs`, `src-tauri/src/state.rs`;
  - `src-tauri/.cargo/config.toml`;
  - `docs/architecture/adr/README.md`.
- Rename: `src-tauri/src/commands/mod.rs` → `src-tauri/src/services.rs`.
- Create:
  - `src-tauri/build.rs` (thay nội dung `tauri_build::build()`);
  - `src-tauri/ui/app.slint` (cửa sổ tạm);
  - `docs/architecture/adr/0011-slint-ui.md`.
- Delete: `src-tauri/tauri.conf.json`, `src-tauri/capabilities/` (nếu có), `src-tauri/gen/` (nếu có).

**Interfaces:**
- Produces:
  - `services::*`: các hàm cũ của `commands` với chữ ký `pub async fn name(state: &AppState, …) -> CommandResult<T>`. Tên giữ nguyên, ví dụ `services::portal_install(state, product_id)`.
  - `lib::run() -> Result<(), Box<dyn std::error::Error>>`.
  - `AppState::portal_appdata() -> AppResult<PathBuf>` (chuyển từ hàm `portal_appdata` cũ).

- [ ] **Step 1: Tạo nhánh.** Chạy `git switch dev; git pull --ff-only; git switch -c feature/slint-ui`.
- [ ] **Step 2: Viết ADR-0011.** Trạng thái "Proposed — chờ owner". Nội dung:
  - lý do: bỏ WebView/Node, một tệp exe, giao diện kính mờ;
  - các quyết định ở mục "Quyết định thiết kế" phía trên;
  - license Royalty-free 2.0 và điều kiện `AboutSlint`;
  - API winit `unstable-winit-030` không có cam kết semver, nên ghim bản Slint chính xác.

  Thêm một dòng vào `adr/README.md`.
- [ ] **Step 3: Sửa `Cargo.toml`.**
  - Đặt `rust-version = "1.95"`.
  - Dependencies:
    - `slint = { version = "=1.19.1", default-features = false, features = ["compat-1-18", "std", "accessibility", "backend-winit", "renderer-skia", "renderer-software", "unstable-winit-030"] }`.
    - Tên feature winit phải khớp trang `slint::docs::cargo_features` của bản 1.19.1. Nếu tên là `unstable-winit-0xx` khác thì dùng tên đúng và ghi lại vào ADR.
  - Build-dependencies: `slint-build = "=1.19.1"`.
  - Dev-dependencies: `i-slint-backend-testing = "=1.19.1"`.
  - `[lib]` chỉ còn `crate-type = ["rlib"]`.
- [ ] **Step 4: Viết `build.rs`.** Biên dịch `ui/app.slint` bằng `slint_build::compile_with_config`, với `CompilerConfiguration` chọn edition 1.19 (`with_edition`).
- [ ] **Step 5: Cấu hình `rust-lld`.** Thêm vào `.cargo/config.toml` (giữ `[net]`):
  ```toml
  [target.x86_64-pc-windows-msvc]
  linker = "rust-lld.exe"
  ```
- [ ] **Step 6: Đổi `commands/mod.rs` thành `services.rs`.**
  - Bỏ `#[tauri::command]`.
  - Thay `state: State<'_, AppState>` bằng `state: &AppState`, và `&state` bằng `state`.
  - Chuyển `portal_appdata()` thành method của `AppState`.
- [ ] **Step 7: Viết lại `lib.rs::run()`.**
  - Giữ đúng thứ tự khởi tạo hiện có: config → db → `ensure_roots` → `seed_builtins`.
  - Chạy các bước đó bằng `rt.block_on`, trên một `tokio::runtime::Runtime` multi-thread do `run()` tạo và giữ.
  - Spawn `portal::run_background` trên runtime đó.
  - Tạo `AppWindow::new()?` rồi `run()`.
  - Xóa phần fallback kích thước cửa sổ của Tauri; Task 2 sẽ làm phần này.
- [ ] **Step 8: Chạy kiểm tra.**
  - Lệnh: `cd src-tauri; cargo fmt --check; cargo clippy --all-targets --locked -- -D warnings; cargo test --locked`.
  - Kết quả mong đợi: clippy sạch; test 60/60 qua (số test Rust trước khi bắt đầu).
- [ ] **Step 9: Kiểm linker.**
  - Lệnh: `cargo rustc --release --bin portable-software-hub -- --print link-args`.
  - Kết quả mong đợi: dòng đầu chứa `rust-lld`.
  - Sau đó chạy `cargo run`: một cửa sổ Slint trống hiện ra, đóng được.
- [ ] **Step 10: Commit.** `build(app)!: replace tauri with slint shell, link with rust-lld`.

### Task 2: Theme, khung cửa sổ kính mờ, lưu và khôi phục cửa sổ

**Files:**
- Create:
  - `src-tauri/src/window_state.rs`;
  - `src-tauri/src/ui_bridge/mod.rs`, `src-tauri/src/ui_bridge/shell.rs`;
  - `src-tauri/ui/theme.slint`;
  - `src-tauri/ui/components/{glass-panel,title-bar,nav-rail,search-box,button}.slint`;
  - `src-tauri/ui/icons/*` (danh sách ở File Structure);
  - `src-tauri/ui/images/backdrop-{ice-cream,charcoal}.svg`;
  - `src-tauri/tests/ui_smoke.rs`.
- Modify:
  - `src-tauri/ui/app.slint`;
  - `src-tauri/src/config.rs`: thêm `UiConfig { theme: ThemeMode }` vào `AppConfig`, có `#[serde(default)]`;
  - `src-tauri/src/window_layout.rs`: bỏ chú thích nhắc tới JS/WebView.

**Interfaces:**
- Produces:
  - `window_state::WindowState { width: u32, height: u32, x: i32, y: i32, maximized: bool }`: pixel vật lý, `Serialize`/`Deserialize`.
  - `window_state::load(path: &Path) -> Option<WindowState>`: tệp không có hoặc hỏng thì trả `None`, không trả lỗi.
  - `window_state::save(path: &Path, s: &WindowState) -> AppResult<()>`: ghi tệp tạm rồi đổi tên.
  - `window_state::MonitorRect { x: i32, y: i32, width: u32, height: u32, scale: f64 }`: vùng làm việc của một màn hình.
  - `window_state::place(saved: Option<WindowState>, monitors: &[MonitorRect], primary: MonitorRect) -> WindowState`.
  - `config::ThemeMode { System, Light, Dark }`: serde lowercase.
  - `ui_bridge::run_async<T: Send + 'static>(rt: &tokio::runtime::Handle, weak: slint::Weak<AppWindow>, fut: impl Future<Output = T> + Send + 'static, done: impl FnOnce(&AppWindow, T) + Send + 'static)`.
  - Slint `global Theme`:
    - `in-out property <int> mode` (0 system, 1 light, 2 dark);
    - `out property <bool> dark`;
    - `in property <bool> blur-supported`;
    - các token màu trong bảng; `out property <brush> glass-fill` chọn `glass-fill-opaque` khi `!blur-supported`.
  - Slint `AppWindow`:
    - `in-out property <int> page` (0 Trang chủ, 1 Ứng dụng, 2 Cài đặt, 3 Giới thiệu);
    - `in-out property <string> query`;
    - `callback drag-window()`, `callback resize-window(int /*ResizeDirection index*/)`, `callback toggle-maximize()`, `callback minimize()`, `callback close-window()`.

- [ ] **Step 1: Viết test cho `place` (`window_state.rs`, mod tests).**
  - `place_first_launch_centers_on_primary`: `place(None, &[m], m)` với m = 1920×1040 tại (0,0), scale 1 → kích thước bằng `compute_window_size((1920,1040),1.0)`, cửa sổ nằm giữa m, `maximized == false`.
  - `place_restores_saved_rect`: lưu 1000×700 tại (100,80) → trả đúng như vậy.
  - `place_centers_when_saved_rect_is_off_every_monitor`: lưu tại (5000,5000) → nằm giữa primary, giữ kích thước đã lưu sau khi giới hạn.
  - `place_clamps_size_to_monitor_and_min`: lưu 4000×3000 → bằng kích thước màn hình; lưu 200×100 → 900×600 nhân scale.
  - `maximized_close_keeps_last_normal_rect`: lưu `maximized: true` với rect thường 1000×700 → trả về `maximized: true` và đúng rect thường đó.
- [ ] **Step 2: Chạy test.** `cargo test window_state`. Kết quả mong đợi: FAIL (hàm chưa có).
- [ ] **Step 3: Cài `place`, `load`, `save`.**
  - Quy tắc "ngoài màn hình": phần giao giữa rect đã lưu và từng màn hình nhỏ hơn 120×40 px. Đủ để còn nắm kéo được thanh tiêu đề.
- [ ] **Step 4: Chạy lại test.** Kết quả mong đợi: PASS.
- [ ] **Step 5: Dựng khung giao diện.**
  - `theme.slint` theo bảng màu.
  - `app.slint`:
    - `no-frame: true`, `background: transparent`;
    - nền là ảnh SVG theo theme;
    - `TitleBar` cao 48 px gồm logo, tiêu đề "Portable Software Hub", `SearchBox` ở giữa, chỗ avatar, ba nút cửa sổ dùng icon `minus`, `square`/`copy`, `x`;
    - `NavRail` rộng 88 px: icon + nhãn bên dưới; mục đang chọn có nền `glass-fill` và một vạch `accent` dài 3 px ở bên trái (như ảnh mẫu);
    - vùng trang cuộn được, chỉ có chữ giữ chỗ tên trang;
    - 8 `TouchArea` quanh mép để đổi kích thước.
  - Icon dùng `@image-url("../icons/x.svg")` và `colorize: Theme.text`.
  - Mọi nút có `accessible-label` tiếng Việt.
- [ ] **Step 6: Viết `shell.rs`.**
  - Lúc khởi động: đọc `window.toml`, lấy danh sách màn hình qua `with_winit_window` (`available_monitors`, `primary_monitor`), gọi `place`, đặt kích thước, vị trí và maximized trước `show()`.
  - Gọi `set_system_backdrop(BackdropType::TransientWindow)` và `set_corner_preference(Round)`.
  - Đặt `Theme.blur-supported` = renderer đang chạy là Skia: đọc `slint::Window::renderer_name()` hoặc tương đương; nếu không có API này thì đặt `true` khi build có Skia.
  - Ghi nhớ rect thường cuối cùng trong `on_winit_window_event` (sự kiện `Resized`/`Moved` khi không maximized). Khi `close-window` hoặc `on_close_requested`: `save` rồi `slint::quit_event_loop()`.
  - Theme: đặt `Theme.mode` từ `config.ui.theme`.
- [ ] **Step 7: Viết `tests/ui_smoke.rs`.**
  - Dùng `i_slint_backend_testing::init_no_event_loop()` rồi `AppWindow::new()`.
  - `nav_has_four_pages_with_labels`: tìm thấy 4 phần tử theo accessible-label "Trang chủ", "Ứng dụng", "Cài đặt", "Giới thiệu".
  - `opaque_glass_without_blur`: `Theme.blur-supported = false` thì `glass-fill` bằng `glass-fill-opaque`.
  - Chạy `cargo test --test ui_smoke`. Kết quả mong đợi: PASS.
- [ ] **Step 8: Kiểm tay.** Chạy `cargo run` và kiểm:
  - thấy kính mờ trên Windows 11;
  - kéo thanh tiêu đề được, đổi kích thước được ở cả 4 cạnh và 4 góc;
  - đóng rồi mở lại thì về đúng chỗ;
  - phóng to rồi đóng, mở lại thì vẫn phóng to;
  - đổi `theme = "dark"` trong `config.toml` thì ra charcoal.

  Nếu cửa sổ đen thay vì trong suốt, đổi feature sang `renderer-femtovg-wgpu`, ghi lý do vào ADR-0011, rồi kiểm lại.
- [ ] **Step 9: Commit.** `feat(ui): glass window frame, themes and saved window state`.

### Task 3: Trang Ứng dụng: đăng nhập, danh sách, Cài / Cập nhật / Mở

**Files:**
- Create:
  - `src-tauri/src/view_model.rs`;
  - `src-tauri/src/ui_bridge/apps.rs`;
  - `src-tauri/ui/pages/apps.slint`;
  - `src-tauri/ui/components/{app-tile,text-field,section,error-banner}.slint`.
- Modify: `src-tauri/ui/app.slint` (avatar và menu tài khoản), `src-tauri/tests/ui_smoke.rs`.

**Interfaces:**
- Consumes: `services::{portal_status, portal_login, portal_logout, portal_refresh, portal_install, portal_open}`, `ui_bridge::run_async` (Task 2).
- Produces:
  - `view_model::ProductAction { Install, Update, Open }`.
  - `view_model::product_actions(p: &ProductView) -> Vec<ProductAction>`: thứ tự Update, Install, Open, lấy theo các cờ `can_*`.
  - `view_model::error_message(code: &str) -> String`. Bảng câu lỗi chép nguyên từ `src/lib/portal.ts`; mã khác thì trả "Đã có lỗi (`<code>`). Hãy thử lại.".
  - `view_model::fold(s: &str) -> String`: chữ thường, bỏ dấu tiếng Việt, đ → d.
  - `view_model::filter_products(items: &[ProductView], query: &str) -> Vec<ProductView>`.
  - `view_model::initials(name: &str) -> String`: tối đa 2 chữ cái đầu của 2 từ đầu, viết hoa.
  - `view_model::tile_hue(id: &str) -> i32`: FNV-1a 32-bit, mod 6.
  - `view_model::format_expiry(iso: &str) -> String`: dạng `dd/MM/yyyy HH:mm` theo giờ máy; không đọc được thì trả nguyên chuỗi.
  - Slint `struct ProductItem { id: string, name: string, initials: string, hue: int, installed: string, latest: string, primary: string /* "install"|"update"|"open"|"" */, secondary-open: bool }`.
  - Slint `global Portal`:
    - `in property <bool> signed-in`, `<string> account`, `<string> account-initials`, `<string> expires`, `<[ProductItem]> products`, `<string> error`, `<bool> busy`;
    - `callback login(string, string)`, `install(string)`, `open(string)`, `refresh()`, `logout()`.

- [ ] **Step 1: Viết test (`view_model.rs`).**
  - `actions_follow_flags`: `can_update && can_open` → `[Update, Open]`; chỉ `can_install` → `[Install]`.
  - `unknown_code_message`: `error_message("X_Y") == "Đã có lỗi (X_Y). Hãy thử lại."`; `error_message("PORTAL_LOGIN_FAILED") == "Sai tài khoản hoặc mật khẩu."`.
  - `search_ignores_case_and_diacritics`: `"so cai"` khớp `"Sổ Cái"`; `"ĐỒNG"` khớp `"Đồng hồ"`; chuỗi rỗng trả tất cả.
  - `initials_two_words`: `"Sổ Cái" → "SC"`; `"acc"` → `"A"`; `""` → `"?"`.
  - `tile_hue_is_stable_and_in_range`: cùng id thì cùng giá trị, giá trị trong 0..6.
- [ ] **Step 2: Chạy test.** `cargo test view_model`. Kết quả mong đợi: FAIL.
- [ ] **Step 3: Cài các hàm.**
  - `fold` dùng bảng thay ký tự cho các nguyên âm có dấu và `đ`, không thêm crate.
  - Lưới 6 nguyên âm × 12 dạng có dấu, cộng y: chép một lần thành hằng `const`.
- [ ] **Step 4: Chạy lại test.** Kết quả mong đợi: PASS.
- [ ] **Step 5: Dựng giao diện trang Ứng dụng.**
  - Chưa đăng nhập:
    - một `GlassPanel` rộng tối đa 380 px;
    - ô "Tài khoản" và ô "Mật khẩu" (`input-type: password`);
    - nút "Đăng nhập", bị khóa khi `busy` hoặc một trong hai ô trống;
    - nhấn Enter ở ô mật khẩu thì gửi;
    - dòng ghi chú: "Hub chỉ kết nối tới máy chủ cấp phép và địa chỉ có trong tài liệu đã ký."
  - Đã đăng nhập:
    - `Section` tiêu đề "Ứng dụng của bạn", bên trong là lưới `AppTile` theo `Portal.products`, đã lọc theo `query`;
    - `AppTile` 200×264: ô màu chữ viết tắt 96×96 bo 16; tên tối đa 2 dòng, cắt bằng `elide`; dòng phiên bản "Đã cài 1.2.0 · Mới 1.3.0"; viên thuốc ở góc dưới phải với nhãn Cài / Cập nhật / Mở;
    - danh sách trống thì hiện "Chưa có ứng dụng nào cho tài khoản này."
  - `ErrorBanner` ở đầu trang, có `accessible-role: alert`.
- [ ] **Step 6: Viết `apps.rs`.**
  - Mỗi callback:
    - đặt `busy = true`;
    - gọi `run_async` với service tương ứng;
    - khi xong: cập nhật `Portal.*` từ `PortalView` (qua các hàm của `view_model`), đặt `error` từ `error_message(code)`, rồi `busy = false`.
  - `install`/`login` không làm gì nếu `busy` đang `true`. Kiểm ở phía Rust, không chỉ dựa vào nút bị khóa trên giao diện.
  - `login` nhận mật khẩu qua tham số, không giữ ở property. Trước khi chạy async, đặt property `password` của ô nhập về `""`.
  - Lúc khởi động gọi `portal_status`. Mất mạng khi `refresh` không phải lỗi: `services::portal_refresh` đã bỏ qua `NetworkUnavailable`.
- [ ] **Step 7: Thêm phần avatar trên thanh tiêu đề.**
  - Đã đăng nhập: vòng tròn 32 px chữ `account-initials`; bấm vào mở `PopupWindow` gồm tên, "Hết hạn: {expires}", "Làm mới", "Đăng xuất" và ghi chú "Đăng xuất Hub không đăng xuất các ứng dụng đang mở."
  - Chưa đăng nhập: nút "Đăng nhập", bấm vào thì `page = 1`.
- [ ] **Step 8: Thêm test vào `ui_smoke.rs`.**
  - `apps_ignores_second_install_while_busy`: thay service bằng một closure đếm số lần gọi (`ui_bridge::apps::wire_with` nhận `Arc<dyn PortalOps>`); gọi `install` hai lần liền → đếm được 1.
  - `password_cleared_after_submit`: gõ mật khẩu, gọi `login` → property `password` là `""`.
  - `refresh_offline_keeps_view_without_error`: `PortalOps::refresh` trả lỗi `PORTAL_NETWORK_UNAVAILABLE` → `products` giữ nguyên, `error` là `""`.

  Để test được, Task này thêm trait `ui_bridge::apps::PortalOps` với các method async tương ứng 6 service; bản dùng thật gọi `services::*`.
- [ ] **Step 9: Chạy kiểm tra.** `cargo test --locked`: PASS. Chạy `cargo run`, đăng nhập bằng tài khoản owner: thấy thẻ "Sổ Cái" và nút đúng trạng thái.
- [ ] **Step 10: Commit.** `feat(ui): apps page with portal sign-in, install, update and open`.

### Task 4: Trang chủ

**Files:**
- Create: `src-tauri/src/ui_bridge/home.rs`, `src-tauri/ui/pages/home.slint`.
- Modify: `src-tauri/ui/app.slint`.

**Interfaces:**
- Consumes: `services::system_health`, `global Portal` (Task 3).
- Produces: Slint `global HomeData { in property <string> version, <int> migrations, <string> database, <string> config-path, <bool> healthy }`.

- [ ] **Step 1: Dựng giao diện Trang chủ.**
  - Panel kính đầu trang: lời chào "Xin chào, {account}" (chưa đăng nhập thì "Chào mừng đến Portable Software Hub") và nút "Mở Ứng dụng".
  - Section "Có bản cập nhật": các thẻ có `primary == "update"`, lấy từ `Portal.products`, lọc trong Slint.
  - Section "Đã cài": các thẻ có `primary == "open"`. Section nào rỗng thì ẩn.
  - Panel "Tình trạng hệ thống" hiện version, số migration, đường dẫn CSDL và config. Đường dẫn quá dài thì cắt ở giữa (`overflow: elide`), có tooltip đầy đủ.
- [ ] **Step 2: Viết `home.rs`.** Gọi `system_health` lúc khởi động và khi bấm nút làm mới ở thanh tiêu đề.
- [ ] **Step 3: Thêm test vào `ui_smoke.rs`.** `home_hides_empty_sections`: `products` rỗng → không tìm thấy phần tử có label "Có bản cập nhật".
- [ ] **Step 4: Chạy kiểm tra.** `cargo test --locked`: PASS.
- [ ] **Step 5: Commit.** `feat(ui): home page`.

### Task 5: Trang Cài đặt và Giới thiệu

**Files:**
- Create:
  - `src-tauri/src/ui_bridge/settings.rs`;
  - `src-tauri/ui/pages/{settings,about}.slint`;
  - `src-tauri/ui/components/toggle.slint`.
- Modify: `src-tauri/src/config.rs`: thêm `save_theme(path, mode)`, hoặc dùng `save` sẵn có.

**Interfaces:**
- Consumes: `services::{storage_get_roots, storage_set_roots, analytics_usage_stats, analytics_set_tracking, provider_list, provider_get_config, provider_set_grant, provider_revoke_grants, provider_validate_manifest}`, `config::ThemeMode` (Task 2).
- Produces:
  - Slint `struct GrantRow { provider-id: string, name: string, trust: string, capability: string, label: string, granted: bool }`.
  - Slint `global SettingsData`:
    - `in-out property <[string]> roots` (6 giá trị theo thứ tự apps, downloads, cache, backups, repository, logs);
    - `in property <bool> tracking`, `<[GrantRow]> grants`, `<string> message`, `<string> manifest-state` (`""` | `"valid"` | `"invalid"`);
    - `callback save-roots([string])`, `set-tracking(bool)`, `set-grant(string, string, bool)`, `revoke(string)`, `validate-manifest(string)`, `set-theme(int)`.

- [ ] **Step 1: Viết test cho config.** `theme_round_trips_and_old_config_loads`: `config.toml` không có `[ui]` thì `theme == System`; lưu `Dark`, đọc lại được `Dark`.
- [ ] **Step 2: Chạy test.** `cargo test config`. Kết quả mong đợi: FAIL. Cài phần còn thiếu, chạy lại. Kết quả mong đợi: PASS.
- [ ] **Step 3: Dựng trang Cài đặt.** Các section kính, theo thứ tự:
  1. "Giao diện": 3 lựa chọn Theo hệ thống / Ice-cream / Charcoal; đổi là áp dụng ngay và lưu.
  2. "Thư mục lưu trữ": 6 ô nhập kèm nhãn và gợi ý, chép từ `SettingsView.vue`; nút "Lưu cấu hình".
  3. "Quyền riêng tư": công tắc theo dõi mức sử dụng.
  4. "Quyền của provider": mỗi provider một dòng gồm các công tắc capability và nút "Thu hồi tất cả". Nhãn capability chép từ `CAPABILITY_LABELS` trong `src/lib/types.ts`; chỉ hiện các capability có trong `CONSENT_CAPABILITIES`.
  5. "Kiểm tra manifest": ô `TextEdit` nhập JSON và nút "Kiểm tra". JSON không hợp lệ thì báo `E-PROV-003` "Manifest không phải JSON hợp lệ.", kiểm ở phía Rust bằng `serde_json`.
- [ ] **Step 4: Dựng trang Giới thiệu.** Tên app, version (`env!("CARGO_PKG_VERSION")` đưa qua property), widget `AboutSlint` (điều kiện license), và dòng "Icon: Lucide (ISC)".
- [ ] **Step 5: Thêm test vào `ui_smoke.rs`.**
  - `about_page_shows_about_slint`: đặt `page = 3` → tìm thấy phần tử của `AboutSlint` (accessible-label do widget cung cấp; kiểm bằng `ElementHandle::find_by_element_type_name("AboutSlint")`).
  - `invalid_manifest_reports_code`: gọi `validate-manifest("{")` → `manifest-state == "invalid"`.
- [ ] **Step 6: Chạy kiểm tra.** `cargo test --locked`: PASS.
- [ ] **Step 7: Commit.** `feat(ui): settings and about pages`.

### Task 6: Gỡ phần web, đổi `src-tauri/` thành `app/`, CI, tài liệu

**Files:**
- Delete:
  - `src/`, `index.html`, `package.json`, `package-lock.json`, `vite.config.ts`, `tsconfig.json`, `tailwind.config.js`, `postcss.config.js`, `components.json`, `dist/`;
  - `tools/generate_icons.mjs`, nếu không còn dùng. Giữ `tools/generate_icons.py` nếu vẫn tạo `icons/icon.ico`.
- Rename: `src-tauri/` → `app/`.
- Modify:
  - `.github/workflows/ci.yml`: bỏ job `frontend`; job `rust` đặt `defaults.run.working-directory: app` để `app/.cargo/config.toml` (có `rust-lld`, `git-fetch-with-cli`) được đọc;
  - `.gitignore`;
  - `README.md`, `docs/engineering/{IMPLEMENTATION-STATUS,CODING-STANDARDS,RELEASE-PROCESS}.md`: thay mọi nhắc tới `src-tauri`, `npm`, `tauri build`;
  - `githooks/*`, `scripts/*`, nếu có nhắc tới `src-tauri`.
- Add: icon cửa sổ và exe. Đặt `Window.icon: @image-url("../icons/app.svg")`; nhúng `.ico` vào exe là việc riêng, xem Known gaps.

- [ ] **Step 1: Xóa và đổi tên.** Dùng `git rm -r` cho các tệp ở trên và `git mv src-tauri app`. Sau đó chạy `rg -n "src-tauri|npm |tauri" -g '!*.lock' -g '!docs/architecture/adr/**'`. Kết quả mong đợi: không còn kết quả nào ngoài lịch sử trong các ADR cũ.
- [ ] **Step 2: Chạy toàn bộ kiểm tra.**
  - Lệnh: `cd app; cargo fmt --check; cargo clippy --all-targets --locked -- -D warnings; cargo test --locked; cargo build --release`.
  - Kết quả mong đợi: tất cả PASS; có `target/release/portable-software-hub.exe`.
- [ ] **Step 3: Kiểm tay trên bản release.**
  - Kính mờ hiện, cả hai theme.
  - Thử với `SLINT_BACKEND=winit-software`: panel dùng nền đặc, chữ đọc được.
  - Đăng nhập; cài, cập nhật, mở "Sổ Cái".
  - Đóng rồi mở lại: cửa sổ về đúng vị trí.
- [ ] **Step 4: Cập nhật tài liệu.**
  - `IMPLEMENTATION-STATUS.md`: thêm một mục mới, ghi đúng những gì code làm.
  - ADR-0011 giữ trạng thái Proposed.
- [ ] **Step 5: Commit.** `chore(repo)!: drop web frontend, move crate to app/`.
- [ ] **Step 6: Mở PR.** Push nhánh, mở PR vào `dev`. CI phải xanh: job `rust` và `Branch policy`.

## Known gaps (ngoài phạm vi, ghi trong PR)

- Bộ cài, bản portable zip và nhúng `.ico` vào exe (`winresource` hoặc `embed-resource` sẽ là dependency mới, cần owner duyệt): chưa làm. `RELEASE-PROCESS.md` vẫn ghi quyết định ở M7.
- Chưa có tùy chọn tắt trong suốt theo cài đặt "Transparency effects" của Windows. Bản đầu chỉ dựa vào renderer.
- Danh mục sản phẩm không có icon; thẻ dùng chữ viết tắt trên ô màu.

## Self-review

- **Đối chiếu yêu cầu:**
  - Slint, `rust-lld`, SVG: Task 1–2.
  - Khung kiểu Store: Task 2, 3.
  - Chỉ giữ component cần: danh sách 10 component ở File Structure; bỏ Badge/Card/Button của shadcn-vue.
  - Kính mờ và hai theme: Task 2.
  - Giữ đủ chức năng: Task 3–5.
  - Quy tắc cửa sổ: Task 2.
- **Tên dùng chéo giữa các task:**
  - `run_async`, `ThemeMode`, `Portal`, `ProductItem`, `PortalOps`, `SettingsData`, `HomeData`: định nghĩa ở Task 2/3/4/5 và dùng đúng tên ở task sau.
  - `services::*` giữ tên lệnh Tauri cũ.
