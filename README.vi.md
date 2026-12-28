# Adminer Instrument

[English](README.md) | Tiếng Việt

Ứng dụng quản lý database chạy ngay trên máy của bạn. Cả ứng dụng là một file, giao diện nằm sẵn bên trong: tải về, chạy, rồi dùng trong cửa sổ riêng hoặc trong trình duyệt. Dùng được với PostgreSQL, MySQL, MariaDB, SQLite và Redis. Nối thẳng hoặc qua SSH đều được. Không cần Docker, Node.js hay chương trình `ssh`.

![Xem dữ liệu của một bảng](docs/images/data.png)

Với PostgreSQL, MySQL, MariaDB và SQLite, bạn có thể:

- xem, lọc và sửa dữ liệu,
- tạo bảng và sửa cấu trúc bảng,
- xem quan hệ giữa các bảng trên sơ đồ: mỗi quan hệ một màu, trỏ vào đường nối để dò theo, bấm vào bảng để chỉ xem các bảng liên quan tới nó,
- chạy SQL, có chọn database hay không đều được (với SQLite thì luôn chạy trong file đang mở),
- import và export,
- tạo và xoá database (trừ SQLite).

Với Redis, bạn có thể xem và sửa key, đặt thời hạn và chạy lệnh.

## Cài đặt

Có bản cho Linux x64 và arm64, macOS chạy chip Apple, và Windows x64. File cho Linux nặng khoảng 15 MB, không cần thư viện nào của hệ thống, lúc rảnh dùng khoảng 11 MB RAM.

