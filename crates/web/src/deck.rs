//! Ảnh nút trực tiếp cho Stream Deck (FR-76): `/api/plan/img/{tên}.png`, 144×144.

use app_core::{Player, State as PlayState, Switch};
use axum::{
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use export::{Face, Glyph, Tone, draw, t};
use serde::Deserialize;

use crate::{
    Hub, PlanStatus,
    api::{Caller, Server},
};

/// Mặc định của FR-76.
const WARN: u8 = 10;

#[derive(Deserialize)]
pub(crate) struct Wish {
    /// Còn chừng này giây thì đổi đỏ, 5–60.
    warn: Option<u8>,
}

pub(crate) async fn picture(
    caller: Caller,
    State(server): State<Server>,
    Path(name): Path<String>,
    Query(wish): Query<Wish>,
) -> Response {
    let warn = wish.warn.unwrap_or(WARN).clamp(5, 60);
    let face = name
        .strip_suffix(".png")
        .and_then(|name| face(name, &caller.player, &server.hub, warn));
    match face {
        Some(face) => {
            let kind = [(header::CONTENT_TYPE, "image/png")];
            (kind, draw(&face).to_vec()).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn face(name: &str, player: &Player, hub: &Hub, warn: u8) -> Option<Face> {
    let caption = |id: &str| t(id).to_uppercase();
    if let Some(channel) = name.strip_prefix("ovl") {
        let channel = channel.parse().ok().filter(|n| (1..=8).contains(n))?;
        return Some(overlay(channel, player, hub));
    }
    if let Some(id) = name.strip_prefix("extra-") {
        let (extra, on) = player.extra_overlay(id)?;
        let tone = if on { Tone::Live } else { Tone::Plain };
        let face = Face::text(&extra.input.title).tone(tone);
        return Some(face.caption(format!("OVL {}", extra.channel)));
    }
    let lit = |label: &str, switch| {
        Face::text(label).tone(match player.is_on(switch) {
            true => Tone::Live,
            false => Tone::Plain,
        })
    };
    let status = || PlanStatus::read(player);
    Some(match name {
        "go" => {
            let status = status();
            let face = Face::text("GO").glyph(Glyph::Go);
            match (
                status.name.is_some() && !status.cues.is_empty(),
                status.holding,
            ) {
                (false, _) => face.tone(Tone::Quiet),
                (true, true) => face.tone(Tone::Ready),
                (true, false) => face,
            }
        }
        "play" => match player.view().state {
            PlayState::Running | PlayState::Looping => {
                Face::text(t("play-pause")).glyph(Glyph::Pause)
            }
            PlayState::Paused => Face::text(t("play-resume")).glyph(Glyph::Play),
            _ => Face::text(t("play-start")).glyph(Glyph::Play),
        },
        "current" => match status() {
            PlanStatus {
                cue_name: Some(name),
                cue_pos: Some(number),
                ..
            } => Face::text(name).caption(cue_number(number)),
            _ => idle().caption(caption("deck-current")),
        },
        "next" => match status() {
            PlanStatus {
                next_name: Some(name),
                ..
            } => Face::text(name).caption(caption("deck-next")),
            _ => Face::text("—")
                .caption(caption("deck-next"))
                .tone(Tone::Quiet),
        },
        "remaining" => remaining(player, warn),
        "rec" => lit("REC", Switch::Recording),
        "stream" => lit("STREAM", Switch::Streaming { stream: None }),
        "ext" => lit("EXT", Switch::External),
        "multicorder" => lit("MULTI CORDER", Switch::MultiCorder),
        "fullscreen" => lit("FULL SCREEN", Switch::Fullscreen),
        "ftb" => lit("FTB", Switch::FadeToBlack),
        "replayrec" => lit("REPLAY REC", Switch::ReplayRecording),
        "cam" => {
            let view = hub.ptz.view();
            let mut cameras = view.cameras.iter();
            match cameras.find(|c| Some(&c.id) == view.active.as_ref()) {
                Some(camera) => Face::text(&camera.name).caption("CAMERA"),
                None => Face::text("—").caption("CAMERA").tone(Tone::Quiet),
            }
        }
        _ => return None,
    })
}

fn cue_number(number: usize) -> String {
    export::with("deck-cue", &[("number", &number.to_string())])
}

fn idle() -> Face {
    Face::text(t("deck-idle")).tone(Tone::Quiet)
}

/// Thời gian còn lại của cue. Đang chờ GO thì nói rõ, vì lúc đó không còn gì để đếm.
fn remaining(player: &Player, warn: u8) -> Face {
    let view = player.view();
    let caption = t("deck-remaining").to_uppercase();
    match (view.state, view.remaining_ms) {
        (PlayState::Holding, _) => Face::text(t("play-hold")).tone(Tone::Live),
        (PlayState::Idle, _) | (_, None) => idle().caption(caption),
        (state, Some(ms)) => {
            // Làm tròn lên như đồng hồ trong app: còn 0,4 giây vẫn là 1.
            let seconds = ms.div_ceil(1000) as u32;
            let face = Face::text(domain::format_length(seconds)).caption(caption);
            match seconds <= u32::from(warn) && state == PlayState::Running {
                true => face.tone(Tone::Live),
                false => face,
            }
        }
    }
}

fn overlay(channel: u8, player: &Player, hub: &Hub) -> Face {
    let view = hub.connection.borrow().clone();
    let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
    let live = inputs.into_iter().find(|i| i.overlays.contains(&channel));
    let plan = player.plan();
    let assigned = plan.as_ref().and_then(|p| p.overlays.get(channel));
    let caption = format!("OVL {channel}");
    match (live, assigned) {
        (Some(input), _) => Face::text(&input.title).tone(Tone::Live),
        (None, Some(row)) => Face::text(&row.input.title),
        (None, None) => Face::text("—").tone(Tone::Quiet),
    }
    .caption(caption)
}
