//! TSL UMD Protocol V3.1, theo tài liệu *TSL UMD Protocol* của TSL Products (19/09/09), mục
//! *Protocol V3.1*: 18 byte gồm địa chỉ, điều khiển và 16 ký tự. Đi trong UDP thì mỗi gói chứa
//! đúng một bản tin.

/// Độ sáng cao nhất: bit 4 và 5 cùng bật.
const FULL: u8 = 0b0011_0000;
pub const TOP_ADDRESS: u8 = 126;

/// Tally 1 (bit 0) là Program, tally 2 (bit 1) là Preview (mục 14.4 của đặc tả).
pub fn packet(address: u8, program: bool, preview: bool, label: &str) -> Vec<u8> {
    let mut packet = vec![0x80 + address.min(TOP_ADDRESS)];
    packet.push(u8::from(program) | u8::from(preview) << 1 | FULL);
    let text = ascii(label);
    // Phải gửi đủ 16 ký tự.
    packet.extend(text.bytes().chain(std::iter::repeat(b' ')).take(16));
    packet
}

/// Bỏ dấu tiếng Việt và mọi ký tự ngoài ASCII. TSL chỉ nhận ký tự từ 20h đến 7Eh.
pub fn ascii(text: &str) -> String {
    let plain = |c: char| match c {
        ' '..='~' => Some(c),
        _ => {
            let lower = c.to_lowercase().next()?;
            let groups = [
                ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
                ('d', "đ"),
                ('e', "èéẻẽẹêềếểễệ"),
                ('i', "ìíỉĩị"),
                ('o', "òóỏõọôồốổỗộơờớởỡợ"),
                ('u', "ùúủũụưừứửữự"),
                ('y', "ỳýỷỹỵ"),
                ('-', "–—·"),
            ];
            let base = groups.iter().find(|(_, all)| all.contains(lower))?.0;
            Some(match c.is_uppercase() {
                true => base.to_ascii_uppercase(),
                false => base,
            })
        }
    };
    text.chars().filter_map(plain).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_layout() {
        // Địa chỉ 5, tally 1 bật, sáng tối đa.
        let mut wanted = vec![0x85, 0x31];
        wanted.extend(b"CAM 1           ");
        assert_eq!(packet(5, true, false, "CAM 1"), wanted);
        assert_eq!(wanted.len(), 18);
        assert_eq!(packet(0, false, true, "")[..2], [0x80, 0x32]);
        assert_eq!(packet(126, true, true, "")[..2], [0xfe, 0x33]);
        assert_eq!(packet(1, false, false, "")[..2], [0x81, 0x30]);
        // Quá khoảng thì dừng ở địa chỉ cuối, không tràn sang byte khác.
        assert_eq!(packet(200, false, false, "")[0], 0xfe);
    }

    #[test]
    fn labels_are_plain_ascii() {
        let text = |label: &str| String::from_utf8(packet(1, true, false, label)[2..].to_vec());
        assert_eq!(text("Đường Phố Ơ").unwrap(), "Duong Pho O     ");
        assert_eq!(
            text("Cam 3 · Khách mời đặc biệt").unwrap(),
            "Cam 3 - Khach mo"
        );
        assert_eq!(text("日本\n").unwrap(), " ".repeat(16));
        for byte in &packet(1, true, true, "Ỷ ữ ~\u{7f}")[2..] {
            assert!((0x20..=0x7e).contains(byte), "{byte:02x}");
        }
    }
}