Bản phát hành được build trên máy Linux x64, nên từ 1.4.0 chỉ có file cho Linux x64. Trên các hệ khác, hãy cài [bản 1.3.0](#nâng-cấp).

### Linux và macOS

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh
```

Máy không có `curl` thì dùng `wget`:

```sh
wget -qO- https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh
```

Script tải bản mới nhất, kiểm tra checksum SHA-256 rồi đặt ứng dụng vào `~/.local/bin/adminer-instrument`. Script không cần `sudo` và không sửa cấu hình shell của bạn. Nếu `~/.local/bin` chưa có trong `PATH`, script sẽ chỉ dòng cần thêm.

Trên Linux, script còn thêm **Adminer Instrument** vào menu ứng dụng. macOS chưa có biểu tượng: hãy [chạy ứng dụng trong terminal](#chạy).

### Windows

Trong PowerShell:

```powershell
irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1 | iex
```

Ứng dụng được đặt vào `%LOCALAPPDATA%\Programs\adminer-instrument\adminer-instrument.exe`. Script còn thêm **Adminer Instrument** vào menu Start. Không cần quyền quản trị.

### Cài bằng tay

Vào [trang phát hành](https://github.com/tnthangvn/adminer-docker/releases/latest), tải file cho máy của bạn và file `SHA256SUMS.txt`. Để hai file chung một thư mục rồi mở terminal ở đó.

| Hệ điều hành | File |
| --- | --- |
| Linux x64 | `adminer-instrument-linux-x86_64` |
| Linux arm64 | `adminer-instrument-linux-aarch64` |
| macOS, chip Apple | `adminer-instrument-macos-aarch64` |
| Windows x64 | `adminer-instrument-windows-x86_64.exe` |

Linux (máy arm64 thì thay bằng tên file tương ứng):

```sh
sha256sum --check --ignore-missing SHA256SUMS.txt
chmod +x adminer-instrument-linux-x86_64
mkdir -p ~/.local/bin
mv -f adminer-instrument-linux-x86_64 ~/.local/bin/adminer-instrument
```

macOS:

```sh
shasum -a 256 --check --ignore-missing SHA256SUMS.txt
chmod +x adminer-instrument-macos-aarch64
mkdir -p ~/.local/bin
mv -f adminer-instrument-macos-aarch64 ~/.local/bin/adminer-instrument
```

Chỉ làm tiếp khi lệnh đầu tiên trả lời `OK`.

Windows: so kết quả của lệnh này với dòng tương ứng trong `SHA256SUMS.txt`, không phân biệt hoa thường. Giống nhau thì mở file. Bạn để file ở thư mục nào cũng được.

```powershell
(Get-FileHash adminer-instrument-windows-x86_64.exe).Hash
```

Cài bằng tay thì không có biểu tượng trong menu.

### Cảnh báo file không ký

Các file chưa được ký bằng chứng chỉ trả phí, nên hệ điều hành có thể cảnh báo khi bạn tải bằng trình duyệt. Hãy kiểm tra checksum trước, sau đó:

- **Windows:** trong cửa sổ SmartScreen màu xanh, chọn **More info** rồi **Run anyway**.
- **macOS:** xoá dấu "tải từ mạng" rồi mở lại ứng dụng:

  ```sh
  xattr -d com.apple.quarantine ~/.local/bin/adminer-instrument
  ```

## Nâng cấp

Chạy lại lệnh cài. Các profile đã lưu vẫn còn.

Nếu ứng dụng đang chạy, script chuyển nó sang phiên bản mới. Ứng dụng làm xong việc đang làm trước, ví dụ một lần import. Sau đó nó chạy lại với cùng các tuỳ chọn, cùng port và cùng đường link, nên cửa sổ đang mở vẫn dùng được. Nếu việc đó lâu thì script không chờ: ứng dụng tự chuyển khi làm xong. Riêng [dịch vụ](#chạy-như-dịch-vụ-trên-linux) có giới hạn: 90 giây để làm xong việc.

Phiên bản 1.3.0 trở về trước chưa làm được như vậy. Script tắt ứng dụng cũ và chạy phiên bản mới mà không có các tuỳ chọn bạn đã đặt, ví dụ `--port`. Nếu có dùng tuỳ chọn, hãy [tắt ứng dụng](#chạy) rồi chạy lại kèm các tuỳ chọn đó. [Dịch vụ](#chạy-như-dịch-vụ-trên-linux) thì vẫn giữ tuỳ chọn.

Nếu bạn cài bằng tay thì tải file mới, làm lại các bước đó, rồi chạy:

```sh
adminer-instrument restart
```

Trên Windows, hãy tắt ứng dụng trước khi thay file, rồi mở lại.

Muốn cài một phiên bản cụ thể, trên Linux và macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh -s -- --version 1.4.0
```

Trên Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1))) -Version 1.3.0
```

## Gỡ cài đặt

Các lệnh dưới đây tắt ứng dụng, gỡ ứng dụng cùng biểu tượng, và **giữ lại** profile đã lưu.

Linux và macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.sh | sh -s -- --uninstall
```

