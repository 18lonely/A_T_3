use std::io;

use export::{CsvSeparator, function_label, t, table};

use super::{AirEnd, AirRow, Entry, LogRow, Logs};

/// `2026-12-28 19:30:05.123` thành ngày và giờ, để Excel lọc riêng được từng cột.
fn split(stamp: &str) -> (String, String) {
    let (day, clock) = stamp.split_once(' ').unwrap_or((stamp, ""));
    (export::date(day), clock.to_owned())
}

/// Bỏ phần mili giây.
fn seconds(clock: &str) -> &str {
    clock.split('.').next().unwrap_or(clock)
}

impl Logs {
    pub fn commands_csv(&self, day: &str) -> io::Result<Vec<u8>> {
        let heading = [
            "log-col-day",
            "log-col-time",
            "log-col-source",
            "log-col-what",
            "log-col-result",
            "log-col-detail",
            "log-col-request",
            "log-col-took",
        ];
        let rows = self.all_commands(day)?;
        let rows = rows.iter().map(command_cells);
        let rows = std::iter::once(heading.map(t).to_vec()).chain(rows);
        Ok(table(CsvSeparator::Semicolon, rows))
    }

    pub fn air_csv(&self, day: &str) -> io::Result<Vec<u8>> {
        let heading = [
            "log-col-day",
            "log-col-from",
            "log-col-to",
            "log-col-length",
            "log-col-slot",
            "log-col-number",
            "log-col-input",
            "log-col-item",
            "log-col-note",
        ];
        let rows = self.air(day)?;
        let rows = std::iter::once(heading.map(t).to_vec()).chain(rows.iter().map(air_cells));
        Ok(table(CsvSeparator::Semicolon, rows))
    }
}

fn command_cells(row: &LogRow) -> Vec<String> {
    let (day, clock) = split(&row.at);
    let source = row.entry.source().map(|source| t(source.label()));
    let mut cells = vec![day, clock, source.unwrap_or_default()];
    let empty = String::new;
    cells.extend(match &row.entry {
        Entry::Command {
            source: _,
            function,
            item,
            request,
            outcome,
            detail,
            took_ms,
        } => {
            let outcome = serde_json::to_value(outcome).unwrap_or_default();
            let outcome = outcome.as_str().unwrap_or_default();
            [
                command_label(function, item),
                t(&format!("log-outcome-{outcome}")),
                detail.clone(),
                request.clone(),
                took_ms.to_string(),
            ]
        }
        entry => [event_label(entry), empty(), empty(), empty(), empty()],
    });
    cells
}

/// Cùng quy tắc với `logLabel` của giao diện.
fn command_label(function: &str, item: &str) -> String {
    match (function, item) {
        ("", item) => item.to_owned(),
        (function, "") => function_label(function),
        (function, item) => format!("{}: {item}", function_label(function)),
    }
}

fn event_label(entry: &Entry) -> String {
    let id = match entry {
        Entry::Cue { number, name } => {
            return format!("{} {number}: {name}", t("log-event-cue"));
        }
        Entry::Alarm { note: Some(note) } => {
            let note = serde_json::to_value(note).unwrap_or_default();
            let reason = t(&format!("alarm-{}", note.as_str().unwrap_or_default()));
            return format!("{}. {reason}", t("alarm-failed"));
        }
        Entry::Alarm { note: None } => "log-event-alarm",
        Entry::Opened => "log-event-opened",
        Entry::Go { .. } => "log-event-go",
        Entry::Pause { .. } => "log-event-pause",
        Entry::Resume { .. } => "log-event-resume",
        Entry::Stop { .. } => "log-event-stop",
        Entry::End => "log-event-end",
        Entry::Command { .. } | Entry::Air { .. } => return String::new(),
    };
    t(id)
}

fn air_cells(row: &AirRow) -> Vec<String> {
    let (day, from) = split(&row.from);
    let to = row.to.as_deref().map(split).map(|(end, clock)| {
        let clock = seconds(&clock).to_owned();
        match end == day {
            true => clock,
            false => format!("{clock} {}", t("next-day")),
        }
    });
    let number = match row.number {
        0 => String::new(),
        number => number.to_string(),
    };
    vec![
        day,
        seconds(&from).to_owned(),
        to.unwrap_or_default(),
        // Luôn đủ giờ:phút:giây, vì Excel đọc `03:05` là 3 giờ 5 phút.
        row.ms
            .map(|ms| domain::format_clock((ms / 1000) as u32))
            .unwrap_or_default(),
        match row.slot {
            0 => t("tally-program"),
            9 => t("log-slot-ftb"),
            channel => export::numbered("cue-overlay", u32::from(channel)),
        },
        number,
        row.title.clone(),
        row.item.clone(),
        match row.end {
            AirEnd::Ended => String::new(),
            AirEnd::OnAir => t("log-end-onAir"),
            AirEnd::NextDay => t("log-end-nextDay"),
            AirEnd::Lost => t("log-end-lost"),
        },
    ]
}
