//! Hình của camera qua RTSP (TCP xen kẽ) và một kiểu UDP đóng vai SRT.
//!
//! Hình đi trong gói RTP dưới dạng từng mảnh JPEG, một kiểu riêng của bộ giả lập mà chỉ
//! `fake-ffmpeg` đọc được. Phần trả lời RTSP thì theo RFC 2326.

use std::{sync::Arc, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpStream, UdpSocket},
    time::{interval, sleep, timeout},
};

use crate::{Feed, Shared, base64};

/// Camera đưa ra nhiều hình hơn app cần.
const EVERY: Duration = Duration::from_millis(50);
const PIECE: usize = 1200;

/// `/sony`, `/udp` hoặc `/tcp`.
fn find(shared: &Shared, path: &str) -> Option<usize> {
    let mut cameras = shared.cameras.iter();
    cameras.position(|camera| path.contains(camera.lock().unwrap().wire.name()))
}

fn packet(sequence: u16, last: bool, piece: &[u8]) -> Vec<u8> {
    let mut packet = vec![0x80, 96 | u8::from(last) << 7];
    packet.extend(sequence.to_be_bytes());
    packet.extend([0; 8]);
    packet.extend(piece);
    packet
}

pub async fn serve_rtsp(stream: TcpStream, shared: Arc<Shared>) {
    let _ = talk(stream, &shared).await;
}

async fn talk(stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if stream.read_line(&mut head).await? == 0 {
                return Ok(());
            }
        }
        shared.note("rtsp", head.as_bytes());
        let mut first = head.split_whitespace();
        let (method, url) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
        let header = |name: &str| {
            let mut lines = head.lines().filter_map(|line| line.split_once(": "));
            lines
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.to_owned())
        };
        let cseq = header("CSeq").unwrap_or_default();
        let index = find(shared, url);
        let feed = index.map(|i| shared.cameras[i].lock().unwrap().feed.clone());
        let say = |status: &str, more: &str, body: &str| {
            let length = body.len();
            format!(
                "RTSP/1.0 {status}\r\nCSeq: {cseq}\r\n{more}Content-Length: {length}\r\n\r\n{body}"
            )
            .into_bytes()
        };
        let (Some(index), Some(feed)) = (index, feed) else {
            stream.write_all(&say("404 Not Found", "", "")).await?;
            continue;
        };
        match feed {
            Feed::Hang => std::future::pending().await,
            Feed::Missing => {
                stream.write_all(&say("404 Not Found", "", "")).await?;
                continue;
            }
            Feed::Redirect(place) if method != "OPTIONS" => {
                stream
                    .write_all(&say(
                        "302 Moved Temporarily",
                        &format!("Location: {place}\r\n"),
                        "",
                    ))
                    .await?;
                continue;
            }
            Feed::Login(name, password)
                if method != "OPTIONS"
                    && header("Authorization")
                        != Some(format!(
                            "Basic {}",
                            base64(format!("{name}:{password}").as_bytes())
                        )) =>
            {
                stream
                    .write_all(&say(
                        "401 Unauthorized",
                        "WWW-Authenticate: Basic realm=\"camera\"\r\n",
                        "",
                    ))
                    .await?;
                continue;
            }
            _ => {}
        }
        match method {
            "DESCRIBE" => {
                let sdp = "v=0\r\ns=truong quay ao\r\nm=video 0 RTP/AVP 96\r\n\
                           a=rtpmap:96 X-SIM-JPEG/90000\r\na=control:track1\r\n";
                stream
                    .write_all(&say("200 OK", "Content-Type: application/sdp\r\n", sdp))
                    .await?;
            }
            "SETUP" => {
                let more = "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\nSession: 7\r\n";
                stream.write_all(&say("200 OK", more, "")).await?;
            }
            "PLAY" => {
                stream
                    .write_all(&say("200 OK", "Session: 7\r\n", ""))
                    .await?;
                return play(stream.into_inner(), shared, index).await;
            }
            _ => {
                stream
                    .write_all(&say(
                        "200 OK",
                        "Public: OPTIONS, DESCRIBE, SETUP, PLAY, TEARDOWN\r\n",
                        "",
                    ))
                    .await?
            }
        }
    }
}

async fn play(mut stream: TcpStream, shared: &Shared, index: usize) -> std::io::Result<()> {
    let mut beat = interval(EVERY);
    let mut sequence = 0u16;
    let mut unread = [0; 512];
    loop {
        tokio::select! {
            read = stream.read(&mut unread) => if read? == 0 { return Ok(()) },
            _ = beat.tick() => {
                let feed = shared.cameras[index].lock().unwrap().feed.clone();
                match feed {
                    Feed::Hang => continue,
                    // Tắt máy giữa chừng.
                    Feed::Missing => return Ok(()),
                    _ => {}
                }
                let picture = shared.shoot(index);
                let pieces: Vec<_> = picture.chunks(PIECE).collect();
                let mut bytes = Vec::new();
                for (at, piece) in pieces.iter().enumerate() {
                    let packet = packet(sequence, at + 1 == pieces.len(), piece);
                    sequence = sequence.wrapping_add(1);
                    bytes.extend([b'$', 0]);
                    bytes.extend((packet.len() as u16).to_be_bytes());
                    bytes.extend(packet);
                }
                stream.write_all(&bytes).await?;
            }
        }
    }
}

/// Ai gửi gói tới thì được gửi hình lại, cho tới khi im hai giây.
pub async fn serve_udp_video(socket: UdpSocket, shared: Arc<Shared>) {
    let mut buffer = [0; 1500];
    loop {
        let Ok((length, peer)) = socket.recv_from(&mut buffer).await else {
            continue;
        };
        let name = String::from_utf8_lossy(&buffer[..length]).into_owned();
        shared.note("srt", &buffer[..length]);
        let Some(index) = find(&shared, &name) else {
            continue;
        };
        let mut sequence = 0u16;
        loop {
            match timeout(Duration::from_secs(2), socket.readable()).await {
                Ok(_) => while socket.try_recv_from(&mut buffer).is_ok() {},
                Err(_) => break,
            }
            if shared.cameras[index].lock().unwrap().feed != Feed::Hang {
                let picture = shared.shoot(index);
                let pieces: Vec<_> = picture.chunks(PIECE).collect();
                for (at, piece) in pieces.iter().enumerate() {
                    let packet = packet(sequence, at + 1 == pieces.len(), piece);
                    sequence = sequence.wrapping_add(1);
                    let _ = socket.send_to(&packet, peer).await;
                }
            }
            sleep(EVERY).await;
        }
    }
}