Windows:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/tnthangvn/adminer-docker/main/packaging/install.ps1))) -Uninstall
```

Muốn **xoá** cả profile đã lưu, khoá của chúng và thư mục `window`, thêm `--purge` sau `--uninstall` (Windows: `-Purge` sau `-Uninstall`). Script sẽ hỏi lại trước, vì xoá rồi thì không lấy lại được.

Gỡ bằng tay: [tắt ứng dụng](#chạy) rồi xoá file của nó (`rm ~/.local/bin/adminer-instrument`). Nếu cài bằng script trên Linux thì xoá thêm `~/.local/share/applications/adminer-instrument.desktop` và `~/.local/share/icons/hicolor/scalable/apps/adminer-instrument.svg`. Muốn xoá cả profile thì xoá [thư mục chứa dữ liệu](#dữ-liệu-được-lưu-ở-đâu).

## Chạy

Mở **Adminer Instrument** từ menu:

- **Linux:** ứng dụng mở ra, không cần terminal. Muốn tắt, bấm chuột phải vào biểu tượng rồi chọn **Thoát**, hoặc chạy `adminer-instrument quit`.
- **Windows:** ứng dụng mở ra kèm một cửa sổ console. Đóng cửa sổ console đó để tắt ứng dụng.

Hoặc chạy trong terminal, dùng được cả trên macOS:

```sh
adminer-instrument
```

Ứng dụng mở ra và in đường link ra terminal. Giữ terminal mở khi đang dùng. Bấm Ctrl+C để tắt.

### Cửa sổ của ứng dụng

Máy có Chrome, Chromium, Edge, Brave hoặc Vivaldi thì ứng dụng mở trong một cửa sổ riêng, không có tab và thanh địa chỉ. Cửa sổ đó là một trình duyệt tách riêng: hồ sơ của nó nằm trong thư mục `window` cạnh các kết nối đã lưu, không có extension, đồng bộ, cookie hay lịch sử của bạn, và đóng trình duyệt đang dùng không làm nó đóng theo. Ứng dụng tìm theo đúng thứ tự trên, riêng Windows thì Edge xếp cuối.

Không có trình duyệt nào trong số đó thì ứng dụng mở trong trình duyệt mặc định. Máy chỉ có Firefox hoặc Safari, trình duyệt cài bằng snap hoặc flatpak (không dùng được thư mục ẩn như thư mục này), hay Linux không có màn hình cũng vậy. Muốn dùng trình duyệt thường ngày thì mở đường link được in ra terminal.

Nếu ứng dụng đang chạy sẵn, kể cả [như dịch vụ](#chạy-như-dịch-vụ-trên-linux), thì biểu tượng và lệnh `adminer-instrument` không kèm tuỳ chọn sẽ mở ứng dụng đó, không chạy thêm cái thứ hai. Nếu file của nó đã được thay bằng phiên bản khác thì nó chạy lại trước để dùng phiên bản đó. Kèm bất kỳ tuỳ chọn nào để chạy ứng dụng, ví dụ `--port`, thì một ứng dụng mới được chạy.

Đường link có mã truy cập, mỗi lần bạn mở ứng dụng là một mã mới. Đừng gửi link này cho người khác.

| Tuỳ chọn | Tác dụng |
| --- | --- |
| `quit` | Tắt ứng dụng đang chạy |
| `restart` | Chạy lại ứng dụng đang chạy để dùng phiên bản mới. Giữ nguyên tuỳ chọn, port và đường link |
| `--port 8000` | Dùng port này. Không đặt thì dùng 7432, nếu 7432 đang bận thì dùng một port trống |
| `--no-open` | Không mở trình duyệt, chỉ in đường link |
| `--listen 0.0.0.0` | Cho [máy khác](#dùng-từ-máy-khác) mở ứng dụng. Không đặt thì dùng 127.0.0.1 |
| `--host-name db.example.com` | Chấp nhận tên này trong địa chỉ, dùng khi có reverse proxy. Có thể đặt nhiều lần |
| `--password-file đường-dẫn` | Đọc mật khẩu truy cập từ file này |
| `--sqlite-folder đường-dẫn` | Cho mở file SQLite trong thư mục này khi máy khác mở được ứng dụng. Có thể đặt nhiều lần |
| `--version` | Xem phiên bản |
| `--help` | Xem mọi tuỳ chọn |

## Dữ liệu được lưu ở đâu

Các profile đã lưu chỉ nằm trên máy đang chạy ứng dụng.

| Hệ điều hành | Thư mục |
| --- | --- |
| Linux | `~/.config/adminer-instrument` |
| macOS | `~/Library/Application Support/adminer-instrument` |
| Windows | `%APPDATA%\adminer-instrument` |

| File | Nội dung |
| --- | --- |
| `profiles.enc` | Các kết nối và mật khẩu đã lưu, mã hoá bằng AES-256-GCM |
| `master.key` | Khoá để giải mã, tự tạo khi cần tới lần đầu |
| `running`, `running.lock` | Cho biết ứng dụng đang chạy ở đâu, để lần mở sau dùng lại. Không cần sao lưu |
| `window/` | Hồ sơ trình duyệt của [cửa sổ ứng dụng](#cửa-sổ-của-ứng-dụng): theme, ngôn ngữ, lịch sử trang SQL, tên các database mở gần đây, cách xếp cột và các file riêng của trình duyệt. Ứng dụng không đưa mật khẩu database đã lưu vào đây. Nếu trình duyệt hỏi có nhớ mật khẩu bạn vừa gõ không và bạn đồng ý, trình duyệt sẽ giữ mật khẩu đó ở đây |

- **Sao lưu hoặc chuyển sang máy khác:** tắt ứng dụng rồi chép `profiles.enc` và `master.key`. Thiếu một trong hai thì không dùng được.
- **Mất `master.key`** thì không đọc lại được các profile. Khi đó ứng dụng có nút **Bắt đầu lại**: bạn có danh sách trống, còn file cũ được giữ dưới tên khác.
- **Không muốn lưu mật khẩu?** Bỏ chọn **Lưu mật khẩu** trong profile. Ứng dụng sẽ hỏi mật khẩu khi kết nối.
- **Muốn dùng thư mục khác:** đặt biến `ADMINER_INSTRUMENT_HOME` trước khi chạy ứng dụng.

Theme, ngôn ngữ, các tuỳ chọn hiển thị, lịch sử của trang SQL và tên các database mở gần đây do trình duyệt đang hiển thị ứng dụng lưu: trong `window/` với cửa sổ riêng, còn lại thì trong trình duyệt của bạn. Hai nơi này không dùng chung, nên lần đầu mở cửa sổ riêng sẽ thấy cài đặt mặc định và lịch sử trống.

## SSH

Chọn **Qua SSH** trong form kết nối khi chỉ có một máy khác vào được database. Khi đó **Server** là địa chỉ nhìn từ máy đó, ví dụ `localhost:5432`.

Có ba cách đăng nhập:

- bằng key và agent mà `~/.ssh/config` chỉ tới,
- bằng một key khác, kèm passphrase nếu có,
- bằng mật khẩu.

Ứng dụng liệt kê các host trong `~/.ssh/config`. Các mục đọc được: `Include`, `HostName`, `User`, `Port`, `IdentityFile`, `IdentitiesOnly`, `IdentityAgent`, `ProxyJump`, `ProxyCommand`, và `Match` với `all`, `host`, `originalhost`, `user` hoặc `localuser`.

Lần đầu kết nối tới một host, ứng dụng hiện fingerprint và hỏi bạn có tin host đó không. Ứng dụng dùng chung file `~/.ssh/known_hosts` với `ssh`. Nếu key của một host đã biết bị thay đổi, ứng dụng từ chối kết nối.

Khi mất tunnel hoặc mất kết nối database, ứng dụng tự nối lại nếu profile có lưu mật khẩu.

## Dùng từ máy khác

Mặc định chỉ máy đang chạy ứng dụng mới mở được. Thường thì vậy là đủ: chạy ứng dụng trên máy của bạn rồi kết nối tới database [qua SSH](#ssh).

### Qua tunnel SSH

Đây là cách an toàn nhất, không cần mật khẩu truy cập. Chạy ứng dụng trên server:

```sh
adminer-instrument --no-open --port 7432
```

Chuyển tiếp port từ máy của bạn. Port ở hai bên phải giống nhau:

```sh
ssh -L 7432:127.0.0.1:7432 you@your-server
```

Sau đó mở đường link mà ứng dụng đã in ra trên server.

### Bằng mật khẩu truy cập

Muốn mở từ điện thoại hay máy khác, hãy đặt mật khẩu truy cập dài ít nhất 12 ký tự và chọn địa chỉ để nghe:

```sh
read -rs ADMINER_INSTRUMENT_PASSWORD && export ADMINER_INSTRUMENT_PASSWORD
adminer-instrument --no-open --listen 0.0.0.0
```

Sau dòng đầu, gõ mật khẩu rồi bấm Enter. Mật khẩu không hiện ra và không nằm trong lịch sử shell. Không có mật khẩu thì ứng dụng không chạy.

Ứng dụng in ra các địa chỉ mà thiết bị khác mở được. Các địa chỉ đó sẽ hỏi mật khẩu truy cập.

> **Trước khi làm:**
>
> - Ai có mật khẩu truy cập cũng dùng được mọi profile đã lưu, xem được mật khẩu trong đó, và dùng được SSH key mà tài khoản chạy ứng dụng đọc được.
> - Ứng dụng dùng HTTP, không mã hoá. Người ở giữa đường mạng đọc được mọi thứ gửi qua, kể cả mật khẩu. Nếu không tin mạng đó, hãy dùng tunnel SSH hoặc [reverse proxy có TLS](#sau-reverse-proxy).

File SQLite chỉ mở được trong các thư mục bạn khai bằng `--sqlite-folder`.

Phiên hết hạn sau 12 giờ không dùng, khi bạn đăng xuất, hoặc khi ứng dụng tắt. Nhập sai 5 lần từ một địa chỉ thì địa chỉ đó phải chờ: lần đầu 30 giây, lâu nhất 15 phút. Ngoài ra còn một giới hạn chung cho mọi địa chỉ.

### Chạy như dịch vụ trên Linux

Cách này dùng systemd để ứng dụng luôn chạy, kể cả sau khi khởi động lại máy. Trước hết, để mật khẩu truy cập trong một file chỉ bạn đọc được. Gõ mật khẩu sau dòng thứ hai rồi bấm Enter:

```sh
mkdir -p ~/.config/systemd/user
(umask 077; read -rs password && printf '%s' "$password" > ~/.config/adminer-instrument-password)
```

Lưu nội dung này thành `~/.config/systemd/user/adminer-instrument.service`:

```ini
[Unit]
Description=Adminer Instrument

