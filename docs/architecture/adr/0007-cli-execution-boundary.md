# ADR-0007 — CLI execution: allowlist, args array, timeout, audit

- Status: Accepted
- Date: 2026-11-30

## Context

Hub cần gọi WinGet/Scoop/Chocolatey/7z/launcher. Remote manifest nếu truyền được shell string sẽ trở thành vector thực thi lệnh tùy ý. CLI cũng có thể treo hoặc yêu cầu quyền cao (D09, INV-17).

## Decision

Process Execution Service riêng: `executable: PathBuf` + `args: Vec<String>` (không shell string), executable allowlist, timeout, cancellation, capture stdout/stderr có giới hạn, ghi audit, không mặc định elevate (elevation confirm riêng). Manifest chỉ chứa operation + placeholder được phép.

## Consequences

- Mọi provider CLI đi qua một boundary dễ test; dễ deny malicious manifest.
- Một số workflow phức tạp phải mô tả bằng nhiều operation thay vì một script — chấp nhận được.

## Alternatives

- `cmd /c <remote string>`: đơn giản nhưng không an toàn, bị AC-14/DoD từ chối.
- Cho phép PowerShell script trong manifest: vi phạm trust model.
