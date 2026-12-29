//! Danh mục hàm vMix dùng trong trình tạo lệnh.
//! Tên hàm và tham số đối chiếu với Shortcut Function Reference của vMix 29.

use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FunctionGroup {
    Transition,
    Monitor,
    Playback,
    Overlay,
    Audio,
    Output,
    Title,
    List,
    Layer,
}

/// Loại tham số, để giao diện chọn đúng ô nhập.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ParamKind {
    /// `Duration`, mili giây, 0–10000.
    Duration,
    /// `Value`, 0–100.
    Volume,
    /// `Value` dạng `âm lượng,mili giây`.
    VolumeFade,
    /// `Value`: M, A–G.
    Bus,
    /// `Value`: số luồng từ 0, để trống là tất cả.
    Stream,
    /// `SelectedName`.
    FieldName,
    /// `Value`, chữ tự do.
    Text,
    /// `Value`, đường dẫn trên máy vMix.
    FilePath,
    /// `Value`, `#RRGGBB`.
    Color,
    /// `Value`, `HH:MM:SS`.
    Timespan,
    /// `Value`, số giây có dấu.
    Seconds,
    /// `Value`, số thứ tự từ 1.
    Index,
    /// `Value`, tên Playlist.
    PlaylistName,
    /// `Value`: All, Red… Custom16.
    Category,
    /// `Transition`: kiểu chuyển cảnh. Tham số riêng của app, không gửi cho vMix.
    Effect,
}

#[derive(Clone, Copy, Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FunctionSpec {
    #[ts(type = "string")]
    pub name: &'static str,
    pub group: FunctionGroup,
    pub needs_input: bool,
    #[ts(as = "Vec<ParamKind>")]
    pub params: &'static [ParamKind],
}

pub fn find(name: &str) -> Option<&'static FunctionSpec> {
    CATALOG.iter().find(|f| f.name == name)
}

macro_rules! catalog {
    ($($group:ident { $($name:literal $input:tt [$($param:ident)*])* })*) => {
        pub const CATALOG: &[FunctionSpec] = &[$($(FunctionSpec {
            name: $name,
            group: FunctionGroup::$group,
            needs_input: catalog!(@ $input),
            params: &[$(ParamKind::$param),*],
        }),*),*];
    };
    (@ in) => { true };
    (@ no) => { false };
}

catalog! {
    Transition {
        "Cut" in [] "CutDirect" in [] "Fade" in [Duration] "Merge" in [Duration]
        "Zoom" in [Duration] "CrossZoom" in [Duration] "CubeZoom" in [Duration]
        "Cube" in [Duration] "Fly" in [Duration] "FlyRotate" in [Duration]
        "Wipe" in [Duration] "WipeReverse" in [Duration]
        "VerticalWipe" in [Duration] "VerticalWipeReverse" in [Duration]
        "Slide" in [Duration] "SlideReverse" in [Duration]
        "VerticalSlide" in [Duration] "VerticalSlideReverse" in [Duration]
        "Stinger1" in [] "Stinger2" in [] "Stinger3" in [] "Stinger4" in []
        "Stinger5" in [] "Stinger6" in [] "Stinger7" in [] "Stinger8" in []
    }
    Monitor {
        "PreviewInput" in [] "ActiveInput" in []
    }
    Playback {
        "Play" in [] "Pause" in [] "PlayPause" in [] "Restart" in [] "QuickPlay" in []
        "LoopOn" in [] "LoopOff" in []
    }
    Overlay {
        "OverlayInput1" in [] "OverlayInput1In" in [] "OverlayInput1Out" no [] "OverlayInput1Off" no [] "OverlayInput1Zoom" no []
        "OverlayInput2" in [] "OverlayInput2In" in [] "OverlayInput2Out" no [] "OverlayInput2Off" no [] "OverlayInput2Zoom" no []
        "OverlayInput3" in [] "OverlayInput3In" in [] "OverlayInput3Out" no [] "OverlayInput3Off" no [] "OverlayInput3Zoom" no []
        "OverlayInput4" in [] "OverlayInput4In" in [] "OverlayInput4Out" no [] "OverlayInput4Off" no [] "OverlayInput4Zoom" no []
        "OverlayInput5" in [] "OverlayInput5In" in [] "OverlayInput5Out" no [] "OverlayInput5Off" no []
        "OverlayInput6" in [] "OverlayInput6In" in [] "OverlayInput6Out" no [] "OverlayInput6Off" no []
        "OverlayInput7" in [] "OverlayInput7In" in [] "OverlayInput7Out" no [] "OverlayInput7Off" no []
        "OverlayInput8" in [] "OverlayInput8In" in [] "OverlayInput8Out" no [] "OverlayInput8Off" no []
        "OverlayInputAllOff" no []
    }
    Audio {
        "AudioOn" in [] "AudioOff" in [] "SetVolume" in [Volume] "SetVolumeFade" in [VolumeFade]
        "AudioBusOn" in [Bus] "AudioBusOff" in [Bus] "Solo" in [] "SoloOff" in []
    }
    Output {
        "StartRecording" no [] "StopRecording" no []
        "StartStreaming" no [Stream] "StopStreaming" no [Stream]
        "StartExternal" no [] "StopExternal" no []
        "StartMultiCorder" no [] "StopMultiCorder" no []
        "FadeToBlack" no [] "Fullscreen" no [] "SelectCategory" no [Category]
    }
    Title {
        "SetText" in [FieldName Text] "SetImage" in [FieldName FilePath] "SetColor" in [FieldName Color]
        "NextTitlePreset" in [] "PreviousTitlePreset" in []
        "StartCountdown" in [] "StopCountdown" in [] "PauseCountdown" in [] "SuspendCountdown" in []
        "SetCountdown" in [Timespan] "ChangeCountdown" in [Timespan] "AdjustCountdown" in [Seconds]
    }
    List {
        "SelectVideoList" in [Effect] "SelectIndex" in [Index Effect] "NextItem" in [] "PreviousItem" in []
        "SelectPlayList" no [PlaylistName] "StartPlayList" no [] "StopPlayList" no []
        "NextPlayListEntry" no [] "PreviousPlayListEntry" no []
    }
    Layer {
        "LayerOn" in [Index] "LayerOff" in [Index]
    }
}
