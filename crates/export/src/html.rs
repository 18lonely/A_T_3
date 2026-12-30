use std::{collections::HashMap, fmt::Write};

use base64::{Engine, prelude::BASE64_STANDARD};
use domain::{AfterCue, Cue, CueColor, CueTiming, ItemBody, Plan, format_length};
use thumbs::Thumbs;

use crate::text::{after_label, clock, facts, item_label, name_column, overlay_labels, t};

const STYLE: &str = include_str!("print.css");
/// Logo chữ cho nền trắng, cùng file với giao diện.
const BRAND: &[u8] = include_bytes!("../../../ui/src/shared/brand/brand-light.png");
/// Ba phần của Roboto đủ cho tiếng Việt, khoảng 100 KB.
const FONTS: [(&[u8], &str); 3] = [
    (
        include_bytes!("../assets/roboto-latin-ext-wght-normal.woff2"),
        "U+100-130, U+132-151, U+154-17F, U+18F, U+192, U+1A0-1A1, U+1AF-1B0, U+218-21B, U+20AB, U+2020, U+2113",
    ),
    (
        include_bytes!("../assets/roboto-vietnamese-wght-normal.woff2"),
        "U+102-103, U+110-111, U+128-129, U+168-169, U+1A0-1A1, U+1AF-1B0, U+300-301, U+303, U+309, U+323, U+1EA0-1EF9, U+20AB",
    ),
    (
        include_bytes!("../assets/roboto-latin-wght-normal.woff2"),
        "U+0-FF, U+131, U+152-153, U+2C6, U+2DA, U+2DC, U+2013-2014, U+2018-201E, U+2022, U+2026, U+2032-2033, U+2212",
    ),
];

