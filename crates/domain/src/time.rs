//! Đọc và viết thời lượng, giờ. Đơn vị là giây.

const MAX_LENGTH: u32 = 99 * 3600 + 59 * 60 + 59;

/// Nhận `HH:MM:SS`, `MM:SS`, `MM'SS` và số trần. Số trần là phút (BR-02).
pub fn parse_length(text: &str) -> Option<u32> {
    let text = text.trim().replace(['\'', '’', '′'], ":");
    let text = text.trim_end_matches(['"', '”', '″', ':']);
    let numbers: Vec<u32> = text
        .split(':')
        .map(|part| part.trim().parse().ok())
        .collect::<Option<_>>()?;
    let seconds = match numbers[..] {
        [minutes] => minutes.checked_mul(60)?,
        [minutes, seconds] if seconds < 60 => minutes.checked_mul(60)?.checked_add(seconds)?,
        [hours, minutes, seconds] if minutes < 60 && seconds < 60 => hours
            .checked_mul(3600)?
            .checked_add(minutes * 60 + seconds)?,
        _ => return None,
    };
    (seconds <= MAX_LENGTH).then_some(seconds)
}

/// Giờ trong ngày, `HH:MM` hoặc `HH:MM:SS`.
pub fn parse_clock(text: &str) -> Option<u32> {
    let numbers: Vec<u32> = text
        .trim()
        .split(':')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    match numbers[..] {
        [h, m] if h < 24 && m < 60 => Some(h * 3600 + m * 60),
        [h, m, s] if h < 24 && m < 60 && s < 60 => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

/// 185 → `03:05`, 3661 → `01:01:01`.
pub fn format_length(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Giờ hiển thị, quay về 00:00 sau nửa đêm (BR-04).
pub fn format_clock(seconds: u32) -> String {
    let s = seconds % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_accepted_form() {
        for (text, seconds) in [
            ("15", 900),
            ("05:00", 300),
            ("5:07", 307),
            ("15'30", 930),
            ("15'00\"", 900),
            ("90:00", 5400),
            ("1:02:03", 3723),
            (" 00:00 ", 0),
        ] {
            assert_eq!(parse_length(text), Some(seconds), "{text}");
        }
        for text in [
            "",
            "abc",
            "1:60",
            "1:2:3:4",
            "-5",
            "1:60:00",
            "100:00:00",
            "99999999999",
        ] {
            assert_eq!(parse_length(text), None, "{text}");
        }
    }

    #[test]
    fn formats_round_trip_and_wrap_at_midnight() {
        for seconds in [0, 59, 300, 3599, 3600, 86_399] {
            assert_eq!(parse_length(&format_length(seconds)), Some(seconds));
        }
        assert_eq!(format_clock(86_400 + 600), "00:10:00");
        assert_eq!(parse_clock("23:50"), Some(85_800));
        assert_eq!(parse_clock("24:00"), None);
    }
}
