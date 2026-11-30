# Release Process

## 1. Versioning

Semantic version `MAJOR.MINOR.PATCH`. MVP sẽ là `0.1.x` cho đến khi 15 release gate item pass. Mỗi release có tag `vX.Y.Z` + GitHub Release note (changelog, known issues, checksum artifact).

## 2. CI pipeline (GitHub Actions)

1. `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --all-targets`.
2. `npm ci`, `npm run lint`, `npm run test` (Vitest), `npm run build`.
3. SQLx offline check (`SQLX_OFFLINE=true`) với `sqlx-data.json` committed.
4. `tauri build` matrix: `windows-x86_64` (P0), `windows-aarch64` (P2), artifact installer + portable.
5. E2E Playwright trên Windows runner cho J1/J2/J4/J6.
6. Security fixtures test (manifest độc hại, CLI deny, export scrub).
7. Upload artifact + checksum SHA-256.

## 3. Build modes

| Mode | Output | Config path |
|---|---|---|
| Installer | `.msi` hoặc `.exe` (quyết định ở M7) | `%APPDATA%\PortableSoftwareHub\` |
| Portable | thư mục zip chứa exe + `PortableHub\` | `./PortableHub/` cạnh exe |

Cùng codebase, khác feature flag/build script; không fork source.

## 4. Release gate

Không tag release nếu chưa pass 15 item trong [`../qa/ACCEPTANCE-CRITERIA.md`](../qa/ACCEPTANCE-CRITERIA.md) §3. Người release phải điền checklist vào GitHub Release (link tới file AC).

## 5. Rollback release

- Giữ artifact 2 bản gần nhất; nếu lỗi nghiêm trọng, revert tag + publish note "known issue", không xóa release đã công bố.
- Lỗi update engine nghiêm trọng → remote kill-switch disable provider/strategy qua config bundled (không gỡ cài đặt tự động).

## 6. Post-release

- Theo dõi issue template: `scanner`, `provider`, `update`, `privacy`.
- Không có telemetry; thu thập log chỉ khi user chủ động đính kèm (đã redact).
- Cập nhật `PERFORMANCE-BASELINE.md` nếu đo trên môi trường mới.