/// Mã chuỗi của tên cột và cách lấy nội dung.
type ExtraColumn = (&'static str, fn(&Cue) -> &str);

/// Một file HTML tự đủ: không tải gì từ mạng, không có mã chạy.
///
/// `thumbs` là ảnh sẽ kèm vào, để trống nếu không cần.
pub fn html(plan: &Plan, thumbs: &Thumbs) -> String {
    let mut out = String::with_capacity(256 * 1024);
    let title = esc(&plan.name);
    out += "<!doctype html>\n<html lang=\"vi\">\n<meta charset=\"utf-8\">\n";
    out += "<meta name=\"viewport\" content=\"width=device-width\">\n";
    // Dù kế hoạch có gì bên trong, trình duyệt cũng không tải hay chạy thêm.
    out += "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:\">\n";
    let _ = writeln!(out, "<title>{title}</title>\n<style>");
    for (font, range) in FONTS {
        let _ = writeln!(
            out,
            "@font-face {{ font-family: Roboto; font-weight: 100 900; src: url(data:font/woff2;base64,{}) format(\"woff2\"); unicode-range: {range}; }}",
            BASE64_STANDARD.encode(font)
        );
    }
    out += STYLE;
    // Mỗi ảnh chỉ nằm trong file một lần dù nhiều lệnh dùng chung.
    let mut pictures = HashMap::new();
    for key in plan.input_keys() {
        if let Some(thumb) = thumbs.get(key)
            && !pictures.contains_key(key)
        {
            let index = pictures.len();
            pictures.insert(key, index);
            let _ = writeln!(
                out,
                ".p{index} {{ background-image: url(data:image/jpeg;base64,{}); }}",
                BASE64_STANDARD.encode(thumb)
            );
        }
    }
    out += "</style>\n<header>\n";
    if let Some(logo) = &plan.info.logo_svg {
        // Đặt trong <img> thì mã nhúng trong SVG không chạy được.
        let _ = writeln!(
            out,
            "<img class=\"logo\" alt=\"\" src=\"data:image/svg+xml;base64,{}\">",
            BASE64_STANDARD.encode(logo)
        );
    }
    let _ = writeln!(out, "<h1>{title}</h1>\n</header>");

    out += "<dl class=\"facts\">";
    for (label, value) in facts(plan) {
        let _ = write!(
            out,
            "<div><dt>{}</dt><dd>{}</dd></div>",
            esc(&label),
            esc(&value)
        );
    }
    out += "</dl>\n";

    let info = &plan.info;
    if !info.schedule.is_empty() || !info.contacts.is_empty() {
        out += "<div class=\"aside\">\n";
        if !info.schedule.is_empty() {
            let _ = write!(out, "<section><h2>{}</h2><ul>", t("info-schedule"));
            for line in &info.schedule {
                let _ = write!(out, "<li>{}</li>", esc(line));
            }
            out += "</ul></section>\n";
        }
        if !info.contacts.is_empty() {
            let _ = write!(
                out,
                "<section><h2>{}</h2><div class=\"contacts\">",
                t("info-contacts")
            );
            for contact in &info.contacts {
                let _ = write!(out, "<div><b>{}</b>", esc(&contact.name));
                for field in contact.fields.iter().filter(|f| !f.value.is_empty()) {
                    let _ = write!(out, "<br>{}: {}", esc(&field.label), esc(&field.value));
                }
                out += "</div>";
            }
            out += "</div></section>\n";
        }
        out += "</div>\n";
    }

    // Cột không cue nào dùng tới thì bỏ, để trang in đỡ chật.
    let extra: Vec<ExtraColumn> = [
        ("plan-col-location", (|c| &c.location) as fn(&Cue) -> &str),
        ("plan-col-media", |c| &c.media),
        ("plan-col-recording", |c| &c.recording),
    ]
    .into_iter()
    .filter(|(_, get)| plan.cues.iter().any(|c| !get(c).is_empty()))
    .collect();

    let _ = write!(
        out,
        "<table>\n<thead><tr><th class=\"n\">{}</th><th>{}</th><th class=\"n\">{}</th><th>{}</th>",
        t("plan-col-position"),
        t("plan-col-start"),
        t("plan-col-length"),
        esc(&name_column(plan)),
    );
    for (id, _) in &extra {
        let _ = write!(out, "<th>{}</th>", t(id));
    }
    let _ = writeln!(
        out,
        "<th>{}</th></tr></thead>\n<tbody>",
        t("plan-col-notes")
    );
    for (index, (cue, timing)) in plan.cues.iter().zip(plan.timing()).enumerate() {
        write_cue(&mut out, plan, index + 1, cue, &timing, &extra, &pictures);
    }
    let _ = writeln!(
        out,
        "</tbody>\n</table>\n<footer><img alt=\"RecMedia\" src=\"data:image/png;base64,{}\">{}</footer>\n</html>",
        BASE64_STANDARD.encode(BRAND),
        t("export-printed")
    );
    out
}

fn write_cue(
    out: &mut String,
    plan: &Plan,
    position: usize,
    cue: &Cue,
    timing: &CueTiming,
    extra: &[ExtraColumn],
    pictures: &HashMap<&str, usize>,
) {
    let color = cue.color.map_or("transparent", hex);
    let _ = write!(
        out,
        "<tr style=\"--cue:{color}\"><td class=\"n pos\">{position}</td><td class=\"time\">{}<small>{}</small></td><td class=\"n\">{}</td><td class=\"what\"><b>{}</b>",
        clock(timing.start),
        clock(timing.end),
        format_length(cue.length),
        esc(&cue.name),
    );
    if !cue.segment.is_empty() {
        let _ = write!(out, "<p>{}</p>", esc(&cue.segment));
    }
    let overlays = overlay_labels(plan, cue);
    if !cue.items.is_empty() || !overlays.is_empty() {
        out.push_str("<div class=\"items\">");
        for label in overlays {
            let _ = write!(out, "<span class=\"command\">{}</span>", esc(&label));
        }
        for item in &cue.items {
            let class = match &item.body {
                ItemBody::LineBreak => {
                    out.push_str("<hr>");
                    continue;
                }
                ItemBody::Text | ItemBody::Vmix { as_text: true, .. } => "text",
                _ => "command",
            };
            let picture = match &item.body {
                ItemBody::Vmix {
                    input: Some(input),
                    as_text: false,
                    ..
                } => pictures.get(input.key.as_str()),
                _ => None,
            };
            let _ = write!(out, "<span class=\"{class}\">");
            if let Some(index) = picture {
                let _ = write!(out, "<i class=\"picture p{index}\"></i>");
            }
            let _ = write!(out, "{}</span>", esc(&item_label(item)));
        }
        out.push_str("</div>");
    }
    out.push_str("</td>");
    for (_, get) in extra {
        let _ = write!(out, "<td>{}</td>", esc(get(cue)));
    }
    let _ = write!(out, "<td>{}", esc(&cue.notes));
    if !cue.technical_notes.is_empty() {
        let _ = write!(
            out,
            "<p><i>{}:</i> {}</p>",
            t("plan-col-technicalNotes"),
            esc(&cue.technical_notes)
        );
    }
    out.push_str("</td></tr>\n");
    if cue.after != AfterCue::Continue {
        let _ = writeln!(
            out,
            "<tr class=\"after\"><td colspan=\"{}\">{}</td></tr>",
            5 + extra.len(),
            after_label(cue.after)
        );
    }
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "<br>")
}

