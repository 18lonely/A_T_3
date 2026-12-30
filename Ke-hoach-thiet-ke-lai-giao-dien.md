# Kế hoạch thiết kế lại giao diện RecMedia Director

Ngày lập: 29/12/2026. Trạng thái: **5 điểm ở mục 10 đã duyệt theo đề xuất ngày 29/12/2026; GĐ1 (logo, màu, chữ) và GĐ2 (khung app) và GĐ3 (timeline, Program/Preview, danh sách input) và GĐ4 (PTZ, Replay, Mixer, đầu ra) đã làm. GĐ5 đến GĐ8 đã làm ngày 30/12/2026, đủ bài thử tự động đạt với thiết bị giả lập**.

## 1. Tóm tắt

- **Làm lại app nào:** `recmedia-director` (cửa sổ chính, trang máy tính bảng, ô trạng thái nhỏ, bộ cài, bản xuất HTML). App này còn dùng logo tạm màu xanh ngọc. Middle Control (`RE/desktop`) đã có logo RecMedia nên không nằm trong đợt này.
- **Ý tưởng chính:** *trong phòng máy tối, thứ duy nhất phát sáng là đèn tally.* Toàn bộ khung app chỉ có xám than và trắng, đúng hai màu còn lại của logo. Màu chỉ xuất hiện khi mang nghĩa: đỏ là đang lên sóng, xanh lá là kế tiếp.
- **Logo:** dùng nguyên bộ ở `prompter/public`. Đỏ thương hiệu `#C01E2E` chỉ nằm trong logo, không tô lên nút, vì ở app này đỏ nghĩa là đang lên sóng.
- **Điểm nhấn:** hai ô Program và Preview có hình, đồng hồ đếm ngược lớn có vạch tiến độ.
- **Chuyển động:** lấy thông số từ Animate UI, viết bằng CSS, không thêm thư viện vào app.
- **Không đổi:** tính năng, phím tắt, lõi Rust điều khiển vMix, khóa gửi lệnh tới thiết bị thật.

Năm điểm cần chốt ở mục 10 đều đã duyệt theo đề xuất.

## 2. Ba bộ skill được dùng thế nào

