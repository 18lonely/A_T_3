//! Che XML trạng thái vMix để gửi đi nhờ xem lỗi: giữ nguyên cấu trúc và mọi con số, bỏ tên input,
//! đường dẫn file và chữ trong title. Mặc định là che, chỉ thứ nhận ra được mới giữ lại, nên thẻ lạ
//! của bản vMix mới không làm lộ nội dung.

use roxmltree::Node;

use crate::{
    VmixError,
    xml::{clean, document},
};

/// Thuộc tính chỉ mang giá trị do vMix đặt, không do người dùng gõ.
const PLAIN: [&str; 6] = ["type", "state", "audiobusses", "effect", "source", "mix"];
/// Thẻ có nội dung do người dùng đặt. Che cả khi nội dung chỉ là số, vì có thể là số điện thoại.
const PRIVATE: [&str; 5] = ["input", "item", "text", "image", "color"];

/// XML cùng cấu trúc, đọc lại được bằng [`crate::parse_state`].
pub fn redact_state(xml: &str) -> Result<String, VmixError> {
    let clean = clean(xml);
    let doc = document(&clean)?;
    let mut out = String::with_capacity(clean.len());
    write(doc.root_element(), &mut out);
    out.push('\n');
    Ok(out)
}

fn write(node: Node, out: &mut String) {
    let tag = node.tag_name().name();
    out.push('<');
    out.push_str(tag);
    for attribute in node.attributes() {
        let (name, value) = (attribute.name(), attribute.value());
        let kept = match name {
            "title" | "shortTitle" => title(node),
            // Tên trường của title, ví dụ `Headline.Text`. Cần để đối chiếu, không phải nội dung.
            "name" if matches!(tag, "text" | "image" | "color") => value.to_owned(),
            name if PLAIN.contains(&name) && is_word(value) => value.to_owned(),
            _ => hide_unless_plain(value),
        };
        out.push_str(&format!(" {name}=\"{}\"", escape(&kept)));
    }
    if !node.has_children() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in node.children() {
        if child.is_element() {
            write(child, out);
        } else if let Some(text) = child.text() {
            out.push_str(&escape(&content(node, tag, text)));
        }
    }
    out.push_str(&format!("</{tag}>"));
}

fn content(node: Node, tag: &str, text: &str) -> String {
    if text.trim().is_empty() || matches!(tag, "version" | "edition") {
        return text.to_owned();
    }
    // vMix ghi lại tiêu đề input ở phần chữ của thẻ `<input>`.
    if tag == "input" && node.attribute("title") == Some(text.trim()) {
        return title(node);
    }
    // Mã màu của title cần để đối chiếu, và không nói gì về nội dung.
    if tag == "color" && is_color(text) {
        return text.to_owned();
    }
    match PRIVATE.contains(&tag) {
        true => hide(text),
        false => hide_unless_plain(text),
    }
}

fn title(node: Node) -> String {
    format!("Input {}", node.attribute("number").unwrap_or("?"))
}

/// `#RRGGBB` hoặc `#AARRGGBB`.
fn is_color(value: &str) -> bool {
    value
        .trim()
        .strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Một từ không dấu, như `VideoList` hay `MAB`.
fn is_word(value: &str) -> bool {
    value.len() <= 24 && value.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn hide_unless_plain(value: &str) -> String {
    match is_plain(value) {
        true => value.to_owned(),
        false => hide(value),
    }
}

/// Số, mã giờ, đúng sai và mã input. Địa chỉ IP thì không.
pub fn is_plain(value: &str) -> bool {
    let value = value.trim();
    let number = value.len() <= 32
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+' | ':' | 'E' | 'e'))
        && value.matches('.').count() < 3;
    let guid = value.len() == 36
        && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && value.matches('-').count() == 4;
    number || guid || matches!(value, "True" | "False" | "true" | "false")
}

/// Giữ độ dài và đuôi file, đủ để biết vMix ghi gì ở đó.
fn hide(value: &str) -> String {
    let value = value.trim();
    let extension = value.rsplit_once('.').map(|(_, end)| end).filter(|end| {
        (2..=4).contains(&end.len()) && end.chars().all(|c| c.is_ascii_alphanumeric())
    });
    let hidden = format!("[che {} ký tự]", value.chars().count());
    match extension {
        Some(extension) => format!("{hidden}.{extension}"),
        None => hidden,
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_state;

    const SHOW: &str = r#"<vmix><version>29.0.0.48</version><edition>4K</edition>
        <preset>C:\Users\Lan\Show mật.vmix</preset><inputs>
        <input key="5e1f0000-0000-4000-8000-000000000001" number="1" type="Capture" title="Cam Lan &amp; Hoa" shortTitle="Cam Lan" state="Running" volume="6,25" audiobusses="M,A">Cam Lan &amp; Hoa</input>
        <input key="5e1f0000-0000-4000-8000-000000000002" number="2" type="VideoList" title="0912345678" selectedIndex="1" camera="rtsp://admin:pw@10.0.0.5/1" ip="10.0.0.5"><list><item selected="true">D:\Khách hàng\quảng cáo.mp4</item></list></input>
        <input key="5e1f0000-0000-4000-8000-000000000003" number="3" type="GT" title="Bảng tên"><text index="0" name="Headline.Text">0987654321</text><image index="1" name="Logo.Source">D:\logo.png</image><color index="2" name="Nen.Fill.Color">#FF2563EB</color></input>
        </inputs><overlays><overlay number="1">3</overlay></overlays><preview>2</preview><active>1</active>
        <dynamic><input1>Phòng họp kín</input1></dynamic><recording duration="75">True</recording></vmix>"#;

    #[test]
    fn hides_names_paths_and_words_but_keeps_the_structure() {
        let hidden = redact_state(SHOW).unwrap();
        for secret in [
            "Lan",
            "Hoa",
            "0912345678",
            "0987654321",
            "Khách",
            "quảng",
            "Bảng tên",
            "logo.png",
            "admin",
            "10.0.0.5",
            "Phòng",
            "mật",
            "Users",
        ] {
            assert!(!hidden.contains(secret), "{secret} còn trong {hidden}");
        }
        for kept in [
            "29.0.0.48",
            "type=\"VideoList\"",
            "volume=\"6,25\"",
            "title=\"Input 2\"",
            "ký tự].mp4",
            "name=\"Headline.Text\"",
            "duration=\"75\"",
            "#FF2563EB",
        ] {
            assert!(hidden.contains(kept), "thiếu {kept} trong {hidden}");
        }

        let (before, after) = (parse_state(SHOW).unwrap(), parse_state(&hidden).unwrap());
        assert_eq!(
            (before.program, before.preview),
            (after.program, after.preview)
        );
        assert_eq!(before.recording, after.recording);
        for (old, new) in before.inputs.iter().zip(&after.inputs) {
            assert_eq!(
                (
                    &old.key,
                    old.number,
                    &old.kind,
                    old.volume,
                    old.tally,
                    &old.overlays
                ),
                (
                    &new.key,
                    new.number,
                    &new.kind,
                    new.volume,
                    new.tally,
                    &new.overlays
                ),
            );
            assert_eq!(
                (old.items.len(), old.fields.len()),
                (new.items.len(), new.fields.len())
            );
        }
        assert_eq!(after.inputs.len(), 3);
    }

    #[test]
    fn refuses_what_is_not_vmix() {
        assert!(redact_state("<html/>").is_err());
        assert!(redact_state("không phải xml").is_err());
    }
}
