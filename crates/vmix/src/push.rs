use std::{collections::VecDeque, time::Duration};

use futures_util::{SinkExt, StreamExt};
use tokio::{net::TcpStream, time::timeout};
use tokio_util::codec::{Framed, LinesCodec};

use crate::Endpoint;

/// Cổng TCP cố định của vMix.
pub const PUSH_PORT: u16 = 8099;
/// Tally dài tối đa khoảng 1011 byte. Dòng dài hơn mức này là dữ liệu hỏng.
const MAX_LINE: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum PushEvent {
    Tally(String),
    Act {
        name: String,
        input: Option<u32>,
        value: f32,
    },
}

pub struct PushStream {
    lines: Framed<TcpStream, LinesCodec>,
    /// Sự kiện tới trong lúc đang chờ xác nhận đăng ký.
    early: VecDeque<PushEvent>,
}

impl PushStream {
    /// Mở kết nối và đăng ký `TALLY` cùng `ACTS`. Trả `None` nếu không dùng được,
    /// khi đó phía gọi chuyển sang đọc XML định kỳ.
    pub async fn open(endpoint: &Endpoint, limit: Duration) -> Option<Self> {
        timeout(limit, Self::subscribe(endpoint)).await.ok()?
    }

    async fn subscribe(endpoint: &Endpoint) -> Option<Self> {
        let address = (endpoint.host.as_str(), endpoint.push_port);
        let socket = TcpStream::connect(address).await.ok()?;
        let mut stream = Self {
            lines: Framed::new(socket, LinesCodec::new_with_max_length(MAX_LINE)),
            early: VecDeque::new(),
        };
        // vMix yêu cầu nhận trả lời rồi mới gửi lệnh kế tiếp.
        // LinesCodec tự thêm "\n", nên chỉ cần "\r" ở cuối.
        for command in ["SUBSCRIBE TALLY\r", "SUBSCRIBE ACTS\r"] {
            stream.lines.send(command).await.ok()?;
            loop {
                let line = stream.lines.next().await?.ok()?;
                if let Some(event) = parse_line(&line) {
                    stream.early.push_back(event);
                } else if let Some(status) = line.strip_prefix("SUBSCRIBE ") {
                    if !status.starts_with("OK") {
                        return None;
                    }
                    break;
                }
            }
        }
        // Quad View chỉ có ở đây, không có trong XML. vMix cũ trả lời lỗi thì thôi.
        stream.lines.send("ACTS ReplayQuadMode\r").await.ok()?;
        Some(stream)
    }

    /// Sự kiện kế tiếp, `None` khi mất kết nối. An toàn khi bị hủy trong `select!`.
    pub async fn next(&mut self) -> Option<PushEvent> {
        if let Some(event) = self.early.pop_front() {
            return Some(event);
        }
        while let Some(Ok(line)) = self.lines.next().await {
            if let Some(event) = parse_line(&line) {
                return Some(event);
            }
        }
        None
    }
}

fn parse_line(line: &str) -> Option<PushEvent> {
    let mut words = line.split_ascii_whitespace();
    match (words.next()?, words.next()?) {
        ("TALLY", "OK") => Some(PushEvent::Tally(words.next().unwrap_or_default().into())),
        ("ACTS", "OK") => {
            let name = words.next()?.to_owned();
            let rest: Vec<_> = words.collect();
            let (input, value) = match rest[..] {
                [value] => (None, value),
                [input, value] => (Some(input.parse().ok()?), value),
                _ => return None,
            };
            // Một số máy Windows ghi số thực theo dấu phẩy thập phân.
            let value = value.replace(',', ".").parse().ok()?;
            Some(PushEvent::Act { name, input, value })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(name: &str, input: Option<u32>, value: f32) -> Option<PushEvent> {
        Some(PushEvent::Act {
            name: name.into(),
            input,
            value,
        })
    }

    #[test]
    fn parses_documented_lines() {
        assert_eq!(
            parse_line("TALLY OK 0121"),
            Some(PushEvent::Tally("0121".into()))
        );
        assert_eq!(parse_line("ACTS OK Input 1 1"), act("Input", Some(1), 1.0));
        assert_eq!(
            parse_line("ACTS OK Recording 0"),
            act("Recording", None, 0.0)
        );
        assert_eq!(
            parse_line("ACTS OK InputVolume 3 0,25"),
            act("InputVolume", Some(3), 0.25)
        );
    }

    #[test]
    fn ignores_everything_else() {
        for line in [
            "",
            "VERSION OK 29.0.0.0",
            "SUBSCRIBE OK TALLY",
            "ACTS ER No Input",
            "ACTS OK",
            "ACTS OK Input x 1",
            "ACTS OK Input 1 2 3",
        ] {
            assert_eq!(parse_line(line), None, "{line}");
        }
    }
}
