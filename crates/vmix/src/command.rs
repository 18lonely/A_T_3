use std::{fmt::Write, time::Duration};

use reqwest::redirect::Policy;

use crate::Endpoint;

/// Kết quả của một lệnh ghi. Không bao giờ tự gửi lại, vì gửi hai lần có thể cắt hình hai lần (BR-38).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Done,
    /// Có trả lời và là lỗi.
    Rejected(String),
    /// Không mở được kết nối, nên chắc chắn lệnh chưa tới.
    NotSent(String),
    /// Đã gửi nhưng không nhận được trả lời.
    Unknown(String),
}

/// Một lệnh gọi hàm vMix, đúng như dòng xem trước trong trình tạo lệnh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Call {
    pub function: String,
    pub params: Vec<(String, String)>,
}

impl Call {
    pub fn new(function: impl Into<String>) -> Self {
        Self {
            function: function.into(),
            params: Vec::new(),
        }
    }

    pub fn with(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.push((name.into(), value.into()));
        self
    }

    /// Chuỗi truy vấn đã mã hóa. Dấu cách thành `%20`, vì không phải máy chủ nào cũng hiểu `+`.
    fn query(&self) -> String {
        let mut query = format!("Function={}", encode(&self.function));
        for (name, value) in &self.params {
            let _ = write!(query, "&{}={}", encode(name), encode(value));
        }
        query
    }
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~,".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub struct WebRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub content_type: &'a str,
    pub body: &'a str,
}

/// Gửi lệnh, tách khỏi client đọc trạng thái để lệnh không phải chờ lần đọc nào.
#[derive(Clone)]
pub struct CommandClient(reqwest::Client);

impl CommandClient {
    pub fn new(timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout((timeout / 2).min(Duration::from_secs(1)))
            .no_proxy()
            // Không đi theo chuyển hướng, để lệnh chỉ tới đúng máy đã được cho phép.
            .redirect(Policy::none())
            // Kết nối giữ sẵn có thể đã bị đầu kia đóng, lúc đó không biết lệnh đã tới hay chưa.
            .pool_max_idle_per_host(0)
            .build()
            .expect("cấu hình HTTP client cố định luôn hợp lệ");
        Self(client)
    }

    pub async fn call(&self, endpoint: &Endpoint, call: &Call) -> Sent {
        let (host, port) = (&endpoint.host, endpoint.http_port);
        let url = format!("http://{host}:{port}/api/?{}", call.query());
        finish(self.0.get(url)).await
    }

    pub async fn request(&self, request: &WebRequest<'_>) -> Sent {
        let Ok(method) = request.method.parse::<reqwest::Method>() else {
            return Sent::NotSent(format!("phương thức {}", request.method));
        };
        let mut builder = self.0.request(method, request.url);
        if !request.body.is_empty() {
            builder = builder
                .header(reqwest::header::CONTENT_TYPE, request.content_type)
                .body(request.body.to_owned());
        }
        finish(builder).await
    }
}

/// Máy trong địa chỉ web, để kiểm trước khi gửi.
pub fn url_host(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(())?;
    url.host_str().map(str::to_owned)
}

async fn finish(request: reqwest::RequestBuilder) -> Sent {
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) if error.is_connect() || error.is_builder() => {
            return Sent::NotSent(root_cause(&error));
        }
        Err(error) => return Sent::Unknown(root_cause(&error)),
    };
    let status = response.status();
    if status.is_success() {
        return Sent::Done;
    }
    let body = response.text().await.unwrap_or_default();
    let body: String = body.trim().chars().take(200).collect();
    Sent::Rejected(match body.is_empty() || body.starts_with('<') {
        true => format!("HTTP {}", status.as_u16()),
        false => body,
    })
}

/// Thông báo ngoài cùng của reqwest chỉ lặp lại URL, nên lấy nguyên nhân gốc.
pub(crate) fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_vietnamese_and_reserved_characters() {
        let call = Call::new("SetText")
            .with("SelectedName", "Tên.Text")
            .with("Value", "Hà & Nội + 50%");
        assert_eq!(
            call.query(),
            "Function=SetText&SelectedName=T%C3%AAn.Text&Value=H%C3%A0%20%26%20N%E1%BB%99i%20%2B%2050%25"
        );
        assert_eq!(
            Call::new("SetVolumeFade").with("Value", "100,500").query(),
            "Function=SetVolumeFade&Value=100,500"
        );
    }

    #[test]
    fn reads_the_host_the_way_the_client_does() {
        assert_eq!(url_host("http://127.0.0.1:9000/a").unwrap(), "127.0.0.1");
        // Dạng viết lạ của cùng một địa chỉ, và phần đăng nhập đặt trước tên máy.
        assert_eq!(url_host("http://2130706433/").unwrap(), "127.0.0.1");
        assert_eq!(url_host("http://127.0.0.1@may-khac/").unwrap(), "may-khac");
        assert_eq!(url_host("file:///c:/x"), None);
        assert_eq!(url_host("không phải địa chỉ"), None);
    }
}
