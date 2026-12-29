//! Xuất kế hoạch ra HTML (in được thành PDF), CSV và cấu hình Companion, và vẽ ảnh nút Stream Deck.

mod button;
mod companion;
mod csv;
mod html;
mod text;

pub use button::{Face, Glyph, SIZE as BUTTON_SIZE, Tone, color_png, draw};
pub use companion::{
    Act, COMPANION_VERSION, Camera, Deck, DeckContent, DeckKey, DeckKeyView, DeckModel,
    DeckOptions, DeckPage, DeckPageKind, DeckPreview, HTTP_MODULE, companion_config,
    companion_deck,
};
pub use csv::{CsvColumn, CsvOptions, CsvSeparator, csv, table};
pub use html::html;
pub use text::{date, function_label, numbered, t, with};
