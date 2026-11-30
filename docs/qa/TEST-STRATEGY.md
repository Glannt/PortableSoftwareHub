# Test Strategy

## 1. Pyramid

| Level | Tool | Phạm vi | Owner |
|---|---|---|---|
| Unit | `cargo test`, Vitest | Invariant, confidence scoring, version compare, manifest validation, state machine transition | Dev |
| Integration | `cargo test` + temp SQLite + mock provider | Migration, reconciliation transaction, adoption, backup gating, CLI timeout/cancel | Dev |
| Contract | Rust trait mocks + TS type check | IPC DTO, event payload, capability gating | Dev |
| E2E | Playwright + Tauri driver | Journey J1–J8 trên Windows fixture | QA/Dev |
| Security | Fixtures độc hại + manual review | Manifest, CLI allowlist, secret scrub, elevation deny, audit append-only | QA |
| Performance | Benchmark script | Quick/Deep Scan, memory, concurrency | QA (M7) |

## 2. Test data

- `tests/fixtures/registry/`: uninstall keys mẫu (thiếu metadata, trùng tên, publisher khác).
- `tests/fixtures/pe/`: exe giả với đủ/thiếu version resource.
- `tests/fixtures/manifests/`: valid, `shell` injection, path traversal, HTTP URL, placeholder lạ.
- `tests/fixtures/repositories/`: JSON release mẫu, response lỗi/thay đổi schema.
- Không dùng secret thật; token mẫu dạng `FAKE_TOKEN_xxx`.

## 3. Môi trường

- Windows 10/11 x64; ổ hệ thống + ổ dữ liệu giả lập (có project dir, node_modules, venv, junction).
- Test chạy non-admin; có 1 case riêng cho elevation deny path.
- DB temp mỗi test; migration chạy từ `0001` để kiểm tra schema sạch.

## 4. Exit criteria cho mỗi milestone

| Milestone | Bắt buộc trước khi merge |
|---|---|
| M1 | Migration test sạch, IPC round-trip, shell chạy được |
| M2 | Dedup test, confidence band test, cancel/resume test, no-data-loss test |
| M3 | Capability gating, CLI timeout/cancel, manifest reject fixtures |
| M4 | Install + checksum + staging test, backup policy per installation |
| M5 | State machine transition test, backup-fail blocks update, rollback test |
| M6 | Import preview/validation, ArtCraft no-duplicate, DBX identity test |
| M7 | E2E journey, security suite, performance baseline, installer + portable smoke |

## 5. Coverage target (định hướng)

- Domain logic: ≥ 80% lines.
- Provider/CLI boundary: 100% negative path.
- E2E: J1, J2, J4, J6 bắt buộc; J3/J5/J7/J8 nếu fixture sẵn.

## 6. Bug & regression

- Mọi bug phải có `TC-*` mới trước khi fix; link AC bị vi phạm.
- Flaky test được tag `#[ignore]` tạm thời kèm issue, không xóa vĩnh viễn.
