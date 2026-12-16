# Coding Standards

## 1. Rust (core)

- `rustfmt` + `clippy -D warnings`; edition 2021/2024 theo toolchain CI.
- Mọi lỗi domain là enum riêng implement `thiserror`; map sang `AppErrorDto` ở `commands/`.
- Không dùng `unwrap()`/`expect()` trong code chạy production; chỉ được phép trong test hoặc khi đã `debug_assert!` invariant.
- Async: `async fn`, `tokio::spawn` có `CancellationToken`; không block runtime (`std::fs` → `tokio::fs` hoặc `spawn_blocking` cho PE parsing nặng).
- Domain module không import `sqlx`, `reqwest`, `std::fs`, `platform::windows`.
- Provider adapter không import `platform::windows`; capability-first.
- Mọi public trait/struct có docs ngắn giải thích invariant.

## 2. Slint UI

- Logic hiển thị (câu lỗi, nhãn, lọc) đặt trong `view_model.rs` kèm unit test.
- Callback Slint đi qua `ui_bridge/` → `services` (hàm async nhận `&AppState`); kết quả về luồng UI bằng `Weak::upgrade_in_event_loop`.
- Mọi chữ hiển thị bằng tiếng Việt; lỗi luôn hiện qua `Toast` (giữa, cách đáy 2.5rem, tự tắt sau 5 giây) với câu từ `view_model`. Mật khẩu không lưu, không log.

## 3. Naming

| Đối tượng | Quy ước |
|---|---|
| DB table/column | `snake_case` |
| Rust type/trait | `PascalCase`; enum variant `UpperCamelCase` |
| Rust function/field | `snake_case` |
| Error code | `E-<DOMAIN>-<NNN>` |
| Test id | `TC-<MODULE>-<NNN>` / `US-<number>` / `AC-<number>` |

## 4. Tests

- Unit cho invariant & scoring; integration cho DB transaction + CLI; E2E cho journey J1–J8.
- Mỗi bug fix phải có regression test.
- Fixture malicious manifest/CLI nằm trong `tests/fixtures/`; không dùng secret thật.
- Coverage target xem `../qa/TEST-STRATEGY.md`.

## 5. Git & docs

- Commit message: `<type>(<scope>): <mô tả ngắn>` (feat, fix, test, docs, refactor, chore).
- Mỗi PR: link ADR/AC liên quan, cập nhật docs bị ảnh hưởng, chạy CI local trước khi push.
- Không commit file chứa token/password/connection string; export profile đã scrub.
- Thông số O01–O10 nằm trong config, không hardcode trong logic.
