# Security & Privacy

## 1. Trust model

| Thành phần | Trust level mặc định | Hành vi |
|---|---|---|
| Builtin provider (WinGet, Scoop, GitHub, ArtCraft, DBX) | official/trusted | Vẫn capability-check + verify asset |
| Custom repository HTTPS | untrusted | User confirm trước khi enable; Không chạy script |
| Remote manifest | untrusted | Validate schema, allowlist args, no shell |
| Local file/PE metadata | low | Chỉ đọc metadata, confidence scoring |
| Process/CLI | allowlist only | Timeout + cancel + audit + no default elevation |

## 2. Threat model (STRIDE-lite)

| Threat | Ví dụ | Mitigation |
|---|---|---|
| Spoofing | Repository giả danh provider chính thức | Trust level, source URL pin, signature status, audit |
| Tampering | Manifest chèn lệnh độc hại | Schema validation, args array, placeholder allowlist, no shell (INV-17) |
| Repudiation | Update thay đổi file không log | Append-only `audit_events` cho mọi transition/CLI |
| Information disclosure | Export lộ token/password | Secret scrub + schema validate, reject secret fields (INV-15) |
| Denial of service | Scan quét vòng lặp junction / repo trả file cực lớn | Junction policy, concurrency limit, capture cap, timeout |
| Elevation of privilege | Installer yêu cầu admin | `requiresElevation` phải khai báo + confirm riêng; mặc định false |

## 3. Rủi ro kỹ thuật đã xác định

| Risk | Impact | Mitigation |
|---|---|---|
| Scanner nhận nhầm EXE | High | Confidence, user verification, mapping edit |
| App tự cập nhật ngoài Hub | High | Rescan + reconciliation version |
| Provider API thay đổi | Medium | Adapter versioning + capability degrade |
| Installer không rollback được | High | Capability declaration, không hứa rollback |
| User data ngoài thư mục cài | High | Adapter xác định scope; không backup bừa |
| CLI package manager lỗi | High | Timeout, log, retry policy, cancel |
| Usage tracking sai | Medium | Opt-in, transparent metrics, chỉ foreground/active |
| Repository độc hại | High | Trust policy, verify, no arbitrary scripts |

## 4. Privacy (usage analytics)

- Usage tracking **opt-in**, mặc định tắt (O05). Có trang giải thích dữ liệu thu thập.
- Chỉ lưu metadata tối thiểu: `launch_count`, `last_used`, `active_duration_ms`, frequency/trend.
- Không thu thập nội dung file, phím bấm, nội dung cửa sổ; **không gửi lên mạng**.
- App chạy nền không tính là active time; Windows foreground source chỉ dùng khi có quyền + đồng ý.
- Có thể xóa toàn bộ usage history (US-703); xóa ghi audit.
- Personal Usage và Global Popularity là hai dữ liệu độc lập; không dùng popularity để đề xuất gỡ app (INV-10/11).

## 5. Secret handling

- Không lưu token/password trong SQLite plaintext; nếu bắt buộc thì dùng Windows Credential Manager (P1).
- Export profile luôn đi qua sanitizer: remove field khớp `token|secret|password|apiKey|connectionString`.
- Log dùng `tracing` với filter; không log stdout có thể chứa secret đầy đủ (capture có giới hạn + redact).

## 6. Elevation & process boundary

Xem chi tiết [`PROVIDER-ARCHITECTURE.md` §6](PROVIDER-ARCHITECTURE.md). Tóm tắt: `executable + args array`, allowlist, timeout, cancellation, audit, không shell string, không remote arbitrary command, không mặc định elevated.

## 7. Security tests bắt buộc (M7)

- Malicious manifest fixtures: `shell`, `cmd /c`, path traversal, placeholder lạ, HTTP (không HTTPS) → reject.
- CLI timeout/cancel/kill child process; stdout/stderr cap.
- Export scrub test với token/password mẫu.
- Audit append-only trigger test.
- Elevation deny path test.
- Permission-denied scan path test (không crash, classify lỗi đúng).
