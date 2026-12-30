# RecMedia Director: tài liệu kỹ thuật

Giới thiệu, cách cài và cách dựng nhanh nằm ở [README](../README.md). File này ghi chi tiết hành vi, API, bộ giả lập, cách kiểm tra và các biên bản thử.

Điều khiển vMix theo rundown, dành cho Windows. Lõi viết bằng Rust, vỏ Tauri 2, giao diện React.
Các mã BR, FR, NFR và số mục trong mã nguồn trỏ tới tài liệu đặc tả nội bộ, không nằm trong kho này.

**Đang ở giai đoạn 7.** Tài liệu cho người dùng: [huong-dan-su-dung.html](huong-dan-su-dung.html). Đã có: soạn kế hoạch (timeline, sửa cue, gắn lệnh), lưu `.rmplan`, nhập `.dplan`, nối kế hoạch con,
ảnh thu nhỏ của input, Mock Mode, xuất HTML và CSV, và phát chương trình: GO, chạy cue theo thời lượng, Chờ GO, lặp, hẹn giờ,
overlay hai cấp, chuyển danh mục vMix (CAT), bấm nút lệnh để chạy ngay, fade âm lượng, định tuyến bus,
đặt mọi video về đầu, điều khiển nhanh từng input, khung tally trên nút lệnh, phím tắt vMix, giữ máy không ngủ,
màn hình nhật ký và Cài đặt, ảnh và thời lượng từng mục của Video List, chạy tiếp ở khay hệ thống khi đóng cửa sổ,
mixer và nhóm âm lượng, điều khiển đầu ra, replay nhanh và bàn replay, HTTP API, trang điều khiển cho máy tính bảng,
camera PTZ, đầu ra tally, MIDI và joystick, bảng tỷ số 28 môn, ticker, cấu hình Companion cho Stream Deck, và camera PTZ tự bám khuôn mặt.
Phần gửi lệnh đã thử với vMix 30.0.0.44 thật ngày 30/12/2026, kết quả ở [Ke-hoach-chay-vMix-that.md](../Ke-hoach-chay-vMix-that.md). Chưa thử với vMix 29. Chưa thử với camera, thiết bị tally, bàn MIDI, joystick, Companion hay Stream Deck thật nào.

**App chỉ gửi lệnh tới vMix giả lập trên chính máy này, hoặc tới vMix thật mà người dùng đã cho phép tại app.** Chưa cho phép thì đồng hồ vẫn chạy để tập dượt, nhưng không lệnh nào được gửi.
Chốt duy nhất là `Gate` trong `crates/app-core/src/commands.rs`. Quyền gồm địa chỉ, cổng và số phiên bản chính (chỉ 29 và 30), lưu ở `allowed_vmix` trong `settings.toml` và được tính lại mỗi lần trạng thái kết nối đổi (`Publish` trong `connection.rs`). Chỉ cửa sổ app mở được, không mở được khi đang phát. Khi đã cho phép, thanh dưới cùng luôn hiện *Gửi lệnh tới vMix thật*.

**Camera VISCA và thiết bị tally cũng vậy: chỉ nhận đích 127.0.0.1.** Khóa thứ hai này nằm ở `REAL_DEVICES` trong `crates/outbound/src/lib.rs`, đang để trống.
Khai báo địa chỉ khác vẫn lưu được, nhưng app báo *Bị khóa* và không gửi gói tin nào. Xem *Thử với thiết bị thật* để biết cách mở.

Ảnh thu nhỏ lấy từ DP Thumbnail Server trên máy vMix (cổng 8098, đổi trong *Cài đặt → Ảnh thu nhỏ*).
Không có máy chủ đó thì app tự chụp bằng `SnapshotInput`, chỉ khi vMix ở chính máy này, vì vMix ghi ảnh ra đĩa của nó.

| Phím | Việc |
|---|---|
| `P` | Phát từ cue đang chọn, tạm dừng, phát tiếp |
| `G` | GO: sang cue kế khi đang chờ hoặc khi cue Chờ GO còn đang chạy, hoặc bắt đầu phát |
| `W` | Bật, tắt Chờ GO cho cue đang chạy |
| `1` đến `9`, `0` | Đưa input 1–10 lên Preview |
| `F1` đến `F10` | Cut input 1–10 vào Program |
| `C`, `Ctrl+Enter` | Cut từ Preview sang Program |
| `Space` `R` `N` `B` `L` | Phát/tạm dừng, từ đầu, mục kế, mục trước, lặp ở Preview. Thêm `Shift` để áp cho Program |
| `Ctrl+Shift+1` đến `8` | Bật, tắt ngay kênh overlay đó trong vMix |
| `,` `.` `/` | Replay nhanh theo ba mốc thời gian của camera đang chọn, khi mở bảng Replay |
| `Esc` | Dừng replay, khi mở bảng Replay |

Từ dòng `1` trở xuống là phím tắt vMix: tắt được ở menu *Tiện ích → Phím tắt…* trên thanh trên cùng, không chạy khi đang gõ hoặc khi mất kết nối.

Bấm nút lệnh trên timeline là **gửi ngay**, bấm chuột phải để sửa, nhân bản, xóa. Muốn chọn cue thì bấm vào tên cue hoặc chỗ trống.
Bấm vào ô chữ của cue **đang chọn** là sửa ngay trên bảng (`CellInput` trong `Timeline.tsx`). Mỗi ô là một bước hoàn tác. Lúc đang gõ, các phím tắt nhường ô nhập.
Nút có khung đỏ nền đỏ nhạt là input của lệnh đang lên Program, khung xanh lá là đang ở Preview.

Fade âm lượng, bus bật thêm khi input lên Program và tự đặt mọi video về đầu trước khi phát nằm trong *Thông tin*, mặc định đều tắt.
Từng lệnh tắt riêng được fade và bus trong trình tạo lệnh.

Mỗi input trong bảng vMix có bốn nút: Preview, Cut, phát lại từ đầu, phát/tạm dừng. Các nút này gửi đúng một lệnh vMix, không kèm fade và bus.
Nút cạnh ô tìm input đặt mọi video về đầu; nếu có video đang chạy trên Program thì phải bấm lần nữa.

Video List có nút *n mục* để mở từng mục: ảnh, thời lượng, kéo hoặc thêm vào cue. Có máy chủ ảnh thì app đọc được hết từ đó.
Không có thì *Quét cả danh sách* chọn lần lượt từng mục trong vMix để đọc thời lượng và chụp ảnh, xong thì trả về mục cũ.
Không quét được khi đang phát, khi danh sách đang lên sóng, trong Mock Mode và khi vMix đang bị khóa.

