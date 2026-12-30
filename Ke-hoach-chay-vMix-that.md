# Kế hoạch chạy với vMix thật

Ngày lập: 29/12/2026. Trạng thái: **đã thử với vMix 30.0.0.44 thật ngày 30/12/2026 trên máy phát triển, bằng bản 1.0.0**. Bản 2.0.0 chạy lại cùng ngày trên cùng máy: mọi mục tự động đạt, gồm bốn mục mới B19 đến B22, và diễn tập 6 phút. Kết quả ghi ở cột cuối của mục 5; chạy lại bằng `node tests/real-vmix.mjs`. A3, A4, A5 chưa bấm tay trong vMix, mới kiểm một phần bằng lệnh API: thang fader, REC, External, nguồn Output 2 đến 4 và Fullscreen. Chưa thấy MultiCorder và Fullscreen bật thật. Chưa thử vMix 29 và vMix ở máy khác. App vẫn khóa cho tới khi bạn cho phép từng máy.

Phân công: phần mã và kiểm tra bằng vMix giả lập làm ở máy này. Phần thử với vMix thật do bạn làm trên máy khác, theo phiếu ở mục 5.

## 1. Tóm tắt

1. Thay khóa cứng trong mã bằng nút **Cho phép gửi lệnh tới vMix này** trong app. Mỗi máy vMix cho phép một lần, khóa lại được bất cứ lúc nào.
2. Vá hai chỗ mã đang dựa vào khóa cũ. Chỗ thứ nhất sẽ gây lỗi ngay khi mở khóa, xem mục 2.
3. Dựng bộ cài 0.2.0-beta để bạn thử trên máy khác.
4. Bạn thử theo phiếu, gửi lại gói thử. Các giả định sai về vMix được sửa theo kết quả đó.

Camera VISCA và thiết bị tally vẫn khóa bằng khóa riêng (`REAL_DEVICES`), không nằm trong kế hoạch này.

## 2. Mã hiện tại đang chặn ở đâu

Mọi lệnh tới vMix đi qua một chốt duy nhất, `Gate::open()` trong `crates/app-core/src/commands.rs`. Chốt chỉ mở khi vMix tự nhận là giả lập và ở trên chính máy này, hoặc khi địa chỉ có trong danh sách `REAL_VMIX`, hiện để trống.

(Đây là bản 0.1.0. Từ 0.2.0-beta, danh sách trong mã được thay bằng quyền theo từng máy.)

Vì chỉ có một chốt nên mở khóa không phải sửa nhiều nơi. Nhưng khi chốt mở cho một máy ở xa, các chỗ sau đổi hành vi:

| Chỗ | Chuyện gì xảy ra | Cách xử lý |
|---|---|---|
| **Tự chụp ảnh thu nhỏ** (`snapshots.rs`) | Mã coi "chốt mở" nghĩa là vMix ở cùng máy. Với vMix ở xa, app sẽ bảo máy đó ghi ảnh vào đường dẫn của máy chạy app, lặp lại theo chu kỳ (mặc định 60 giây), và không bao giờ đọc được ảnh | **Phải sửa trước khi mở khóa:** chỉ chụp khi vMix ở cùng máy. Ở xa thì dùng DP Thumbnail Server, không có thì hiện icon |
| **Title tỷ số và ticker** (`score/titles.rs`) | Chốt vừa mở là app gửi ngay mọi trường title đã ánh xạ | Lúc cho phép, app nói rõ sẽ gửi bao nhiêu trường title, và cho chọn tạm chưa gửi |
| **HTTP Request trong cue** | Chỉ gửi tới chính máy này, kể cả khi vMix đã được phép | Giữ nguyên |
| **Camera PTZ qua vMix** | Mở cùng chốt, camera thật sẽ quay | Giữ, nhưng thử sau cùng, có người đứng cạnh camera |

## 3. Cách mở khóa

- Nối tới vMix thật thì app vẫn khóa như hiện nay. Thanh phát hiện *Khóa lệnh tới vMix này*, bấm vào đó để mở hộp thoại cho phép.
- Hộp thoại ghi: địa chỉ, phiên bản, input đang lên Program, có đang ghi hay phát trực tiếp không. Nút xác nhận ghi đúng việc: *Cho phép gửi lệnh tới 192.168.1.100*.
- App nhớ theo **địa chỉ, cổng và số phiên bản chính**. Đổi máy hoặc nâng vMix từ 29 lên 30 thì hỏi lại.
- Chỉ nhận vMix 29 và 30. Bản khác vẫn khóa và nói lý do.
- **Khóa lại** nằm trong menu cạnh địa chỉ máy vMix, có tác dụng ngay, kể cả khi đang phát.
- Chỉ mở khóa được tại app. Máy tính bảng, HTTP API, MIDI và Companion không mở được.
- Đang phát thì không mở khóa được, để đồng hồ tập dượt không bất ngờ biến thành lệnh thật.
- Khi đã cho phép, thanh dưới cùng luôn hiện *Gửi lệnh tới vMix thật*.

