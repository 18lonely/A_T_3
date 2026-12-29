use domain::{InputRef, new_id};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use vmix::Tally;

use crate::{osc, tsl};

/// Trạng thái của một quy tắc, đã lọc theo điều kiện.
pub type Lit = Tally;

/// Khi nào quy tắc sáng.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "TallyWhen")]
pub enum When {
    #[default]
    Program,
    Preview,
    Both,
}

impl When {
    pub fn filter(self, tally: Tally) -> Lit {
        match (self, tally) {
            (Self::Program | Self::Both, Tally::Program) => Tally::Program,
            (Self::Preview | Self::Both, Tally::Preview) => Tally::Preview,
            _ => Tally::Off,
        }
    }

    /// Trạng thái khi bấm *Thử bật*.
    pub fn sample(self) -> Lit {
        match self {
            Self::Program | Self::Both => Tally::Program,
            Self::Preview => Tally::Preview,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "TallyProtocol")]
pub enum Protocol {
    #[default]
    Udp,
    Tcp,
    Osc,
    Http,
    Tsl,
}

/// Một quy tắc: input nào, lúc nào, gửi gì, tới đâu (FR-54).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "TallyRule")]
pub struct Rule {
    pub id: String,
    pub enabled: bool,
    /// `None` là chưa chọn.
    pub input: Option<InputRef>,
    pub when: When,
    pub protocol: Protocol,
    /// Địa chỉ IP và cổng. Không dùng với HTTP.
    pub host: String,
    pub port: u16,
    /// Nội dung khi sáng và khi tắt. Với OSC là địa chỉ kèm giá trị, với HTTP là địa chỉ web, với
    /// TSL thì `on` là nhãn. `off` để trống là không gửi gì khi tắt.
    pub on: String,
    pub off: String,
    /// Chỉ dùng với HTTP.
    pub post: bool,
    /// Địa chỉ màn hình TSL, 0–126.
    pub address: u8,
    /// Nhắc lại trạng thái mỗi 2 giây.
    pub repeat: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: true,
            input: None,
            when: When::default(),
            protocol: Protocol::default(),
            host: "127.0.0.1".into(),
            port: 4000,
            on: "{input} {state}".into(),
            off: "{input} {state}".into(),
            post: false,
            address: 1,
            repeat: false,
        }
    }
}

/// Toàn bộ `tally.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct TallySetup {
    /// Công tắc chung.
    pub on: bool,
    pub rules: Vec<Rule>,
}

/// Quy tắc còn thiếu gì nên chưa chạy được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RuleProblem {
    NoInput,
    NoTarget,
    /// Nội dung OSC phải bắt đầu bằng một địa chỉ như `/tally/1`.
    BadOsc,
}

/// Thứ cần gửi, đã thay biến.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    Udp(Vec<u8>),
    Tcp(Vec<u8>),
    Http { method: &'static str, url: String },
}

/// Những gì thay vào biến.
#[derive(Clone, Copy, Debug)]
pub struct Content<'a> {
    pub number: u32,
    pub title: &'a str,
    pub lit: Lit,
}

impl Content<'_> {
    fn state(self) -> &'static str {
        match self.lit {
            Tally::Program => "program",
            Tally::Preview => "preview",
            Tally::Off => "off",
        }
    }

    /// `{input}` là số input, `{state}` là `program`, `preview` hoặc `off`, `{tally}` là 1 hoặc 0.
    fn fill(self, text: &str) -> String {
        text.replace("{input}", &self.number.to_string())
            .replace("{state}", self.state())
            .replace("{tally}", if self.lit == Tally::Off { "0" } else { "1" })
    }
}

/// `\r`, `\n`, `\t`, `\\` và `\x0D`, để gửi được byte không gõ được.
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.extend(rest[..at].bytes());
        let after = &rest[at + 1..];
        let hex = after
            .strip_prefix('x')
            .and_then(|h| h.get(..2))
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        let (byte, used) = match (hex, after.bytes().next()) {
            (Some(byte), _) => (byte, 3),
            (_, Some(b'r')) => (b'\r', 1),
            (_, Some(b'n')) => (b'\n', 1),
            (_, Some(b't')) => (b'\t', 1),
            (_, Some(b'\\')) => (b'\\', 1),
            _ => (b'\\', 0),
        };
        out.push(byte);
        rest = &after[used..];
    }
    out.extend(rest.bytes());
    out
}

impl Rule {
    /// Gói cần gửi cho trạng thái này. `Ok(None)` là không phải gửi gì.
    pub fn packet(&self, content: Content) -> Result<Option<Packet>, RuleProblem> {
        if self.protocol == Protocol::Tsl {
            // TSL luôn gửi, vì chính gói đó tắt đèn.
            let label = match self.on.trim().is_empty() {
                true => content.title.to_owned(),
                false => content.fill(&self.on),
            };
            let (program, preview) = (content.lit == Tally::Program, content.lit == Tally::Preview);
            let packet = tsl::packet(self.address, program, preview, &label);
            return Ok(Some(Packet::Udp(packet)));
        }
        let text = match content.lit {
            Tally::Off => &self.off,
            _ => &self.on,
        };
        if text.trim().is_empty() {
            return Ok(None);
        }
        let text = content.fill(text);
        Ok(Some(match self.protocol {
            Protocol::Udp => Packet::Udp(unescape(&text)),
            Protocol::Tcp => Packet::Tcp(unescape(&text)),
            Protocol::Osc => Packet::Udp(osc::packet(&text).ok_or(RuleProblem::BadOsc)?),
            Protocol::Http => Packet::Http {
                method: if self.post { "POST" } else { "GET" },
                url: text.trim().to_owned(),
            },
            Protocol::Tsl => unreachable!("đã xử lý ở trên"),
        }))
    }

