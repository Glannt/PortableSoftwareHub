# Coding Standards

## 1. Rust (core)

- `rustfmt` + `clippy -D warnings`; edition 2021/2024 theo toolchain CI.
- Mọi lỗi domain là enum riêng implement `thiserror`; map sang `AppErrorDto` ở `commands/`.
- Không dùng `unwrap()`/`expect()` trong code chạy production; chỉ được phép trong test hoặc khi đã `debug_assert!` invariant.
- Async: `async fn`, `tokio::spawn` có `CancellationToken`; không block runtime (`std::fs` → `tokio::fs` hoặc `spawn_blocking` cho PE parsing nặng).
- Domain module không import `sqlx`, `reqwest`, `std::fs`, `platform::windows`.
- Provider adapter không import `platform::windows`; capability-first.
- Mọi public trait/struct có docs ngắn giải thích invariant.

## 2. TypeScript / Vue

- Strict TS (`strict: true`, `noUncheckedIndexedAccess`), ESLint + Prettier.
- Pinia store chỉ giữ UI state; không gọi Tauri trực tiếp trong component — dùng `lib/ipc.ts`.
- DTO type sinh/hand-maintain theo `API-CONTRACTS.md`; thay đổi field phải sửa docs cùng PR.
- Event listener đăng ký trong `onMounted`, hủy trong `onUnmounted`.
- Không dùng `any`; lỗi IPC luôn render qua `AppErrorDto`.

## 3. Naming

| Đối tượng | Quy ước |
|---|---|
| DB table/column | `snake_case` |
| Rust type/trait | `PascalCase`; enum variant `UpperCamelCase` |
| Rust function/field | `snake_case` |
| Tauri command | `domain.action` (VD `scanner.startScan`) |
| Event | `domain://event` (VD `update://progress`) |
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
