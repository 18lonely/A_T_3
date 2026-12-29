//! Chặn trang web lạ mượn trình duyệt của người dùng để điều khiển show.
//!
//! * DNS rebinding: trang lạ đổi tên miền của nó thành địa chỉ máy này. Khi đó `Host` vẫn là tên
//!   miền lạ, nên chỉ nhận `Host` là địa chỉ IP, `localhost` hoặc tên của máy này.
//! * CSRF: trang lạ gửi yêu cầu tới địa chỉ thật của máy này. Khi đó `Origin` là trang lạ, nên
//!   có `Origin` thì phải trùng với `Host`. Không bao giờ trả lời CORS.

use std::{net::IpAddr, sync::atomic::Ordering};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::api::Server;

const CSP: &str = "default-src 'self'; img-src 'self' data:; font-src 'self' data:; \
                   style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; \
                   form-action 'none'";

fn without_port(host: &str) -> &str {
    if let Some(rest) = host.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default();
    }
    host.rsplit_once(':').map_or(host, |(name, _)| name)
}

fn known_host(host: &str, machine: &str) -> bool {
    let name = without_port(host);
    let machine = machine.to_ascii_lowercase();
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost"
        || name.parse::<IpAddr>().is_ok()
        || (!machine.is_empty() && (name == machine || name == format!("{machine}.local")))
}

fn same_origin(origin: &str, host: &str) -> bool {
    let rest = origin.strip_prefix("http://");
    rest.is_some_and(|rest| rest.eq_ignore_ascii_case(host))
}

fn trusted(headers: &HeaderMap, machine: &str) -> bool {
    let text = |name| headers.get(name).map(|v: &HeaderValue| v.to_str().ok());
    let Some(Some(host)) = text(header::HOST) else {
        return false;
    };
    let origin = match text(header::ORIGIN) {
        None => true,
        Some(origin) => origin.is_some_and(|origin| same_origin(origin, host)),
    };
    // Trình duyệt mới tự khai yêu cầu đến từ đâu, kể cả khi không gửi `Origin`.
    let site = text(header::HeaderName::from_static("sec-fetch-site")).flatten();
    let site = site.is_none_or(|site| matches!(site, "same-origin" | "none"));
    known_host(host, machine) && origin && site
}

pub async fn check(State(server): State<Server>, request: Request, next: Next) -> Response {
    if server.closed.load(Ordering::Acquire) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let machine = std::env::var("COMPUTERNAME").unwrap_or_default();
    let mut response = match trusted(request.headers(), &machine) {
        true => next.run(request).await,
        false => (StatusCode::FORBIDDEN, "Forbidden").into_response(),
    };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_FRAME_OPTIONS, "DENY"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(host: &str, extra: &[(&'static str, &str)]) -> bool {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, host.parse().unwrap());
        for (name, value) in extra {
            headers.insert(*name, value.parse().unwrap());
        }
        trusted(&headers, "PHONG-THU")
    }

    #[test]
    fn only_this_machine_by_address_or_name() {
        for host in [
            "192.168.1.5:8570",
            "127.0.0.1:8570",
            "localhost:8570",
            "LOCALHOST",
            "[::1]:8570",
            "phong-thu:8570",
            "Phong-Thu.local:8570",
        ] {
            assert!(asked(host, &[]), "{host}");
        }
        // DNS rebinding: địa chỉ đúng máy này nhưng tên là của trang lạ.
        for host in [
            "trang-la.vn:8570",
            "192.168.1.5.nip.io",
            "localhost.trang-la.vn",
            "1.2.3",
            "",
        ] {
            assert!(!asked(host, &[]), "{host}");
        }
        assert!(!trusted(&HeaderMap::new(), "PHONG-THU"));
    }

    #[test]
    fn other_sites_cannot_send_requests() {
        let host = "192.168.1.5:8570";
        assert!(asked(host, &[("origin", "http://192.168.1.5:8570")]));
        for origin in [
            "http://trang-la.vn",
            "http://192.168.1.5",
            "http://192.168.1.5:9000",
            "https://192.168.1.5:8570",
            "null",
        ] {
            assert!(!asked(host, &[("origin", origin)]), "{origin}");
        }
        assert!(asked(host, &[("sec-fetch-site", "same-origin")]));
        for site in ["cross-site", "same-site"] {
            assert!(!asked(host, &[("sec-fetch-site", site)]), "{site}");
        }
    }
}
