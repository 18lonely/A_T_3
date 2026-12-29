use crate::{VmixError, VmixErrorCode};

/// Địa chỉ một máy vMix. `push_port` chỉ khác 8099 khi kiểm thử.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub http_port: u16,
    pub push_port: u16,
}

impl Endpoint {
    /// Nhận cả địa chỉ dán từ trình duyệt, ví dụ `http://192.168.1.5:8088/api`.
    /// Cổng nằm trong địa chỉ được ưu tiên hơn `port`.
    pub fn parse(address: &str, port: u16) -> Result<Self, VmixError> {
        let bad = || VmixError::new(VmixErrorCode::BadAddress, address.trim());
        let rest = address.trim();
        let rest = rest.split_once("://").map_or(rest, |(_, r)| r);
        let rest = rest.split(['/', '?']).next().unwrap_or_default();
        let (host, port) = match rest.split_once(':') {
            Some((host, p)) => (host, p.parse().map_err(|_| bad())?),
            None => (rest, port),
        };
        let valid = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            });
        // Chuỗi chỉ gồm số và dấu chấm phải là IPv4 đúng, tránh nhận nhầm "192.168.1".
        let numeric = host.chars().all(|c| c.is_ascii_digit() || c == '.');
        if !valid || port == 0 || (numeric && host.parse::<std::net::Ipv4Addr>().is_err()) {
            return Err(bad());
        }
        Ok(Self {
            host: host.to_owned(),
            http_port: port,
            push_port: crate::PUSH_PORT,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_and_pasted_addresses() {
        for (text, host, port) in [
            (" 192.168.1.5 ", "192.168.1.5", 8088),
            ("192.168.1.5:9000", "192.168.1.5", 9000),
            ("http://vmix-pc:8088/api/?x=1", "vmix-pc", 8088),
            ("localhost", "localhost", 8088),
        ] {
            let e = Endpoint::parse(text, 8088).unwrap();
            assert_eq!((e.host.as_str(), e.http_port), (host, port), "{text}");
        }
    }

    #[test]
    fn rejects_bad_addresses() {
        for text in [
            "",
            "192.168.1",
            "256.1.1.1",
            "a b",
            "host:abc",
            "host:0",
            "a..b",
            "::1",
        ] {
            assert!(Endpoint::parse(text, 8088).is_err(), "{text}");
        }
        assert!(Endpoint::parse("localhost", 0).is_err());
    }
}