**Đóng cửa sổ khi đang phát hoặc đang chờ hẹn giờ thì app chạy tiếp**: có biểu tượng ở khay hệ thống và một ô trạng thái nhỏ luôn nằm trên cùng.
Mở lại bằng nút trên ô đó, bằng khay, hoặc mở app lần nữa. Muốn thoát hẳn thì chọn *Kế hoạch → Thoát app* hoặc *Thoát app…* ở khay.

## Bàn điều khiển

Thanh dọc ở mép phải (nằm ngang khi cửa sổ hẹp hơn 900 px) bật tắt các bảng: vMix, PTZ, Replay, Mixer. Cửa sổ rộng từ 1700 px thì các bảng đứng cạnh nhau, hẹp hơn thì xếp chồng.

**Mixer.** Kéo fader theo quãng tay di chuyển, chạm vào giữa thanh thì mức không nhảy. Nút dưới fader đưa mức về 0 rồi trả lại đúng mức cũ, khác với mute của vMix.
Nhóm âm lượng giữ cân bằng giữa các thành viên khi kéo chung. Nhóm, dải đã ghim và thời gian fade lưu cùng kế hoạch.
Dải đang tắt trong mixer thì fade của cue cũng không tự bật tiếng lại.

**Đầu ra.** REC, STREAM, FTB, EXT, MULTICORDER, FULLSCREEN và ghi replay đều phải bấm hai lần, cách nhau ít nhất 0,4 giây. Bấm đúp hay giữ Enter chỉ tính là một lần.
Chọn nguồn cho Output 2–4, External 2, Fullscreen 1–2 xong phải bấm *Đổi*.

**Replay.** Đặt số camera, tên và ba mốc thời gian bằng nút bút chì. Replay nhanh chỉ dùng được khi đang ghi replay. Bàn replay đầy đủ hiện khi nối vMix 30.

## Camera PTZ

Mở bảng PTZ, bấm nút bút chì để khai báo camera. Hai kiểu:

* **VISCA over IP**: app gửi thẳng tới camera, chạy cả khi chưa nối vMix. Có Sony UDP 52381, VISCA qua UDP 1259 và TCP 5678.
* **vMix**: camera đã cài PTZ trong vMix. Mỗi preset là một input ảo; lưu preset lần đầu sẽ tạo thêm input trong vMix nên app hỏi trước.

Giữ mũi tên, zoom, nét hoặc kéo joystick ảo để quay, thả ra là dừng. Bấm **STORE** rồi chọn số để lưu preset.
Biểu tượng tay cầm chọn camera mà MIDI và joystick điều khiển.

**Mất nguồn điều khiển thì camera tự dừng trong 500 ms** (BR-36): máy tính bảng rớt mạng, app treo, đóng cửa sổ, chuyển sang cửa sổ khác, rút tay cầm.
Camera mất mạng đúng lúc đang quay thì lệnh dừng được giữ lại và gửi ngay khi có mạng. Nếu tiến trình app bị tắt ngang thì không còn ai gửi lệnh dừng.

### Tự động bám khuôn mặt

Bút chì ở bảng PTZ → sửa camera → *Tự động bám khuôn mặt*, điền **Địa chỉ hình của camera**:

* `http://…` là địa chỉ trả về **một ảnh JPEG** mỗi lần hỏi (thường có chữ `snapshot` trong tài liệu camera). Không cần cài gì thêm.
* `rtsp://…` hoặc `srt://…` cần **ffmpeg từ bản 5.1** nằm trong PATH. App không kèm và không tự tải ffmpeg.
  Trên camera nên đặt: H.264, 1280×720 (luồng phụ cũng được), **25 hình mỗi giây trở lên**, hình I mỗi 1–2 giây, độ trễ SRT từ 60 ms trở xuống. Thưa hoặc trễ hơn thì app nói rõ và không lái.
* Tên và mật khẩu viết trong địa chỉ: `rtsp://tên:mật-khẩu@192.168.1.50/1`. Mật khẩu có `/`, `@`, `:` thì viết `%2F`, `%40`, `%3A`.

Bấm *Bật* trên thẻ camera, trên trang PTZ của máy tính bảng, bằng hành động *Bật/tắt tự bám* của MIDI, hoặc `/api/ptz/track`. Thẻ camera nói rõ đang tìm, đang bám, hay vì sao chưa bám được.

* **Chạm vào nút điều khiển là camera theo tay ngay**, tự bám nghỉ 4 giây kể từ lần chạm cuối. Nút **DỪNG** tắt hẳn tự bám.
* *Khi lên sóng*: *Nhẹ nhàng* quay chậm, đổi tốc độ từ từ và không tự về Home; *Đứng yên*; *Bình thường*.
* *Khi mất khuôn mặt* quá 2,5 giây: về Home, về preset, hoặc giữ nguyên.
* App biết camera đang lên sóng nhờ *Input để bật đèn tally*. Chưa chọn input, hoặc mất nối vMix, thì app coi như **đang lên sóng**.
* Nhiều người trong hình thì bám người đầu tiên tới khi mất hẳn người đó, không nhảy qua lại.
* Mất hình, hình đứng, mạng nghẽn hay bộ nhận diện treo thì camera tự dừng trong 500 ms. Riêng luồng RTSP hoặc SRT mà đứng hình đúng lúc camera vừa bắt đầu quay thì có thể mất tới khoảng 0,9 giây.
* Mở app thì tự bám luôn tắt.

App chỉ tìm xem có khuôn mặt ở đâu, **không nhận dạng là ai**. Bộ nhận diện (YuNet, giấy phép MIT) nằm sẵn trong app và chạy trên máy này. Hình chỉ nằm trong RAM, không lưu và không gửi đi đâu. Mật khẩu camera lưu dạng chữ thường trong `ptz.json`, và nằm trong dòng lệnh của ffmpeg khi đang chạy.

Đèn tally trên camera có ba mức: *Tắt*, *Bật*, *Theo input*. vMix không có lệnh cho đèn này, nên chỉ dùng được với camera qua VISCA.

## Đầu ra tally

*Cài đặt → Đầu ra tally*. Mỗi quy tắc gồm input, điều kiện (Program, Preview, cả hai), giao thức (UDP, TCP, OSC, HTTP, TSL 3.1), đích và nội dung.
Biến dùng được: `{input}` là số input, `{state}` là `program`, `preview` hoặc `off`, `{tally}` là 1 hoặc 0. UDP và TCP nhận thêm `\r`, `\n`, `\x0D`.
*Thử bật*, *Thử tắt* chạy cả khi công tắc chung đang tắt. Đích hỏng thì báo ngay trên quy tắc đó, quy tắc khác vẫn chạy.
Mất kết nối vMix quá 3 giây, vào Mock Mode hoặc thoát app thì mọi đèn đang sáng được tắt.

## MIDI và joystick

