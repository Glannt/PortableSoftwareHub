# User Stories

## Scanner & Inventory (P0/P1)

| ID | Story | Priority |
|---|---|---|
| US-601 | Chạy Quick Scan để thu thập inventory | P0 |
| US-602 | Chạy Deep Scan theo ổ đĩa | P0 |
| US-603 | Tiếp tục scan sau khi bị gián đoạn | P1 |
| US-604 | Cấu hình exclusion directories | P0 |
| US-605 | Xem confidence của nhận diện | P0 |

## Adoption (P0)

| ID | Story | Priority |
|---|---|---|
| US-606 | Adopt ứng dụng bên ngoài | P0 |
| US-607 | Chỉ Adopt các capability được hỗ trợ | P0 |
| US-608 | Theo dõi nguồn quản lý hiện tại | P0 |

## Usage analytics (P1)

| ID | Story | Priority |
|---|---|---|
| US-701 | Xem usage ranking | P1 |
| US-702 | Bật/tắt personal usage tracking | P1 |
| US-703 | Xóa usage history | P1 |
| US-704 | Xem global popularity | P1 |

## Backup & Export (P0/P1)

| ID | Story | Priority |
|---|---|---|
| US-801 | Cấu hình backup policy từng ứng dụng | P0 |
| US-802 | Export environment JSON | P1 |
| US-803 | Import environment JSON | P1 |
| US-804 | Preview trước khi import | P1 |

## Integrations (P1)

| ID | Story | Priority |
|---|---|---|
| US-901 | Tích hợp ArtCraft launcher | P1 |
| US-902 | Nhận diện 17 Craft Apps | P1 |
| US-903 | Nhận diện DBX installation | P1 |
| US-904 | Resolve DBX release metadata | P1 |

## Định dạng story (khi breakdown thành task)

```
Với tư cách là <persona>, tôi muốn <hành vi> để <giá trị>.
Acceptance: link AC-xx + test id TC-xx.
Out of scope: các capability không được provider khai báo.
```
