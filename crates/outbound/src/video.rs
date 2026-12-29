//! Đọc RTSP và SRT bằng ffmpeg do người dùng cài.
//!
//! ffmpeg tự mở kết nối, và khi camera bảo chuyển hướng thì nó đi theo tới bất cứ máy nào. Vì vậy
//! ffmpeg không bao giờ được biết địa chỉ thật: nó chỉ nối tới một cổng trung gian trên 127.0.0.1 do
//! app mở, và chỉ được dùng đúng một giao thức. Đường từ đó tới camera do app mở qua [`Exit`], nên
//! chịu cùng một chốt với mọi gói tin khác, kể cả khi vừa vào Mock Mode.

use std::{
    net::Ipv4Addr,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use process_wrap::tokio::{ChildWrapper, CommandWrap, CreationFlags, JobObject, KillOnDrop};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    process::ChildStdout,
    task::JoinHandle,
    time::timeout,
};

use crate::{
    Exit, Fault, Refusal,
    picture::PictureFault,
    place::{PictureKind, Place},
};

const CONNECT: Duration = Duration::from_secs(3);
/// Không hiện cửa sổ dòng lệnh, và nhường CPU cho phần phát.
const FLAGS: u32 = 0x0800_0000 | 0x0000_4000;

/// Khung hình ffmpeg phải đưa ra: điểm ảnh RGB thô, đúng cỡ và đúng nhịp.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub rate: u32,
}

type Trouble = Arc<Mutex<Option<PictureFault>>>;

/// Một ffmpeg đang chạy. Hủy giá trị này là tắt nó. App bị tắt ngang thì Windows cũng tắt nó, vì nó
/// nằm trong một Job Object chỉ app giữ.
pub struct Video {
    // Trường này bị hủy trước, nên ffmpeg chết trước khi đường nối đóng.
    child: Box<dyn ChildWrapper>,
    output: ChildStdout,
    relay: JoinHandle<()>,
    trouble: Trouble,
    exit: Exit,
    size: usize,
    row: usize,
}

/// Một khung hình thô.
pub struct Still {
    pub pixels: Vec<u8>,
    /// Thời điểm trong video, mili giây, quay về 0 sau 65536.
    pub stamp: u16,
}

impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        self.relay.abort();
    }
}

impl Exit {
    /// Mở một địa chỉ `rtsp://` hoặc `srt://`. `ffmpeg` là đường dẫn đầy đủ tới `ffmpeg.exe`.
    pub async fn video(
        &self,
        ffmpeg: &Path,
        url: &str,
        shape: Shape,
    ) -> Result<Video, PictureFault> {
        let place = Place::read(url)?;
        self.check(&place.host, place.port)?;
        let trouble = Trouble::default();
        let local = (Ipv4Addr::LOCALHOST, 0);
        let blocked = |_| PictureFault::Offline;
        let (port, relay) = match place.kind {
            PictureKind::Http => return Err(PictureFault::BadUrl),
            PictureKind::Rtsp => {
                let listener = TcpListener::bind(local).await.map_err(blocked)?;
                let port = listener.local_addr().map_err(blocked)?.port();
                let relay = rtsp(listener, self.clone(), place.clone(), trouble.clone());
                (port, tokio::spawn(relay))
            }
            PictureKind::Srt => {
                let socket = UdpSocket::bind(local).await.map_err(blocked)?;
                let port = socket.local_addr().map_err(blocked)?.port();
                let relay = srt(socket, self.clone(), place.clone(), trouble.clone());
                (port, tokio::spawn(relay))
            }
        };
        let mut command = CommandWrap::with_new(ffmpeg, |command| {
            command
                .args(arguments(place.kind, &place.through(port), shape))
                // Biến này làm ffmpeg ghi cả dòng lệnh, có mật khẩu, ra một file nhật ký.
                .env_remove("FFREPORT")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                // Thông báo lỗi của ffmpeg chép lại địa chỉ, nên bỏ hết.
                .stderr(Stdio::null());
        });
        command
            .wrap(CreationFlags(FLAGS))
            .wrap(KillOnDrop)
            .wrap(JobObject);
        let started = command.spawn();
        let output = started.map(|mut child| (child.stdout().take(), child));
        let Ok((Some(output), child)) = output else {
            relay.abort();
            return Err(PictureFault::NoFfmpeg);
        };
        Ok(Video {
            child,
            output,
            relay,
            trouble,
            exit: self.clone(),
            size: (shape.width * shape.height * 3) as usize,
            row: (shape.width * 3) as usize,
        })
    }
}