Nút hình đàn trên thanh trên cùng. Bật *Dùng bàn MIDI* hoặc *Dùng tay cầm và joystick*, bấm *Thêm phép gán → Học tín hiệu*, chạm vào thiết bị, rồi chọn hành động.
Có thiết bị ảo để thử khi chưa có thiết bị. Phép gán lưu trong `midi.json`, xuất và nhập được bằng file.

* Núm xoay vô tận có ba cách gửi bước tùy hãng. Xoay mà mức nhảy lung tung thì đổi *Kiểu núm*.
* Windows chỉ đưa tín hiệu joystick khi cửa sổ app đang được chọn. MIDI thì chạy cả khi app ở dưới nền.
* Lưu preset của camera qua vMix từ bàn MIDI chỉ ghi đè preset đã có, không tạo input mới.

## Bảng tỷ số và ticker

Nút hình cúp trên thanh trên cùng, hoặc trang SCORE và TICKER trên điện thoại, máy tính bảng. Mọi máy cùng sửa một trận, bấm cùng lúc thì lần nào cũng được tính.

1. *Đội và môn*: chọn môn, tên đội, viết tắt, màu, logo. Luật mặc định theo luật thi đấu hiện hành, sửa được từng số. Đổi luật giữa trận thì tỷ số giữ nguyên.
2. *Điều khiển*: đồng hồ, điểm, lỗi, hội ý, sang hiệp. Chạm vào đồng hồ để gõ giờ. **Hoàn tác** lùi tối đa 100 bước và ghi rõ sắp lùi việc gì.
3. Hết set, app dừng ở đó chờ bấm *Sang set kế*. Nhờ vậy hai người cùng bấm điểm cuối thì điểm thừa không rơi sang set sau.

**Đưa lên hình có hai cách:**

* **Title của vMix**: *Title vMix → Thêm title…*. App tự ánh xạ theo tên trường (`HomeScore.Text`, `Clock.Text`…), sai thì chọn lại. App chỉ gửi giá trị vừa đổi.
  Logo gửi bằng đường dẫn file trên máy chạy app, nên chỉ dùng được khi vMix ở cùng máy.
* **Trang web nền trong 1920×1080**: thêm Web Browser input (vMix) hoặc Browser source (OBS) với địa chỉ ghi ở *Đồ họa*. Có bốn kiểu Bar, Broadcast, Minimal, Table. Cần bật Web Controller.

Ticker có trang cuộn hoặc lật (`/ticker/overlay`), RSS (`/ticker/feed.rss`), JSON (`/ticker/data`), hoặc gửi vào một trường title. Bật *Tỷ số ở đầu* thì mục đầu tự đổi theo trận.

Các địa chỉ `/score/…` và `/ticker/…` **không cần PIN**: ai vào được mạng đó đều xem được tỷ số, tên đội, logo và tin đang chạy, nhưng không sửa được gì.

## Stream Deck qua Companion

App xuất file cho **Bitfocus Companion 5.1.5** và module *Generic: HTTP Requests* 3.2.0. App không cài hay chạy Companion.
File được kiểm theo mã nguồn của đúng hai bản đó, và mọi nút đã được gọi thử vào app. **Chưa nhập thử vào Companion thật.**

**Xuất từ app**

1. Bật *Cài đặt → Web Controller* và đặt PIN. Companion ở máy khác thì chọn thêm *Máy trong mạng LAN*.
2. Mở kế hoạch, *Xuất → Companion*. Chọn mẫu Stream Deck, các trang, và thời điểm nút đổi đỏ.
3. Để nguyên *Để trống, tôi tự điền trong Companion*, rồi *Lưu cấu hình Companion*.

**Nhập vào Companion**

1. Trong Companion, mở *Modules*, tìm *Generic: HTTP Requests*, cài bản 3.2.0 nếu chưa có.
2. Nếu đang dùng Companion cho việc khác, xuất một bản sao lưu ở *Import / Export* trước.
3. *Import / Export → Import*, chọn file `.companionconfig`, mở tab **Buttons**. Chọn từng trang trong file và trang trống sẽ nhận nó, **theo đúng thứ tự và liền nhau**, vì phím sang trang tính theo khoảng cách.
   Ở lần nhập đầu chọn tạo kết nối mới cho `recmedia`, các trang sau chọn lại kết nối đó.
   **Đừng bấm Full Import**, trừ khi Companion còn trống: nó xóa cấu hình đang có.
4. Mở *Connections → recmedia*, gõ PIN của Web Controller vào ô **Password**. Tên đăng nhập giữ nguyên `companion`, để nhật ký ghi đúng nguồn.
5. Ở *Surfaces*, chọn trang đầu cho Stream Deck. Nút *Còn lại* phải tự đổi khi phát cue.

Chọn *Ghi PIN vào file* thì khỏi bước 4, nhưng **ai có file đó đều điều khiển được show**. App chỉ giữ PIN dạng băm nên phải gõ lại PIN lúc xuất.

**Cần biết khi dùng**

* **Nút quay camera chỉ nhích một nấc (250 ms) mỗi lần bấm**, giữ cũng vậy. Companion không báo khi deck bị rút dây lúc đang giữ nút, nên không có cách giữ để quay mà vẫn chắc chắn camera sẽ dừng (BR-36). Trên Stream Deck + XL có núm PAN và TILT.
* Phát từ cue, chuyển cue, REC, STREAM, FTB và các đầu ra phải **giữ một giây**. Các nút khác chạy ngay khi bấm.
* Nút lệnh gắn với kế hoạch lúc xuất. Thêm, xóa cue hoặc lệnh thì xuất và nhập lại.
* Đổi PIN thì gõ lại PIN trong kết nối `recmedia`. Đổi cổng thì xuất lại.

## Dùng với máy tính bảng

1. Trong app: *Cài đặt → Web Controller*, đặt PIN 4–8 số rồi bật.
2. Chọn *Máy trong mạng LAN*. Mặc định app chỉ nghe trên chính máy này.
3. Windows hỏi quyền mạng ở lần đầu: chỉ chọn mạng riêng (Private). Nếu lỡ từ chối thì vào *Windows Security → Firewall & network protection → Allow an app through firewall*, tìm RecMedia Director và bật cột Private.
4. Quét mã QR bằng máy tính bảng cùng mạng Wi-Fi, nhập PIN một lần. Máy có nhiều card mạng thì thử lần lượt các địa chỉ được liệt kê.
5. Trên iPad, đặt *Cài đặt → Màn hình & Độ sáng → Tự động khóa* thành *Không* khi trực. Trang không tự giữ màn hình sáng được, vì trình duyệt chỉ cho phép việc đó với địa chỉ HTTPS.