| Skill | Dùng cho | Lấy gì | Không lấy gì, vì sao |
|---|---|---|---|
| [unslop](https://github.com/heydamir/unslop) (CC BY 4.0, Damir Sokolovsky) | Định hướng và thứ tự làm | Rà lỗi, 5 dòng định hướng, 9 lượt sửa theo thứ tự, thang khoảng cách | Phần hero, ảnh sinh bằng AI, video: dành cho landing page |
| [UI/UX Pro Max](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill) (MIT) | Kiểm tra chất lượng | Hồ sơ *Data-Dense Dashboard* và *Real-Time Monitoring*, quy tắc tương phản, cỡ vùng bấm, thao tác thay cho kéo thả | Gợi ý "glassmorphism", "HUD/Sci-Fi", đèn nhấp nháy phát sáng: làm mờ ranh giới tally và khó đọc khi trực lâu |
| [Animate UI](https://github.com/imskyleen/animate-ui) (MIT + Commons Clause) | Chuyển động | Thời lượng, đường cong, độ co giãn, quy tắc giảm chuyển động | Component React và thư viện Motion, xem mục 6 |

Ba skill chưa được cài trên máy; kế hoạch này viết sau khi đọc thẳng mã nguồn của chúng. Hai lưu ý:

- Công cụ tìm kiếm của UI/UX Pro Max cần Python, máy này chưa có. Các hồ sơ ở trên được đọc trực tiếp từ file dữ liệu của skill, chưa chạy bộ sinh design system.
- Giấy phép Animate UI cho dùng trong sản phẩm thương mại, chỉ cấm bán lại chính các component.

## 3. Hiện trạng

Đánh giá theo unslop: **lỗi nhẹ**. App đã có token màu, icon Lucide thống nhất, không gradient, không phát sáng. Vấn đề nằm ở nhận diện, thứ bậc và độ nhất quán.

| # | Vấn đề | Bằng chứng | Sửa ở |
|---|---|---|---|
| 1 | Logo không phải của RecMedia | `ui/public/logo.svg` là hình tạm nền xanh ngọc; icon app và khay cũng vậy | GĐ1 |
| 2 | Màu nhấn xanh ngọc không còn gốc khi đổi logo, lại trùng họ với màu cue "cyan" | `--accent: #22b8cf`, dùng ở 57 chỗ trong 8 file CSS | GĐ1 |
| 3 | Thanh trên quá tải | Khoảng 20 nút và nhãn trong 48 px, phần lớn chỉ có icon | GĐ2 |
| 4 | Thông tin quan trọng nhất khi chạy show lại nhỏ | Đếm ngược 28 px, nhỏ hơn nhiều so với tầm nhìn từ ghế đạo diễn; không có vạch tiến độ | GĐ2 |
| 5 | Program và Preview chỉ là chữ | `OnAir` trong `InputPanel.tsx` không có ảnh, dù app đã có sẵn ảnh thu nhỏ của input | GĐ3 |
| 6 | Đỏ bị dùng loãng | Mọi vạch "Chờ GO" đều đỏ, kể cả cue chưa tới, nên đỏ mất sức báo động | GĐ3 |
| 7 | Timeline nhiều màu nền | Mỗi hàng nhuộm một màu cue, cạnh tranh với khung tally | GĐ3 |
| 8 | Cỡ chữ, bo góc, khoảng cách tự phát | 25 cỡ chữ khác nhau; bo góc 2, 3, 4, 6, 8, 10, 12, 14, 16 px; khoảng cách lệch lưới 4 px như 6 px (76 lần), 10 px (51), 14 px (27) | GĐ1–5 |
| 9 | Viền ô nhập quá mờ | `#2a313c` trên `#171b22` chỉ đạt 1,32:1, trong khi viền ô cần 3:1 | GĐ1 |
| 10 | Gần như không có phản hồi khi bấm | Cả app chỉ có 3 chỗ khai báo `transition` | GĐ7 |

## 4. Định hướng

- **Sản phẩm:** bàn điều khiển rundown cho đạo diễn hình, điều khiển vMix trong lúc chương trình đang phát.
- **Tính cách:** *chính xác, điềm tĩnh, dứt khoát.*
- **Thế giới:** phòng điều khiển ban đêm: tường monitor, đèn tally, mặt máy kim loại xám than, đồng hồ studio.
- **Điểm nhấn:** (1) cặp ô Program và Preview có hình; (2) đồng hồ đếm ngược và vạch tiến độ cue.
- **Dấu ấn riêng:** hình tam giác phát có đường cắt cong trong logo RecMedia, dùng làm **dấu cue đang chạy**. Chỉ dùng ở đó, trên app, máy tính bảng và ô trạng thái nhỏ.

### Quy tắc dùng logo

| File gốc | Kích thước | Dùng ở |
|---|---|---|
| `brand-dark.png` (Rec đỏ, Media trắng) | 471×88 | Thanh trên, màn chào, đăng nhập máy tính bảng khi giao diện tối |
| `brand-light.png` (Rec đỏ, Media đen) | 471×88 | Các chỗ trên khi giao diện sáng, bản xuất HTML, hình trong bộ cài |
| `logo.png` (dấu máy quay) | 256×256 | Cửa sổ hẹp, icon app, khay hệ thống, favicon |

- Không đổi màu, không bóng, không đặt trên nền màu khác. Khoảng trống quanh logo tối thiểu bằng nửa chiều cao logo.
- Chữ "RecMedia" cao 20 px trên thanh trên (rộng 107 px). Từ 1240 px trở xuống chuyển sang dấu máy quay 28 px.
- Đỏ `#C01E2E` trên nền tối chỉ đạt 3,14:1, đủ cho hình nhưng **không đủ cho chữ**. Đây là lý do thứ hai không dùng nó cho chữ và nút. Trên nền `surface` chỉ còn 2,93:1, nên thanh trên phải dùng nền `bg`.
- Bộ logo chỉ có PNG. File 471 px vẫn nét khi hiện rộng tới 235 px trên màn hình 200%. Icon 16 và 32 px cần bản vector vẽ lại từ PNG vì đường cắt trong tam giác sẽ mất khi thu nhỏ.

## 5. Hệ thống thiết kế

### 5.1. Màu

Tương phản dưới đây đã tính theo công thức WCAG 2, không ước lượng.

| Token | Tối | Sáng | Dùng cho |
|---|---|---|---|
| `bg` | `#0F1012` | `#ECEDEE` | Nền app, thanh trên |
| `surface` | `#17181B` | `#F7F7F8` | Bảng, thanh phát |
| `raised` | `#1F2024` | `#FFFFFF` | Thẻ, hộp thoại, menu |
| `button` | `#282A2F` | `#FFFFFF` | Nút |
| `field` | `#0F1012` | `#FFFFFF` | Ô nhập, ô chọn |
| `surface-hover` | `#32343A` | `#E2E3E6` | Rê chuột, mục đang bật |
| `border` | `#33353A` | `#D3D5DA` | Đường kẻ phân vùng |
| `edge` | `#747781` | `#7C7F88` | Viền ô nhập, ô chọn (từ 3,2:1 trên mọi nền nghỉ) |
| `text` | `#F2F2F3` | `#17181B` | Chữ chính (từ 11:1) |
| `text-secondary` | `#B9BBC1` | `#4A4C54` | Chữ phụ (từ 6,4:1) |
| `text-muted` | `#9A9DA6` | `#5F626B` | Chú thích (từ 4,5:1 trên mọi nền) |
| `accent` / `on-accent` | `#F2F2F3` / `#17181B` | `#17181B` / `#FFFFFF` | Nút chính, mục chọn, vòng tiêu điểm (15,9:1 và 17,8:1) |
| `program` / `program-text` | `#EF4444` / `#F87171` | `#DC2626` / `#B91C1C` | **Chỉ** Program, đang chờ GO, đang ghi hoặc phát |
| `preview` / `preview-text` | `#22C55E` / `#4ADE80` | `#15803D` / `#166534` | **Chỉ** Preview và nút GO sẵn sàng |
| `warning` | `#F59E0B` | `#9A4A06` | Cảnh báo, mất kết nối, chưa lưu |
| `brand` | `#C01E2E` | `#C01E2E` | **Chỉ** trong file logo |

Quy tắc kèm theo:

- `accent` giữ tên cũ nhưng đổi từ xanh ngọc sang trắng/đen. Bài thử `ui/src/shared/tokens.test.ts` tính lại tương phản mỗi lần chạy `npm test`.
- Màu tally giữ nguyên giá trị cũ. Riêng `warning` bản sáng đậm hơn một chút để đọc được trên nền xám.
- Hàng có nền tally pha tối đa 14%. Trên hàng đang chạy ở giao diện sáng, chữ mờ chỉ còn 4,07:1, nên phải dùng `text-secondary`.
- 16 màu cue giữ nguyên vì người dùng tự chọn. Chỉ hiện ở vạch trái 4 px và nền pha 3%, thay cho 7%. Trên máy tính bảng pha 6%, thay cho 12%.
- Đồng hồ mức âm thanh: trắng xám và vàng, thay cho xanh ngọc và vàng.
- Trạng thái luôn kèm chữ hoặc icon, không chỉ dựa vào màu.

### 5.2. Chữ

Giữ Roboto theo đặc tả, số đều nhau.

| Vai trò | Cỡ / dòng | Độ đậm |
|---|---|---|
| Đếm ngược | 40 / 44 | 600 |
| Đồng hồ giờ, tỷ số trong bàn điều khiển | 28 / 32 | 600 |
| Tiêu đề hộp thoại, tên màn | 20 / 28 | 600 |
| Tên input lên sóng, nút GO | 16 / 24 | 600 |
| Tên cue, nội dung, nút | 14 / 20 | 500 / 400 |
| Bảng, nhật ký, mã lệnh | 13 / 20 | 400 |
| Nhãn, chú thích | 12 / 16 | 500 |

Không còn chữ 11 px trên app và máy tính bảng, trừ thanh trang trên điện thoại hẹp vì "Replay nhanh" không vừa ở cỡ 12; GĐ6 xử lý. Tỷ số lớn trên máy tính bảng được phép dùng cỡ riêng.

### 5.3. Khoảng cách, bo góc, độ sâu

- Khoảng cách: 4, 8, 12, 16, 20, 24, 32, 48. Bước 2 px chỉ dùng bên trong nút nhỏ.
- Chiều cao: hàng 36, nút thường 32, nút thanh phát 48, nút máy tính bảng từ 48. Vùng bấm nhỏ nhất trên máy tính 28 px, trên máy tính bảng 44 px.
- Bo góc: 4 (nhãn), 6 (nút, ô nhập), 8 (thẻ), 12 (hộp thoại). Góc trong bằng góc ngoài trừ khoảng đệm, tối thiểu 4.
- Độ sâu tạo bằng bậc nền và đường kẻ. Chỉ menu, hộp thoại, thông báo có bóng, màu đen trung tính.
- Icon: Lucide, nét 1,75, cỡ 16 / 20 / 24 theo đặc tả.

## 6. Chuyển động

**Nguyên tắc:** chuyển động báo rằng app đã nhận lệnh, không bao giờ bắt người dùng chờ.

| Chỗ | Token Animate UI | Giá trị CSS |
|---|---|---|
| Nhấn nút | `spring.press`, `scale.press` | co về 0,97; 400 ms, đường cong `linear()` xuất từ công cụ của skill |
| Vạch chọn của tab và nhóm nút | `spring.selection` | trượt 500 ms, gần tới nơi sau khoảng 200 ms |
| Mở menu, bảng nhỏ | `transition.menu`, `scale.menu` | mờ và lớn từ 0,9; 220 ms `cubic-bezier(.215,.61,.355,1)` |
| Mở hộp thoại | `transition.menu` | mờ và trượt lên 8 px, 220 ms. Không dùng `spring.dialog` (750 ms) vì quá chậm khi đang phát |
| Thông báo góc màn hình | `spring.toast`, `scale.toast` | nổi lên từ 0,96; 550 ms |
| Đổi icon Phát/Tạm dừng, sáng/tối | `transition.swap` | 150 ms `cubic-bezier(.23,1,.32,1)` |
| Rê chuột, đổi màu nền | `transition.color` | 200 ms `ease` |
| Vạch tiến độ cue | không có | `transform: scaleX`, bốn lần mỗi giây, theo thời gian lõi Rust gửi lên |

**Tuyệt đối không có chuyển động:** khung tally, ô Program và Preview khi đổi nguồn, chữ số đếm ngược, nút GO khi sẵn sàng, danh sách cue, cuộn timeline. Những thứ này phải đổi ngay lập tức. "CHỜ GO" nhấp nháy như hiện nay vì đó là báo động thật.

**Vì sao không cài thư viện:** đo thử bằng esbuild, phần tối thiểu của Motion cùng token Animate UI nặng 61 KB sau nén, trong khi mã JS của cửa sổ chính hiện là 117 KB, tức tăng khoảng một nửa. App đã dùng `<dialog>` và `popover` có sẵn của trình duyệt nên CSS làm được hết các mục trên. Đóng menu và hộp thoại thì biến mất ngay, không có hiệu ứng ra.

Khi Windows hoặc iPad bật giảm chuyển động: bỏ co giãn và trượt, giữ mờ dần. iPad quá cũ không hiểu cú pháp mới thì menu hiện ngay, không lỗi.

## 7. Bố cục mới

### 7.1. Cửa sổ chính, 1280×800

```text
┌──────────────────────────────────────────────────────────────────────────────────┐
│ ▣ RecMedia │ Kế hoạch ▾  Lưu  ↶ ↷ │ Bản tin tối · Chưa lưu     │ Thông tin  Xuất │
│            │                      │     Tỷ số  MIDI  Nhật ký  Cài đặt  ☀  ⋯      │
│            │                      │     vMix 127.0.0.1 ▾               15:31:02  │  48
├──────────────────────────────────────────────────────────────────────────────────┤
│ [ Phát P ] [   GO  G   ] [Dừng] [Chờ W] [Lặp] │  00:12   2/5 · Chào khán giả     │
│                                               │          Tiếp theo: Phóng sự     │
│                                               │              CAT  OVL 1  Hẹn giờ │  72
│▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░ vạch tiến độ cue ░░░░░░░░░░░░░░░░░│   3
├─────────────────────────────────────────────────┬──────────────────────────┬─────┤
│ + Thêm cue   Tính thời lượng     S M L  Bảng/DS │ ┌ Program ──┐┌ Preview ─┐│ vMix│
│ ▌ 1  19:00:00  00:20  Hình hiệu    [Cut][Prev]  │ │   hình    ││   hình   ││ PTZ │
│ ▌▶2  19:00:20  00:45  Chào khán giả [Fade][Cut] │ │ 1 Cam 1   ││ 2 Cam 2  ││ Re- │
│ ── Chờ GO ───────────────────────────────────── │ └───────────┘└──────────┘│ play│
│ ▌ 3  19:01:05  02:30  Phóng sự     [Cut][Prev]  │ Tìm input                │Mixer│
│ ▌ 4  19:03:35  05:00  Phỏng vấn    [Cut][Cut]   │ ▾ Camera 5               │     │
├─────────────────────────────────────────────────┴──────────────────────────┴─────┤
│ Tổng 09:05 · 5 cue · vMix 30.0 · 22 input                      Gửi lệnh: giả lập │
└──────────────────────────────────────────────────────────────────────────────────┘
```

Thanh trên thật ra là một hàng; khung trên xuống dòng chỉ vì khổ giấy.

| Vùng | Thay đổi |
|---|---|
| Thanh trên | Logo RecMedia, đồng hồ giờ 28 px ở mép phải. Bốn nút mở bảng chuyển sang thanh dọc bên phải. *Ngắt kết nối* vào menu cạnh địa chỉ máy vMix. *Giữ máy không ngủ*, *Phím tắt…* vào menu *Tiện ích* (nút ba chấm); nút *Sáng/tối* ở lại vì 17 file bài thử đang bấm nó. Đang giữ máy không ngủ hoặc đang tắt phím tắt vMix thì thanh dưới cùng ghi rõ. **Số hàng chỉ theo bề rộng cửa sổ** (một hàng từ 1024 px), không theo nội dung, để báo mất kết nối không đẩy nút GO đi |
| Thanh phát | Đếm ngược 40 px. Vạch tiến độ 3 px, màu `accent`, cập nhật bốn lần mỗi giây cho nhẹ máy; cue chờ, lặp hoặc không có thời lượng thì không hiện vạch. GO luôn đứng yên một chỗ, xanh lá khi sẵn sàng như cũ |
| Thanh bảng bên phải | Rộng 64 px, icon kèm chữ, hết cảnh phải đoán icon. Từ 900 px trở xuống thành một hàng ngang |
| Timeline | Nền trung tính, vạch cue 4 px. "Chờ GO" chưa tới lượt màu xám; **chỉ đỏ khi chương trình đang thật sự dừng chờ**. Cue đang chạy có dấu tam giác RecMedia |
| Program / Preview | Hình 16:9 lấy từ ảnh thu nhỏ sẵn có, viền tally 2 px. Gợi ý ghi rõ *ảnh thu nhỏ, không phải hình trực tiếp*. Không có ảnh thì trở về ô chữ như hiện nay |
| Danh sách input | Giữ chiều cao hàng 36 và 60 px, để không phải sửa bài thử đang kiểm chiều cao |

### 7.2. Các màn khác

| Màn | Thay đổi |
|---|---|
| Màn chào và kết nối | Logo lớn rộng 200 px. Một nút chính duy nhất: *Tạo kế hoạch* khi chưa có kế hoạch. *Kết nối* là nút phụ |
| Sửa cue, tạo lệnh | Hai cột rõ ràng, chân hộp thoại cố định, danh sách input có ảnh |
| PTZ | Cụm hướng, zoom, nét tách nhóm bằng khoảng cách. **DỪNG** tách khỏi các nút khác, rộng hết hàng |
| Replay | Nhóm lại theo việc: chọn camera, chọn tốc độ, lấy đoạn. Phím tắt thành ô phím nhỏ |
| Mixer | Fader và đồng hồ mức cao hơn, số dB thẳng cột. REC, STREAM đỏ chỉ khi đang chạy |
| Nhật ký, Cài đặt | Bảng dày, cột thẳng, lỗi có icon và chữ |
| Bàn tỷ số | Giữ hai màu đội làm điểm nhấn, phần còn lại trung tính |
| Máy tính bảng | Cùng token. Ô cue lấp đầy ngang, hết khoảng trống bên phải. Thanh dưới 9 mục giữ nguyên thứ tự |
| Ô trạng thái nhỏ | Dấu RecMedia, đếm ngược, tên cue, nút *Mở* |

### 7.3. Ngoài phạm vi

Đồ họa tỷ số và ticker đưa vào vMix (`graphic.css`) **không đổi**, vì đó là hình khán giả nhìn thấy và có thể đang dùng trong show. Muốn làm lại thì tách đợt riêng.

## 8. Icon app và khay hệ thống

- Prompter đã dùng dấu máy quay nền trong suốt. Nếu Director dùng y hệt, hai app **trông giống nhau trên thanh tác vụ**. Đề xuất: đặt dấu máy quay lên ô trắng bo góc. Logo vẫn đúng màu và rõ trên cả thanh tác vụ sáng lẫn tối.
- Khay hệ thống đang gắn chấm đỏ khi chờ GO và chấm xanh ngọc khi đang phát (`badge()` trong `background.rs`). Icon mới màu đỏ sẽ nuốt mất chấm đỏ, nên chấm phải có viền trắng dày, và chấm đang phát đổi sang màu than. Kiểm ở 16 px trên cả hai nền.
- Bộ cài: thêm `installer.ico`, hình đầu trang 150×57 và hình bên 164×314 dạng BMP.

## 9. Các giai đoạn

Mỗi giai đoạn kết thúc với app chạy được, `npm test` đạt, và ảnh trước/sau để bạn xem.

### GĐ0 · Chuẩn bị

- [x] `git init` và commit bản trước khi sửa.
- [ ] Cài 3 skill (lệnh ở mục 12). Không bắt buộc.
- [x] Ảnh gốc: `docs/img` trong commit đầu tiên. Số gốc của `tests/perf.mjs`: mở kế hoạch 500 cue 1750 ms, cuộn p95 16,8 ms, đổi khung tally 42 ms, CPU khi phát 0,8%.

**Xong khi:** có commit gốc, bộ ảnh gốc, bảng số hiệu năng gốc.

### GĐ1 · Logo, màu, chữ

- [x] Chép 2 file logo chữ vào `ui/src/shared/brand/` và `import` từ mã. Vite đưa chúng vào `/assets/…`, đường dẫn mà máy chủ cho máy tính bảng đã phục vụ sẵn, nên không phải thêm route.
- [x] Vẽ lại dấu máy quay thành SVG, thay `ui/public/logo.svg` (đường dẫn `/logo.svg` giữ nguyên).
- [x] Viết lại `tokens.css`, `base.css`. Đồng bộ `backgroundColor` trong `tauri.conf.json` và `theme-color` trong `tablet.html` để không chớp màu cũ khi mở.
- [x] Tạo bộ icon mới (`node scripts/icons.mjs`), sửa màu chấm khay trong `background.rs`.
- [x] Thêm bài thử đơn vị tính tương phản từ `tokens.css` cho cả hai giao diện.

**Xong khi:** không còn `#22b8cf` trong mã; bài thử tương phản đạt; logo đúng ở hai giao diện.

### GĐ2 · Khung app

`App.tsx`, `PlaybackBar.tsx`, `StatusBar.tsx`, `styles.css`, `sides.css`.

- [x] Đếm ngược 40 px và đồng hồ giờ 28 px.
- [x] Thanh trên, thanh phát, vạch tiến độ, thanh bảng bên phải, thanh dưới.
- [x] Kiểm ở 13 bề rộng từ 560 đến 1920 px, gồm cỡ tương đương mức phóng 125% và 150% của cửa sổ 1280 px.
- [x] Bài thử giữ nút GO đứng yên: `play.test.mjs` (sẵn sàng, đang phát, chờ GO) và `command.test.mjs` (mất kết nối, sáu bề rộng).

**Xong khi:** không chữ nào bị cắt ở các cỡ trên; GO không xê dịch giữa mọi trạng thái phát; mọi nút cũ vẫn tới được bằng bàn phím.

### GĐ3 · Timeline, Program/Preview, danh sách input

`Timeline.tsx`, `InputPanel.tsx`, `plan.css`.

- [x] Ô Program và Preview có hình 16:9, viền tally 2 px, chữ *Ảnh tĩnh* ngay trên hình. Nhãn Program tô đặc, Preview thì không. Cửa sổ thấp hơn 700 px hoặc nhiều bảng xếp chồng thì chỉ còn chữ.
- [x] Dấu cue đang chạy là tam giác của logo RecMedia (`RunningMark.tsx`).
- [x] Nút lệnh cao 28 px thay vì 24, vì bấm là gửi ngay. Hàng tiêu đề còn một dòng.
- [x] Danh sách input ở bảng hẹp: nhãn Program/Preview thành icon, nhường chỗ cho tên.

**Xong khi:** `test:perf` không kém số gốc quá 10%; nhìn ảnh chụp đen trắng vẫn phân biệt được Program và Preview.

### GĐ4 · PTZ, Replay, Mixer, đầu ra

`PtzCard.tsx`, `ReplayDesk.tsx`, `Mixer.tsx`, `Outputs.tsx`, `Fader.tsx`, `console.css`. Các file này dùng chung với máy tính bảng, nên kiểm cả hai nơi.

- [x] Mixer: fader và đồng hồ mức cao 160 px (trước 132), mức và dB nằm hai hàng thẳng cột.
- [x] Đầu ra chia hai nhóm: *Ghi và phát trực tiếp*, *Hình ra màn*. Đang ghi hoặc đang phát thì tô đỏ đặc như nhãn Program. Nhiều bảng xếp chồng thì phần này tự thu gọn, để fader Master không bị đẩy khỏi màn hình.
- [x] PTZ: **DỪNG** một mình một hàng, rộng hết thẻ.
- [x] Bàn replay chia ba nhóm: *Kênh và góc camera*, *Tốc độ và tua*, *Cắt đoạn và sự kiện*.
- [x] Sửa cuộn timeline bị giật khi mở Mixer: đồng hồ mức của cả 200 input cùng chạy hiệu ứng, kể cả dải ngoài màn hình. Giờ chỉ dải đang thấy mới chạy. Khung hình chậm giảm từ khoảng 7% còn dưới 1%.

**Xong khi:** các bài thử PTZ, mixer, replay đạt, gồm bài kiểm camera tự dừng khi mất điều khiển.

### GĐ5 · Hộp thoại, màn chào, bàn tỷ số

21 hộp thoại trong 15 file, `dialogs.css`, `score.css`. Tất cả dùng chung `Modal` trong `ui.tsx`, nên khung chỉ sửa một chỗ.

- [x] Khung chung: tiêu đề 20 px, lề 24 px, bo góc 12. Tab và hàng nút cuối đứng yên khi nội dung cuộn. Cửa sổ thấp hơn 600 px thì khung mỏng lại.
- [x] Mở hộp thoại thì tiêu điểm vào đúng ô hay nút chính. Trước đây luôn rơi vào nút Đóng, vì `autoFocus` của React chạy trước lúc hộp hiện ra; giờ dùng `data-focus`.
- [x] Sửa cue hai cột: trái là cue chạy thế nào, phải là ghi chép. Ở 1280×800 không còn phải cuộn.
- [x] Tạo lệnh: danh sách input có ảnh, chọn được bằng mũi tên, Home, End. Nút *Thêm vào cue* luôn thấy.
- [x] Màn chào: chỉ *Tạo kế hoạch* là nút chính; *Kết nối* thành nút chính sau khi đã mở kế hoạch.
- [x] Bàn tỷ số: tên đội giữ nền màu đội, nút cộng điểm chỉ còn vạch và nền pha nhạt, để đội áo đỏ không giống đèn đang lên sóng.
- [x] Bài thử đạt. Sửa hai chỗ trong `mock` và `replay` còn theo giao diện cũ, thêm bài chọn input bằng phím.

**Xong khi:** mọi hộp thoại mở, đóng bằng `Esc` và dùng được bằng bàn phím; chân hộp thoại không che nội dung ở cửa sổ cao 480 px.

### GĐ6 · Máy tính bảng và ô trạng thái nhỏ

`ui/src/tablet/`, `Mini.tsx`. Kiểm khổ iPad dọc, ngang và điện thoại.

- [x] Số cột là mức nhiều nhất; hàng ít nút hơn thì các nút giãn kín bề ngang.
- [x] Dấu tam giác RecMedia ở cue đang chạy. Đếm ngược 40 px như trên app.
- [x] Điện thoại: hết chữ 11 px, "Replay nhanh" rút thành "Nhanh". Bốn nút phát chia tỷ lệ cố định, nên "Tạm dừng" hết bị cắt mà GO vẫn đứng yên.
- [x] Ô trạng thái nhỏ có dấu máy quay, nền `bg`, rộng 420 px thay vì 380.
- [x] `web.test.mjs` và `background.test.mjs` đạt.

**Xong khi:** mọi nút từ 44 px; `web.test.mjs` và `background.test.mjs` đạt.

### GĐ7 · Chuyển động

- [x] Token thời lượng và đường cong nằm trong `tokens.css`, quy tắc gom hết vào `ui/src/shared/motion.css`. Đường cong lò xo tự tính từ hệ dao động tắt dần theo thời lượng ở mục 6, không xuất từ công cụ của Animate UI.
- [x] Chỉ nút trong khung, menu và hộp thoại co lại khi nhấn. GO, nút giữ để quay camera, DỪNG, nút đầu ra, nút lệnh trên timeline và máy tính bảng thì không.
- [x] Chế độ giảm chuyển động: bỏ co giãn và trượt, giữ mờ dần (có bài thử tự động đo hộp thoại không dời chỗ).
- [x] `test:perf`: cuộn p95 16,8 ms, đổi khung tally 42 ms, CPU khi phát 0,8%, ngang số gốc.
- [x] Bấm GO dồn dập: 10 lần liền không nhảy cóc cue nào; từ lúc bấm phím tới lúc vMix giả lập nhận lệnh chậm nhất khoảng 25 ms (`tests/ready.test.mjs`).

**Xong khi:** `test:perf` vẫn đạt mức ở GĐ3; bấm GO liên tiếp không bị hiệu ứng làm trễ.

### GĐ8 · Bộ cài, tài liệu, dọn dẹp

- [x] Hình bộ cài (`node scripts/icons.mjs` vẽ cả icon lẫn hai file BMP), `print.css` của bản xuất HTML, logo ở chân bản xuất và đầu tài liệu.
- [ ] Đã dựng bộ cài 0.3.0-beta. Còn xem hình trên trang cài thật, cần quyền quản trị.
- [x] Chụp lại ảnh và dựng lại `docs/huong-dan-su-dung.html`.
- [x] Sửa mục 16.1, 16.3 và 16.5 của tài liệu BA cho khớp màu và bố cục mới.
- [x] Chạy đủ `npm test`, `cargo test`, `npm run test:desktop`, `npm run test:perf`.

## 10. Đã chốt ngày 29/12/2026: theo cột Đề xuất

| # | Câu hỏi | Đề xuất | Phương án khác |
|---|---|---|---|
| 1 | Màu nút chính | **Trắng/đen theo logo.** Đỏ giữ riêng cho tally | Đỏ RecMedia như Middle Control: đồng bộ hơn giữa hai app, nhưng nút *Lưu* sẽ cùng họ màu với đèn đang lên sóng |
| 2 | "Chờ GO" chưa tới lượt | **Màu xám**, chỉ đỏ khi đang dừng chờ | Giữ đỏ toàn bộ như đặc tả hiện nay |
| 3 | Icon app | **Dấu máy quay trên ô trắng** | Nền trong suốt giống Prompter |
| 4 | Logo vector | Bạn gửi file AI hoặc SVG gốc nếu có | Tôi vẽ lại từ PNG 256 px |
| 5 | Git | **`git init` tại thư mục này** | Sao chép thư mục làm bản dự phòng |

## 11. Rủi ro

| Rủi ro | Cách giảm |
|---|---|
| Đổi chỗ nút làm hỏng bài thử tự động: các bài tìm nút theo tên và theo lớp CSS như `.chip`, `.go`, `.playback`, `.panel-toggles` | Giữ nguyên tên nút và các lớp này. Chỉ sửa bốn file bấm nút chuyển vào menu: `mock`, `play` (ngắt kết nối), `overlay` (giữ máy không ngủ), `command` (phím tắt) |
| Người dùng quen vị trí cũ | GO, Phát, Dừng và mọi phím tắt giữ nguyên thứ tự |
| Ảnh ở ô Program bị hiểu nhầm là hình trực tiếp | Có gợi ý ghi rõ; ô thay ảnh ngay khi đổi nguồn |
| Timeline 500 cue bị giật | Không đặt chuyển động trên hàng cue; đo sau GĐ3 và GĐ7 |
| Chưa thử với vMix, camera, iPad thật | Như hiện nay, chỉ kiểm được với thiết bị giả lập. Khóa gửi lệnh không bị đụng tới |

## 12. Lệnh cài skill

Chạy trong terminal, rồi mở phiên Claude Code mới.

```powershell
claude plugin marketplace add heydamir/unslop
```

```powershell
claude plugin install unslop@heydamir
```

```powershell
claude plugin marketplace add nextlevelbuilder/ui-ux-pro-max-skill
```

```powershell
claude plugin install ui-ux-pro-max@ui-ux-pro-max-skill
```

```powershell
claude plugin marketplace add imskyleen/animate-ui --sparse .claude-plugin
```

```powershell
claude plugin install animate-ui@animate-ui
```

Công cụ tìm kiếm của UI/UX Pro Max cần thêm Python 3. Không có Python vẫn làm được cả kế hoạch, vì các quy tắc cần dùng đã nằm trong file này.