    /// Còn thiếu gì trước khi chạy được.
    pub fn problem(&self) -> Option<RuleProblem> {
        if self.input.is_none() {
            return Some(RuleProblem::NoInput);
        }
        let target = match self.protocol {
            Protocol::Http => &self.on,
            _ => &self.host,
        };
        if target.trim().is_empty() || self.protocol != Protocol::Http && self.port == 0 {
            return Some(RuleProblem::NoTarget);
        }
        let states = [Tally::Program, Tally::Off];
        states.into_iter().find_map(|lit| {
            let content = Content {
                number: 1,
                title: "",
                lit,
            };
            self.packet(content).err()
        })
    }
}

impl TallySetup {
    /// Sửa những gì ngoài khoảng, đặt mã cho quy tắc mới.
    pub fn tidy(mut self) -> Self {
        let mut seen = Vec::new();
        for rule in &mut self.rules {
            if rule.id.is_empty() || seen.contains(&rule.id) {
                rule.id = new_id();
            }
            seen.push(rule.id.clone());
            rule.host = rule.host.trim().to_owned();
            rule.address = rule.address.min(tsl::TOP_ADDRESS);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(protocol: Protocol, on: &str, off: &str) -> Rule {
        Rule {
            protocol,
            on: on.into(),
            off: off.into(),
            input: Some(InputRef::default()),
            ..Default::default()
        }
    }

    fn content(lit: Lit) -> Content<'static> {
        Content {
            number: 3,
            title: "Khách mời",
            lit,
        }
    }

    #[test]
    fn conditions_and_variables() {
        use Tally::{Off, Preview, Program};
        let table = [
            (When::Program, [Program, Off, Off]),
            (When::Preview, [Off, Preview, Off]),
            (When::Both, [Program, Preview, Off]),
        ];
        for (when, wanted) in table {
            assert_eq!([Program, Preview, Off].map(|t| when.filter(t)), wanted);
        }
        let udp = rule(Protocol::Udp, "IN{input} {state}={tally}\\r\\n", "");
        let sent = |lit| udp.packet(content(lit)).unwrap();
        assert_eq!(
            sent(Program),
            Some(Packet::Udp(b"IN3 program=1\r\n".to_vec()))
        );
        assert_eq!(
            sent(Preview),
            Some(Packet::Udp(b"IN3 preview=1\r\n".to_vec()))
        );
        assert_eq!(sent(Off), None, "để trống thì không gửi khi tắt");
        let off = rule(Protocol::Tcp, "a", "\\x02{tally}\\x03\\\\\\q");
        assert_eq!(
            off.packet(content(Off)).unwrap(),
            Some(Packet::Tcp(b"\x020\x03\\\\q".to_vec()))
        );
    }

    #[test]
    fn every_protocol_builds_its_own_packet() {
        let web = Rule {
            post: true,
            ..rule(Protocol::Http, " http://127.0.0.1/{input}/{state} ", "")
        };
        assert_eq!(
            web.packet(content(Tally::Program)).unwrap(),
            Some(Packet::Http {
                method: "POST",
                url: "http://127.0.0.1/3/program".into()
            })
        );
        let osc = rule(Protocol::Osc, "/tally/{input} {tally}", "/tally/{input} 0");
        assert_eq!(
            osc.packet(content(Tally::Program)).unwrap(),
            Some(Packet::Udp(b"/tally/3\0\0\0\0,i\0\0\0\0\0\x01".to_vec()))
        );
        // TSL: nhãn để trống thì lấy tên input, và lúc tắt vẫn gửi.
        let tsl = rule(Protocol::Tsl, "", "");
        let Some(Packet::Udp(bytes)) = tsl.packet(content(Tally::Off)).unwrap() else {
            panic!("TSL đi bằng UDP")
        };
        assert_eq!(bytes, b"\x81\x30Khach moi       ");
        let Some(Packet::Udp(bytes)) = tsl.packet(content(Tally::Preview)).unwrap() else {
            panic!("TSL đi bằng UDP")
        };
        assert_eq!(bytes[1], 0x32);
    }

    #[test]
    fn says_what_is_missing() {
        assert_eq!(Rule::default().problem(), Some(RuleProblem::NoInput));
        assert_eq!(rule(Protocol::Udp, "a", "b").problem(), None);
        let bad = rule(Protocol::Osc, "tally 1", "");
        assert_eq!(bad.problem(), Some(RuleProblem::BadOsc));
        let bad = rule(Protocol::Http, "", "http://x");
        assert_eq!(bad.problem(), Some(RuleProblem::NoTarget));
        let setup = TallySetup {
            on: true,
            rules: vec![Rule::default(), Rule::default()],
        };
        let rules = setup.tidy().rules;
        assert!(!rules[0].id.is_empty() && rules[0].id != rules[1].id);
    }
}