## 4. Các bước làm

### Bước 1 · Vá chỗ dựa vào khóa cũ

- [x] `snapshots.rs`: thêm điều kiện vMix ở cùng máy. Bài thử: vMix giả lập đóng vai máy ở xa, không nhận lệnh `SnapshotInput` nào.
- [x] Rà lại mọi nơi gọi `Gate::open()` và `Gate::state()`, ghi lại phần nào tự gửi mà không cần người bấm.

### Bước 2 · Quyền theo từng máy

- [x] Lõi: danh sách máy được phép trong `settings.toml`, thay cho `REAL_VMIX`. File hỏng hoặc thiếu thì coi như chưa cho phép máy nào.
- [x] Giao diện: hộp thoại cho phép, mục *Khóa lại*, dòng trạng thái trong *Cài đặt → vMix*.
- [x] Bài thử: sai địa chỉ, sai cổng, sai phiên bản thì vẫn khóa; khóa lại giữa lúc phát thì không lệnh nào đi thêm; API và máy tính bảng không mở được khóa.
- [x] Giữ bài thử hiện có: chưa cho phép thì không lệnh nào tới vMix thật.

### Bước 3 · Công cụ để bạn gửi kết quả

- [x] Nút *Xuất gói thử vMix…* trong *Cài đặt → vMix* (chưa có trong bản 0.3.0-beta, dùng từ bản kế tiếp): gom nhật ký lệnh, nhật ký phát của hai ngày gần nhất, XML trạng thái và phiên bản vào một file ZIP. App chỉ đọc vMix, không gửi lệnh, nên xuất được cả khi chưa cho phép gửi lệnh.
- [x] Che tên input, tên cue, đường dẫn file, chữ trong title và địa chỉ mạng, ở cả XML lẫn nhật ký. Mặc định là che: thẻ lạ của bản vMix khác chỉ còn độ dài. Giữ lại mã và số input, loại input, tên trường của title, giờ và kết quả.

### Bước 4 · Bộ cài và tài liệu

- [x] Chạy trọn bộ bài thử, dựng bộ cài 0.2.0-beta.
- [x] Sửa README và hướng dẫn sử dụng: bỏ câu "chỉ gửi lệnh tới vMix giả lập", ghi rõ phần nào đã và chưa kiểm với vMix thật.
- [x] Đăng lên GitHub dạng **Pre-release**, để người khác không nhầm là bản phát sóng được.

### Bước 5 · Sửa theo kết quả thử

- [x] (30/12/2026) Sửa các giả định sai, đưa XML thật (đã che tên) vào bài thử tự động, cập nhật vMix giả lập cho giống bản thật.

## 5. Phiếu thử trên máy khác

**Trước khi thử:** dùng một show thử, không dùng show đang phục vụ. Tắt ghi, tắt phát trực tiếp, không nối đầu ra tới màn LED hay máy phát sóng. Bật *Web Controller* trong vMix. Mở cổng TCP 8088 và 8099 trên máy vMix nếu app ở máy khác.

### Phần A · Chỉ đọc, làm được ngay với bản 0.1.0 đã phát hành

Bản này vẫn khóa nên không gửi gì vào vMix.

| # | Làm | Phải thấy | Kết quả |
|---|---|---|---|
| A1 | Nối app tới vMix | Đúng phiên bản, đủ số input, đúng tên và loại | Đạt. 30.0.0.44 Trial, 8 input |
| A2 | Cắt vài lần thẳng trong vMix | Khung đỏ và xanh trong app đổi theo ngay, thanh dưới ghi *Tally tức thời* | Đạt. Tally đổi sau 36–45 ms |
| A3 | Mở *Mixer*, kéo fader trong vMix ở 0, 25, 50, 75, 100 | Ghi lại số app hiện ở từng mức | |
| A4 | Bật rồi tắt từng đầu ra trong vMix: REC, External, MultiCorder, Fullscreen | App hiện đúng trạng thái | |
| A5 | Đổi nguồn Output 2, 3, 4 và External 2 trong vMix | App hiện đúng nguồn sau tối đa 5 giây | |
| A6 | *Cài đặt → vMix → Xuất gói thử vMix…* | Gửi lại file ZIP này. Tên đã được che, nhưng vẫn nên mở xem trước khi gửi. Bản 0.3.0-beta trở về trước chưa có nút này: mở `http://<máy vMix>:8088/api` bằng trình duyệt rồi lưu thành file. **File lưu cách đó còn đủ tên input và đường dẫn, đừng đăng lên GitHub** | Đạt với vMix giả lập và một mẫu XML thật |

