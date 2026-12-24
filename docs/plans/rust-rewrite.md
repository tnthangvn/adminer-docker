# Viết lại bằng Rust: một file cài, không cần Docker

Trạng thái: **đã duyệt 2026-12-24** (cả 4 mục ở "Đã chốt"). Run 1a, 1b xong 2026-12-24; các run còn lại đang làm.

## Mục tiêu

- Sang máy khác: tải một file, chạy, dùng được. Không Docker, PHP, Node hay `ssh` cài sẵn.
- Giao diện theo [System Design](https://claude.ai/artifact/S77cKtLQVe9T3tYbe7oWmU).
- Mỗi màn có bản desktop, tablet (700–1099 px) và mobile (dưới 700 px), đã vẽ ở hai khung Tablet và Mobile trong design. Run nào làm màn nào thì làm luôn cả ba cỡ.
- Bản PHP trong `src/` vẫn chạy tới khi bản Rust thay được, rồi mới xoá.

## Đã đo thử (2026-12-24, bản nháp ngoài repo)

Một file gồm web server, giao diện nhúng, driver PostgreSQL, MySQL, SQLite, Redis và SSH, build trên Linux x64.

| | Bản nháp Rust | Bản Docker hiện tại |
|---|---|---|
| Dung lượng | 8,8 MB | image 73 MB |
| RAM khi rảnh | khoảng 10 MB | khoảng 31 MB |
| Khởi động | 1 ms | không đo |

- Đã nối thật tới PostgreSQL 18 và Redis 7; SQLite chạy; SSH đi tới bước kiểm tra host key. MySQL mới chỉ biên dịch.
- Bản build static (9,1 MB) không cần thư viện hệ thống nào; đã chạy trên Debian 12 và Ubuntu 22.04 sạch. Đề xuất dùng bản này cho Linux.
- Dung lượng và RAM sẽ tăng khi có đủ chức năng.
- Viết lại **không** làm truy vấn nhanh hơn: 80–90 % thời gian mỗi trang nằm ở PostgreSQL. Phần nhanh lên đến từ việc sửa hai truy vấn chậm (khoá ngoại qua `information_schema`, `pg_table_size` ở mỗi trang), làm luôn trong bản mới.

## Cấu trúc

`quick-edit-nbl` viết bằng Next.js, không có Rust, nên chỉ lấy cách tổ chức. Phần build và phát hành Rust lấy từ `clipsync-rs` (một file static, Makefile, CI) và `quickshot` (build Windows trên GitHub).

```
Cargo.toml                 workspace, khoá phiên bản thư viện dùng chung
rust-toolchain.toml  .nvmrc
Makefile  setup.sh         make help, make setup, make dev, make check, make build
crates/
  core/                    kiểu dữ liệu chung, trait Driver, mã lỗi; không phụ thuộc web hay DB
  drivers/                 postgres, redis, mysql, sqlite; mỗi DB một module + một cờ feature
  tunnel/                  SSH: ~/.ssh/config, known_hosts, agent, giữ và mở lại tunnel
  store/                   private key, profile đã mã hoá, cài đặt
  server/src/
    engine/                dựng router, OpenAPI, đổi lỗi ra JSON, chặn truy cập lạ
    containers/            mỗi chức năng một thư mục
      connection/  browse/  schema/  query/  transfer/  setting/
        routes.rs          request, response, khai báo API
        actions/           mỗi use case một file, một hàm run
        tasks/             việc nhỏ dùng lại giữa các action
        errors.rs  tests.rs
  app/                     file chạy: đọc tham số, mở trình duyệt, nhúng ui/dist
ui/                        React + Vite
  src/ui/                  primitives → molecules → organisms → templates
  src/pages/
  src/client/api/generated/   hook và type sinh từ docs/api.json, không sửa tay
  src/client/{hooks,stores,providers}/
  messages/{en,vi}/        mọi chữ trên màn hình
docs/api.json              OpenAPI do server sinh ra
packaging/                 script cài, gói cho từng hệ điều hành
.github/workflows/         ci.yml, release.yml
src/  theme/  Dockerfile   bản PHP, giữ tới run 8
```

Chiều phụ thuộc: `app → server → (drivers, tunnel, store) → core`. Driver không biết HTTP; giao diện chỉ gọi API.

`Driver` có nhóm lệnh chung (kết nối, liệt kê, đọc dữ liệu, chạy lệnh) và khai báo khả năng (khoá ngoại, enum, sửa cấu trúc, export). Màn nào DB không hỗ trợ thì ẩn, để Redis không phải giả làm SQL.

### Lấy gì từ quick-edit-nbl

| Phần | Lấy | Đổi cho hợp Rust |
|---|---|---|
| Chia module (Porto) | route → action → task; mỗi chức năng một thư mục | bỏ lớp cha và bỏ Controller, Transformer riêng; Rust dùng hàm và kiểu dữ liệu |
| API | server sinh `docs/api.json`, Orval sinh client; CI chặn khi lệch | `utoipa` thay `zod-openapi` |
| Lỗi | trả mã `DOMAIN.REASON`, giao diện tự dịch | enum lỗi trong `core` |
| Giao diện | Atomic Design, Tailwind v4, shadcn, TanStack Query, zustand, next-themes | Vite thay Next.js vì không cần server Node; `react-i18next` thay `next-intl` |
| Mật khẩu | AES-256-GCM, dạng `enc:v1:…`, `master.key` quyền `0600`, API riêng cho nút Hiện | mã hoá cả profile, không chỉ mật khẩu |
| Lệnh dev | `make` và `setup.sh`; pre-commit chạy đúng bộ kiểm tra của CI | thêm `cargo fmt`, `clippy`, `cargo test` |

Không lấy: `DATA_DRIVER` (app chỉ lưu ở máy đang chạy), lưu dữ liệu ngay trong thư mục chạy lệnh (app này mỗi máy một bộ profile), phát hành qua npm.

Node chỉ cần khi phát triển và build. Máy cài app không cần Node.

### Dữ liệu trên máy

| Thứ | Chỗ lưu |
|---|---|
| Private key | tự tạo ở lần chạy đầu, một key cho mỗi máy, file riêng quyền `0600` trong thư mục cấu hình (Linux: `~/.config/adminer-instrument/`) |
| Profile: mọi thứ người dùng nhập (server, user, mật khẩu database, SSH, passphrase) | cùng thư mục, mã hoá toàn bộ bằng private key |
| Theme, ngôn ngữ | cùng thư mục, không mã hoá |
| `~/.ssh` | đọc tại chỗ, không sao chép |

Luật lưu và hiện:

- Chỉ lưu ở máy đang chạy, không gửi đi đâu, không nằm trong repo.
- Mở form thì giải mã và điền lại đủ giá trị đã lưu. Mật khẩu hiện dạng chấm; bấm Show thì server mới giải mã và gửi mật khẩu ra (`POST …/reveal`, không cache).
- Bỏ chọn "Save passwords" thì profile không giữ mật khẩu nào và hỏi lại khi đăng nhập.
- Mã hoá AES-256-GCM, có kiểm tra toàn vẹn: file bị sửa hoặc sai key thì báo lỗi, không đọc ra dữ liệu sai.
- Mất key thì không giải mã lại được, phải nhập lại. Sang máy khác thì nhập mới, hoặc tự chép cả key lẫn file profile.

### An toàn

- Private key chặn được trường hợp file profile bị lộ một mình (backup, chép nhầm, commit nhầm). Nó không chặn được người đã vào được tài khoản hệ điều hành đó, vì key nằm cùng máy.
- API thường chỉ báo mật khẩu đã lưu hay chưa. Chỉ API của nút Show trả mật khẩu, cho phiên có mã truy cập. Không ghi mật khẩu vào log.
- Mã truy cập nằm sau dấu `#` của link và gửi bằng header, không dùng cookie, vì cookie của `127.0.0.1` lộ cho app khác trên cùng máy.
- Mặc định chỉ nghe ở `127.0.0.1`. Muốn mở ra mạng phải bật bằng tham số và bắt buộc đặt mật khẩu truy cập.
- Mỗi lần chạy có mã truy cập riêng; kiểm tra `Host` và `Origin` để trang web khác không gọi lén vào API.
- Host key SSH lạ phải hỏi người dùng, không tự tin như bản hiện tại.

## Chia run

| Run | Kết quả dùng được | Ghi chú |
|---|---|---|
| 1a | Khung source: workspace, giao diện nhúng, API mẫu sinh client, Makefile, CI | `make setup`, `make dev`, `make check` chạy được; ra một file static |
| 1b | Tải về, chạy, nối PostgreSQL, xem danh sách bảng | có luôn build phát hành cho các hệ điều hành đã chọn |
| 2 | SSH, profile, tự nối lại khi mất phiên | đọc `~/.ssh/config` gồm `Include`, `ProxyJump` |
| 3 | Xem, lọc, sắp xếp, thêm, sửa, xoá dữ liệu | cần vẽ màn sửa dòng |
| 4 | Schema canvas và Structure | lấy thuật toán đi dây từ prototype |
| 5 | SQL, import, export | giữ các sửa lỗi export PostgreSQL đang có; cần vẽ Import, Export |
| 6 | Redis | |
| 7 | MySQL, SQLite, sửa cấu trúc bảng | cần vẽ màn alter table |
| 8 | Gỡ bản PHP và Docker | chỉ khi run 1–7 đã thay đủ |

Mỗi run chạy qua `/lead`. Kiểm thử driver dùng database tạm trong Docker trên máy dev; máy người dùng không cần.

## Đã chốt

| # | Câu hỏi | Đề xuất | Cách khác |
|---|---|---|---|
| 1 | Dạng ứng dụng | file chạy tự mở trình duyệt; chạy được cả trên server không màn hình, và mở được từ điện thoại khi bật truy cập qua mạng | cửa sổ desktop riêng (Tauri): giống app hơn, nặng việc đóng gói hơn |
| 2 | Hệ điều hành ở run 1 | Linux x64, Windows x64, macOS arm64 | chỉ hệ đang dùng |
| 3 | Database | PostgreSQL → Redis → MySQL, SQLite | thêm MongoDB: bản hiện tại có, đề xuất chưa làm |
| 4 | Giao diện | React + Vite, cùng bộ thư viện với `quick-edit-nbl` | giữ TypeScript thuần: nhẹ hơn, phải tự viết nhiều hơn |

Đã chốt 2026-12-24: dữ liệu chỉ lưu ở máy đang chạy; một private key mã hoá toàn bộ thông tin đã nhập; khi hiển thị thì giải mã.

## Rủi ro

- **Chưa thử build cho Windows và macOS.** Run 1 kiểm tra bằng máy build của GitHub.
- **Cảnh báo khi cài:** Windows và macOS cảnh báo file không ký. Chứng chỉ ký là khoản mua riêng, chưa tính.
- **Chức năng ít dùng của Adminer** (trigger, routine, user, event, driver lạ) không nằm trong 8 run. Cần thì thêm run.
- **Giấy phép:** chép lại câu SQL từ Adminer thì phải giữ `NOTICE`.
