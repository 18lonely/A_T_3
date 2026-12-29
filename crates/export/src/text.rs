use domain::{AfterCue, Cue, CueItem, InputRef, ItemBody, Plan};
use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use std::sync::LazyLock;

/// Cùng file chuỗi với giao diện, để hai nơi luôn dùng chung thuật ngữ.
static STRINGS: LazyLock<FluentBundle<FluentResource>> = LazyLock::new(|| {
    let source = include_str!("../../../ui/src/shared/vi.ftl").replace("\r\n", "\n");
    let mut bundle = FluentBundle::new_concurrent(vec!["vi-VN".parse().expect("mã ngôn ngữ")]);
    bundle.set_use_isolating(false);
    // Chuỗi trùng hoặc hỏng bị bỏ qua ở đây, kiểm thử của giao diện sẽ báo.
    let resource = FluentResource::try_new(source).unwrap_or_else(|(resource, _)| resource);
    bundle.add_resource_overriding(resource);
    bundle
});

pub fn t(id: &str) -> String {
    lookup(id, None).unwrap_or_else(|| id.to_owned())
}

/// Chuỗi có tham số.
pub fn with(id: &str, args: &[(&str, &str)]) -> String {
    format(id, args).unwrap_or_else(|| id.to_owned())
}

/// Chuỗi chỉ có tham số `number`.
pub fn numbered(id: &str, number: u32) -> String {
    with(id, &[("number", &number.to_string())])
}

fn lookup(id: &str, number: Option<&str>) -> Option<String> {
    match number {
        Some(number) => format(id, &[("number", number)]),
        None => format(id, &[]),
    }
}

fn format(id: &str, values: &[(&str, &str)]) -> Option<String> {
    let pattern = STRINGS.get_message(id)?.value()?;
    let mut args = FluentArgs::new();
    for (name, value) in values {
        args.set(*name, (*value).to_owned());
    }
    Some(
        STRINGS
            .format_pattern(pattern, Some(&args), &mut Vec::new())
            .into_owned(),
    )
}

/// Hàm lạ từ file cũ hiện đúng tên gốc.
pub fn function_label(name: &str) -> String {
    let numbered = |prefix: &str, id: &str| {
        let rest = name.strip_prefix(prefix)?;
        let number = rest.get(..1).filter(|n| n.as_bytes()[0].is_ascii_digit())?;
        lookup(&format!("fn-{id}{}", &rest[1..]), Some(number))
    };
    let camera = || {
        let (channel, number) = name.strip_prefix("Replay")?.split_once("Camera")?;
        let known = matches!(channel, "" | "A" | "B" | "C" | "D");
        (known && number.parse::<u8>().is_ok()).then(|| lookup("fn-ReplayCamera", Some(number)))?
    };
    numbered("OverlayInput", "Overlay")
        .or_else(camera)
        .or_else(|| numbered("Stinger", "Stinger"))
        .or_else(|| lookup(&format!("fn-{name}"), None))
        .unwrap_or_else(|| name.to_owned())
}

fn input_label(input: &InputRef) -> String {
    if input.title.is_empty() && input.number > 0 {
        lookup("input-number", Some(&input.number.to_string())).unwrap_or_default()
    } else {
        input.title.clone()
    }
}

/// Các overlay riêng của cue, ví dụ `Overlay 2: Bảng tên`.
pub fn overlay_labels(plan: &Plan, cue: &Cue) -> Vec<String> {
    let labels = cue.overlays.iter().map(|overlay| {
        let assigned = || Some(&plan.overlays.get(overlay.channel)?.input);
        let input = overlay.input.as_ref().or_else(assigned);
        let channel = lookup("cue-overlay", Some(&overlay.channel.to_string()));
        let parts = [channel, input.map(input_label)].into_iter().flatten();
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        parts.join(": ")
    });
    labels.collect()
}

/// Chữ trên nút lệnh. Cùng quy tắc với `itemLabel` của giao diện.
pub fn item_label(item: &CueItem) -> String {
    match &item.body {
        ItemBody::Vmix {
            function, input, ..
        } => {
            let function = function_label(function);
            let target = match input {
                _ if !item.label.is_empty() => item.label.clone(),
                Some(input) if !input.title.is_empty() => input.title.clone(),
                Some(input) => {
                    lookup("input-number", Some(&input.number.to_string())).unwrap_or_default()
                }
                None => String::new(),
            };
            if target.is_empty() {
                function
            } else {
                format!("{function}: {target}")
            }
        }
        ItemBody::Http { url, .. } => {
            let target = if item.label.is_empty() {
                url
            } else {
                &item.label
            };
            format!("{}: {target}", t("fn-http"))
        }
        ItemBody::Text => item.label.clone(),
        ItemBody::LineBreak => String::new(),
    }
}

pub fn after_label(after: AfterCue) -> String {
    t(match after {
        AfterCue::Continue => "after-continue",
        AfterCue::WaitGo => "after-waitGo",
        AfterCue::LoopUntilGo => "after-loopUntilGo",
    })
}

pub fn name_column(plan: &Plan) -> String {
    match plan.info.name_column.as_str() {
        "" => t("plan-col-name"),
        custom => custom.to_owned(),
    }
}

/// `2026-12-28` thành `28/12/2026`.
pub fn date(iso: &str) -> String {
    match iso.split('-').collect::<Vec<_>>()[..] {
        [y, m, d] => format!("{d}/{m}/{y}"),
        _ => iso.to_owned(),
    }
}

/// Giờ quá nửa đêm có dấu `+1` (BR-04).
pub fn clock(seconds: u32) -> String {
    let clock = domain::format_clock(seconds);
    if seconds >= 86_400 {
        format!("{clock} {}", t("next-day"))
    } else {
        clock
    }
}

/// Các dòng thông tin chung có nội dung.
pub fn facts(plan: &Plan) -> Vec<(String, String)> {
    let info = &plan.info;
    let fixed = [
        ("info-show", info.show.clone()),
        ("info-productionNo", info.production_no.clone()),
        ("info-version", info.version.clone()),
        ("info-date", date(&info.date)),
        ("info-start", domain::format_clock(info.start)),
        (
            "info-end",
            info.end.map(domain::format_clock).unwrap_or_default(),
        ),
        ("info-total", domain::format_length(plan.total())),
    ];
    let fixed = fixed.into_iter().map(|(id, value)| (t(id), value));
    let custom = info
        .custom_fields
        .iter()
        .map(|f| (f.label.clone(), f.value.clone()));
    fixed
        .chain(custom)
        .filter(|(_, value)| !value.is_empty())
        .collect()
}
