//! Kết nối tới vMix: HTTP để đọc toàn bộ trạng thái, TCP 8099 để nhận thay đổi tức thời.
//! Lệnh điều khiển chỉ đi qua [`CommandClient`]. Ai được gọi nó do `app-core` quyết định.

mod command;
mod endpoint;
mod error;
mod http;
mod model;
mod push;
mod redact;
mod xml;

pub use command::{Call, CommandClient, Sent, WebRequest, url_host};
pub use endpoint::Endpoint;
pub use error::{VmixError, VmixErrorCode};
pub use http::HttpClient;
pub use model::{
    BusState, Input, InputGroup, Levels, ListItem, OutputState, PlayState, ReplayChannel,
    ReplayState, Tally, TitleField, TitleKind, VmixState,
};
pub use push::{PUSH_PORT, PushEvent, PushStream};
pub use redact::{is_plain, redact_state};
pub use xml::{parse_levels, parse_state};
