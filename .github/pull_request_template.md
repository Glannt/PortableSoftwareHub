## Mô tả

<!-- Tóm tắt thay đổi và lý do. Giữ tiếng Việt, thuật ngữ kỹ thuật English. -->

## Loại thay đổi

- [ ] `feature/*` → PR vào `dev`
- [ ] `fix/*` → PR vào `dev`
- [ ] `hotfix/*` → PR vào `main` **và** `dev`
- [ ] `release/vX.Y.Z` → PR vào `main`

## Kiểm tra

- [ ] Branch name đúng `docs/engineering/GIT-BRANCHING.md`
- [ ] Commit message đúng Conventional Commits
- [ ] `npm run typecheck` / `npm test` / `npm run build` xanh
- [ ] `cargo fmt --check` / `cargo clippy -D warnings` / `cargo test` xanh
- [ ] Docs/API/ADR liên quan đã cập nhật cùng PR
- [ ] Không thêm chạy lệnh tuỳ ý từ manifest; side-effect có consent + grant + audit
- [ ] Không thu thập/gửi dữ liệu người dùng mặc định

Refs: <!-- #issue hoặc mã milestone, ví dụ M4-01 -->
