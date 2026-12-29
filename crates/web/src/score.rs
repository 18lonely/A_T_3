//! Tỷ số và ticker qua HTTP (mục 14.3 của đặc tả).
//!
//! Các đường dẫn `/score/…` và `/ticker/…` không cần PIN, vì vMix và OBS mở chúng như một trang web
//! thường. Chúng chỉ đọc, không nhận đường dẫn file, và không nói gì ngoài tỷ số và ticker. Kiểm
//! `Host`, `Origin` vẫn áp dụng như mọi đường dẫn khác.

use std::fmt::Write;

use app_core::{ScoreEdit, ScoreOrder, ScoreSide, TickerOrder, TickerTitle, TitleEdit};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::api::{Answer, Caller, Failed, Server, body, done, file, number, to_json};

pub(crate) fn routes() -> Router<Server> {
    Router::new()
        .route("/api/score", get(read).post(edit))
        .route("/api/score/cmd", get(order_get).post(order_post))
        .route("/api/score/sports", get(sports))
        .route("/api/score/titles", get(titles).post(edit_titles))
        .route("/api/ticker", get(ticker).post(set_ticker_title))
        .route("/api/ticker/cmd", get(ticker_get).post(ticker_post))
        .route("/score/overlay", get(score_page))
        .route("/score/state", get(score_state))
        .route("/score/data", get(score_data))
        .route("/score/color/{name}", get(color))
        .route("/score/logo/{name}", get(logo))
        .route("/ticker/overlay", get(ticker_page))
        .route("/ticker/state", get(ticker_state))
        .route("/ticker/data", get(ticker_data))
        .route("/ticker/feed.rss", get(rss))
}

impl From<app_core::ScoreRefused> for Failed {
    fn from(refused: app_core::ScoreRefused) -> Self {
        Self::Score(refused)
    }
}

impl From<app_core::TickerProblem> for Failed {
    fn from(problem: app_core::TickerProblem) -> Self {
        Self::Ticker(problem)
    }
}

// Cần PIN

async fn read(_: Caller, State(server): State<Server>) -> Answer {
    to_json(&server.hub.score.view())
}

async fn edit(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    server
        .hub
        .score
        .edit(caller.source, body::<ScoreEdit>(&bytes)?);
    done()
}

/// Danh sách môn, cách tính và các bộ luật đặt sẵn.
async fn sports(_: Caller) -> Answer {
    to_json(&*app_core::SPORTS)
}

async fn order_get(
    caller: Caller,
    State(server): State<Server>,
    Query(query): Query<Map<String, Value>>,
) -> Answer {
    let order = score_order(query)?;
    server.hub.score.order(caller.source, order)?;
    done()
}

async fn order_post(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    let order = score_order(body(&bytes)?)?;
    server.hub.score.order(caller.source, order)?;
    done()
}

/// Các trường luôn là số. Trong địa chỉ web thì mọi giá trị đều là chữ.
const NUMBERS: [&str; 8] = [
    "value", "ms", "home", "away", "to", "by", "speed", "seconds",
];

/// Đổi tham số thành lệnh. Tên lệnh không phân biệt hoa thường, như các API khác.
fn parse<T: DeserializeOwned>(mut fields: Map<String, Value>, names: &[&str]) -> Result<T, Failed> {
    let cmd = fields
        .get("cmd")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let known = names.iter().find(|name| name.eq_ignore_ascii_case(cmd));
    let known = known.ok_or(Failed::Bad("badCommand"))?;
    fields.insert("cmd".into(), (*known).into());
    for (name, value) in &mut fields {
        if NUMBERS.contains(&name.as_str())
            && let Some(n) = number(value).filter(|n| n.fract() == 0.0 && n.abs() < 1e9)
        {
            *value = json!(n as i64);
        } else if let Some(on) = value.as_str().and_then(|text| text.parse::<bool>().ok()) {
            *value = on.into();
        }
    }
    serde_json::from_value(fields.into()).map_err(|_| Failed::Bad("badValue"))
}