impl Video {
    /// Khung kế tiếp. Phải gọi liên tục, để khung cũ không xếp hàng trong ống.
    pub async fn next(&mut self) -> Result<Still, PictureFault> {
        let mut pixels = vec![0; self.size + self.row];
        let read = self.output.read_exact(&mut pixels).await;
        self.exit.awake()?;
        if read.is_ok() {
            let stamp = u16::from_be_bytes([pixels[self.size], pixels[self.size + 1]]);
            pixels.truncate(self.size);
            return Ok(Still { pixels, stamp });
        }
        // Lý do nằm ở đường nối, còn ffmpeg chỉ biết là hết dữ liệu. ffmpeg có thể thoát trước khi
        // đường nối kịp ghi lại, nên chờ một chút.
        let _ = timeout(Duration::from_millis(300), &mut self.relay).await;
        let why = *self.trouble.lock().unwrap();
        Err(why.unwrap_or(PictureFault::Stopped))
    }

    /// Mã tiến trình, để kiểm thử biết nó đã chết hay chưa.
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }
}

/// Mỗi tham số là một phần tử riêng, và địa chỉ luôn bắt đầu bằng tên giao thức, nên không gì người
/// dùng nhập trở thành tham số khác được.
fn arguments(kind: PictureKind, url: &str, shape: Shape) -> Vec<String> {
    let Shape {
        width,
        height,
        rate,
    } = shape;
    let mut list = vec!["-nostdin", "-hide_banner", "-loglevel", "quiet"];
    // Một luồng cho mỗi đầu: nhiều luồng thì ffmpeg luôn giữ lại một khung, tức là cả một nhịp.
    list.extend(["-threads", "1"]);
    list.extend(match kind {
        PictureKind::Srt => vec!["-protocol_whitelist", "srt"],
        _ => vec!["-protocol_whitelist", "rtsp,tcp", "-rtsp_transport", "tcp"],
    });
    // Đừng gom hình trước khi đưa ra: hình trễ thì không lái được. Không giới hạn thì ffmpeg xem trước
    // tới năm giây rồi mới đưa khung đầu.
    list.extend(["-fflags", "nobuffer", "-flags", "low_delay"]);
    list.extend(["-analyzeduration", "300000", "-fpsprobesize", "0"]);
    // Lấy hình đầu tiên trong mỗi ô thời gian. Bộ lọc `fps` cũng ra đúng nhịp đó, nhưng luôn giữ khung
    // lại tới khi có hình kế tiếp.
    // Hàng cuối ghi thời điểm của khung, vì điểm ảnh thô không mang theo thời điểm.
    let shrink = format!(
        "select=isnan(prev_selected_t)+gt(floor(t*{rate})\\,floor(prev_selected_t*{rate}))\
         +lt(t\\,prev_selected_t),scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,format=rgb24,split[a][b];\
         [b]crop={width}:1:0:0,geq=r=mod(floor(T*1000/256)\\,256):g=mod(floor(T*1000)\\,256):b=0,\
         format=rgb24[c];[a][c]vstack"
    );
    list.extend([
        "-i", url, "-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &shrink,
    ]);
    list.extend(["-fps_mode", "passthrough", "-threads", "1"]);
    list.extend(["-f", "rawvideo", "pipe:1"]);
    list.into_iter().map(str::to_owned).collect()
}

fn note(trouble: &Trouble, fault: PictureFault) {
    trouble.lock().unwrap().get_or_insert(fault);
}

fn why(fault: Fault) -> PictureFault {
    match fault {
        Fault::Refused(refusal) => PictureFault::Refused(refusal),
        Fault::NotSent(_) | Fault::Rejected(_) => PictureFault::Offline,
        Fault::Unknown(_) => PictureFault::Silent,
    }
}

/// Nối ffmpeg với camera qua TCP, và chặn trả lời chuyển hướng.
async fn rtsp(listener: TcpListener, exit: Exit, place: Place, trouble: Trouble) {
    while let Ok((near, _)) = listener.accept().await {
        if let Err(fault) = carry(near, &exit, &place).await {
            note(&trouble, fault);
            // Đóng cổng luôn, để ffmpeg không thử lại mãi.
            return;
        }
    }
}