[Service]
ExecStart=%h/.local/bin/adminer-instrument --no-open --port 7432 --listen 0.0.0.0 --password-file %h/.config/adminer-instrument-password
Restart=on-failure

[Install]
WantedBy=default.target
```

Chạy dịch vụ. Dòng cuối cho phép nó chạy cả khi bạn chưa đăng nhập vào máy:

```sh
systemctl --user daemon-reload
systemctl --user enable --now adminer-instrument
sudo loginctl enable-linger "$USER"
```

- Xem thông báo của ứng dụng: `journalctl --user -u adminer-instrument`
- Sau khi nâng cấp: script cài đặt tự chạy lại dịch vụ. Nếu cài bằng tay thì chạy `systemctl --user restart adminer-instrument`. Ứng dụng làm xong việc đang chạy trước, ví dụ một lần import. Sau 90 giây thì systemd tắt ứng dụng, kể cả khi việc đó chưa xong. Phiên bản 1.3.0 trở về trước thì tắt ngay.
- Trước khi gỡ cài đặt: `systemctl --user disable --now adminer-instrument`, rồi xoá file dịch vụ và file mật khẩu.

### Sau reverse proxy

Có thể mở ứng dụng bằng địa chỉ IP. Muốn mở bằng tên, hãy khai tên đó bằng `--host-name`. Nếu proxy chạy cùng máy thì bỏ `--listen` để không ai đi vòng qua proxy được:

```sh
adminer-instrument --no-open --port 7432 --host-name db.example.com --password-file ~/.config/adminer-instrument-password
```

Với nginx, thêm đoạn này vào khối `server` đang có chứng chỉ của bạn:

```nginx
location / {
    proxy_pass http://127.0.0.1:7432;
    proxy_set_header Host $http_host;
    proxy_read_timeout 1h;
    client_max_body_size 0;
}
```

`proxy_read_timeout` dành cho câu lệnh chạy lâu, không có dòng này thì nginx ngắt sau 60 giây. `client_max_body_size 0` cho phép import file lớn.

Ứng dụng không tin `X-Forwarded-For`, nên khi đứng sau proxy, mọi người dùng chung một giới hạn số lần nhập sai.

## Database được hỗ trợ

| Database | Đã thử với | Nhập gì vào ô Server |
| --- | --- | --- |
| PostgreSQL | 16, 17, 18 | `host:5432` |
| MySQL | 5.7, 8.4 | `host:3306` |
| MariaDB | 10.6, 11 | `host:3306` |
| SQLite | phiên bản có sẵn trong ứng dụng | đường dẫn đầy đủ của file đã có, ví dụ `~/data/app.db`, hoặc `C:\data\app.db` trên Windows |
| Redis | 7 | `host:6379`, hoặc `rediss://host:6379` nếu dùng TLS |
| Valkey | 8 | giống Redis |