Nên thử theo thứ tự: chạm một nút lệnh, hai máy cùng bấm GO, kéo fader, nhấn giữ nút lệnh, giữ nút quay camera rồi tắt Wi-Fi, xoay ngang dọc, bật Wi-Fi lại, đóng cửa sổ app khi đang phát.
Cần Safari 17 hoặc Chrome 120 trở lên. Lệnh từ máy tính bảng đi qua cùng một chốt, nên máy vMix chưa được cho phép tại app thì máy tính bảng cũng không gửi được.

Dữ liệu trong LAN không mã hóa, nên chỉ dùng trên mạng riêng của ê-kíp. Đổi PIN thì mọi máy phải nhập lại.

## HTTP API

Cổng 8570, đường dẫn và tên lệnh theo mục 14.3 của đặc tả. Gửi PIN trong header `X-DP-Pin`:

```powershell
curl.exe -H "X-DP-Pin: 1234" "http://127.0.0.1:8570/api/plan/cmd?cmd=go"
curl.exe -H "X-DP-Pin: 1234" "http://127.0.0.1:8570/api/plan"
curl.exe -N "http://127.0.0.1:8570/api/events?pin=1234"
```

| Đường dẫn | Nội dung gửi |
|---|---|
| `/api/fire` | `buttonId`: mã lệnh trong `/api/surface`, `ovl:1` đến `ovl:8`, `extra:<mã>` cho dòng overlay thêm (mã ở `overlays.extras` của `/api/surface`), `cat:Red`. `alt`: `restart` hoặc `playpause` |
| `/api/plan/cmd` | `cmd`, `value`. Lệnh `go` nhận thêm `held` là mã cue đang phát mà người bấm thấy; khác với cue đang phát thật thì bị bỏ qua. Không gửi `held` thì hai lần `go` cách nhau quá 300 ms sẽ đi hai cue nếu cue sau đặt Chờ GO, kể cả khi nó chưa hết giờ. `cue` nhận số cue từ 1 |
| `/api/mixer/set` | `id`: `bus:M`, `input:<khóa>`, `group:<mã>`. Kèm `level` 0–100, `step` (tăng giảm so với mức hiện tại) hoặc `on` |
| `/api/mixer/fn` | `fn`: `StartRecording`, `StopStreaming`, `FadeToBlackOn`, `SetOutput2`… Hàm ngoài danh sách cho phép bị từ chối |
| `/api/replay/cmd` | `cmd`, `value`. Thêm `quick` với `{"camera":2,"seconds":10}` |
| `/api/score`, `/api/score/cmd` | Tỷ số. `cmd`: `add` `set` `foul` `timeout` `next` `undo` `clock`… kèm `side` là `home` hoặc `away`. `/api/score/sports` là danh mục môn |
| `/api/ticker`, `/api/ticker/cmd` | Ticker. `cmd`: `add` `edit` `shift` `show` `remove` `score` `mode` |
| `/api/plan/img/{tên}.png` | Ảnh nút 144×144: `go` `play` `current` `next` `remaining` `rec` `stream` `cam` `ovl1`…`ovl8` `extra-<mã>`. `?warn=` là số giây đổi đỏ |
| `/api/ptz` | Trạng thái mọi camera. `/api/ptz/cameras` là danh sách gọn, `/api/ptz/vmix` là các input khai báo được làm camera |
| `/api/ptz/cmd` | `camera` (để trống là camera đang chọn), `cmd`, `value`. Xem dưới bảng |
| `/api/ptz/favs` | GET: preset của `camera`. POST: `number`, thêm `store: true` để lưu, `create: true` để cho vMix tạo input ảo |
| `/api/ptz/track` | GET: tự bám của mọi camera. POST: `camera`, `on` (`true`, `false`, `"toggle"`), `onAir` (`gentle` `still` `normal`), `lost` (`home` `preset` `stay`), `lostPreset` 1–8. Chỉ đổi những mục có gửi |
| `/api/events` | SSE: `surface`, `playback`, `plan`, `vmix`, `mixer`, `ptz`, `score`, `titles`, `ticker`, `thumbs`. `?only=levels` cho đồng hồ mức |

Lệnh `/api/ptz/cmd`: `left` `right` `up` `down` `upleft` `upright` `downleft` `downright` `zoomin` `zoomout` `focusnear` `focusfar` (`value` là tốc độ 1–100),
`move` (`pan`, `tilt`, `zoom`, `focus` từ −1 đến 1), `stop` `home` `focusauto` `preset` `store` `speed` `light` `select` `camnext` `camprev`.
**Các lệnh quay phải gửi lại ít nhất mỗi 300 ms khi còn giữ**, nếu không camera tự dừng sau 400 ms. Gửi kèm `holder` (mã riêng của nơi gửi) và `seq` tăng dần thì tin tới muộn bị bỏ.
Nơi chỉ báo được lúc bấm thì dùng `nudge` với `value` là hướng: camera nhích 250 ms rồi tự dừng.

Trả lời: 200 là xong, 400 lệnh hoặc giá trị sai, 401 sai PIN, 404 không có nút hoặc cue đó, 409 hiểu lệnh nhưng lúc này không làm được, 429 đang bị khóa vì sai PIN.
Nơi không đặt được header thì đăng nhập kiểu Basic với mật khẩu là PIN. Tên đăng nhập `companion` làm nhật ký ghi nguồn là Companion.

## Chạy thử

Cần Rust stable, Node 24 trở lên và WebView2.

```powershell
npm ci
npm run sim          # cửa sổ 1: vMix giả lập ở cổng 8088 và 8099
npm run tauri dev    # cửa sổ 2: app, bấm "vMix chạy trên máy này"
```

Đổi trạng thái vMix giả lập bằng trình duyệt: `http://127.0.0.1:8088/api/?Function=Cut&Input=3`.
Các tùy chọn: `npm run sim -- --help`. Hay dùng: `--auto 3` tự chuyển camera, `--inputs 200` thử show lớn, `--no-push` giả lập cổng 8099 bị chặn, `--thumb-port 8098` kèm máy chủ ảnh, `--as-real` tự nhận là vMix thật để thử khóa và nút cho phép, `--version 30.0.0.12` để thử bàn replay.

Camera và thiết bị tally giả lập:

```powershell
npm run sim:devices   # ba camera VISCA ở cổng 52381, 1259, 5678; máy nhận tally ở UDP 4000, TCP 4001, HTTP 4080
```

Mỗi camera giả lập có hình của một trường quay ảo, camera quay thì khuôn mặt vẽ dịch theo. Địa chỉ hình là `http://127.0.0.1:4080/_picture/sony.jpg` (hoặc `udp.jpg`, `tcp.jpg`).
Mở `http://127.0.0.1:4080/_set?people=0&walk=12:10` để người đi qua lại, `people=-10,15` là hai người, `feed=frozen` là hình đứng, `view=12` là zoom gần. `npm run sim:devices -- --help` liệt kê hết.
Cổng 4554 (RTSP) và 4560 (SRT) của bộ giả lập chỉ dành cho `fake-ffmpeg` trong kiểm thử, ffmpeg thật không đọc được.

