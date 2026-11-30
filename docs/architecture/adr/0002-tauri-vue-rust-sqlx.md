# ADR-0002 — Stack Tauri 2 + Vue 3 + Rust + SQLx

- Status: Accepted
- Date: 2026-11-30

## Context

Cần desktop shell nhẹ, bảo mật IPC tốt, core logic xử lý filesystem/PE/CLI đồng thời, và persistence có quan hệ + transaction update.

## Decision

- Desktop: Tauri 2; UI: Vue 3 + TypeScript + Pinia + Tailwind + shadcn-vue.
- Core: Rust + Tokio; persistence: SQLite + SQLx (không ORM nặng); Serde; reqwest; zip + 7z; tracing.
- Test: Vitest + cargo test; E2E Playwright; CI GitHub Actions.

## Consequences

- Một codebase build được cả installer lẫn portable build (D10).
- SQLx compile-time query giúp phát hiện sai schema sớm; cần `sqlx-data.json` cho offline CI.
- Rust learning curve cho logic scanner/CLI; bù lại concurrency và an toàn bộ nhớ.

## Alternatives

- Electron + Node: bundle lớn, IPC kém kiểm soát hơn cho filesystem/CLI nhạy cảm.
- ORM (Diesel/Prisma qua IPC): che transaction update, khó kiểm soát migration thủ công.

## References

`ARCHITECTURE.md` §1/§7, `DATABASE-DESIGN.md` §1.
