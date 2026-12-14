-- CR-020: phiên đăng nhập Worker và danh mục sản phẩm đã kiểm chữ ký (ADR-0010).
CREATE TABLE portal_session (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    ticket      TEXT NOT NULL,
    account_id  TEXT NOT NULL,
    received_at TEXT NOT NULL
);

CREATE TABLE portal_catalog (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    json       TEXT NOT NULL,
    fetched_at TEXT NOT NULL
);