Khai báo camera với địa chỉ `127.0.0.1` và các cổng trên. Xem các gói đã nhận ở `http://127.0.0.1:4080/_seen`, trạng thái camera ở `/_cameras`.
`/_set?camera=tcp&off=1` tắt nguồn một camera, `mute=1` làm nó thôi trả lời.

Trang máy tính bảng lấy từ `dist`, nên khi chạy `tauri dev` phải `npm run build` trước.
Mở `http://127.0.0.1:8088/_requests` để xem app đã gửi những yêu cầu nào, `/_commands` để xem riêng các lệnh kèm thời điểm.

## Bộ cài và tài liệu người dùng

```powershell
npm run build:installer    # target\release\bundle\nsis\RecMedia Director_2.0.0_x64-setup.exe
```

Lệnh này gom giấy phép thư viện, dựng tài liệu, rồi mới dựng app và bộ cài. Icon app và hình trong bộ cài vẽ bằng `node scripts/icons.mjs`, chỉ cần chạy lại khi đổi logo. Lần đầu trên máy mới, Tauri tải NSIS từ GitHub.

* **Chưa ký số.** Có chứng chỉ thì thêm `bundle.windows.signCommand` trong `apps/desktop/tauri.conf.json`.
* Cài cho cả máy vào `C:\Program Files\RecMedia Director`, chỉ có tiếng Việt. Máy thiếu WebView2 thì bộ cài tự tải từ Microsoft.
* **Bộ cài không bao giờ tắt app đang chạy** (`apps/desktop/windows/hooks.nsh`): cài thường thì nhắc người dùng tự thoát, cài im lặng thì dừng với mã 5. Mẫu có sẵn của Tauri tắt app luôn, có thể làm hỏng chương trình đang phát.
* Gỡ mà chọn *Xóa dữ liệu ứng dụng* thì xóa đúng những file app tạo ra. **Thêm file cấu hình mới thì phải thêm tên vào `hooks.nsh`.**
* Bộ cài không tự mở tường lửa. Windows hỏi khi người dùng bật Web Controller cho mạng LAN.
* `scripts/licenses.mjs` dừng lại nếu gặp thư viện có giấy phép lạ.

Thử cài, chạy, cài đè, gỡ (PowerShell mở bằng Run as administrator, máy chưa cài app và chưa có dữ liệu của app):

```powershell
powershell -ExecutionPolicy Bypass -File tests\install-check.ps1 -Installer "target\release\bundle\nsis\RecMedia Director_2.0.0_x64-setup.exe"
```

Tài liệu người dùng viết ở `docs/huong-dan.html`, ảnh ở `docs/img`. `npm run build:manual` gộp thành một file `docs/huong-dan-su-dung.html`, mở được từ *Kế hoạch → Hướng dẫn sử dụng*.
Chữ trong thẻ `<b>` phải đúng như trên app, script đối chiếu với `vi.ftl` và báo lỗi nếu lệch. Đổi giao diện thì chụp lại ảnh bằng `node scripts/manual-shots.mjs` (cần `npm run build:debug` trước).

## Kiểm tra

```powershell
cargo test --workspace     # lõi, chạy với vMix giả lập trên loopback
npm test                   # tìm kiếm, định dạng, đủ chuỗi tiếng Việt
npm run build:debug        # EXE debug, cần trước lệnh dưới
npm run test:desktop       # app thật trong WebView2; cần cổng 8099 trống nên phải tắt vMix. Phần máy tính bảng dùng Edge
npm run test:perf          # đo với 500 cue, 5000 lệnh, 200 input, và CPU khi tự bám
```

Thử với **vMix thật** đang mở trên máy này, chỉ trên show thử (thấy input lạ thì dừng ngay). Danh sách input mẫu nằm ở đầu file:

```powershell
node tests/real-vmix.mjs          # phiếu thử phần A và B, khoảng 1,5 phút
node tests/real-vmix.mjs C1 60    # diễn tập 60 phút
```

Thử RTSP và SRT với ffmpeg thật và hình H.264, vẫn chỉ trong máy này. Dự án không kèm ffmpeg nên phải chỉ đường dẫn:

```powershell
$env:FFMPEG = "C:\đường\dẫn\ffmpeg.exe"; node --test tests/ffmpeg.test.mjs
```

`test:desktop` có hai phần. Các file `ptz`, `track`, `list`, `controls`, `mixer`, `mock`, `plan`, `inline`, `replay`, `background` chạy lần lượt ở phần sau: chúng giữ hoặc kéo chuột, hay cần cửa sổ của mình đứng trước. Cửa sổ của file khác mở lên đúng lúc đó sẽ lấy mất focus, làm mất thao tác kéo và làm camera dừng (đúng BR-36). Viết thêm bài thử có giữ chuột thì đưa file đó vào phần này. Trong lúc chạy đừng dùng máy.

Chạy `cargo test` một mình, đừng dựng bộ cài hay chạy bài khác cùng lúc: các ca tự bám khuôn mặt đo thời gian thật, máy đói CPU thì app báo hình chậm và không lái, nên ca thử hỏng.

Thử bản phát hành thay cho bản debug: `$env:RECMEDIA_DIRECTOR_EXE = "target\release\recmedia-director.exe"; npm run test:desktop`.

Mọi ca thử chạy với thư mục cấu hình tạm (`RECMEDIA_DIRECTOR_CONFIG`). Khi biến này có mặt, app không bao giờ mở bàn MIDI hay joystick của máy, và không tự chạy ffmpeg có sẵn trên máy: chỉ dùng file ghi ở `RECMEDIA_DIRECTOR_FFMPEG`.

## Thử với thiết bị thật

Chưa có thiết bị thật nào được thử. Làm lần lượt từng loại, ngoài giờ phát sóng, và ghi vào biên bản ở cuối mục.

**MIDI và joystick** không cần sửa mã. Đóng phần mềm khác đang dùng bàn MIDI, cắm thiết bị, mở màn *Gán thiết bị*, bật công tắc rồi học tín hiệu.
Có thể dùng cùng `npm run sim` và `npm run sim:devices` để không đụng tới vMix và camera thật.

**Camera VISCA và thiết bị tally** đang bị khóa. Mở từng thiết bị một:

1. Ghi lại địa chỉ IP và cổng của đúng thiết bị đó.
2. Thêm vào `REAL_DEVICES` trong `crates/outbound/src/lib.rs`, ví dụ `("192.168.1.50", 52381)`. Chỉ đúng địa chỉ và đúng cổng đã ghi mới nhận được gói tin.
3. Sửa ca thử `only_this_machine_until_a_device_is_agreed` cho khớp, chạy lại `cargo test`, rồi build lại app.

