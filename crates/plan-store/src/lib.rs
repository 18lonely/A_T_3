//! File kế hoạch `.rmplan`, trạng thái vMix đã lưu `.rmmock`, bản sao lưu tự động
//! và bộ nhập `.dplan`.

mod autosave;
mod dplan;
mod file;
mod mock;

pub use autosave::{Autosave, Snapshot};
pub use dplan::{ImportNote, ImportNoteCode, ImportReport, import};
pub use file::{EXTENSION, FileError, FileErrorCode, load, save, write_atomic};
pub use mock::{MOCK_EXTENSION, Mock, load_mock, save_mock};
