# Architecture Decision Records

| ADR | Title | Status |
|---|---|---|
| [0001](0001-three-bounded-contexts.md) | Chia domain thành 3 bounded contexts | Accepted |
| [0002](0002-tauri-vue-rust-sqlx.md) | Stack Tauri 2 + Vue 3 + Rust + SQLx | Accepted |
| [0003](0003-capability-based-providers.md) | Provider capability-based, không monolithic trait | Accepted |
| [0004](0004-adoption-explicit-consent.md) | Adopt là nghiệp vụ có xác nhận và cấp capability riêng | Accepted |
| [0005](0005-local-first-privacy.md) | Local-first, usage opt-in, không telemetry | Accepted |
| [0006](0006-multi-stage-scanning.md) | Multi-stage scan + confidence + reconciliation | Accepted |
| [0007](0007-cli-execution-boundary.md) | CLI execution: allowlist, args array, timeout, audit | Accepted |
| [0008](0008-installation-identity.md) | Installation identity là application + normalized path | Accepted |
| [0010](0010-portal-worker-https.md) | PSH gọi HTTPS tới Worker cấp phép và tải tài liệu ký | Accepted |
| [0011](0011-slint-ui.md) | Chuyển giao diện từ Tauri + Vue sang Slint | Proposed |
| [0012](0012-hub-self-update.md) | Hub tự cập nhật qua danh mục ký | Accepted |
| [0013](0013-tray-and-process-lifetime.md) | Icon khay, hỏi khi đóng, một Hub mỗi phiên | Accepted |
| [0014](0014-move-storage-folders.md) | Chuyển thư mục lưu trữ, junction ở chỗ cũ của Ứng dụng | Accepted |

Quy ước: mỗi ADR ghi Context → Decision → Consequences → Alternatives. ADR mới chỉ được tạo khi quyết định khó đảo ngược; thông số cấu hình (O01–O10) không cần ADR.
