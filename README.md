<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="ui/src/shared/brand/brand-dark.png">
    <img src="ui/src/shared/brand/brand-light.png" alt="RecMedia" width="300">
  </picture>
</p>

<h1 align="center">RecMedia Director</h1>

<p align="center">Chạy chương trình vMix theo rundown, dành cho đạo diễn hình trên Windows.</p>

<p align="center">
  <a href="https://github.com/18lonely/A_T_3/releases"><b>Tải bộ cài</b></a> ·
  <a href="docs/ky-thuat.md">Tài liệu kỹ thuật</a>
</p>

![Màn hình chính: timeline các cue bên trái, bảng vMix bên phải](docs/img/man-chinh.png)

Mỗi phần của chương trình là một **cue**, có thời lượng và các lệnh gửi tới vMix. Bấm phát, app chạy lần lượt theo giờ và dừng đúng chỗ cần chờ đạo diễn bấm **GO**.

> [!IMPORTANT]
> **Bản 1.0.0 đã thử với vMix 30 thật (30.0.0.44, cùng máy với app). Các thay đổi của bản 2.0.0 mới thử với vMix giả lập.** App chỉ gửi lệnh sau khi bạn cho phép từng máy.
> - Chưa thử với thiết bị thật: vMix 29, vMix ở máy khác, replay, phát trực tiếp, camera PTZ qua vMix, iPad, MIDI, joystick, Stream Deck. Dùng các phần này thì hãy diễn tập trước.
> - Camera VISCA và đèn tally thật vẫn bị khóa.
> - Kết quả từng mục: [Ke-hoach-chay-vMix-that.md](Ke-hoach-chay-vMix-that.md).

## Tính năng

| Nhóm | Có gì |
|---|---|
| **Kế hoạch** | Timeline kéo thả, tự tính giờ, 16 màu cue, hoàn tác, nối kế hoạch con, tự sao lưu, nhập file `.dplan` |
| **Phát** | GO, Chờ GO, chạy theo thời lượng, lặp, hẹn giờ. Đóng cửa sổ khi đang phát thì app chạy tiếp ở khay hệ thống |
| **vMix** | Program và Preview, ảnh thu nhỏ, khung tally trên từng nút lệnh, overlay hai cấp, phím tắt, Mock Mode để soạn khi không có vMix |
| **Âm thanh và đầu ra** | Mixer, nhóm âm lượng, fade, REC, STREAM, FTB, replay nhanh và bàn replay |
| **Camera PTZ** | VISCA qua UDP và TCP, camera qua vMix, preset, tự bám khuôn mặt chạy ngay trên máy |
| **Tỷ số và ticker** | 28 môn, đồng hồ, hoàn tác 100 bước, gửi vào title vMix hoặc trang web nền trong |
| **Điều khiển từ xa** | Trang cho máy tính bảng và điện thoại, HTTP API, MIDI, joystick, xuất cấu hình Companion cho Stream Deck |

<table>
  <tr>
    <td width="50%"><img src="docs/img/cho-go.png" alt="Đang chờ GO: nút GO xanh lá, vạch Chờ GO màu đỏ"></td>
    <td width="50%"><img src="docs/img/may-tinh-bang.png" alt="Trang điều khiển trên máy tính bảng"></td>
  </tr>
  <tr>
    <td align="center">Đang chờ đạo diễn bấm GO</td>
    <td align="center">Trang máy tính bảng</td>
  </tr>
</table>

Đỏ luôn nghĩa là đang lên sóng, đang ghi hoặc phát, hay đang dừng chờ GO. Xanh lá là kế tiếp lên sóng. Hai màu này không dùng để trang trí.

## Cài đặt

Cần Windows 10 bản 22H2 trở lên hoặc Windows 11, loại 64 bit, và quyền quản trị để cài.

1. Tải bộ cài ở trang [Releases](https://github.com/18lonely/A_T_3/releases). Bản có chữ *Pre-release* là bản thử.
2. So mã SHA-256 với mã ghi ở trang đó:

   ```powershell
   Get-FileHash .\RecMedia-Director_*_x64-setup.exe
   ```

3. Chạy file. Bộ cài **chưa ký số** nên Windows sẽ hiện *Windows protected your PC*. Mã SHA-256 khớp thì bấm *More info → Run anyway*.

Hướng dẫn sử dụng đầy đủ cài kèm app: mở *Kế hoạch → Hướng dẫn sử dụng*.

## Chạy từ mã nguồn

Cần Rust stable, Node 24 trở lên và WebView2. Không cần có vMix, vì dự án kèm sẵn vMix giả lập.

```powershell
npm ci
npm run build
npm run sim          # cửa sổ 1: vMix giả lập
npm run tauri dev    # cửa sổ 2: app, bấm "vMix chạy trên máy này"
```

Camera và máy nhận tally giả lập: `npm run sim:devices`.

Dựng bộ cài, kết quả nằm ở `target\release\bundle\nsis`:

```powershell
npm run build:installer
```

## Kiểm tra

```powershell
cargo test --workspace     # lõi
npm test                   # giao diện: định dạng, đủ chuỗi tiếng Việt, độ tương phản màu
npm run build:debug        # cần trước lệnh dưới
npm run test:desktop       # app thật với thiết bị giả lập, trong lúc chạy đừng dùng máy
npm run test:perf          # 500 cue, 5000 lệnh, 200 input
```

## Cấu trúc

Lõi viết bằng Rust và không phụ thuộc giao diện, vỏ là Tauri 2, giao diện là React. Giao diện treo hay tải lại thì chương trình vẫn chạy.

| Thư mục | Nội dung |
|---|---|
| `crates/` | Lõi: kế hoạch, bộ phát, vMix, camera, tally, tỷ số, HTTP API |
| `apps/desktop/` | Vỏ Tauri, khay hệ thống, bộ cài |
| `ui/` | Giao diện app, trang máy tính bảng, đồ họa tỷ số và ticker |
| `tools/` | vMix, camera và máy nhận tally giả lập |
| `tests/` | Bài thử trên app thật |
| `docs/` | Hướng dẫn sử dụng và [tài liệu kỹ thuật](docs/ky-thuat.md) |

## Dữ liệu và quyền riêng tư

- App không gửi dữ liệu ra Internet. Bộ cài chỉ tải WebView2 từ Microsoft khi máy chưa có.
- Tự bám khuôn mặt chỉ tìm vị trí khuôn mặt, không nhận dạng là ai. Hình không được lưu hay gửi đi.
- Trang máy tính bảng tắt sẵn và cần PIN. Dữ liệu trong mạng LAN không mã hóa, nên chỉ bật trên mạng riêng của ê-kíp.
- Mật khẩu camera lưu dạng chữ thường trên máy, trong file `ptz.json`.

## Bản quyền

© 2026 RecMedia. Kho này chưa kèm giấy phép mã nguồn mở, nên mọi quyền được giữ lại. Thư viện bên thứ ba giữ giấy phép riêng, liệt kê ở [apps/desktop/licenses/thu-vien.txt](apps/desktop/licenses/thu-vien.txt).

vMix, Companion và Stream Deck là nhãn hiệu của chủ sở hữu tương ứng. RecMedia Director là phần mềm độc lập, không thuộc các hãng này.
