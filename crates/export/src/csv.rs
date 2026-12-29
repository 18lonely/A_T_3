use domain::{Plan, format_length};
use serde::Deserialize;
use ts_rs::TS;

use crate::text::{after_label, clock, facts, item_label, name_column, overlay_labels, t};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CsvColumn {
    Position,
    Start,
    End,
    Length,
    Name,
    Segment,
    Location,
    Media,
    Recording,
    After,
    Commands,
    Notes,
    TechnicalNotes,
}

#[derive(Clone, Copy, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CsvSeparator {
    Semicolon,
    Comma,
    Tab,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CsvOptions {
    pub columns: Vec<CsvColumn>,
    pub separator: CsvSeparator,
    /// Thêm tên kế hoạch và thông tin chương trình phía trên bảng.
    pub header_block: bool,
}

/// CSV có BOM để Excel nhận ra UTF-8, xuống dòng kiểu Windows.
pub fn table(separator: CsvSeparator, rows: impl IntoIterator<Item = Vec<String>>) -> Vec<u8> {
    let separator = match separator {
        CsvSeparator::Semicolon => ';',
        CsvSeparator::Comma => ',',
        CsvSeparator::Tab => '\t',
    };
    let mut out = String::from('\u{feff}');
    for cells in rows {
        for (index, text) in cells.iter().enumerate() {
            if index > 0 {
                out.push(separator);
            }
            out.push_str(&cell(text, separator));
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

pub fn csv(plan: &Plan, options: &CsvOptions) -> Vec<u8> {
    let mut rows = Vec::new();
    if options.header_block {
        rows.push(vec![plan.name.clone()]);
        rows.extend(
            facts(plan)
                .into_iter()
                .map(|(label, value)| vec![label, value]),
        );
        rows.push(vec![]);
    }
    rows.push(options.columns.iter().map(|c| heading(plan, *c)).collect());
    for (index, (cue, timing)) in plan.cues.iter().zip(plan.timing()).enumerate() {
        let value = |column: &CsvColumn| match column {
            CsvColumn::Position => (index + 1).to_string(),
            CsvColumn::Start => clock(timing.start),
            CsvColumn::End => clock(timing.end),
            CsvColumn::Length => format_length(cue.length),
            CsvColumn::Name => cue.name.clone(),
            CsvColumn::Segment => cue.segment.clone(),
            CsvColumn::Location => cue.location.clone(),
            CsvColumn::Media => cue.media.clone(),
            CsvColumn::Recording => cue.recording.clone(),
            CsvColumn::After => after_label(cue.after),
            CsvColumn::Commands => overlay_labels(plan, cue)
                .into_iter()
                .chain(cue.items.iter().map(item_label))
                .filter(|label| !label.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            CsvColumn::Notes => cue.notes.clone(),
            CsvColumn::TechnicalNotes => cue.technical_notes.clone(),
        };
        rows.push(options.columns.iter().map(value).collect());
    }
    table(options.separator, rows)
}

fn heading(plan: &Plan, column: CsvColumn) -> String {
    t(match column {
        CsvColumn::Name => return name_column(plan),
        CsvColumn::Position => "plan-col-position",
        CsvColumn::Start => "plan-col-start",
        CsvColumn::End => "plan-col-end",
        CsvColumn::Length => "plan-col-length",
        CsvColumn::Segment => "plan-col-segment",
        CsvColumn::Location => "plan-col-location",
        CsvColumn::Media => "plan-col-media",
        CsvColumn::Recording => "plan-col-recording",
        CsvColumn::After => "plan-col-after",
        CsvColumn::Commands => "plan-col-commands",
        CsvColumn::Notes => "plan-col-notes",
        CsvColumn::TechnicalNotes => "plan-col-technicalNotes",
    })
}

fn cell(text: &str, separator: char) -> String {
    // Excel coi ô bắt đầu bằng các dấu này là công thức: ghi chú "- Nhắc MC" sẽ thành
    // lỗi, còn "=…" sẽ chạy thật. Dấu nháy đơn buộc Excel đọc là chữ.
    let formula = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let text = if formula {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([separator, '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Cue, PlanEdit};

    fn plan() -> Plan {
        let mut plan = Plan::new("Bản tin; tối");
        plan.info.start = 23 * 3600 + 59 * 60;
        plan.info.date = "2026-12-28".into();
        let cue = Cue {
            name: "Mở \"màn\"".into(),
            length: 120,
            notes: "- Nhắc MC\nChờ nhạc".into(),
            segment: "=1+1".into(),
            ..Default::default()
        };
        plan.apply(PlanEdit::InsertCue { at: 0, cue }).unwrap()
    }

    #[test]
    fn excel_opens_it_with_vietnamese_accents() {
        let options = CsvOptions {
            columns: vec![
                CsvColumn::Position,
                CsvColumn::End,
                CsvColumn::Name,
                CsvColumn::Segment,
                CsvColumn::Notes,
            ],
            separator: CsvSeparator::Semicolon,
            header_block: false,
        };
        let bytes = csv(&plan(), &options);
        assert_eq!(bytes[..3], [0xEF, 0xBB, 0xBF]);
        assert_eq!(
            std::str::from_utf8(&bytes[3..]).unwrap(),
            "VT;Kết thúc;Cue;Phân đoạn;Ghi chú\r\n\
             1;00:01:00 +1;\"Mở \"\"màn\"\"\";'=1+1;\"'- Nhắc MC\nChờ nhạc\"\r\n"
        );
    }

    #[test]
    fn header_block_comes_first() {
        let options = CsvOptions {
            columns: vec![CsvColumn::Name],
            separator: CsvSeparator::Tab,
            header_block: true,
        };
        let text = String::from_utf8(csv(&plan(), &options)).unwrap();
        let lines: Vec<_> = text.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(lines[0], "Bản tin; tối");
        assert!(lines.contains(&"Ngày phát\t28/12/2026"));
        assert!(lines.contains(&""));
    }
}
