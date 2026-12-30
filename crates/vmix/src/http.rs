use std::time::Duration;

use crate::{
    Endpoint, Levels, VmixError, VmixErrorCode, VmixState, command::root_cause, parse_levels,
    parse_state,
};

/// XML của show rất lớn cũng chỉ vài MB. Giới hạn này chặn máy chủ lạ trả dữ liệu vô hạn.
const MAX_BODY: usize = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct HttpClient(reqwest::Client);

impl HttpClient {
    pub fn new(timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .no_proxy()
            .build()
            .expect("cấu hình HTTP client cố định luôn hợp lệ");
        Self(client)
    }

    pub async fn fetch_state(&self, endpoint: &Endpoint) -> Result<VmixState, VmixError> {
        parse_state(&self.fetch(endpoint).await?)
    }

    pub async fn fetch_levels(&self, endpoint: &Endpoint) -> Result<Levels, VmixError> {
        parse_levels(&self.fetch(endpoint).await?)
    }

    /// Nguyên văn XML trạng thái.
    pub async fn fetch(&self, endpoint: &Endpoint) -> Result<String, VmixError> {
        let url = format!("http://{}:{}/api/", endpoint.host, endpoint.http_port);
        let mut response = self.0.get(url).send().await.map_err(map_error)?;
        if !response.status().is_success() {
            return Err(VmixError::new(
                VmixErrorCode::NotVmix,
                format!("HTTP {}", response.status().as_u16()),
            ));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_error)? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err(VmixError::new(VmixErrorCode::NotVmix, "phản hồi quá lớn"));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

fn map_error(error: reqwest::Error) -> VmixError {
    let code = if error.is_timeout() {
        VmixErrorCode::Timeout
    } else {
        VmixErrorCode::Unreachable
    };
    VmixError::new(code, root_cause(&error))
}