async fn carry(mut near: TcpStream, exit: &Exit, place: &Place) -> Result<(), PictureFault> {
    let mut far = exit
        .tcp(&place.host, place.port, CONNECT)
        .await
        .map_err(why)?;
    let mut guard = RtspGuard::default();
    let mut buffer = vec![0; 16 * 1024];
    loop {
        // Đọc từ camera qua `receive` để chỉ có một chỗ đọc và ghi đường ra ngoài.
        tokio::select! {
            from = near.read(&mut buffer) => match from {
                Ok(length) if length > 0 => far.send(&buffer[..length]).await.map_err(why)?,
                _ => return guard.verdict(),
            },
            from = far.receive() => {
                exit.awake()?;
                let bytes = from.map_err(|_| PictureFault::Offline)?;
                if bytes.is_empty() {
                    return guard.verdict().and(Err(PictureFault::Stopped));
                }
                let pass = guard.pass(&bytes)?;
                if near.write_all(&pass).await.is_err() {
                    return guard.verdict();
                }
            }
        }
    }
}

/// Đọc theo dòng trả lời RTSP để biết camera từ chối gì, và giữ lại trả lời chuyển hướng.
#[derive(Default)]
struct RtspGuard {
    held: Vec<u8>,
    /// Phần thân còn lại phải cho qua.
    skip: usize,
    refused: Option<PictureFault>,
}

/// Phần đầu của một trả lời không thể dài hơn mức này.
const LONGEST_HEAD: usize = 32 * 1024;
/// ffmpeg cắt bỏ phần sau 4096 byte của mỗi dòng.
const LONGEST_LINE: usize = 4000;
/// Phần thân chỉ là mô tả luồng, vài nghìn byte.
const LONGEST_BODY: usize = 1024 * 1024;

impl RtspGuard {
    fn pass(&mut self, bytes: &[u8]) -> Result<Vec<u8>, PictureFault> {
        self.held.extend_from_slice(bytes);
        let mut out = Vec::with_capacity(self.held.len());
        loop {
            let now = self.skip.min(self.held.len());
            out.extend(self.held.drain(..now));
            self.skip -= now;
            match self.held.as_slice() {
                _ if self.skip > 0 => return Ok(out),
                [] => return Ok(out),
                // Gói hình xen giữa các trả lời: kênh, rồi hai byte độ dài.
                [b'$', _, high, low, ..] => {
                    self.skip = 4 + usize::from(u16::from_be_bytes([*high, *low]));
                }
                [b'$', ..] => return Ok(out),
                held => match held.windows(4).position(|w| w == b"\r\n\r\n") {
                    Some(end) => {
                        let head = String::from_utf8_lossy(&held[..end]).into_owned();
                        self.skip = end + 4 + self.read(&head)?;
                    }
                    None if held.len() > LONGEST_HEAD => return Err(PictureFault::NotPicture),
                    None => return Ok(out),
                },
            }
        }
    }

    /// Độ dài phần thân. Chỗ nào ffmpeg có thể hiểu khác thì từ chối, vì một trả lời chuyển hướng giấu
    /// trong phần mà bên này tưởng là thân sẽ dẫn ffmpeg tới máy khác.
    fn read(&mut self, head: &str) -> Result<usize, PictureFault> {
        let odd = |line: &str| line.starts_with('$') || line.len() > LONGEST_LINE;
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or_default().split_whitespace();
        let (version, code) = (first.next(), first.next());
        if version.is_none() || head.lines().any(odd) {
            return Err(PictureFault::NotPicture);
        }
        // Camera cũng có thể tự gửi yêu cầu REDIRECT.
        if version == Some("REDIRECT") {
            return Err(PictureFault::Moved);
        }
        if version.is_some_and(|v| v.starts_with("RTSP/")) {
            self.refused = match code.and_then(|code| code.parse::<u16>().ok()) {
                Some(300..=399) => return Err(PictureFault::Moved),
                Some(401 | 403) => Some(PictureFault::Login),
                Some(code) if code >= 400 => Some(PictureFault::Missing),
                Some(_) => None,
                None => return Err(PictureFault::NotPicture),
            };
        }
        let mut length = None;
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            if !name.trim().eq_ignore_ascii_case("content-length") {
                continue;
            }
            let value = value.trim().parse().ok();
            let value = value.filter(|value| *value <= LONGEST_BODY && name == name.trim());
            if value.is_none() || length.is_some() && length != value {
                return Err(PictureFault::NotPicture);
            }
            length = value;
        }
        Ok(length.unwrap_or(0))
    }

    /// Camera đóng kết nối, hoặc ffmpeg bỏ cuộc: trả lời cuối có phải là từ chối không.
    fn verdict(&self) -> Result<(), PictureFault> {
        self.refused.map_or(Ok(()), Err)
    }
}

/// Camera SRT đòi giữ hình lâu hơn mức này thì không lái an toàn được.
const LONGEST_DELAY: Duration = Duration::from_millis(60);