fn score_order(mut fields: Map<String, Value>) -> Result<ScoreOrder, Failed> {
    let cmd = fields.get("cmd").and_then(Value::as_str);
    let cmd = cmd.unwrap_or_default().to_ascii_lowercase();
    match cmd.as_str() {
        // Viết gọn cho nút bấm: `cmd=toggle` là chạy hoặc dừng đồng hồ.
        "start" | "stop" | "toggle" | "reset" => {
            fields.insert("cmd".into(), "clock".into());
            fields.insert("order".into(), cmd.into());
        }
        // `value` tính bằng giây.
        "clockadjust" | "clockset" if !fields.contains_key("ms") => {
            let seconds = fields.get("value").and_then(number);
            let ms = seconds.ok_or(Failed::Bad("badValue"))? * 1000.0;
            fields.insert("ms".into(), json!(ms));
        }
        "add" | "foul" | "timeout" | "penalty" => {
            fields.entry("value").or_insert(1.into());
        }
        "finish" => {
            fields.entry("winner").or_insert(Value::Null);
            fields.entry("by").or_insert("score".into());
        }
        _ => {}
    }
    const NAMES: [&str; 19] = [
        "add",
        "set",
        "foul",
        "timeout",
        "penalty",
        "serve",
        "throw",
        "bust",
        "cards",
        "ball",
        "strike",
        "out",
        "next",
        "finish",
        "new",
        "undo",
        "clock",
        "clockAdjust",
        "clockSet",
    ];
    parse(fields, &NAMES)
}

async fn titles(_: Caller, State(server): State<Server>) -> Answer {
    to_json(&server.hub.score.titles())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Titles {
    Edit(TitleEdit),
    Resend { resend: bool },
}

async fn edit_titles(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    match body(&bytes)? {
        Titles::Edit(edit) => server.hub.score.edit_titles(caller.source, edit)?,
        Titles::Resend { resend: true } => server.hub.score.resend(),
        Titles::Resend { resend: false } => {}
    }
    done()
}

async fn ticker(_: Caller, State(server): State<Server>) -> Answer {
    to_json(&server.hub.score.ticker())
}

#[derive(Deserialize)]
struct SetTickerTitle {
    title: Option<TickerTitle>,
}

async fn set_ticker_title(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    let SetTickerTitle { title } = body(&bytes)?;
    server.hub.score.set_ticker_title(caller.source, title);
    done()
}

const TICKER: [&str; 10] = [
    "add", "edit", "move", "shift", "show", "remove", "score", "mode", "speed", "seconds",
];

async fn ticker_get(
    caller: Caller,
    State(server): State<Server>,
    Query(query): Query<Map<String, Value>>,
) -> Answer {
    let order = parse::<TickerOrder>(query, &TICKER)?;
    server.hub.score.order_ticker(caller.source, order)?;
    done()
}

async fn ticker_post(caller: Caller, State(server): State<Server>, bytes: Bytes) -> Answer {
    let order = parse::<TickerOrder>(body(&bytes)?, &TICKER)?;
    server.hub.score.order_ticker(caller.source, order)?;
    done()
}

// Không cần PIN

async fn score_page(State(server): State<Server>) -> Response {
    file(&server, "score.html", "no-cache")
}

async fn ticker_page(State(server): State<Server>) -> Response {
    file(&server, "ticker.html", "no-cache")
}

async fn score_state(State(server): State<Server>) -> Answer {
    let mut view = server.hub.score.view();
    // Khán giả không cần biết người bấm vừa làm gì.
    view.undo = None;
    to_json(&view)
}

/// Một bảng một dòng, đúng dạng nguồn dữ liệu JSON của vMix.
async fn score_data(State(server): State<Server>) -> Answer {
    to_json(&[server.hub.score.data()])
}

/// Chỉ những dòng đang chạy. Tin đang tắt có thể là tin chưa được phép đưa.
async fn ticker_state(State(server): State<Server>) -> Json<Value> {
    let view = server.hub.score.ticker();
    Json(json!({
        "lines": view.lines,
        "mode": view.ticker.mode,
        "speed": view.ticker.speed,
        "seconds": view.ticker.seconds,
        "now": view.now,
    }))
}

async fn ticker_data(State(server): State<Server>) -> Json<Value> {
    let lines = server.hub.score.ticker().lines;
    let rows = lines
        .iter()
        .enumerate()
        .map(|(index, text)| json!({"number": index + 1, "text": text}));
    Json(rows.collect())
}

fn png(bytes: Vec<u8>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, "no-cache"),
    ];
    (headers, bytes).into_response()
}