### Phần B · Gửi lệnh, cần bản 0.2.0-beta trở lên

| # | Làm | Phải thấy | Kết quả |
|---|---|---|---|
| B1 | Nối vMix, chưa cho phép, bấm vài nút lệnh | vMix không đổi gì | Đạt |
| B2 | Cho phép máy này | vMix không đổi gì, thanh dưới ghi *Gửi lệnh tới vMix thật* | Đạt |
| B3 | Cut, Fade, đưa lên Preview, mỗi lệnh một lần | Đúng input. Nhật ký ghi *Xong*, xem số ở cột *Mất (ms)* | Đạt. 27–42 ms |
| B4 | Đổi thứ tự input trong vMix, bấm lại nút cũ | Vẫn đúng input | Đạt |
| B5 | Khóa lại, bấm nút lệnh | Không gửi | Đạt |
| B6 | Chạy kế hoạch 5 cue, có *Chờ GO* và *Lặp đến khi GO* | Đúng giờ, GO sang cue ngay | Đạt. Cue 2 giây dài 2005 ms |
| B7 | Overlay chương trình *Luôn bật*, nhảy qua lại vài cue | Logo không nháy | Đạt. 1 lệnh overlay cho 4 lần đổi cue |
| B8 | Overlay *Nhường cue*: cue thay bảng tên trên cùng kênh | Ghi lại có nháy hay không | Đạt. Không thấy lần đọc nào trống overlay |
| B9 | Kéo fader trong app tới 25, 50, 75 | Vị trí fader trong vMix trùng với app | Đạt |
| B10 | Fade âm lượng theo cue, kéo fader khi đang fade | Tay thắng, không giật về mức cũ | Đạt. vMix bỏ qua `SetVolume` khi đang fade, app gửi lại sau fade |
| B11 | Quét một Video List không lên sóng | Đủ thời lượng, trả về mục cũ. Ghi lại vMix có tự phát khi đổi mục không | Đạt. Không tự phát |
| B12 | Bấm REC hai lần để ghi, rồi dừng | Ghi và dừng đúng | Đạt sau khi sửa. Bật 0,2–1,9 giây |
| B13 | Đổi nguồn Output 2 và External 2 từ app | Đúng nguồn, đúng Mix | Đạt sau khi sửa. External 2 chính là Output 2 |
| B14 | Replay nhanh 5, 10, 20 giây (nếu có Replay) | Đúng camera, đúng đoạn | **Chưa thử** |
| B15 | Gửi tỷ số vào title | Chữ và màu đúng, chỉ trường đổi mới gửi | Đạt. Chỉ gửi trường vừa đổi; chưa thử trường màu |
| B16 | Rút mạng 30 giây khi đang phát, cắm lại | Đồng hồ vẫn đúng, **không gửi bù** lệnh cũ | Đạt. Rút 12 giây, nối lại sau khoảng 9 giây, không gửi bù |
| B17 | Tắt vMix rồi mở lại khi app đang nối | Tự nối lại, không gửi lệnh lạ | **Chưa thử** với vMix thật |
| B18 | Camera PTZ qua vMix: quay, thả tay, zoom, nét | Thả tay là dừng. Làm sau cùng, có người cạnh camera | **Chưa thử** |
| B19 | Bấm đúp GO khi cue *Chờ GO* còn đang chạy | Sang cue kế ngay, chỉ đi một cue, lệnh chưa chạy của cue cũ bị bỏ. Cue *Tự động tiếp tục* không bị GO | Đạt (2.0.0). vMix đổi hình sau 96 ms, tính cả bấm đúp |
| B20 | Sửa thời lượng và tên cue trên bảng khi đang phát, gõ cả chữ g, p, w | Lưu đúng, vMix không nhận lệnh nào, show vẫn chạy | Đạt (2.0.0) |
| B21 | *Overlay thêm*: gõ tìm input, bật hai dòng chung kênh lần lượt, rồi Phát và Dừng | Dòng sau thay dòng trước, Dừng không tắt dòng đang bật | Đạt (2.0.0). Thay sau 39 ms, không thấy lần đọc nào trống overlay |
| B22 | Bật overlay thêm và GO sớm qua HTTP API, hai máy cùng bấm GO | Như trên, hai máy cùng bấm chỉ đi một cue | Đạt (2.0.0). Mới gọi thẳng API, chưa dùng iPad hay Stream Deck thật |