/// Cùng bảng màu với giao diện (`--cue-*` trong tokens.css).
fn hex(color: CueColor) -> &'static str {
    match color {
        CueColor::Blue => "#3b82f6",
        CueColor::Cyan => "#06b6d4",
        CueColor::Turquoise => "#14b8a6",
        CueColor::Green => "#22a35a",
        CueColor::Lime => "#84cc16",
        CueColor::Yellow => "#eab308",
        CueColor::Amber => "#d97706",
        CueColor::Orange => "#f97316",
        CueColor::Red => "#e5484d",
        CueColor::Pink => "#ec4899",
        CueColor::Violet => "#a855f7",
        CueColor::Indigo => "#6366f1",
        CueColor::GrayLight => "#b6bfca",
        CueColor::Gray => "#7f8a99",
        CueColor::GrayDark => "#4b5563",
        CueColor::Contrast => "#17181b",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{CueItem, CueOverlay, InputRef, PlanEdit};

    #[test]
    fn one_file_without_network_or_scripts() {
        let mut plan = Plan::new("Đêm nhạc <2026> & bạn");
        plan.info.logo_svg = Some("<svg onload=\"alert(1)\"/>".into());
        plan.info.name_column = "Đồ họa".into();
        let input = InputRef {
            title: "Bảng tên".into(),
            ..Default::default()
        };
        let cue = Cue {
            name: "<script>alert(1)</script>".into(),
            length: 90,
            after: AfterCue::WaitGo,
            location: "Sân khấu A".into(),
            overlays: vec![CueOverlay {
                channel: 4,
                input: Some(input.clone()),
            }],
            items: vec![
                CueItem::new("", ItemBody::vmix("OverlayInput2In", Some(input.clone()))),
                CueItem::new("", ItemBody::vmix("Stinger3", Some(input))),
                CueItem::new("", ItemBody::vmix("HàmLạ", None)),
                CueItem::new(
                    "",
                    ItemBody::vmix(
                        "Cut",
                        Some(InputRef {
                            number: 3,
                            ..Default::default()
                        }),
                    ),
                ),
            ],
            ..Default::default()
        };
        plan = plan.apply(PlanEdit::InsertCue { at: 0, cue }).unwrap();
        let page = html(&plan, &Thumbs::new());
        for expected in [
            "Đêm nhạc &lt;2026&gt; &amp; bạn",
            "&lt;script&gt;",
            ">Overlay 4: Bảng tên<",
            "Bật Overlay 2: Bảng tên",
            "Stinger 3: Bảng tên",
            ">HàmLạ<",
            "Cut: Input 3",
            "<th>Đồ họa</th>",
            "Sân khấu A",
            "Chờ GO",
        ] {
            assert!(page.contains(expected), "{expected}");
        }
        for banned in ["<script", "http:", "https:", "onload", "Ghi hình"] {
            assert!(!page.contains(banned), "{banned}");
        }
        assert!(page.len() < 400_000);
    }
}
