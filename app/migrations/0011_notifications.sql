-- Thông báo có bản cập nhật (Hub và app): mỗi (sản phẩm, phiên bản) một dòng, để nhớ đã đọc hay chưa.
CREATE TABLE notifications (
    product_id   TEXT NOT NULL,
    version      TEXT NOT NULL,
    display_name TEXT NOT NULL,
    from_version TEXT,             -- bản đã cài lúc thấy bản mới
    created_at   INTEGER NOT NULL,
    read_at      INTEGER,          -- NULL: chưa đọc
    PRIMARY KEY (product_id, version)
);
