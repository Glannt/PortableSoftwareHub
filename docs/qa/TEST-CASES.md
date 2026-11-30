# Test Cases (rút gọn)

Mapping: `TC-*` → `US-*` → `AC-*`. Bảng dưới là khung; khi implement M1–M7, mỗi dòng được tách thành test cụ thể trong code.

## Scanner & Inventory

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-SCAN-001 | Quick Scan với registry/AppX/WinGet/Scoop fixtures | Không traverse toàn ổ; inventory có confidence | US-601, AC-10 |
| TC-SCAN-002 | Deep Scan trên ổ có `node_modules`, `.venv`, `target` | Bỏ qua exclusions, không bỏ cả ổ | US-602/604, AC-10 |
| TC-SCAN-003 | Cancel giữa chừng rồi resume | Checkpoint hợp lệ, không duplicate | US-603, AC-10 |
| TC-SCAN-004 | Đổi exclusions rồi resume | Checkpoint invalidate, scan lại từ đầu stage | AC-10 |
| TC-SCAN-005 | Hai installation cùng app, khác path | Giữ cả hai (INV-01) | AC-03, ADR-0008 |
| TC-SCAN-006 | Finding low confidence | Unknown, không auto-adopt | US-605, AC-11 |
| TC-SCAN-007 | Medium conflict | `needs_review`, user sửa mapping được | US-605, AC-11 |
| TC-SCAN-008 | Scan fail giữa transaction | Inventory cũ còn nguyên | AC-10, INV-18 |
| TC-SCAN-009 | Junction loop | Không lặp vô hạn, classify Unsupported | AC-10 |

## Adoption

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-ADP-001 | Adopt app có provider update | Wizard hiển thị capability, consent | US-606/607, AC-12 |
| TC-ADP-002 | Adopt app không adapter update | `unsupported`/`manual`, nút Update ẩn | US-607, AC-12 |
| TC-ADP-003 | Adopt external app | Không move/uninstall/thay updater | AC-12, INV-05 |
| TC-ADP-004 | Revoke Managed → Unmanaged | Application vẫn tồn tại | AC-12 |
| TC-ADP-005 | Low confidence attempt adopt | Bị từ chối | AC-11/12 |

## Provider & CLI

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-PROV-001 | Provider trả lỗi HTTP | Hub không crash, event `provider://error` | AC-14 |
| TC-PROV-002 | Provider không khai báo update | Action update không hiển thị | AC-14 |
| TC-PROV-003 | Manifest có `shell: "cmd /c ..."` | Reject, audit denied | AC-14, ADR-0007 |
| TC-PROV-004 | CLI timeout + cancel | Child process bị kill, job failed, log cap | AC-14 |
| TC-PROV-005 | Executable ngoài allowlist | Deny trước khi spawn | AC-14 |
| TC-PROV-006 | Elevation request bị từ chối | Hủy operation, không chạy | AC-14, O10 |

## Update & Backup

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-UPD-001 | Version resolver fixture | Unknown ≠ Update Available | AC-04 |
| TC-UPD-002 | Update có xác nhận user | Job chỉ chạy sau confirm | AC-08 |
| TC-UPD-003 | Checksum sai | Staging xóa, bản cũ giữ nguyên | AC-09 |
| TC-UPD-004 | Backup required fail | Không sang staging | AC-15 |
| TC-UPD-005 | Rollback support true/false | Đúng state `rolled_back` hoặc `failed` | AC-09/15 |
| TC-UPD-006 | Xóa backup đang dùng | Bị chặn | AC-15 |
| TC-UPD-007 | Restore có preview + confirm | Không ghi đè trước confirm | AC-15 |
| TC-UPD-008 | App tự update ngoài Hub | Rescan reconciliation version | Risk R2 |

## Storage, Export/Import

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-STO-001 | Đổi Apps/Downloads/Cache/Backups roots | Config lưu, path validate | AC-09 |
| TC-STO-002 | Path `..` traversal | Reject `E-STO-001` | SEC |
| TC-EXP-001 | Export profile có token mẫu | Token bị scrub | AC-16, INV-15 |
| TC-EXP-002 | Import sai schemaVersion | Reject, không apply | AC-16 |
| TC-EXP-003 | Import preview app thiếu | Hiển thị missing/conflict, không tự cài | US-804, AC-16 |

## Analytics & integrations

| ID | Case | Expected | Map |
|---|---|---|---|
| TC-USG-001 | Tracking tắt | Không ghi usage_sessions | US-702, AC-13 |
| TC-USG-002 | App background | Không tính active duration | AC-13 |
| TC-USG-003 | Clear history | Usage tables sạch, audit ghi | US-703, AC-13 |
| TC-ART-001 | Launcher + 17 app | Không duplicate installation | US-902, AC-17 |
| TC-ART-002 | Chỉ mở launcher, chưa verify | Không báo update success | AC-17 |
| TC-DBX-001 | DBX identity | Không nhầm database engine | US-903, AC-18 |
| TC-DBX-002 | Không rõ user data | Không migration/backup đầy đủ | AC-18 |

## E2E (Playwright)

| ID | Journey | Expected |
|---|---|---|
| TC-E2E-001 | J1 Quick Scan | Inventory hiển thị sau first-run |
| TC-E2E-002 | J2 Adopt | Wizard → Managed capability hiển thị |
| TC-E2E-003 | J4 Update | Confirm → progress → completed/history |
| TC-E2E-004 | J6 Export/Import | Preview, không tự cài |