/// Độ trễ hai bên chốt cho hình camera gửi, nằm trong gói bắt tay của camera (SRT bản 5, phần HSRSP).
/// Gói khác thì bằng 0.
fn srt_delay(packet: &[u8]) -> Duration {
    /// Loại gói điều khiển ở đầu gói, và chỗ bắt đầu phần mở rộng của bắt tay.
    const HANDSHAKE: [u8; 4] = [0x80, 0, 0, 0];
    const EXTENSIONS: usize = 16 + 48;
    let mut longest = 0;
    let mut rest = match packet.starts_with(&HANDSHAKE) {
        true => packet.get(EXTENSIONS..).unwrap_or_default(),
        false => &[],
    };
    while let [k0, k1, w0, w1, body @ ..] = rest {
        let [kind, words] = [[*k0, *k1], [*w0, *w1]].map(u16::from_be_bytes);
        // Số trước đó là độ trễ của chiều ngược lại.
        if let (2, [_, _, _, _, _, _, _, _, _, _, s0, s1, ..]) = (kind, body) {
            longest = longest.max(u16::from_be_bytes([*s0, *s1]));
        }
        rest = body.get(usize::from(words) * 4..).unwrap_or_default();
    }
    Duration::from_millis(longest.into())
}

/// Nối ffmpeg với camera qua UDP. SRT không có chuyển hướng nên chỉ cần chép gói.
async fn srt(near: UdpSocket, exit: Exit, place: Place, trouble: Trouble) {
    let far = match exit.udp(&place.host, place.port).await {
        Ok(far) => far,
        Err(fault) => return note(&trouble, why(fault)),
    };
    let mut buffer = [0; 2048];
    // Chỉ nhận từ nơi gửi gói đầu tiên, là ffmpeg vừa mở.
    let mut peer = None;
    loop {
        tokio::select! {
            from = near.recv_from(&mut buffer) => {
                let Ok((length, from)) = from else { continue };
                if *peer.get_or_insert(from) != from {
                    continue;
                }
                match far.send(&buffer[..length]).await {
                    Err(Fault::Refused(refusal)) => return note(&trouble, refusal.into()),
                    // Windows báo ở lần gửi sau khi không có gì nghe ở cổng kia.
                    Err(_) => note(&trouble, PictureFault::Offline),
                    Ok(()) => {}
                }
            }
            from = far.receive() => {
                if exit.awake().is_err() {
                    return note(&trouble, Refusal::Mock.into());
                }
                match (from, peer) {
                    (Ok(bytes), Some(_)) if srt_delay(&bytes) > LONGEST_DELAY => {
                        return note(&trouble, PictureFault::Slow);
                    }
                    (Ok(bytes), Some(peer)) => {
                        *trouble.lock().unwrap() = None;
                        let _ = near.send_to(&bytes, peer).await;
                    }
                    (Err(_), _) => tokio::time::sleep(Duration::from_millis(20)).await,
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: Shape = Shape {
        width: 320,
        height: 180,
        rate: 5,
    };

    #[test]
    fn the_address_is_one_argument_and_only_one_protocol_is_open() {
        let url = "rtsp://-i:-y@127.0.0.1:9/-f?-y";
        let list = arguments(PictureKind::Rtsp, url, SHAPE);
        let at = list.iter().position(|a| a == "-i").unwrap();
        assert_eq!(list[at + 1], url);
        assert_eq!(list.iter().filter(|a| a.contains("127.0.0.1")).count(), 1);
        let allowed = list.iter().position(|a| a == "-protocol_whitelist");
        assert_eq!(list[allowed.unwrap() + 1], "rtsp,tcp");
        assert!(
            allowed.unwrap() < at,
            "phải đứng trước địa chỉ mới có tác dụng"
        );
        let list = arguments(PictureKind::Srt, "srt://127.0.0.1:9?mode=caller", SHAPE);
        assert!(list.contains(&"srt".to_owned()));
        assert!(
            !list
                .iter()
                .any(|a| a.contains("rtsp") || a.contains("file"))
        );
    }

    #[test]
    fn reads_the_delay_a_camera_asks_for() {
        let mut packet = vec![0x80, 0, 0, 0];
        packet.resize(64, 0);
        let plain = packet.clone();
        // Phần HSRSP: ba từ, bản 1.5.3, cờ, trễ nhận 40 ms và trễ gửi 500 ms. Trước đó là một phần lạ.
        packet.extend([0, 5, 0, 1, 1, 2, 3, 4]);
        packet.extend([0, 2, 0, 3, 0, 1, 5, 3, 0, 0, 0, 0xbf, 0, 40, 1, 0xf4]);
        assert_eq!(srt_delay(&packet), Duration::from_millis(500));
        assert_eq!(srt_delay(&plain), Duration::ZERO);
        for length in 0..packet.len() {
            srt_delay(&packet[..length]);
        }
        // Gói hình không bị đọc nhầm.
        packet[0] = 0;
        assert_eq!(srt_delay(&packet), Duration::ZERO);
    }

    /// Trả lời bị cắt ở mọi chỗ thì kết quả vẫn như nhau.
    #[test]
    fn a_redirect_never_reaches_ffmpeg() {
        let ok = b"RTSP/1.0 200 OK\r\nCSeq: 1\r\nContent-Length: 12\r\n\r\nRTSP/1.0 302";
        let media = [b"$\x00\x00\x15".as_slice(), b"RTSP/1.0 302 x\r\n\r\n.. "].concat();
        let moved = b"RTSP/1.0 302 Moved\r\nLocation: rtsp://192.0.2.1/a\r\n\r\n";
        let mut good = ok.to_vec();
        good.extend(&media);
        let all = [good.as_slice(), moved].concat();
        for size in 1..all.len() {
            let mut guard = RtspGuard::default();
            let mut out = Vec::new();
            let mut stopped = None;
            for part in all.chunks(size) {
                match guard.pass(part) {
                    Ok(bytes) => out.extend(bytes),
                    Err(fault) => stopped = Some(fault),
                }
            }
            assert_eq!(stopped, Some(PictureFault::Moved), "cắt mỗi {size} byte");
            assert!(good.starts_with(&out), "cắt mỗi {size} byte");
        }
        let mut guard = RtspGuard::default();
        assert_eq!(guard.pass(&good), Ok(good.clone()));
        let ask = b"REDIRECT rtsp://a RTSP/1.0\r\n\r\n";
        assert_eq!(guard.pass(ask), Err(PictureFault::Moved));
    }

    /// ffmpeg đọc phần đầu theo cách riêng. Chỗ nào hai bên có thể hiểu khác nhau thì phải từ chối, nếu
    /// không một trả lời chuyển hướng nằm trong "phần thân" sẽ tới được ffmpeg.
    #[test]
    fn an_odd_reply_cannot_smuggle_a_redirect() {
        let moved = "RTSP/1.0 302 Moved\r\nLocation: rtsp://192.0.2.1/a\r\n\r\n";
        let long = format!("Content-Length:{}{}", " ".repeat(5000), moved.len());
        let body = moved.len();
        let heads = [
            // ffmpeg lấy độ dài cuối cùng.
            format!("RTSP/1.0 200 OK\r\nContent-Length: {body}\r\nContent-Length: 0"),
            // ffmpeg không nhận tên có khoảng trắng.
            format!("RTSP/1.0 200 OK\r\nContent-Length : {body}"),
            format!("RTSP/1.0 200 OK\r\n Content-Length: {body}"),
            // ffmpeg cắt dòng quá dài.
            format!("RTSP/1.0 200 OK\r\n{long}"),
            // ffmpeg coi đầu dòng này là một gói hình.
            format!("RTSP/1.0 200 OK\r\n$\0\0\u{8}Content-Length: {body}"),
            "RTSP/1.0 200 OK\r\nContent-Length: 18446744073709551615".to_owned(),
            // Dòng trống đứng trước là hết một trả lời.
            "\r\nRTSP/1.0 302 Moved\r\nLocation: rtsp://192.0.2.1/a".to_owned(),
            "RTSP/1.0 302x Moved\r\nLocation: rtsp://192.0.2.1/a".to_owned(),
        ];
        for head in heads {
            let text = format!("{head}\r\n\r\n{moved}");
            let answer = RtspGuard::default().pass(text.as_bytes());
            assert_eq!(answer, Err(PictureFault::NotPicture), "{head:.80}");
        }
        // Hai độ dài giống nhau thì không có gì để hiểu khác.
        let twice = b"RTSP/1.0 200 OK\r\nContent-Length: 2\r\ncontent-length: 2\r\n\r\nab";
        assert_eq!(RtspGuard::default().pass(twice), Ok(twice.to_vec()));
    }

    #[test]
    fn remembers_why_the_camera_said_no() {
        let mut guard = RtspGuard::default();
        guard.pass(b"RTSP/1.0 401 Unauthorized\r\n\r\n").unwrap();
        assert_eq!(guard.verdict(), Err(PictureFault::Login));
        // Lần thứ hai có mật khẩu thì được.
        guard.pass(b"RTSP/1.0 200 OK\r\n\r\n").unwrap();
        assert_eq!(guard.verdict(), Ok(()));
        guard.pass(b"RTSP/1.0 404 Not Found\r\n\r\n").unwrap();
        assert_eq!(guard.verdict(), Err(PictureFault::Missing));
    }
}