Các phiên bản khác có thể vẫn dùng được, nhưng chưa được thử.

## Chưa có và giới hạn

| Mục | Cần biết |
| --- | --- |
| Chưa có màn riêng, hãy dùng trang SQL | Đổi tên database. Xem và dừng tiến trình. Tạo, sửa view, trigger, CHECK, function, procedure, sequence, kiểu và event. User và quyền. Biến và trạng thái server. Chép, check, repair bảng. Gom nhóm dòng. Sửa hoặc xoá mọi dòng khớp bộ lọc |
| Sửa cấu trúc bảng | Chưa có ô cho engine, collation, phân vùng, giá trị auto increment kế tiếp, thứ tự cột, và index FULLTEXT, SPATIAL, partial. Hãy dùng trang SQL |
| Chưa có | Nhân bản nhiều dòng một lần. Chọn giá trị khoá ngoại từ danh sách. So sánh các dòng. Sửa nhiều ô rồi lưu một lần. Import file nằm trên server. Export nhiều database một lần, export XML hoặc bz2. Link đăng nhập điền sẵn thông tin |
| Không hỗ trợ | Database khác, plugin, image Docker, ngôn ngữ khác ngoài tiếng Anh và tiếng Việt |
| TLS tới database | Kết nối được mã hoá nhưng chứng chỉ không được kiểm tra. Xem [Bảo mật](#bảo-mật) |
| Mật khẩu truy cập | Phiên hết hạn sau 12 giờ không dùng. Phần bạn đang gõ dở khi đó sẽ mất |
| Export | File `.sql` không có owner, quyền và definer. Đầu file có liệt kê những gì bị bỏ ra. Dữ liệu PostgreSQL được ghi bằng `COPY`, không phải `INSERT` |
| Export file `.dump` | Chỉ từ PostgreSQL: một hoặc nhiều bảng, một schema hoặc cả database, khôi phục được bằng ứng dụng này hoặc `pg_restore` từ bản 12. File không có owner, quyền, role, tablespace, user mapping, publication, subscription, ngôn ngữ và foreign data wrapper tự tạo, cài đặt của database và dữ liệu của foreign table. Large object chỉ có khi export cả database. Form liệt kê những gì bị bỏ ra trước khi bạn bắt đầu |
| Import file `.dump` | File của `pg_dump -Fc`, vào PostgreSQL. Đã thử với file từ PostgreSQL 9.6, 10, 11, 12, 14, 16, 17 và 18. File được khôi phục vào database đang mở, không có owner, quyền, tablespace và thống kê của bộ lập kế hoạch. Không hỗ trợ file `.tar` và thư mục của `pg_dump` |
| Kết quả của trang SQL | Nhiều nhất 10.000 dòng cho mỗi câu lệnh |
| File trong một ô | Nhiều nhất 64 MB |
| MySQL và MariaDB: hoàn tác | Server lưu ngay các thay đổi cấu trúc, ví dụ `CREATE TABLE`. Các thay đổi đó vẫn còn, kể cả khi bạn chạy trong một transaction và bị lỗi. Bảng không có transaction, như MyISAM và MEMORY, thì giữ lại mọi thay đổi |
| MySQL và MariaDB: file lớn | Server từ chối file lớn hơn `max_allowed_packet` của nó |
| MySQL và MariaDB: tài khoản | Tài khoản dùng `sha256_password` hoặc `parsec` không đăng nhập được. `caching_sha2_password`, mặc định của MySQL 8, và `ed25519` của MariaDB thì được |
| MySQL trước 8.0.18 | Không có **Explain analyze** |
| SQLite | Không có chế độ chỉ đọc. Ứng dụng không tạo file mới, và chỉ mở file trên máy đang chạy ứng dụng, không mở qua SSH |
| Redis | Không sửa được giá trị dài hơn 64 KB. Message trong stream chỉ thêm và xoá được, không sửa được. Ứng dụng không đi theo key sang server khác của Redis Cluster |
| SSH | Không hỗ trợ `Match exec` trong `~/.ssh/config`: ứng dụng bỏ qua khối đó và báo trong terminal. Không dùng được với host hỏi mã dùng một lần |
| Linux arm64, Windows và macOS | File mới nhất là của bản 1.3.0. File cho Windows và macOS chưa có người dùng thử. Gặp lỗi thì [báo giúp](https://github.com/tnthangvn/adminer-docker/issues) |
| Biểu tượng trên macOS | Chưa có. Hãy chạy ứng dụng trong terminal |
| Trình duyệt | Đã thử với Chromium. Firefox, Safari và điện thoại thật thì chưa thử |

## Bảo mật

- Ứng dụng chỉ nghe ở `127.0.0.1`, trừ khi bạn [chọn địa chỉ khác](#dùng-từ-máy-khác), lúc đó bắt buộc có mật khẩu truy cập.
- Mọi yêu cầu lấy dữ liệu đều cần mã truy cập hoặc phiên mở bằng mật khẩu truy cập. Đường link có mã chỉ dùng được trên máy đang chạy ứng dụng, hoặc qua tunnel SSH tới máy đó.
- Ứng dụng không ghi mật khẩu vào log, đường link hay bộ nhớ của trình duyệt. Câu lệnh trông như có mật khẩu thì không được lưu vào lịch sử của trang SQL.
- File mã hoá bảo vệ mật khẩu khi chỉ riêng file đó bị lộ, ví dụ từ một bản sao lưu. Nó không chặn được người đã dùng được tài khoản của bạn trên máy này, vì khoá cũng nằm ở đó.
- Với PostgreSQL, MySQL và MariaDB, ứng dụng dùng TLS khi server có, giống `sslmode=prefer`. Với Redis, ứng dụng dùng TLS khi địa chỉ bắt đầu bằng `rediss://`. Chứng chỉ không được kiểm tra, nên người ở giữa có thể giả làm server. Muốn chắc chắn, hãy kết nối qua SSH.

## Xử lý sự cố

| Vấn đề | Cách xử lý |
| --- | --- |
| `adminer-instrument: command not found` | Thêm `~/.local/bin` vào `PATH`, hoặc chạy `~/.local/bin/adminer-instrument` |
| "Hãy mở ứng dụng bằng đường link" | Ứng dụng đã được chạy lại nên link cũ hết dùng được. Hãy mở lại từ biểu tượng, hoặc mở link trong terminal |
| "Địa chỉ này không được phép" | Bạn đã mở ứng dụng bằng tên hoặc port mà ứng dụng không biết. Hãy dùng link trong terminal, hoặc chạy ứng dụng với `--host-name` |
| "Nhập sai mật khẩu quá nhiều lần" | Chờ hết thời gian ghi trên màn hình, hoặc chạy lại ứng dụng |
| `port 7432 is already in use` | Tắt chương trình đang dùng port đó, hoặc chọn port khác bằng `--port` |
| Cửa sổ hoặc trình duyệt không tự mở | Tự mở đường link được in ra |
| "Key của SSH host này đã thay đổi" | Hỏi người quản lý host vì sao. Nếu đúng là có thay đổi, xoá key cũ bằng `ssh-keygen -R your-host`, hoặc `ssh-keygen -R '[your-host]:2222'` khi port khác 22 |
| "Không tải được các kết nối đã lưu" | Chép lại đúng file `master.key`, hoặc chọn **Bắt đầu lại** |
| PostgreSQL báo database "is being accessed by other users" khi đổi tên hoặc xoá ở trang SQL | Ứng dụng tự đóng các kết nối đang rảnh của mình trước khi chạy câu lệnh như vậy, nên lỗi này nghĩa là chương trình khác đang mở database đó, hoặc bạn còn câu lệnh đang chạy ở đó. Cũng không đổi tên hay xoá được chính database mà câu lệnh đang chạy trên đó: hãy mở **Chạy SQL** ở danh sách database rồi chọn database khác. Muốn xoá bằng được thì xoá từ danh sách, ở đó có thể đóng cả kết nối của người khác |
| Script cài báo checksum sai | Chưa có gì được cài. Hãy chạy lại. Nếu vẫn bị, hãy [tạo issue](https://github.com/tnthangvn/adminer-docker/issues) |

## Chuyển từ image Docker

Ứng dụng này thay cho image Docker `adminer-instrument` (dựa trên Adminer và PHP). Ứng dụng không đọc cấu hình hay volume của image.

1. Trước khi xoá container, hãy ghi lại các kết nối và host SSH đang dùng. Image không xuất được mật khẩu.
2. [Cài đặt](#cài-đặt) ứng dụng trên máy bạn sẽ dùng, rồi chạy.
3. Nhập lại từng kết nối một lần và lưu thành profile. Các host trong `~/.ssh/config` tự hiện trong danh sách.
4. Muốn nhiều thiết bị dùng chung một ứng dụng, hãy [đặt mật khẩu truy cập](#bằng-mật-khẩu-truy-cập).
5. Xem [những gì chưa có](#chưa-có-và-giới-hạn). MongoDB không còn được hỗ trợ.

Các biến của image không còn tác dụng:

| Biến | Dùng gì thay |
| --- | --- |
| `ADMINER_DEFAULT_*`, `ADMINER_PERMANENT_KEY`, `ADMINER_SSH_PROFILES` | Profile đã lưu |
| `ADMINER_SSH_CONFIG_DIR`, `ADMINER_SSH_KEY`, `ADMINER_SSH_KNOWN_HOSTS`, `ADMINER_SSH_OPTS` | `~/.ssh` của tài khoản chạy ứng dụng |
| `ADMINER_SSH_TUNNELS` và các biến `ADMINER_SSH_*` còn lại | Không cần đặt: ứng dụng mở tunnel khi bạn kết nối |
| `ADMINER_THEME` | Nút đổi giao diện trong ứng dụng |
| `ADMINER_PLUGINS*`, `ADMINER_DRIVERS`, `ADMINER_PASSWORDLESS`, `PHP_CLI_SERVER_WORKERS` | Không cần đặt |

## Build từ source

Cần Git, Make, trình biên dịch C, [rustup](https://rustup.rs) và Node.js 24. File cho Linux cần thêm `musl-gcc` (gói `musl-tools`) hoặc Docker.

Trên Linux:

```sh
git clone https://github.com/tnthangvn/adminer-docker.git
cd adminer-docker
make setup
make build
make install
```

`make build` tạo file cho đúng loại chip của máy (x64 hoặc arm64) trong `dist/`, `make install` chép file đó vào `~/.local/bin`. Lệnh này không thêm biểu tượng vào menu.

Trên macOS và Windows, chạy trong thư mục của dự án:

```sh
cd ui
corepack pnpm install --frozen-lockfile
corepack pnpm build
cd ..
cargo build --release --locked
```

File kết quả nằm trong `target/release/`.

Chạy `make help` để xem các lệnh khác, và đọc [ARCHITECTURE.md](ARCHITECTURE.md) trước khi sửa code.

## Giấy phép

[Apache License 2.0](LICENSE). [NOTICE](NOTICE) nêu phần của người khác mà dự án này sử dụng. Mỗi bản phát hành có giấy phép của các phần đó trong `THIRD-PARTY-LICENSES.txt`.
