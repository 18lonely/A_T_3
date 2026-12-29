//! Gói OSC 1.0, theo *The Open Sound Control 1.0 Specification* (opensoundcontrol.stanford.edu).

/// Chữ kết thúc bằng 0 và lấp cho tròn bốn byte.
fn text(packet: &mut Vec<u8>, text: &str) {
    packet.extend(text.bytes().filter(|b| *b != 0));
    packet.push(0);
    while !packet.len().is_multiple_of(4) {
        packet.push(0);
    }
}

/// `line` dạng `/địa/chỉ giá_trị giá_trị…`. Số nguyên thành `i`, số có dấu chấm thành `f`, còn lại
/// là `s`. Chữ có dấu cách thì đặt trong ngoặc kép. `None` nếu địa chỉ không bắt đầu bằng `/`.
pub fn packet(line: &str) -> Option<Vec<u8>> {
    let mut words = words(line).into_iter();
    let (address, _) = words.next().filter(|(word, _)| {
        word.starts_with('/')
            && word
                .chars()
                .all(|c| c.is_ascii_graphic() && !"#*,?[]{}".contains(c))
    })?;
    let mut tags = String::from(",");
    let mut values = Vec::new();
    for (word, quoted) in words {
        if let (false, Ok(number)) = (quoted, word.parse::<i32>()) {
            tags.push('i');
            values.extend(number.to_be_bytes());
        } else if let (false, true, Ok(number)) = (quoted, word.contains('.'), word.parse::<f32>())
        {
            tags.push('f');
            values.extend(number.to_be_bytes());
        } else {
            tags.push('s');
            text(&mut values, &word);
        }
    }
    let mut packet = Vec::new();
    text(&mut packet, &address);
    text(&mut packet, &tags);
    packet.extend(values);
    Some(packet)
}

/// Tách theo dấu cách. Vế thứ hai là từ đó nằm trong ngoặc kép.
fn words(line: &str) -> Vec<(String, bool)> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        let quoted = rest.strip_prefix('"');
        let (word, after) = match quoted {
            Some(inner) => inner.split_once('"').unwrap_or((inner, "")),
            None => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        words.push((word.to_owned(), quoted.is_some()));
        rest = after.trim_start();
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hai ví dụ trong đặc tả OSC 1.0.
    #[test]
    fn matches_the_examples_in_the_specification() {
        let one = packet("/oscillator/4/frequency 440.0").unwrap();
        let mut wanted = b"/oscillator/4/frequency\0,f\0\0".to_vec();
        wanted.extend([0x43, 0xdc, 0, 0]);
        assert_eq!(one, wanted);
        let two = packet("/foo 1000 -1 hello 1.234 5.678").unwrap();
        let mut wanted = b"/foo\0\0\0\0,iisff\0\0".to_vec();
        wanted.extend([0, 0, 3, 0xe8, 0xff, 0xff, 0xff, 0xff]);
        wanted.extend(b"hello\0\0\0");
        wanted.extend([0x3f, 0x9d, 0xf3, 0xb6, 0x40, 0xb5, 0xb2, 0x2d]);
        assert_eq!(two, wanted);
    }

    #[test]
    fn quotes_keep_spaces_and_text() {
        let made = packet("/a \"Cam 1\" \"7\"").unwrap();
        assert_eq!(made, b"/a\0\0,ss\0Cam 1\0\0\x007\0\0\0");
        assert_eq!(packet("/a").unwrap(), b"/a\0\0,\0\0\0");
        for bad in ["", "a 1", "/a*b 1", "\"x\" 1"] {
            assert_eq!(packet(bad), None, "{bad}");
        }
    }
}