/// `/score/color/2563eb.png`: một ô màu, để title có ô ảnh dùng làm nền theo màu đội.
async fn color(Path(name): Path<String>) -> Response {
    let hex = name.strip_suffix(".png").unwrap_or_default();
    let fits = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    match u32::from_str_radix(hex, 16) {
        Ok(color) if fits => png(export::color_png(color)),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Chỉ có hai tên. Không ghép tên này vào đường dẫn file nào.
async fn logo(State(server): State<Server>, Path(name): Path<String>) -> Response {
    let side = match name.as_str() {
        "home.png" => ScoreSide::Home,
        "away.png" => ScoreSide::Away,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match server.hub.score.logo(side) {
        Some(bytes) => png(bytes),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Thoát cho XML. Bỏ cả những ký tự XML 1.0 không cho phép, vì một ký tự như vậy làm hỏng cả file.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

async fn rss(State(server): State<Server>, headers: HeaderMap) -> Response {
    // `Host` đã qua `guard`, nhưng vẫn là chữ từ bên ngoài.
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let link = xml(&format!(
        "http://{}/ticker/overlay",
        host.unwrap_or("127.0.0.1")
    ));
    let title = xml(&export::t("ticker-title"));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = write!(
        out,
        "<rss version=\"2.0\"><channel><title>{title}</title><link>{link}</link>\
         <description>{title}</description><language>vi</language><ttl>1</ttl>"
    );
    for line in server.hub.score.ticker().lines {
        let line = xml(&line);
        let _ = write!(
            out,
            "<item><title>{line}</title><description>{line}</description></item>"
        );
    }
    out.push_str("</channel></rss>\n");
    let kind = [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")];
    (kind, out).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::ScoreSide::Home;

    fn order(text: &str) -> Result<ScoreOrder, &'static str> {
        let fields = text.split('&').map(|pair| {
            let (name, value) = pair.split_once('=').unwrap();
            (name.to_owned(), Value::from(value))
        });
        score_order(fields.collect()).map_err(|failed| match failed {
            Failed::Bad(code) => code,
            _ => "khác",
        })
    }

    #[test]
    fn reads_orders_from_a_web_address() {
        use app_core::ScoreOrder::*;
        for (text, wanted) in [
            (
                "cmd=add&side=home",
                Add {
                    side: Home,
                    value: 1,
                },
            ),
            (
                "cmd=ADD&side=home&value=-1",
                Add {
                    side: Home,
                    value: -1,
                },
            ),
            ("cmd=clockset&value=125", ClockSet { ms: 125_000 }),
            ("cmd=clockAdjust&value=-60", ClockAdjust { ms: -60_000 }),
            ("cmd=cards&home=10&away=9", Cards { home: 10, away: 9 }),
            ("cmd=undo", Undo),
        ] {
            assert_eq!(order(text), Ok(wanted), "{text}");
        }
        assert!(matches!(order("cmd=toggle"), Ok(Clock { .. })));
        assert!(matches!(
            order("cmd=finish"),
            Ok(Finish { winner: None, .. })
        ));
        assert_eq!(order("cmd=xoa"), Err("badCommand"));
        assert_eq!(order("cmd="), Err("badCommand"));
        for bad in [
            "cmd=add&side=giua",
            "cmd=add",
            "cmd=add&side=home&value=99999999999",
            "cmd=add&side=home&value=1.5",
            "cmd=clockset&value=x",
            "cmd=cards&home=300&away=9",
        ] {
            assert_eq!(order(bad), Err("badValue"), "{bad}");
        }
    }

    #[test]
    fn escapes_everything_xml_cares_about() {
        assert_eq!(
            xml("<a href='x'>&\"\u{1}\u{ffff}é"),
            "&lt;a href=&#39;x&#39;&gt;&amp;&quot; é"
        );
    }
}
