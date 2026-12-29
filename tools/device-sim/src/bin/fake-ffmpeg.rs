//! Đóng vai `ffmpeg.exe` cho kiểm thử: nhận đúng dòng lệnh app gửi, đọc hình của bộ giả lập, và đưa
//! ra điểm ảnh thô. Như ffmpeg thật, nó đi theo chuyển hướng tới bất cứ đâu, nên bài thử biết được
//! app có chặn hay không.
//!
//! Đặt `FAKE_FFMPEG_LOG` để ghi lại dòng lệnh và các nơi nó đã nối tới.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpStream, UdpSocket},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use image::{ImageFormat, RgbImage, imageops};

type Newest = Arc<Mutex<Option<Vec<u8>>>>;

fn log(line: &str) {
    if let Some(path) = std::env::var_os("FAKE_FFMPEG_LOG") {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
        let _ = file.and_then(|mut file| writeln!(file, "{line}"));
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    log(&format!("args {args:?}"));
    let url = args
        .iter()
        .position(|a| a == "-i")
        .map(|at| args[at + 1].clone());
    let url = url.expect("thiếu -i");
    let newest = Newest::default();
    let writer = newest.clone();
    let rate = args
        .iter()
        .find_map(|a| a.split_once("floor(t*")?.1.split_once(')')?.0.parse().ok());
    let step = Duration::from_secs(1) / rate.expect("thiếu nhịp");
    thread::spawn(move || write_frames(&writer, step));
    let done = match url.split_once("://") {
        Some(("rtsp", _)) => rtsp(url, &newest),
        Some(("srt", rest)) => srt(rest, &newest),
        _ => Err(io::Error::other("giao thức lạ")),
    };
    log(&format!("end {done:?}"));
    std::process::exit(1);
}

/// Đúng nhịp và đúng cỡ app đòi. Bộ giả lập vẽ không kịp thì lặp lại hình cũ, để nhịp vẫn đều như
/// luồng thật. Nguồn im thì cũng im.
fn write_frames(newest: &Newest, step: Duration) {
    let begun = Instant::now();
    let mut next = begun;
    let mut kept: Option<(Instant, Vec<u8>)> = None;
    loop {
        next += step;
        thread::sleep(next.saturating_duration_since(Instant::now()));
        if let Some(jpeg) = newest.lock().unwrap().take()
            && let Ok(picture) = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
        {
            let small = picture.thumbnail(320, 180).into_rgb8();
            let mut whole = RgbImage::new(320, 180);
            imageops::replace(&mut whole, &small, 0, 0);
            kept = Some((Instant::now(), whole.into_raw()));
        }
        let Some((at, pixels)) = &kept else { continue };
        if at.elapsed() > Duration::from_millis(150) {
            continue;
        }
        // Hàng cuối là thời điểm của khung.
        let mut stamp = [0; 320 * 3];
        let now = begun.elapsed().as_millis() as u16;
        stamp[..2].copy_from_slice(&now.to_be_bytes());
        let mut out = io::stdout().lock();
        let done = out.write_all(pixels).and_then(|()| out.write_all(&stamp));
        if done.and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
    }
}

/// Ghép các mảnh JPEG trong gói RTP.
#[derive(Default)]
struct Pieces(Vec<u8>);

impl Pieces {
    fn add(&mut self, packet: &[u8], newest: &Newest) {
        if packet.len() < 12 {
            return;
        }
        self.0.extend(&packet[12..]);
        if packet[1] & 0x80 != 0 {
            *newest.lock().unwrap() = Some(std::mem::take(&mut self.0));
        }
    }
}

fn rtsp(mut url: String, newest: &Newest) -> io::Result<()> {
    let bad = || io::Error::other("trả lời lạ");
    'open: loop {
        let rest = url.strip_prefix("rtsp://").ok_or_else(bad)?;
        let (place, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (login, host) = match place.rsplit_once('@') {
            Some((login, host)) => (Some(plain(login)), host),
            None => (None, place),
        };
        log(&format!("connect {host}"));
        let mut stream = BufReader::new(TcpStream::connect(host)?);
        let mut auth = String::new();
        for (count, method) in ["OPTIONS", "DESCRIBE", "SETUP", "PLAY"]
            .into_iter()
            .enumerate()
        {
            loop {
                let ask = format!(
                    "{method} rtsp://{host}/{path} RTSP/1.0\r\nCSeq: {count}\r\n{auth}\r\n"
                );
                stream.get_mut().write_all(ask.as_bytes())?;
                let (status, headers) = read_answer(&mut stream)?;
                let find = |name: &str| {
                    headers
                        .iter()
                        .find(|(n, _)| n == name)
                        .map(|(_, v)| v.clone())
                };
                match status {
                    200 => break,
                    300..=399 => {
                        url = find("location").ok_or_else(bad)?;
                        continue 'open;
                    }
                    401 if auth.is_empty() && login.is_some() => {
                        let login = login.clone().unwrap_or_default();
                        let code = device_sim::base64(login.as_bytes());
                        auth = format!("Authorization: Basic {code}\r\n");
                    }
                    _ => return Err(io::Error::other(format!("{status}"))),
                }
            }
        }
        let mut pieces = Pieces::default();
        loop {
            let mut head = [0; 4];
            stream.read_exact(&mut head)?;
            let mut packet = vec![0; usize::from(u16::from_be_bytes([head[2], head[3]]))];
            stream.read_exact(&mut packet)?;
            pieces.add(&packet, newest);
        }
    }
}

type Headers = Vec<(String, String)>;

fn read_answer(stream: &mut BufReader<TcpStream>) -> io::Result<(u16, Headers)> {
    let mut line = String::new();
    stream.read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok());
    let status = status.ok_or_else(|| io::Error::other("đóng giữa chừng"))?;
    let mut headers = Headers::new();
    loop {
        line.clear();
        stream.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        headers.push((name.to_ascii_lowercase(), value.to_owned()));
    }
    let length = headers.iter().find(|(name, _)| name == "content-length");
    let length = length.and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    stream.read_exact(&mut vec![0; length])?;
    Ok((status, headers))
}

fn srt(rest: &str, newest: &Newest) -> io::Result<()> {
    let (host, query) = rest.split_once('?').unwrap_or((rest, ""));
    log(&format!("connect {host}"));
    let socket = UdpSocket::bind("127.0.0.1:0")?;
    socket.connect(host)?;
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut pieces = Pieces::default();
    let mut buffer = [0; 2048];
    let mut asked = None::<Instant>;
    loop {
        if asked.is_none_or(|at| at.elapsed() > Duration::from_millis(400)) {
            let _ = socket.send(query.as_bytes());
            asked = Some(Instant::now());
        }
        if let Ok(length) = socket.recv(&mut buffer) {
            pieces.add(&buffer[..length], newest);
        }
    }
}

fn plain(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'%' => {
                let code = [bytes.next(), bytes.next()].map(|b| b.unwrap_or(b'0') as char);
                u8::from_str_radix(&code.iter().collect::<String>(), 16).unwrap_or(b'?')
            }
            byte => byte,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}
