-- Lưu số file THỰC tế đếm được trên từng volume của mỗi lần scan.
-- Trước đây report gán toàn bộ files_seen vào volume đầu tiên nên C: bị gắn
-- nhầm số file của D:. Column này giúp mở lại session vẫn hiện đúng.
ALTER TABLE scan_sessions ADD COLUMN per_drive_json TEXT NOT NULL DEFAULT '{}';
