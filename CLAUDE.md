## Team agent
Dự án dùng team agent Scrum: ticket bug/task hoặc mô tả chức năng → `/lead …`; ý tưởng cần tìm hiểu/lên kế hoạch → `/plan-feature …`. Luật: skill `team-rules`.

## Không dùng CI/CD
Repo này **không dùng GitHub Actions** để tránh bị tính phí. Không thêm file vào `.github/workflows`, không bật lại Actions. Kiểm tra, build và phát hành đều chạy ở máy local.

- **Trước khi đẩy lên `main`:** `make check`, `make test-db`, `python3 packaging/test_install.py`.
- **Phát hành** (thay `X.Y.Z`):
  1. Sửa version trong `Cargo.toml` và các ví dụ `--version` trong hai README, chạy `make api`, rồi commit.
  2. `git tag -a vX.Y.Z -m "Adminer Instrument X.Y.Z"`, đẩy `main` và tag.
  3. `make build && make licenses`, build từ đúng commit của tag.
  4. `gh release create vX.Y.Z --verify-tag --title "Adminer Instrument X.Y.Z" --notes-file <ghi-chú> dist/adminer-instrument-linux-* dist/SHA256SUMS.txt dist/THIRD-PARTY-LICENSES.txt`
- Chỉ phát hành file **Linux x64**. Windows, macOS và Linux arm64: người dùng clone repo rồi tự build theo README, mục "Build from source".
