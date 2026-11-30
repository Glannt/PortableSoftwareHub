# Git Branching Policy

> Repo: `Glannt/PortableSoftwareHub`. Cập nhật 2026-11-30. Mọi thay đổi code/docs đều đi qua branch có prefix và PR — không commit trực tiếp vào nhánh bảo vệ.

## 1. Hai nhánh bảo vệ

| Branch | Vai trò | Chỉ nhận từ | Ghi chú |
|---|---|---|---|
| `main` | Release-ready, deployable | `release/v*` hoặc `hotfix/*` | Tag `vX.Y.Z` tại commit merge. Không push trực tiếp. |
| `dev` | Integration mặc định | `feature/*`, `fix/*`, `hotfix/*` | Mọi công việc mới đều branch từ `dev`. |

Ngoại lệ duy nhất: commit import ban đầu (bootstrap) nằm trên `main` để repo có baseline. Sau đó `main` chỉ thay đổi qua PR.

## 2. Prefix bắt buộc

| Prefix | Pattern | Branch từ | PR tới | Ví dụ |
|---|---|---|---|---|
| `feature` | `feature/<slug>` | `dev` | `dev` | `feature/m4-auto-inventory` |
| `fix` | `fix/<slug>` | `dev` | `dev` | `fix/inventory-empty-after-quick-scan` |
| `hotfix` | `hotfix/<slug>` | `main` | `main` **và** `dev` | `hotfix/update-cancel-during-applying` |
| `release` | `release/v<major>.<minor>.<patch>` | `dev` | `main` | `release/v1.1.0` |

**Slug** (phần sau `/`): chỉ `a-z`, `0-9`, `-`; 3–64 ký tự; lowercase; không dấu, không khoảng trắng, không `_`, không `.`. Nên thêm mã issue/milestone ở đầu: `feature/m4-01-update-pipeline`.

Regex enforcement:

```text
^(feature|fix|hotfix)/[a-z0-9]+(?:-[a-z0-9]+){1,15}$
^release/v[0-9]+\.[0-9]+\.[0-9]+$
```

`main` và `dev` là tênReserved — không tạo branch mới trùng hai tên này.

## 3. Quy trình chuẩn

1. `git switch dev && git pull --ff-only`
2. `./scripts/new-branch.ps1 -Type feature -Slug m4-01-update-pipeline` (script tự validate + tạo từ đúng base).
3. Commit theo Conventional Commits (xem §4).
4. `git push -u origin <branch>`; mở PR tới đúng base theo bảng §2.
5. CI (`ci.yml`) + branch policy (`branch-policy.yml`) phải xanh; ít nhất 1 review.
6. Squash merge vào `dev`; xoá branch sau merge.
7. Khi phát hành: `release/vX.Y.Z` từ `dev` → PR vào `main` → tag `vX.Y.Z` → merge ngược lại `dev`.

`hotfix/*` chỉ dùng cho lỗi đang ảnh hưởng bản đã phát hành; phải mở **2 PR** (vào `main` và vào `dev`) để không mất fix ở integration branch.

## 4. Commit message

```text
<type>(<scope>): <mô tả ngắn, lowercase, ≥ 3 ký tự>

[body: lý do + hệ quả]
[footer: Refs: #<issue>, BREAKING CHANGE: ...]
```

`type` ∈ `feat | fix | docs | refactor | test | chore | perf | build | ci | style`. Scope là module: `scanner`, `provider`, `update`, `ui`, `db`, `docs`. Ví dụ: `fix(scanner): populate installations from registry findings`.

## 5. Enforcement

| Cơ chế | File | Chặn gì |
|---|---|---|
| `commit-msg` hook | `githooks/commit-msg` | Commit message sai format |
| `pre-push` hook | `githooks/pre-push` | Branch sai prefix; push `main` từ branch không phải `release/*`/`hotfix/*`; push `dev` từ `main` |
| GitHub Actions | `.github/workflows/branch-policy.yml` | PR có head branch sai prefix hoặc sai base |
| CI | `.github/workflows/ci.yml` | Typecheck/test/build + fmt/clippy/test trên mọi PR |

Kích hoạt hook local (chạy 1 lần sau clone):

```powershell
git config core.hooksPath githooks
```

Hoặc chạy `./scripts/setup-git-hooks.ps1`. Hook là local config, nên workflow GitHub vẫn là lớp chặn bắt buộc trên server.

## 6. Branch protection trên GitHub (cấu hình thủ công trong Settings → Branches)

Áp dụng cho cả `main` và `dev`:

- Require a pull request before merging (≥ 1 approval).
- Require status checks: `Branch policy`, `frontend`, `rust`.
- Dismiss stale approvals khi có commit mới.
- Block force push và deletion.
- `main`: chỉ cho phép `release/*` và `hotfix/*` làm head; require tag trước khi release.
- `dev`: requirement CI là bắt buộc; cho phép squash merge.

## 7. Tag & release

`release/v1.1.0` chỉ thay đổi version/changelog/release notes — không tính năng mới. Sau merge vào `main`:

```powershell
git tag -a v1.1.0 -m "Release v1.1.0"
git push origin v1.1.0
```
