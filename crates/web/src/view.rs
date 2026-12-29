//! Những gì trang Cài đặt cần để hiện về Web Controller.

use app_core::WebSettings;
use serde::Serialize;
use ts_rs::TS;

use crate::{QrPicture, WebError, lan_addresses, qr};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct WebAddress {
    pub url: String,
    pub qr: Option<QrPicture>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WebView {
    pub settings: WebSettings,
    /// PIN chỉ lưu dạng băm, nên không bao giờ hiện lại được.
    pub has_pin: bool,
    pub running: bool,
    pub error: Option<WebError>,
    /// Cổng trống để đề nghị khi cổng đang bận.
    pub suggested_port: Option<u16>,
    pub addresses: Vec<WebAddress>,
    pub devices: usize,
}

/// Địa chỉ để mở trang điều khiển, địa chỉ dễ đúng nhất đứng đầu.
pub fn addresses(lan: bool, port: u16) -> Vec<WebAddress> {
    let hosts: Vec<String> = match lan {
        true => lan_addresses().iter().map(ToString::to_string).collect(),
        false => vec!["127.0.0.1".into()],
    };
    let urls = hosts
        .into_iter()
        .map(|host| format!("http://{host}:{port}/"));
    urls.map(|url| WebAddress {
        // Mã QR chỉ có ích cho máy khác.
        qr: lan.then(|| qr(&url)).flatten(),
        url,
    })
    .collect()
}