**Camera qua vMix** đi cùng quyền của máy vMix: cho phép gửi lệnh tới vMix đó tại app là điều khiển được camera, không cần sửa mã.

**Hình để bám khuôn mặt** cũng đi qua khóa này. Cổng hình khác cổng VISCA, nên phải thêm một dòng riêng, ví dụ `("192.168.1.50", 554)` cho RTSP hoặc `("192.168.1.50", 80)` cho JPEG.

Nên thử theo thứ tự: quay từng hướng ở tốc độ thấp, thả tay, zoom, nét, Home, STORE và gọi lại, rồi mới tới các ca mất kết nối.
Đứng cạnh camera ở lần đầu, và biết cách ngắt điện nó.

### Biên bản thử GĐ4

Điền khi thử. Để trống nghĩa là chưa thử.

| # | Nội dung | Thiết bị, phiên bản firmware | Ngày, người thử | Kết quả | Ghi chú |
|---|---|---|---|---|---|
| 1 | Camera VISCA: 8 hướng, thả thì dừng, tốc độ 1% và 100% | | | | |
| 2 | Zoom, nét gần, nét xa, AF | | | | |
| 3 | Home, STORE và gọi preset 1–8, preset đúng số | | | | |
| 4 | Giữ nút rồi rút dây mạng của **máy chạy app**, cắm lại | | | | |
| 5 | Giữ nút trên iPad rồi tắt Wi-Fi: đo thời gian camera dừng (phải dưới 500 ms) | | | | |
| 6 | Đang quay thì chuyển sang cửa sổ khác, đóng cửa sổ, thoát app | | | | |
| 7 | Đèn tally đỏ trên camera sáng quá 15 giây không tắt; đèn xanh nếu có | | | | |
| 8 | Camera qua vMix: quay, dừng, STORE tạo input ảo, gọi lại | | | | |
| 9 | Tally ra thiết bị thật: giao thức, thời gian từ lúc cắt tới lúc đèn đổi | | | | |
| 10 | Bàn MIDI: phím, fader, núm vô tận (ghi rõ kiểu núm) | | | | |
| 11 | Rút dây USB của bàn MIDI khi đang giữ camera | | | | |
| 12 | Joystick: hai cần lái hai việc, thả tay thì camera dừng hẳn | | | | |
| 13 | Rút joystick khi đang giữ camera | | | | |
| 14 | MIDI và joystick cùng lúc, nhật ký ghi đúng nguồn | | | | |

### Biên bản thử GĐ5

Điền khi thử. Để trống nghĩa là chưa thử. Có thể dùng cùng `npm run sim` và `npm run sim:devices` để không đụng tới vMix và camera thật.

| # | Nội dung | Phiên bản, thiết bị | Ngày, người thử | Kết quả | Ghi chú |
|---|---|---|---|---|---|
| 1 | Nhập file vào Companion 5.1.5 qua tab Buttons, không có cảnh báo | | | | |
| 2 | Kết nối `recmedia` báo OK sau khi gõ PIN; gõ sai PIN thì báo lỗi | | | | |
| 3 | Bố cục và chữ trên Stream Deck thật, ghi rõ mẫu | | | | |
| 4 | Phím sang trang tới đủ mọi trang, giữ để nhảy phần | | | | |
| 5 | Phím cue, GO: chạy đúng, giữ chưa đủ một giây thì không chạy | | | | |
| 6 | Nút *Còn lại* đếm và đổi đỏ đúng lúc, GO đổi xanh khi chờ | | | | |
| 7 | Trang Replay, OVL, CAT, CTRL: mỗi phím một lần | | | | |
| 8 | PTZ: mỗi lần bấm nhích một nấc; **rút dây deck khi đang giữ**, camera vẫn dừng | | | | |
| 9 | Núm xoay trên Stream Deck + hoặc + XL, cả hai chiều | | | | |
| 10 | Tắt app rồi mở lại: nút sống lại không cần làm gì | | | | |
| 11 | Companion ở máy khác trong mạng LAN | | | | |
| 12 | Đồ họa tỷ số trong Web Browser input của vMix: nền trong, bốn kiểu | | | | |
| 13 | Title vMix: chữ, màu, logo, đồng hồ; đóng mở vMix thì tự gửi lại đủ | | | | |
| 14 | Trang SCORE trên điện thoại thật suốt một trận | | | | |

### Biên bản thử GĐ6

Điền khi thử, sau khi các dòng 1–7 của GĐ4 đã đạt với chính camera đó. Để trống nghĩa là chưa thử. Lần đầu để ngoài giờ phát sóng, tay đặt sẵn ở nút DỪNG.
Người trong hình cần biết và đồng ý là camera đang tự bám theo họ.

| # | Nội dung | Camera, firmware, kiểu hình | Ngày, người thử | Kết quả | Ghi chú |
|---|---|---|---|---|---|
| 1 | Mở được hình: JPEG, RTSP, SRT; sai mật khẩu thì báo đúng lý do | | | | |
| 2 | Bật bám, người đứng yên ở cảnh trung bình: mặt vào giữa, rồi camera đứng hẳn | | | | |
| 3 | Người đi chậm qua lại: vẫn trong hình, không giật, không lắc | | | | |
| 4 | Lặp lại 2 và 3 ở zoom rộng, vừa và gần | | | | |
| 5 | **Đang lên Program**, chế độ nhẹ nhàng: xem lại bản ghi, không thấy giật (điều kiện xong của giai đoạn) | | | | |
| 6 | Quay mặt đi, đội mũ, đeo kính, ngược sáng, đeo khẩu trang | | | | |
| 7 | Hai người, người kia đi ngang qua phía trước | | | | |
| 8 | Rời khung hình: về Home, về preset, giữ nguyên; đang lên sóng thì không tự về | | | | |
| 9 | Đang bám thì cầm joystick: camera theo tay ngay, 4 giây sau bám lại | | | | |
| 10 | Đang quay thì rút dây mạng của **máy chạy app**: đo thời gian camera dừng | | | | |
| 11 | Đang quay thì tắt luồng hình của camera: dừng dưới 500 ms | | | | |
| 12 | Tắt ngang app khi đang dùng RTSP: ffmpeg biến mất khỏi Task Manager | | | | |
| 13 | CPU khi bám một và hai camera RTSP | | | | |
| 14 | Chạy liên tục hai giờ | | | | |

## Cấu trúc