### Phần C · Diễn tập

| # | Làm | Phải thấy | Kết quả |
|---|---|---|---|
| C1 | Show 60 phút, đủ loại cue, một lần rút mạng, một lần đóng cửa sổ app | Không lệch giờ, không lệnh sai, không treo | Đạt. 61 phút, 180 cue, 24 lần GO, lệch lớn nhất 44 ms; 2 cue không gửi đúng lúc rút mạng |

**Dừng thử ngay** nếu app cắt sai input, tự gửi lệnh khi không ai bấm, hoặc GO chạy hai cue. Xuất gói thử ngay lúc đó và gửi lại trước khi thử tiếp.

Phần A và B1–B9 đạt thì mới làm tiếp B10 trở đi. Chỉ khi C1 đạt mới nên bỏ cảnh báo *chưa dùng để phát sóng*.

## 6. Những giả định phiếu thử sẽ kiểm

| Giả định | Bài kiểm | Nếu sai |
|---|---|---|
| Thang fader: biên độ = (vị trí / 100)⁴ × 100 | A3, B9 | Đổi công thức ở một chỗ |
| Thẻ `<outputs>`, nhất là External 2 | A5, B13 | Sửa bộ đọc XML |
| Chỉ số Mix bắt đầu từ 1 | B13 | Lệch một số |
| Đổi overlay cùng kênh không cần tắt trước | B8 | Thêm lệnh tắt hoặc đổi kiểu chuyển |
| vMix nhận `SetVolume` khi đang fade | B10 | Dừng fade trước khi đặt mức |
| Chọn mục Video List không tự phát | B11 | Gửi thêm lệnh dừng sau khi chọn |
| Ba bước của replay nhanh, cách nhau 80 ms | B14 | Chỉnh thứ tự hoặc khoảng nghỉ |
| Trường màu của title nằm trong thẻ `<color>` | B15 | Sửa bộ đọc XML |
| `items.json` của DP Thumbnail Server đếm từ 1 | Mở bảng Video List khi có máy chủ ảnh | Lệch một số |

**Kết quả ngày 30/12/2026:** đúng: thang fader, chỉ số Mix từ 1, đổi overlay cùng kênh, chọn mục Video List. Sai, đã sửa hoặc đã phòng sẵn: External 2 không có thẻ riêng; vMix bỏ qua `SetVolume` khi đang fade; `StartRecording` trả lời *completed* mà có thể chưa ghi. Chưa kiểm: replay, trường màu của title, `items.json`.

## 7. Rủi ro

| Rủi ro | Cách giảm |
|---|---|
| Lệnh thật vào show đang phát sóng | Khóa mặc định, hỏi theo từng máy, không mở được khi đang phát, thử trên show riêng |
| Hai app cùng điều khiển một vMix | App luôn đọc lại trạng thái vMix trước khi bật tắt, nhưng hai người vẫn có thể cắt ngược nhau. Chỉ một máy phát kế hoạch |
| Người lạ tải bản beta từ GitHub | Đăng dạng Pre-release, giữ cảnh báo ở đầu trang |
| Ai trong mạng LAN cũng gọi được API của vMix | Đây là đặc điểm của vMix. Chỉ dùng mạng riêng của ê-kíp |

## 8. Đã chốt ngày 29/12/2026: theo cột Đề xuất. Câu 3 còn chờ trả lời

| # | Câu hỏi | Đề xuất |
|---|---|---|
| 1 | App nhớ máy đã cho phép, hay hỏi lại mỗi lần mở? | **Nhớ**, vì hỏi mỗi lần thì người dùng sẽ bấm theo quán tính |
| 2 | Bản beta đăng ở đâu? | **Pre-release trên GitHub**, tiện tải ở máy khác |
| 3 | Máy thử chạy vMix 29 hay 30, app cài cùng máy hay máy khác? | Cho mình biết để chuẩn bị đúng phiếu |