| Đường dẫn | Nội dung |
|---|---|
| `crates/domain` | Kế hoạch, cue, lệnh, danh mục hàm vMix, các phép sửa và cách tính giờ |
| `crates/playback` | Máy trạng thái phát và hẹn giờ. Hàm thuần, nhận thời gian từ ngoài |
| `crates/plan-store` | Đọc/ghi `.rmplan` và `.rmmock`, tự sao lưu, nhập `.dplan` |
| `crates/thumbs` | Đọc ảnh thu nhỏ từ máy chủ ảnh, thu về 320×180 |
| `crates/score` | Luật 28 môn, đồng hồ, hoàn tác, ticker. Hàm thuần, nhận thời gian từ ngoài |
| `crates/export` | Bản HTML để in, bảng CSV, ảnh nút 144×144, cấu hình Companion, và chuỗi tiếng Việt cho phần viết bằng Rust |
| `crates/ptz` | Gói VISCA và luật giữ, thả một trục. Hàm thuần, không mở mạng |
| `crates/tracking` | Tự bám khuôn mặt: chọn khuôn mặt, máy trạng thái, cách lái, bộ nhận diện YuNet. Hàm thuần, không mở mạng |
| `crates/tally` | Quy tắc tally, gói OSC và TSL 3.1. Hàm thuần |
| `crates/control-input` | MIDI và joystick: đọc thiết bị (`sources`), học và xử lý tín hiệu (`engine`), danh sách hành động |
| `crates/outbound` | Chốt duy nhất cho gói tin tới camera và thiết bị tally, kể cả đọc hình. Chạy ffmpeg |
| `crates/vmix` | Đọc trạng thái qua HTTP, nhận tally qua TCP 8099, gửi lệnh |
| `crates/app-core` | Giữ kết nối, kế hoạch đang mở, hoàn tác, cài đặt, chạy bộ phát, khóa và hàng lệnh, mixer, đầu ra, replay, camera, tally, MIDI và joystick, quét Video List, nhật ký. Không phụ thuộc Tauri |
| `crates/web` | HTTP API, SSE, PIN và chặn trang web lạ. Không phụ thuộc Tauri |
| `apps/desktop` | Vỏ Tauri, khay hệ thống và ô trạng thái (`src/background.rs`) |
| `tools/vmix-sim` | vMix giả lập, vừa là chương trình vừa là thư viện cho kiểm thử |
| `tools/device-sim` | Camera VISCA và máy nhận tally giả lập. Cố ý không dùng `ptz` và `tally`, để lỗi bên gửi không bị che bởi cùng lỗi đó ở bên nhận |
| `tools/stage` | Trường quay ảo: người đi lại trước camera quay được, vẽ thành ảnh JPEG. Hai bộ giả lập cùng dùng |
| `ui/src/shared` | Màu, font, icon, chuỗi tiếng Việt, mixer, đầu ra, replay: dùng chung cho app và máy tính bảng |
| `ui/src/desktop` | Màn hình của app |
| `ui/src/tablet` | Trang máy tính bảng, trang vào là `ui/tablet.html` |
| `ui/src/overlay` | Trang đồ họa tỷ số và ticker, trang vào là `ui/score.html`, `ui/ticker.html` |

Các crate khác trong mục 15.3 của đặc tả được thêm khi bắt đầu làm tính năng tương ứng.

## Quy ước

- Chuỗi giao diện nằm trong `ui/src/shared/vi.ftl`, không viết thẳng trong mã.
- Icon lấy từ `ui/src/shared/icons.ts`, đặt tên theo chức năng.
- Đỏ và xanh lá chỉ dùng cho tally, dải Chờ GO, và đỏ cho đang ghi, đang phát trực tiếp. Màu cue do người dùng chọn và màu danh mục vMix là ngoại lệ. Đồng hồ mức dùng trắng xám và vàng. Chuyển động nằm hết trong `ui/src/shared/motion.css`: không đặt lên khung tally, Program và Preview, chữ số đếm ngược, nút GO và hàng cue.
- `volume` trong XML là biên độ, `SetVolume` nhận vị trí fader. Chỉ đổi thang ở `fader` (`crates/vmix/src/xml.rs`). Từ đó trở đi mọi nơi dùng vị trí fader 0–100. Không dùng số trong sự kiện `ACTS`, vì tài liệu không nêu thang: thấy âm lượng đổi thì đọc lại XML.
- Kéo fader đi qua `Faders` (`crates/app-core/src/faders.rs`), không vào hàng lệnh. Muốn tự đổi âm lượng ở nơi khác thì phải hỏi `held` và `touched_since` trước, để không giành với tay người dùng.
- Đầu ra và replay có hàng lệnh riêng (`Lane`), để vMix trả lời chậm cũng không giữ chân lệnh cắt hình.
- Lệnh đầu ra luôn nói rõ bật hay tắt. FTB của vMix chỉ có lệnh đảo, nên `set_switch` so với trạng thái trước khi gửi.
- Đồng hồ mức nằm trong `LevelStore` (`ui/src/shared/levels.tsx`), ngoài React, và lõi chỉ đọc khi có bảng cần tới đang hiện.
- Mỗi nguồn điều khiển giữ một `Player::by(Source::…)`, nhật ký lấy tên nguồn từ đó.
- `crates/web` không tự giữ trạng thái và không gọi vMix. Thêm đường dẫn mới thì phải nhận tham số `Caller`, là chỗ kiểm PIN và phiên.
- Gói tin tới camera và thiết bị tally chỉ đi qua `outbound::Exit`. Chốt được hỏi lại trước từng gói. Đừng mở socket hay tạo HTTP client cho thiết bị ở nơi khác.
- Nơi điều khiển camera không gửi "bắt đầu" rồi "dừng", mà gửi đi gửi lại toàn bộ những gì tay đang giữ, mỗi tin có số thứ tự. Im lặng quá `LEASE` (400 ms) là dừng.
  Trong giao diện, mọi nút giữ và cần kéo đi qua `Hold` (`ui/src/shared/ptz.ts`), nằm ngoài React để không kẹt ở giá trị của lần vẽ trước.
- Lệnh dừng camera được gửi lại tới khi camera nhận, vì dừng nhiều lần cũng như một. Home, preset, STORE thì không bao giờ tự gửi lại.
- Mỗi camera một tác vụ (`crates/app-core/src/cameras/worker.rs`), mỗi quy tắc tally một hàng đợi (`tally_out.rs`). Không nơi nào chờ nhau.
- Tự bám gửi lệnh với `Order::auto` là lúc camera chụp hình. Hạn giữ tính từ đó, nên đừng thay bằng giờ hiện tại.
- Địa chỉ hình có thể chứa mật khẩu. Không in ra, không đưa vào `PtzView`, lỗi hay nhật ký. `PictureFault` cố ý không mang chữ nào.
- Hình đứng đi qua bộ nén vẫn đổi từng điểm ảnh, nên không so khớp tuyệt đối để biết hình đứng. `Outline` so theo ô, và `Tracker::glance` so với quãng camera phải quay.
- Mô hình ở `crates/tracking/model/` là file gốc của OpenCV Zoo. Đổi mô hình thì chạy `cargo test -p tracking --test model` và ghi lại mã băm ở mục 15.5 của đặc tả.
- Đổi tham số ffmpeg hay hằng số tuổi khung (`RTSP`, `SRT` trong `cameras/track.rs`) thì phải chạy lại `tests/ffmpeg.test.mjs` với ffmpeg thật. `fake-ffmpeg` không có độ trễ của bản thật.
- ffmpeg chỉ được chạy ở `crates/outbound/src/video.rs` và chỉ nhận địa chỉ 127.0.0.1 của cổng trung gian.
- Sửa cách lái thì chạy `cargo test -p tracking`: bài thử lái một camera mô phỏng ở nhiều mức zoom và độ trễ, xong trong một giây.
- Lưu form khai báo thiết bị thì chỉ ghi những mục người dùng đã sửa (`mergeCamera`), vì bảng PTZ và máy tính bảng có thể vừa đổi mục khác.
- Lệnh kế hoạch từ HTTP API, MIDI và joystick cùng đi qua `Player::plan_command`.
- Thêm hành động cho MIDI và joystick: thêm dòng trong `crates/control-input/src/action.rs`, phần chạy trong `controls.rs`, và chuỗi `do-<nhóm>-<tên>`.
- Địa chỉ mạng của camera chỉ có trong `ptz_setup`, dùng trong app. `PtzView` gửi cho cả máy tính bảng nên không có địa chỉ.
- Số đưa vào chuỗi tiếng Việt được tự chấm phần nghìn. Cổng mạng phải truyền dạng chữ.
- *Overlay thêm* (`ShowOverlays::extras`) chỉ để bật tay qua `Player::show_overlay`; bộ phát và phím `Ctrl+Shift+1..8` không dùng danh sách này. Nhiều dòng chung một kênh được. Máy tính bảng và Companion gọi từng dòng bằng mã `extra:<mã>`, nên thêm bớt dòng khác không làm nút trỏ nhầm; dòng đã xóa trả 404. Trong file Companion chỉ 24 dòng đầu có ảnh đổi màu theo vMix.
- Kênh overlay phải hiện gì chỉ quyết định ở `Plan::overlay_during` (`crates/domain/src/overlay.rs`). Bộ phát so với những gì đã gửi rồi chỉ gửi phần khác.
- Fade âm lượng nằm ở `Sender::take` (`crates/app-core/src/commands.rs`). Chỉ lệnh đặt âm lượng được tự gửi lại, lệnh chuyển cảnh thì không bao giờ.
- Định tuyến bus nằm ở `Sender::route`, chạy sau khi chuyển cảnh và sau fade. Chỉ gửi `AudioBusOn`, không gỡ bus nào, không tự gửi lại.
- Tally của nút lệnh nằm trong `TallyStore` (`ui/src/desktop/tally.tsx`), ngoài React. Đừng truyền tally qua props của `Timeline`, vì sẽ vẽ lại cả kế hoạch.
- Vị trí phát của clip đi kèm `VmixState::read_at`, giao diện tự đếm tiếp. Lõi đọc lại sau mỗi lệnh phát, còn lại theo chu kỳ 5 giây.
- Mỗi file trong `tests` dùng cổng riêng. `RECMEDIA_DIRECTOR_PUSH_PORT` đổi cổng tally, chỉ dùng khi thử.
- Giờ và số thứ tự của cue luôn được tính, không lưu vào file.
- `ui/src/shared/bindings` do `cargo test` sinh ra từ Rust, không sửa tay.
- Bảng tỷ số chỉ nhận lệnh tương đối ("cộng 1", "dời lên 1 chỗ"), không nhận giá trị giao diện đang vẽ, để hai máy bấm cùng lúc không mất lần nào.
- Gửi vào title đi qua `TitleWriter` (`crates/app-core/src/score/titles.rs`), không vào hàng lệnh cắt hình. Nó nhớ giá trị vMix đã nhận và quên hết khi mất nối hoặc title biến mất, nên lần sau gửi đủ.
- Đường dẫn không cần PIN chỉ có GET, nằm trong `crates/web/src/score.rs`. Chữ người dùng nhập tới trang đồ họa dưới dạng JSON và do React vẽ, không ghép vào HTML.
- Logo đội được giải mã, thu nhỏ và ghi lại thành PNG trong `logos/`. Máy tính bảng không gửi được đường dẫn file.
- Phiên bản Companion và module nằm ở `COMPANION_VERSION`, `HTTP_MODULE` trong `crates/export/src/companion.rs`. Đổi thì phải đối chiếu lại nguồn ghi ở mục 15.5 của đặc tả và sửa `checkConfig` trong `tests/companion.test.mjs`.
- Đừng thêm lệnh Companion giữ để quay camera. Muốn điều khiển camera từ nơi chỉ báo lúc bấm thì dùng `Ptz::nudge`.
- Không mượn `watch::borrow()` hai lần trong một biểu thức: có người ghi chen giữa là treo.
- Cài đặt nằm ở `%APPDATA%\RecMedia Director\settings.toml`. Đặt `RECMEDIA_DIRECTOR_CONFIG` để dùng thư mục khác khi thử.
- Khai báo thiết bị nằm cùng thư mục: `ptz.json`, `tally.json`, `midi.json`. Trận đấu và tin chạy ở `score.json`, `ticker.json`. File hỏng được đổi tên thành `.json.bad`.
- Mỗi thư mục cấu hình chỉ chạy được một bản app. Mở lần nữa thì cửa sổ của bản đang chạy hiện lên.
- Nhật ký lệnh và nhật ký phát ghi chung file `phat-YYYY-MM-DD.jsonl` trong `%LOCALAPPDATA%\RecMedia Director\logs`, giữ 30 ngày.
  Đọc bằng `Logs` (`crates/app-core/src/journal`). Dòng lạ do bản mới hơn ghi thì bỏ qua, nên thêm loại dòng mới không làm hỏng bản cũ.
- Thời lượng từng mục Video List nằm trong `ItemLengths` (`crates/app-core/src/lengths.rs`) và được ghép vào mỗi lần đọc trạng thái.
  Khóa của mục tính từ đường dẫn file, nên đổi thứ tự trong vMix thì ảnh và thời lượng vẫn đúng.
- Quét Video List nằm ở `crates/app-core/src/scan.rs`. Mọi lệnh chọn mục đi qua `Commands`, và mục cũ luôn được trả lại trước lệnh đầu tiên của cue.
- Khi thử đóng cửa sổ, dùng `tests/win.mjs` thay cho `taskkill`: `taskkill` gửi lệnh đóng tới cả các cửa sổ ẩn của khay.
- Bản tự sao lưu là `autosave.json` cùng thư mục, ghi mỗi 60 giây khi có thay đổi chưa lưu.
