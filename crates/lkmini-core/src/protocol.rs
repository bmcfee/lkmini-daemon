use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

use crate::device::DeviceModel;
use crate::palette::{nearest_palette_index, palette_rgb, relative_luminance};

/// MIDI Channel 16 (0-indexed) used for DAW control messages.
pub const DAW_CHANNEL: u8 = 15;
/// Status byte for Note On on Channel 16 (`0x9F`).
pub const STATUS_NOTE_ON_CH16: u8 = 0x9F;
/// Status byte for Control Change on Channel 16 (`0xBF`).
pub const STATUS_CC_CH16: u8 = 0xBF;
/// Status byte for Note On on Channel 1 (`0x90`).
pub const STATUS_NOTE_ON_CH1: u8 = 0x90;
/// Status byte for Note Off on Channel 1 (`0x80`).
pub const STATUS_NOTE_OFF_CH1: u8 = 0x80;

/// Enter DAW mode: Ch 16, Note 12, Velocity 127.
pub const DAW_MODE_ENTER: [u8; 3] = [0x9F, 0x0C, 0x7F];
/// Exit DAW mode: Ch 16, Note 12, Velocity 0.
pub const DAW_MODE_EXIT: [u8; 3] = [0x9F, 0x0C, 0x00];

/// CC number on Ch 16 to select pad layout (MK3).
pub const CC_PAD_LAYOUT: u8 = 0x03;
/// CC number on Ch 16 to select or report pot mode (MK3).
pub const CC_POT_MODE: u8 = 0x09;
/// CC number on Ch 16 to select or report fader mode (MK3 49/61/88).
pub const CC_FADER_LAYOUT_MK3: u8 = 0x0A; // 10

/// First CC number for MK3 49/61/88 faders 1..=9 (Ch 16, CC 53..=61).
pub const MK3_FADER_CC_START: u8 = 53;
/// Last CC number for MK3 49/61/88 faders 1..=9 (Ch 16, CC 53..=61).
pub const MK3_FADER_CC_END: u8 = 61;

/// MIDI Channel 7 (0-indexed `6`, status `0xB6`) used for MK4 mode reports, Shift, and feature controls.
pub const MK4_FEATURE_CHANNEL: u8 = 6;
/// CC number on Ch 7 (`0xB6`) to select or report MK4 pad mode.
pub const MK4_CC_PAD_MODE: u8 = 0x1D; // 29
/// CC number on Ch 7 (`0xB6`) to select or report MK4 encoder mode.
pub const MK4_CC_ENCODER_MODE: u8 = 0x1E; // 30
/// CC number on Ch 7 (`0xB6`) to select or report MK4 fader mode (49/61/88).
pub const MK4_CC_FADER_MODE: u8 = 0x1F; // 31
/// CC number on Ch 7 (`0xB6`) for MK4 Shift button.
pub const MK4_CC_SHIFT: u8 = 0x3F; // 63
/// Secondary CC number on Ch 7 (`0xB6`) reported by MK4 Shift in some firmware revisions.
pub const MK4_CC_SHIFT_SECONDARY: u8 = 0x48; // 72
/// CC number on Ch 7 (`0xB6`) to enable/disable DAW control over MK4 Drum mode pads.
pub const MK4_CC_DAW_DRUM_MODE: u8 = 0x54; // 84
/// Enable DAW control of Drum mode pads on MK4 (`[0xB6, 0x54, 0x01]`).
pub const MK4_DAW_DRUM_ENABLE: [u8; 3] = [0xB6, 0x54, 0x01];
/// Disable DAW control of Drum mode pads on MK4 (`[0xB6, 0x54, 0x00]`).
pub const MK4_DAW_DRUM_DISABLE: [u8; 3] = [0xB6, 0x54, 0x00];
/// MIDI Channel 4 (0-indexed `3`, status `0xB3`) used for MK4 monochrome button LED brightness.
pub const MK4_MONO_LED_CHANNEL: u8 = 3;
/// MIDI Channel 10 (0-indexed `9`) used for DAW Drum layout notes and LEDs.
pub const DRUM_CHANNEL: u8 = 9;

/// First CC number for rotary pots 1..=8 in DAW modes (Ch 16, CC 21..=28).
pub const POT_CC_START: u8 = 0x15; // 21
/// Last CC number for rotary pots 1..=8 in DAW modes (Ch 16, CC 21..=28).
pub const POT_CC_END: u8 = 0x1C; // 28
/// First CC number for MK4 encoders 1..=8 in relative Transport mode (Ch 16, CC 85..=92).
pub const POT_REL_CC_START: u8 = 0x55; // 85
/// Last CC number for MK4 encoders 1..=8 in relative Transport mode (Ch 16, CC 85..=92).
pub const POT_REL_CC_END: u8 = 0x5C; // 92
/// Offset-binary pivot (no movement) for MK4 relative encoders.
pub const POT_REL_PIVOT: u8 = 0x40; // 64
/// First CC number for MK4 49/61/88 faders 1..=9 in Volume mode (Ch 16, CC 5..=13).
pub const FADER_CC_START: u8 = 0x05; // 5
/// Last CC number for MK4 49/61/88 faders 1..=9 in Volume mode (Ch 16, CC 5..=13).
pub const FADER_CC_END: u8 = 0x0D; // 13

/// Total number of hardware rotary pots / encoders.
pub const POT_COUNT: usize = 8;
/// Total number of hardware faders on Launchkey MK4 49/61/88 (8 track + 1 master).
pub const FADER_COUNT: usize = 9;
/// Total number of hardware pads.
pub const PAD_COUNT: usize = 16;
/// Maximum number of simultaneous notes permitted in a single chord pad.
pub const MAX_CHORD_NOTES: usize = 16;

/// Session pad top row (pads 0..=7) note range: 96..=103 (`0x60..=0x67`).
pub const SESSION_TOP_ROW_START: u8 = 0x60;
pub const SESSION_TOP_ROW_END: u8 = 0x67;
/// Session pad bottom row (pads 8..=15) note range: 112..=119 (`0x70..=0x77`).
pub const SESSION_BOTTOM_ROW_START: u8 = 0x70;
pub const SESSION_BOTTOM_ROW_END: u8 = 0x77;

/// Drum layout note numbers ordered by pad index `0..=15` (top row 0..=7, bottom row 8..=15).
pub const DRUM_PAD_NOTES: [u8; PAD_COUNT] = [
    40, 41, 42, 43, 48, 49, 50, 51, // top row (pads 0..=7)
    36, 37, 38, 39, 44, 45, 46, 47, // bottom row (pads 8..=15)
];

/// MIDI System Realtime clock messages.
pub const MIDI_CLOCK: u8 = 0xF8;
pub const MIDI_START: u8 = 0xFA;
pub const MIDI_CONTINUE: u8 = 0xFB;
pub const MIDI_STOP: u8 = 0xFC;

/// Default Launchkey Mini MK3 Port 2 control button CC addresses (0-indexed MIDI channel).
/// Firmware revisions can override any of these in `config.toml`.
pub const BTN_PLAY: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 115,
};
pub const BTN_RECORD: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 117,
};
pub const BTN_CAPTURE_MIDI: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 116,
};
pub const BTN_SCENE_LAUNCH: ButtonAddress = ButtonAddress {
    channel: 0,
    cc: 104,
};
pub const BTN_STOP_SOLO_MUTE: ButtonAddress = ButtonAddress {
    channel: 0,
    cc: 105,
};
pub const BTN_TRACK_LEFT: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 103,
};
pub const BTN_TRACK_RIGHT: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 102,
};
pub const BTN_SHIFT_SCENE_UP: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 104,
};
pub const BTN_SHIFT_SCENE_DOWN: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 105,
};
pub const BTN_SHIFT: ButtonAddress = ButtonAddress {
    channel: 15,
    cc: 108,
};

/// A 0-indexed MIDI channel and CC pair identifying a control button on Port 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ButtonAddress {
    /// 0-indexed MIDI channel (`0..=15`).
    pub channel: u8,
    /// MIDI CC number (`0..=127`).
    pub cc: u8,
}

/// LED hardware type associated with a control button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonLedKind {
    /// RGB button supporting 128-color palette on Ch 1/2/3 (`0xB0`/`0xB1`/`0xB2`).
    #[default]
    Rgb,
    /// MK4 monochrome button supporting brightness (`0`/`32`/`127`) on Ch 4 (`0xB3`),
    /// flashing on Ch 2 (`0xB1`), and pulsing on Ch 3 (`0xB2`).
    Monochrome,
    /// MK3 transport/navigation button driven directly on its own channel.
    DirectChannel,
    /// Button without controllable LED (e.g. Shift).
    None,
}

/// Named control buttons across Launchkey Mini MK3 and Launchkey MK4 models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlButton {
    Play,
    Record,
    CaptureMidi,
    SceneLaunch,
    StopSoloMute,
    TrackLeft,
    TrackRight,
    ShiftSceneUp,
    ShiftSceneDown,
    Shift,
    Stop,
    Loop,
    Quantise,
    Metronome,
    Undo,
    PadUp,
    PadDown,
    EncoderUp,
    EncoderDown,
    DeviceSelect,
    DeviceLock,
    #[serde(rename = "fader_button_1")]
    FaderButton1,
    #[serde(rename = "fader_button_2")]
    FaderButton2,
    #[serde(rename = "fader_button_3")]
    FaderButton3,
    #[serde(rename = "fader_button_4")]
    FaderButton4,
    #[serde(rename = "fader_button_5")]
    FaderButton5,
    #[serde(rename = "fader_button_6")]
    FaderButton6,
    #[serde(rename = "fader_button_7")]
    FaderButton7,
    #[serde(rename = "fader_button_8")]
    FaderButton8,
    FaderButtonMode,
}

impl ControlButton {
    pub const FADER_BUTTONS: [Self; 8] = [
        Self::FaderButton1,
        Self::FaderButton2,
        Self::FaderButton3,
        Self::FaderButton4,
        Self::FaderButton5,
        Self::FaderButton6,
        Self::FaderButton7,
        Self::FaderButton8,
    ];
}

impl fmt::Display for ControlButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Play => "play",
            Self::Record => "record",
            Self::CaptureMidi => "capture_midi",
            Self::SceneLaunch => "scene_launch",
            Self::StopSoloMute => "stop_solo_mute",
            Self::TrackLeft => "track_left",
            Self::TrackRight => "track_right",
            Self::ShiftSceneUp => "shift_scene_up",
            Self::ShiftSceneDown => "shift_scene_down",
            Self::Shift => "shift",
            Self::Stop => "stop",
            Self::Loop => "loop",
            Self::Quantise => "quantise",
            Self::Metronome => "metronome",
            Self::Undo => "undo",
            Self::PadUp => "pad_up",
            Self::PadDown => "pad_down",
            Self::EncoderUp => "encoder_up",
            Self::EncoderDown => "encoder_down",
            Self::DeviceSelect => "device_select",
            Self::DeviceLock => "device_lock",
            Self::FaderButton1 => "fader_button_1",
            Self::FaderButton2 => "fader_button_2",
            Self::FaderButton3 => "fader_button_3",
            Self::FaderButton4 => "fader_button_4",
            Self::FaderButton5 => "fader_button_5",
            Self::FaderButton6 => "fader_button_6",
            Self::FaderButton7 => "fader_button_7",
            Self::FaderButton8 => "fader_button_8",
            Self::FaderButtonMode => "fader_button_mode",
        };
        f.write_str(name)
    }
}

/// Runtime-overridable mapping between `ControlButton` names and Port 2 `(channel, cc)` pairs.
#[derive(Debug, Clone)]
pub struct ButtonMap {
    by_button: BTreeMap<ControlButton, ButtonAddress>,
    by_addr: BTreeMap<ButtonAddress, ControlButton>,
    led_kinds: BTreeMap<ControlButton, ButtonLedKind>,
    led_kind_by_addr: BTreeMap<ButtonAddress, ButtonLedKind>,
}

impl Default for ButtonMap {
    fn default() -> Self {
        Self::for_model(DeviceModel::MiniMk3)
    }
}

impl ButtonMap {
    /// Build the default control button map and LED kinds for a specific `DeviceModel`.
    pub fn for_model(model: DeviceModel) -> Self {
        let mut map = Self {
            by_button: BTreeMap::new(),
            by_addr: BTreeMap::new(),
            led_kinds: BTreeMap::new(),
            led_kind_by_addr: BTreeMap::new(),
        };

        match model {
            DeviceModel::MiniMk3 => {
                let entries = [
                    (ControlButton::Play, BTN_PLAY, ButtonLedKind::DirectChannel),
                    (
                        ControlButton::Record,
                        BTN_RECORD,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::CaptureMidi,
                        BTN_CAPTURE_MIDI,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::SceneLaunch,
                        BTN_SCENE_LAUNCH,
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::StopSoloMute,
                        BTN_STOP_SOLO_MUTE,
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::TrackLeft,
                        BTN_TRACK_LEFT,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::TrackRight,
                        BTN_TRACK_RIGHT,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::ShiftSceneUp,
                        BTN_SHIFT_SCENE_UP,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::ShiftSceneDown,
                        BTN_SHIFT_SCENE_DOWN,
                        ButtonLedKind::DirectChannel,
                    ),
                    (ControlButton::Shift, BTN_SHIFT, ButtonLedKind::None),
                ];
                for (btn, addr, kind) in entries {
                    map.insert_with_kind(btn, addr, kind);
                }
                map.by_addr.insert(
                    ButtonAddress {
                        channel: 0,
                        cc: 108,
                    },
                    ControlButton::Shift,
                );
            }
            DeviceModel::Mk3Compact | DeviceModel::Mk3Full | DeviceModel::Mk3Full88 => {
                let entries = [
                    (
                        ControlButton::Shift,
                        ButtonAddress {
                            channel: 0,
                            cc: 108,
                        },
                        ButtonLedKind::None,
                    ),
                    (ControlButton::Play, BTN_PLAY, ButtonLedKind::DirectChannel),
                    (
                        ControlButton::Record,
                        BTN_RECORD,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::Stop,
                        ButtonAddress {
                            channel: 15,
                            cc: 116,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::Loop,
                        ButtonAddress {
                            channel: 15,
                            cc: 118,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::CaptureMidi,
                        ButtonAddress {
                            channel: 15,
                            cc: 74,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::Quantise,
                        ButtonAddress {
                            channel: 15,
                            cc: 75,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::Metronome,
                        ButtonAddress {
                            channel: 15,
                            cc: 76,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::Undo,
                        ButtonAddress {
                            channel: 15,
                            cc: 77,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::TrackLeft,
                        BTN_TRACK_LEFT,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::TrackRight,
                        BTN_TRACK_RIGHT,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::SceneLaunch,
                        BTN_SCENE_LAUNCH,
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::StopSoloMute,
                        BTN_STOP_SOLO_MUTE,
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::PadUp,
                        ButtonAddress {
                            channel: 15,
                            cc: 106,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::PadDown,
                        ButtonAddress {
                            channel: 15,
                            cc: 107,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::DeviceSelect,
                        ButtonAddress {
                            channel: 15,
                            cc: 51,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::DeviceLock,
                        ButtonAddress {
                            channel: 15,
                            cc: 52,
                        },
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::ShiftSceneUp,
                        BTN_SHIFT_SCENE_UP,
                        ButtonLedKind::DirectChannel,
                    ),
                    (
                        ControlButton::ShiftSceneDown,
                        BTN_SHIFT_SCENE_DOWN,
                        ButtonLedKind::DirectChannel,
                    ),
                ];
                for (btn, addr, kind) in entries {
                    map.insert_with_kind(btn, addr, kind);
                }
                map.by_addr.insert(BTN_SHIFT, ControlButton::Shift);

                if matches!(model, DeviceModel::Mk3Full | DeviceModel::Mk3Full88) {
                    for (idx, btn) in ControlButton::FADER_BUTTONS.iter().enumerate() {
                        map.insert_with_kind(
                            *btn,
                            ButtonAddress {
                                channel: 15,
                                cc: 37 + idx as u8,
                            },
                            ButtonLedKind::Rgb,
                        );
                    }
                    map.insert_with_kind(
                        ControlButton::FaderButtonMode,
                        ButtonAddress {
                            channel: 15,
                            cc: 45,
                        },
                        ButtonLedKind::DirectChannel,
                    );
                }
            }
            DeviceModel::MiniMk4 => {
                let entries = [
                    (
                        ControlButton::Shift,
                        ButtonAddress {
                            channel: MK4_FEATURE_CHANNEL,
                            cc: MK4_CC_SHIFT,
                        },
                        ButtonLedKind::None,
                    ),
                    (
                        ControlButton::Play,
                        ButtonAddress {
                            channel: 0,
                            cc: 115,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Record,
                        ButtonAddress {
                            channel: 0,
                            cc: 117,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::SceneLaunch,
                        ButtonAddress {
                            channel: 0,
                            cc: 104,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::StopSoloMute,
                        ButtonAddress {
                            channel: 0,
                            cc: 105,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::PadUp,
                        ButtonAddress {
                            channel: 0,
                            cc: 106,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::PadDown,
                        ButtonAddress {
                            channel: 0,
                            cc: 107,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::EncoderUp,
                        ButtonAddress { channel: 0, cc: 51 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::EncoderDown,
                        ButtonAddress { channel: 0, cc: 52 },
                        ButtonLedKind::Monochrome,
                    ),
                    // Mini MK4 swaps Track Left (102) and Track Right (103) vs regular MK4.
                    (
                        ControlButton::TrackLeft,
                        ButtonAddress {
                            channel: 0,
                            cc: 102,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::TrackRight,
                        ButtonAddress {
                            channel: 0,
                            cc: 103,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                ];
                for (btn, addr, kind) in entries {
                    map.insert_with_kind(btn, addr, kind);
                }
                map.by_addr.insert(
                    ButtonAddress {
                        channel: MK4_FEATURE_CHANNEL,
                        cc: MK4_CC_SHIFT_SECONDARY,
                    },
                    ControlButton::Shift,
                );
            }
            DeviceModel::Mk4Compact | DeviceModel::Mk4Full => {
                let entries = [
                    (
                        ControlButton::Shift,
                        ButtonAddress {
                            channel: MK4_FEATURE_CHANNEL,
                            cc: MK4_CC_SHIFT,
                        },
                        ButtonLedKind::None,
                    ),
                    (
                        ControlButton::Play,
                        ButtonAddress {
                            channel: 0,
                            cc: 115,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Record,
                        ButtonAddress {
                            channel: 0,
                            cc: 117,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Stop,
                        ButtonAddress {
                            channel: 0,
                            cc: 116,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Loop,
                        ButtonAddress {
                            channel: 0,
                            cc: 118,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::CaptureMidi,
                        ButtonAddress { channel: 0, cc: 74 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Quantise,
                        ButtonAddress { channel: 0, cc: 75 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Metronome,
                        ButtonAddress { channel: 0, cc: 76 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::Undo,
                        ButtonAddress { channel: 0, cc: 77 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::SceneLaunch,
                        ButtonAddress {
                            channel: 0,
                            cc: 104,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::StopSoloMute,
                        ButtonAddress {
                            channel: 0,
                            cc: 105,
                        },
                        ButtonLedKind::Rgb,
                    ),
                    (
                        ControlButton::PadUp,
                        ButtonAddress {
                            channel: 0,
                            cc: 106,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::PadDown,
                        ButtonAddress {
                            channel: 0,
                            cc: 107,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::EncoderUp,
                        ButtonAddress { channel: 0, cc: 51 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::EncoderDown,
                        ButtonAddress { channel: 0, cc: 52 },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::TrackLeft,
                        ButtonAddress {
                            channel: 0,
                            cc: 103,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                    (
                        ControlButton::TrackRight,
                        ButtonAddress {
                            channel: 0,
                            cc: 102,
                        },
                        ButtonLedKind::Monochrome,
                    ),
                ];
                for (btn, addr, kind) in entries {
                    map.insert_with_kind(btn, addr, kind);
                }
                map.by_addr.insert(
                    ButtonAddress {
                        channel: MK4_FEATURE_CHANNEL,
                        cc: MK4_CC_SHIFT_SECONDARY,
                    },
                    ControlButton::Shift,
                );

                if model == DeviceModel::Mk4Full {
                    for (idx, btn) in ControlButton::FADER_BUTTONS.iter().enumerate() {
                        map.insert_with_kind(
                            *btn,
                            ButtonAddress {
                                channel: 0,
                                cc: 37 + idx as u8,
                            },
                            ButtonLedKind::Rgb,
                        );
                    }
                    map.insert_with_kind(
                        ControlButton::FaderButtonMode,
                        ButtonAddress { channel: 0, cc: 45 },
                        ButtonLedKind::Rgb,
                    );
                }
            }
        }

        map
    }

    fn insert_with_kind(
        &mut self,
        button: ControlButton,
        addr: ButtonAddress,
        kind: ButtonLedKind,
    ) {
        self.by_button.insert(button, addr);
        self.by_addr.insert(addr, button);
        self.led_kinds.insert(button, kind);
        self.led_kind_by_addr.insert(addr, kind);
    }

    /// Override or insert a button's `(channel, cc)` address while preserving its LED kind.
    pub fn set(&mut self, button: ControlButton, addr: ButtonAddress) {
        let kind = self
            .led_kinds
            .get(&button)
            .copied()
            .unwrap_or(if addr.channel == 0 {
                ButtonLedKind::Rgb
            } else {
                ButtonLedKind::DirectChannel
            });
        if let Some(old_addr) = self.by_button.insert(button, addr) {
            if self.by_addr.get(&old_addr) == Some(&button) {
                self.by_addr.remove(&old_addr);
            }
            self.led_kind_by_addr.remove(&old_addr);
        }
        self.by_addr.insert(addr, button);
        self.led_kinds.insert(button, kind);
        self.led_kind_by_addr.insert(addr, kind);
    }

    /// Look up the logical control button for an incoming CC on `(channel, cc)`.
    pub fn lookup(&self, channel: u8, cc: u8) -> Option<ControlButton> {
        self.by_addr.get(&ButtonAddress { channel, cc }).copied()
    }

    /// Look up the hardware `(channel, cc)` address for a control button.
    pub fn address(&self, button: ControlButton) -> Option<ButtonAddress> {
        self.by_button.get(&button).copied()
    }

    /// Look up the LED type for a control button.
    pub fn led_kind(&self, button: ControlButton) -> ButtonLedKind {
        self.led_kinds
            .get(&button)
            .copied()
            .unwrap_or(ButtonLedKind::Rgb)
    }

    /// Look up the LED type for a button address.
    pub fn led_kind_for_addr(&self, addr: ButtonAddress) -> ButtonLedKind {
        self.led_kind_by_addr.get(&addr).copied().unwrap_or({
            if addr.channel == 0 {
                ButtonLedKind::Rgb
            } else {
                ButtonLedKind::DirectChannel
            }
        })
    }
}

/// Hardware pad layout mode (`[0xBF, 0x03, mode]` on MK3; `[0xB6, 0x1D, mode]` on MK4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PadLayout {
    Custom = 0x00,
    Drum = 0x01,
    #[default]
    Session = 0x02,
}

impl PadLayout {
    pub fn from_byte(val: u8) -> Option<Self> {
        match val {
            0x00 => Some(Self::Custom),
            0x01 => Some(Self::Drum),
            0x02 => Some(Self::Session),
            _ => None,
        }
    }

    pub fn from_mk4_byte(val: u8) -> Option<Self> {
        match val {
            0x01 => Some(Self::Drum),
            0x02 => Some(Self::Session),
            0x05..=0x08 => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn to_mk4_byte(self) -> u8 {
        match self {
            Self::Drum => 0x01,
            Self::Session => 0x02,
            Self::Custom => 0x05,
        }
    }
}

/// Hardware rotary pot / encoder mode across MK3 and MK4.
///
/// Overlapping modes share canonical serde names with MK4 aliases (`plugin`, `mixer`, `sends`,
/// `custom_1`) so a single profile works seamlessly across both generations.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PotMode {
    #[serde(alias = "custom_1")]
    Custom,
    #[serde(alias = "mixer")]
    Volume,
    #[default]
    #[serde(alias = "plugin")]
    Device,
    Pan,
    #[serde(alias = "sends")]
    SendA,
    SendB,
    Transport,
    #[serde(rename = "custom_2")]
    Custom2,
    #[serde(rename = "custom_3")]
    Custom3,
    #[serde(rename = "custom_4")]
    Custom4,
}

impl PotMode {
    pub const ALL_DAW: [Self; 5] = [
        Self::Device,
        Self::Volume,
        Self::Pan,
        Self::SendA,
        Self::SendB,
    ];

    pub const ALL: [Self; 6] = [
        Self::Custom,
        Self::Device,
        Self::Volume,
        Self::Pan,
        Self::SendA,
        Self::SendB,
    ];

    pub const ALL_MK3: [Self; 6] = Self::ALL;

    pub const ALL_MK4: [Self; 8] = [
        Self::Device,
        Self::Volume,
        Self::SendA,
        Self::Transport,
        Self::Custom,
        Self::Custom2,
        Self::Custom3,
        Self::Custom4,
    ];

    pub const fn to_mk3_byte(self) -> Option<u8> {
        match self {
            Self::Custom => Some(0x00),
            Self::Volume => Some(0x01),
            Self::Device => Some(0x02),
            Self::Pan => Some(0x03),
            Self::SendA => Some(0x04),
            Self::SendB => Some(0x05),
            Self::Transport | Self::Custom2 | Self::Custom3 | Self::Custom4 => None,
        }
    }

    pub const fn from_mk3_byte(val: u8) -> Option<Self> {
        match val {
            0x00 => Some(Self::Custom),
            0x01 => Some(Self::Volume),
            0x02 => Some(Self::Device),
            0x03 => Some(Self::Pan),
            0x04 => Some(Self::SendA),
            0x05 => Some(Self::SendB),
            _ => None,
        }
    }

    pub const fn from_byte(val: u8) -> Option<Self> {
        Self::from_mk3_byte(val)
    }

    pub const fn to_mk4_byte(self) -> Option<u8> {
        match self {
            Self::Volume => Some(0x01),
            Self::Device => Some(0x02),
            Self::SendA => Some(0x04),
            Self::Transport => Some(0x05),
            Self::Custom => Some(0x06),
            Self::Custom2 => Some(0x07),
            Self::Custom3 => Some(0x08),
            Self::Custom4 => Some(0x09),
            Self::Pan | Self::SendB => None,
        }
    }

    pub const fn from_mk4_byte(val: u8) -> Option<Self> {
        match val {
            0x01 => Some(Self::Volume),
            0x02 => Some(Self::Device),
            0x04 => Some(Self::SendA),
            0x05 => Some(Self::Transport),
            0x06 => Some(Self::Custom),
            0x07 => Some(Self::Custom2),
            0x08 => Some(Self::Custom3),
            0x09 => Some(Self::Custom4),
            _ => None,
        }
    }

    /// Returns `true` when this mode emits relative offset-binary CCs (`85..=92`) on MK4.
    #[inline]
    pub const fn is_mk4_relative(self) -> bool {
        matches!(self, Self::Transport)
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Volume => "Volume",
            Self::Device => "Device",
            Self::Pan => "Pan",
            Self::SendA => "Send A",
            Self::SendB => "Send B",
            Self::Transport => "Transport",
            Self::Custom2 => "Custom 2",
            Self::Custom3 => "Custom 3",
            Self::Custom4 => "Custom 4",
        }
    }

    pub const fn display_label_for(self, model: DeviceModel) -> &'static str {
        if model.is_mk4() {
            match self {
                Self::Device => "Plugin",
                Self::Volume => "Mixer",
                Self::SendA => "Sends",
                Self::Transport => "Transport",
                Self::Custom => "Custom 1",
                Self::Custom2 => "Custom 2",
                Self::Custom3 => "Custom 3",
                Self::Custom4 => "Custom 4",
                Self::Pan => "Pan",
                Self::SendB => "Send B",
            }
        } else {
            self.display_label()
        }
    }
}

impl fmt::Display for PotMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Custom => "custom",
            Self::Volume => "volume",
            Self::Device => "device",
            Self::Pan => "pan",
            Self::SendA => "send_a",
            Self::SendB => "send_b",
            Self::Transport => "transport",
            Self::Custom2 => "custom_2",
            Self::Custom3 => "custom_3",
            Self::Custom4 => "custom_4",
        };
        f.write_str(name)
    }
}

/// Hardware fader mode for Launchkey MK3 49/61/88 and MK4 49/61/88.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FaderMode {
    #[default]
    Volume,
    #[serde(alias = "plugin")]
    Device,
    Pan,
    #[serde(alias = "sends")]
    SendA,
    SendB,
    #[serde(rename = "custom_1", alias = "custom")]
    Custom1,
    #[serde(rename = "custom_2")]
    Custom2,
    #[serde(rename = "custom_3")]
    Custom3,
    #[serde(rename = "custom_4")]
    Custom4,
}

impl FaderMode {
    pub const ALL_MK3: [Self; 6] = [
        Self::Custom1,
        Self::Volume,
        Self::Device,
        Self::Pan,
        Self::SendA,
        Self::SendB,
    ];

    pub const ALL_MK4: [Self; 5] = [
        Self::Volume,
        Self::Custom1,
        Self::Custom2,
        Self::Custom3,
        Self::Custom4,
    ];

    pub const ALL: [Self; 5] = Self::ALL_MK4;

    pub const fn to_mk3_byte(self) -> Option<u8> {
        match self {
            Self::Custom1 => Some(0x00),
            Self::Volume => Some(0x01),
            Self::Device => Some(0x02),
            Self::Pan => Some(0x03),
            Self::SendA => Some(0x04),
            Self::SendB => Some(0x05),
            Self::Custom2 | Self::Custom3 | Self::Custom4 => None,
        }
    }

    pub const fn from_mk3_byte(val: u8) -> Option<Self> {
        match val {
            0x00 => Some(Self::Custom1),
            0x01 => Some(Self::Volume),
            0x02 => Some(Self::Device),
            0x03 => Some(Self::Pan),
            0x04 => Some(Self::SendA),
            0x05 => Some(Self::SendB),
            _ => None,
        }
    }

    pub const fn to_mk4_byte(self) -> Option<u8> {
        match self {
            Self::Volume => Some(0x01),
            Self::Custom1 => Some(0x06),
            Self::Custom2 => Some(0x07),
            Self::Custom3 => Some(0x08),
            Self::Custom4 => Some(0x09),
            Self::Device | Self::Pan | Self::SendA | Self::SendB => None,
        }
    }

    pub const fn from_mk4_byte(val: u8) -> Option<Self> {
        match val {
            0x01 => Some(Self::Volume),
            0x06 => Some(Self::Custom1),
            0x07 => Some(Self::Custom2),
            0x08 => Some(Self::Custom3),
            0x09 => Some(Self::Custom4),
            _ => None,
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Device => "Device",
            Self::Pan => "Pan",
            Self::SendA => "Send A",
            Self::SendB => "Send B",
            Self::Custom1 => "Custom 1",
            Self::Custom2 => "Custom 2",
            Self::Custom3 => "Custom 3",
            Self::Custom4 => "Custom 4",
        }
    }

    pub const fn display_label_for(self, model: DeviceModel) -> &'static str {
        if model.is_mk3() && matches!(self, Self::Custom1) {
            "Custom"
        } else {
            self.display_label()
        }
    }
}

impl fmt::Display for FaderMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Volume => "volume",
            Self::Device => "device",
            Self::Pan => "pan",
            Self::SendA => "send_a",
            Self::SendB => "send_b",
            Self::Custom1 => "custom_1",
            Self::Custom2 => "custom_2",
            Self::Custom3 => "custom_3",
            Self::Custom4 => "custom_4",
        };
        f.write_str(name)
    }
}

/// LED lighting mode for Launchkey Session pads and RGB/monochrome buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedMode {
    /// Static color (Ch 1 for RGB, Ch 4 for MK4 monochrome).
    #[default]
    Solid,
    /// Tempo-synced flashing (Ch 2).
    Flashing,
    /// Smooth pulsing (Ch 3).
    Pulsing,
}

impl LedMode {
    /// Channel offset (0, 1, or 2) added to `0x90` (note) or `0xB0` (CC).
    #[inline]
    pub const fn channel_offset(self) -> u8 {
        match self {
            Self::Solid => 0,
            Self::Flashing => 1,
            Self::Pulsing => 2,
        }
    }

    /// Note-On status byte for pad LED control.
    #[inline]
    pub const fn pad_status_byte(self) -> u8 {
        STATUS_NOTE_ON_CH1 | self.channel_offset()
    }
}

/// Encode pad layout selection message for MK3 (`[0xBF, 0x03, mode]`).
#[inline]
pub const fn encode_pad_layout(layout: PadLayout) -> [u8; 3] {
    [STATUS_CC_CH16, CC_PAD_LAYOUT, layout as u8]
}

/// Encode pad layout selection message for a given `DeviceModel`.
#[inline]
pub const fn encode_pad_layout_for_model(model: DeviceModel, layout: PadLayout) -> [u8; 3] {
    if model.is_mk4() {
        [
            0xB0 | MK4_FEATURE_CHANNEL,
            MK4_CC_PAD_MODE,
            layout.to_mk4_byte(),
        ]
    } else {
        encode_pad_layout(layout)
    }
}

/// Encode pot mode selection message for MK3 (`[0xBF, 0x09, mode]`).
#[inline]
pub const fn encode_pot_mode(mode: PotMode) -> [u8; 3] {
    let byte = match mode.to_mk3_byte() {
        Some(b) => b,
        None => 0x02,
    };
    [STATUS_CC_CH16, CC_POT_MODE, byte]
}

/// Encode pot/encoder mode selection message for a given `DeviceModel`.
#[inline]
pub const fn encode_pot_mode_for_model(model: DeviceModel, mode: PotMode) -> Option<[u8; 3]> {
    if model.is_mk4() {
        match mode.to_mk4_byte() {
            Some(b) => Some([0xB0 | MK4_FEATURE_CHANNEL, MK4_CC_ENCODER_MODE, b]),
            None => None,
        }
    } else {
        match mode.to_mk3_byte() {
            Some(b) => Some([STATUS_CC_CH16, CC_POT_MODE, b]),
            None => None,
        }
    }
}

/// Encode MK4 fader mode selection message (`[0xB6, 0x1F, mode]`).
#[inline]
pub const fn encode_fader_mode(mode: FaderMode) -> [u8; 3] {
    let byte = match mode.to_mk4_byte() {
        Some(b) => b,
        None => 0x01,
    };
    [0xB0 | MK4_FEATURE_CHANNEL, MK4_CC_FADER_MODE, byte]
}

/// Encode fader mode selection message for a given `DeviceModel` (`[0xBF, 0x0A, mode]` on MK3; `[0xB6, 0x1F, mode]` on MK4).
#[inline]
pub const fn encode_fader_mode_for_model(model: DeviceModel, mode: FaderMode) -> Option<[u8; 3]> {
    if !model.has_faders() {
        return None;
    }
    if model.is_mk4() {
        match mode.to_mk4_byte() {
            Some(b) => Some([0xB0 | MK4_FEATURE_CHANNEL, MK4_CC_FADER_MODE, b]),
            None => None,
        }
    } else {
        match mode.to_mk3_byte() {
            Some(b) => Some([STATUS_CC_CH16, CC_FADER_LAYOUT_MK3, b]),
            None => None,
        }
    }
}

/// Encode MK4 encoder feedback position message (`[0xBF, 21 + pot, value]`).
#[inline]
pub const fn encode_pot_value_feedback(pot: u8, value: u8) -> Option<[u8; 3]> {
    if pot < POT_COUNT as u8 {
        Some([STATUS_CC_CH16, POT_CC_START + pot, value & 0x7F])
    } else {
        None
    }
}

/// Map Session pad index (`0..=15`) to its hardware MIDI note number.
#[inline]
pub const fn session_pad_to_note(pad: u8) -> Option<u8> {
    if pad < 8 {
        Some(SESSION_TOP_ROW_START + pad)
    } else if pad < 16 {
        Some(SESSION_BOTTOM_ROW_START + (pad - 8))
    } else {
        None
    }
}

/// Map a hardware Session note number to its pad index (`0..=15`).
#[inline]
pub const fn note_to_session_pad(note: u8) -> Option<u8> {
    match note {
        SESSION_TOP_ROW_START..=SESSION_TOP_ROW_END => Some(note - SESSION_TOP_ROW_START),
        SESSION_BOTTOM_ROW_START..=SESSION_BOTTOM_ROW_END => {
            Some(8 + (note - SESSION_BOTTOM_ROW_START))
        }
        _ => None,
    }
}

/// Map a pad index (`0..=15`) to its Drum layout MIDI note number (`36..=51`).
#[inline]
pub const fn drum_pad_to_note(pad: u8) -> Option<u8> {
    if (pad as usize) < PAD_COUNT {
        Some(DRUM_PAD_NOTES[pad as usize])
    } else {
        None
    }
}

/// Map a Drum layout MIDI note number (`36..=51`) to its pad index (`0..=15`).
#[inline]
pub const fn note_to_drum_pad(note: u8) -> Option<u8> {
    let mut i = 0;
    while i < PAD_COUNT {
        if DRUM_PAD_NOTES[i] == note {
            return Some(i as u8);
        }
        i += 1;
    }
    None
}

/// Map pad index (`0..=15`) to hardware note number for `layout`.
#[inline]
pub const fn pad_to_note_for_layout(pad: u8, layout: PadLayout) -> Option<u8> {
    match layout {
        PadLayout::Drum => drum_pad_to_note(pad),
        PadLayout::Session | PadLayout::Custom => session_pad_to_note(pad),
    }
}

/// Map a Ch 16 rotary pot CC (`21..=28`) to pot index (`0..=7`).
#[inline]
pub const fn cc_to_pot(cc: u8) -> Option<u8> {
    match cc {
        POT_CC_START..=POT_CC_END => Some(cc - POT_CC_START),
        _ => None,
    }
}

/// Map a pot index (`0..=7`) to its Ch 16 CC number (`21..=28`).
#[inline]
pub const fn pot_to_cc(pot: u8) -> Option<u8> {
    if pot < POT_COUNT as u8 {
        Some(POT_CC_START + pot)
    } else {
        None
    }
}

/// Map an MK4 relative Transport encoder CC (`85..=92`) to pot index (`0..=7`).
#[inline]
pub const fn cc_to_rel_pot(cc: u8) -> Option<u8> {
    match cc {
        POT_REL_CC_START..=POT_REL_CC_END => Some(cc - POT_REL_CC_START),
        _ => None,
    }
}

/// Map an MK4 fader CC (`5..=13`) to fader index (`0..=8`).
#[inline]
pub const fn cc_to_fader(cc: u8) -> Option<u8> {
    match cc {
        FADER_CC_START..=FADER_CC_END => Some(cc - FADER_CC_START),
        _ => None,
    }
}

/// Map a fader index (`0..=8`) to its MK4 Ch 16 CC number (`5..=13`).
#[inline]
pub const fn fader_to_cc(fader: u8) -> Option<u8> {
    if fader < FADER_COUNT as u8 {
        Some(FADER_CC_START + fader)
    } else {
        None
    }
}

/// Map an MK3 49/61/88 fader CC (`53..=61`) to fader index (`0..=8`).
#[inline]
pub const fn cc_to_mk3_fader(cc: u8) -> Option<u8> {
    match cc {
        MK3_FADER_CC_START..=MK3_FADER_CC_END => Some(cc - MK3_FADER_CC_START),
        _ => None,
    }
}

/// Map a fader index (`0..=8`) to its MK3 Ch 16 CC number (`53..=61`).
#[inline]
pub const fn mk3_fader_to_cc(fader: u8) -> Option<u8> {
    if fader < FADER_COUNT as u8 {
        Some(MK3_FADER_CC_START + fader)
    } else {
        None
    }
}

/// Format a MIDI note number (`0..=127`) as a standard pitch name (e.g., `36` -> `"C2"`, `60` -> `"C4"`).
pub fn midi_note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let n = note.min(127);
    let pitch = NAMES[usize::from(n % 12)];
    let octave = i16::from(n / 12) - 1;
    format!("{pitch}{octave}")
}

/// Convert a 128-entry Launchkey palette index to an MK4 monochrome LED brightness (`0`, `32`, or `127`).
pub fn palette_to_mono_brightness(color: u8) -> u8 {
    let idx = color & 0x7F;
    if idx == 0 {
        return 0;
    }
    if idx == 127 {
        return 127;
    }
    if relative_luminance(palette_rgb(idx)) < 0.15 {
        32
    } else {
        127
    }
}

/// Encode a Session pad RGB LED message: `[0x90 | mode, note, color & 0x7F]`.
#[inline]
pub const fn encode_pad_led(pad: u8, mode: LedMode, color: u8) -> Option<[u8; 3]> {
    match session_pad_to_note(pad) {
        Some(note) => Some([mode.pad_status_byte(), note, color & 0x7F]),
        None => None,
    }
}

/// Encode a pad LED message for `layout` (`Session` uses Ch 1–3; `Drum` uses Ch 10–12).
#[inline]
pub const fn encode_pad_led_for_layout(
    pad: u8,
    layout: PadLayout,
    mode: LedMode,
    color: u8,
) -> Option<[u8; 3]> {
    match layout {
        PadLayout::Drum => match drum_pad_to_note(pad) {
            Some(note) => Some([
                0x90 | (DRUM_CHANNEL + mode.channel_offset()),
                note,
                color & 0x7F,
            ]),
            None => None,
        },
        PadLayout::Session | PadLayout::Custom => encode_pad_led(pad, mode, color),
    }
}

/// Encode an MK4 24-bit RGB LED SysEx message (`[header..., 01, 43, target_id, r7, g7, b7, F7]`).
pub fn encode_mk4_rgb_sysex(
    model: DeviceModel,
    target_id: u8,
    r: u8,
    g: u8,
    b: u8,
) -> Option<Vec<u8>> {
    if !model.has_rgb_sysex() {
        return None;
    }
    let header = model.sysex_header()?;
    let mut msg = Vec::with_capacity(header.len() + 7);
    msg.extend_from_slice(&header);
    msg.push(0x01);
    msg.push(0x43);
    msg.push(target_id & 0x7F);
    msg.push((r >> 1) & 0x7F);
    msg.push((g >> 1) & 0x7F);
    msg.push((b >> 1) & 0x7F);
    msg.push(0xF7);
    Some(msg)
}

/// Encode a pad `LedState` message for `model` and `layout`, using MK4 24-bit RGB SysEx when solid RGB is requested.
pub fn encode_pad_led_message(
    model: DeviceModel,
    pad: u8,
    layout: PadLayout,
    state: LedState,
) -> Option<Vec<u8>> {
    if state.mode == LedMode::Solid && model.has_rgb_sysex() {
        if let Some((r, g, b)) = state.rgb {
            let note = pad_to_note_for_layout(pad, layout)?;
            return encode_mk4_rgb_sysex(model, note, r, g, b);
        }
    }
    encode_pad_led_for_layout(pad, layout, state.mode, state.color).map(|b| b.to_vec())
}

/// Encode a control button `LedState` message for `model`, using MK4 24-bit RGB SysEx for fader buttons when applicable.
pub fn encode_button_led_message(
    model: DeviceModel,
    addr: ButtonAddress,
    kind: ButtonLedKind,
    state: LedState,
) -> Option<Vec<u8>> {
    if kind == ButtonLedKind::Rgb
        && state.mode == LedMode::Solid
        && model.has_rgb_sysex()
        && (37..=45).contains(&addr.cc)
    {
        if let Some((r, g, b)) = state.rgb {
            return encode_mk4_rgb_sysex(model, addr.cc, r, g, b);
        }
    }
    encode_button_led_for_kind(addr, kind, state.mode, state.color).map(|b| b.to_vec())
}

/// Encode a control button LED message (MK3 compatible helper).
#[inline]
pub const fn encode_button_led(addr: ButtonAddress, mode: LedMode, color: u8) -> [u8; 3] {
    let ch = if addr.channel == 0 {
        mode.channel_offset()
    } else {
        addr.channel & 0x0F
    };
    [0xB0 | ch, addr.cc & 0x7F, color & 0x7F]
}

/// Encode a control button LED message using its `ButtonLedKind`.
pub fn encode_button_led_for_kind(
    addr: ButtonAddress,
    kind: ButtonLedKind,
    mode: LedMode,
    color: u8,
) -> Option<[u8; 3]> {
    match kind {
        ButtonLedKind::None => None,
        ButtonLedKind::Rgb => Some([0xB0 | mode.channel_offset(), addr.cc & 0x7F, color & 0x7F]),
        ButtonLedKind::Monochrome => {
            let brightness = palette_to_mono_brightness(color);
            let ch = match mode {
                LedMode::Solid => MK4_MONO_LED_CHANNEL,
                LedMode::Flashing => 1,
                LedMode::Pulsing => 2,
            };
            Some([0xB0 | ch, addr.cc & 0x7F, brightness])
        }
        ButtonLedKind::DirectChannel => {
            Some([0xB0 | (addr.channel & 0x0F), addr.cc & 0x7F, color & 0x7F])
        }
    }
}

/// Encode any `LedTarget` update into its 3-byte MIDI message (MK3 defaults).
#[inline]
pub const fn encode_led_target(target: LedTarget, mode: LedMode, color: u8) -> Option<[u8; 3]> {
    match target {
        LedTarget::Pad(pad) => encode_pad_led(pad, mode, color),
        LedTarget::Button(addr) => Some(encode_button_led(addr, mode, color)),
    }
}

/// Encode any `LedTarget` update using a `ButtonMap` to determine MK3/MK4 LED encoding.
pub fn encode_led_target_for_map(
    target: LedTarget,
    mode: LedMode,
    color: u8,
    buttons: &ButtonMap,
) -> Option<[u8; 3]> {
    match target {
        LedTarget::Pad(pad) => encode_pad_led(pad, mode, color),
        LedTarget::Button(addr) => {
            let kind = buttons.led_kind_for_addr(addr);
            encode_button_led_for_kind(addr, kind, mode, color)
        }
    }
}

/// Returns `true` if `msg` is a 1-byte MIDI realtime clock/transport message (`0xF8`, `0xFA`, `0xFB`, `0xFC`).
#[inline]
pub const fn is_realtime_clock(msg: &[u8]) -> bool {
    matches!(msg, [MIDI_CLOCK | MIDI_START | MIDI_CONTINUE | MIDI_STOP])
}

/// Decoded Port 2 DAW message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DawMessage {
    PadNoteOn {
        pad: u8,
        velocity: u8,
    },
    PadNoteOff {
        pad: u8,
        velocity: u8,
    },
    PadPolyAftertouch {
        pad: u8,
        pressure: u8,
    },
    PadChannelPressure {
        pressure: u8,
    },
    PotChange {
        pot: u8,
        value: u8,
    },
    PotRelative {
        pot: u8,
        delta: i8,
    },
    FaderChange {
        fader: u8,
        value: u8,
    },
    PotModeChanged(PotMode),
    FaderModeChanged(FaderMode),
    PadLayoutChanged(PadLayout),
    DeviceInquiryReply(DeviceModel),
    Button {
        button: ControlButton,
        pressed: bool,
        value: u8,
    },
    Unknown,
}

impl fmt::Display for DawMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PadNoteOn { pad, velocity } => {
                write!(f, "PadNoteOn(pad={pad}, vel={velocity})")
            }
            Self::PadNoteOff { pad, velocity } => {
                write!(f, "PadNoteOff(pad={pad}, vel={velocity})")
            }
            Self::PadPolyAftertouch { pad, pressure } => {
                write!(f, "PadPolyAftertouch(pad={pad}, pressure={pressure})")
            }
            Self::PadChannelPressure { pressure } => {
                write!(f, "PadChannelPressure(pressure={pressure})")
            }
            Self::PotChange { pot, value } => {
                write!(f, "PotChange(pot={}, val={value})", pot + 1)
            }
            Self::PotRelative { pot, delta } => {
                write!(f, "PotRelative(pot={}, delta={delta:+})", pot + 1)
            }
            Self::FaderChange { fader, value } => {
                write!(f, "FaderChange(fader={}, val={value})", fader + 1)
            }
            Self::PotModeChanged(mode) => write!(f, "PotModeChanged({mode})"),
            Self::FaderModeChanged(mode) => write!(f, "FaderModeChanged({mode})"),
            Self::PadLayoutChanged(layout) => write!(f, "PadLayoutChanged({layout:?})"),
            Self::DeviceInquiryReply(model) => write!(f, "DeviceInquiryReply({model})"),
            Self::Button {
                button,
                pressed,
                value,
            } => write!(f, "Button({button}, pressed={pressed}, val={value})"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// Decode a raw MIDI message received from Launchkey Mini MK3 Port 2.
pub fn decode_daw_message(msg: &[u8], buttons: &ButtonMap) -> DawMessage {
    decode_daw_message_for_model(DeviceModel::MiniMk3, msg, buttons)
}

/// Decode a raw MIDI message received from Launchkey MK3 or MK4 Port 2.
pub fn decode_daw_message_for_model(
    model: DeviceModel,
    msg: &[u8],
    buttons: &ButtonMap,
) -> DawMessage {
    if msg.first() == Some(&0xF0) {
        if let Some(detected) = DeviceModel::from_device_inquiry(msg) {
            return DawMessage::DeviceInquiryReply(detected);
        }
        return DawMessage::Unknown;
    }

    if msg.len() >= 2 && (msg[0] & 0xF0) == 0xD0 {
        let ch = msg[0] & 0x0F;
        if ch == 0 || ch == DRUM_CHANNEL {
            return DawMessage::PadChannelPressure {
                pressure: msg[1] & 0x7F,
            };
        }
    }

    if msg.len() < 3 {
        return DawMessage::Unknown;
    }
    let status = msg[0];
    let d1 = msg[1] & 0x7F;
    let d2 = msg[2] & 0x7F;
    let kind = status & 0xF0;
    let channel = status & 0x0F;

    match (kind, channel) {
        (0x90, 0) => {
            if let Some(pad) = note_to_session_pad(d1) {
                if d2 > 0 {
                    DawMessage::PadNoteOn { pad, velocity: d2 }
                } else {
                    DawMessage::PadNoteOff { pad, velocity: 0 }
                }
            } else {
                DawMessage::Unknown
            }
        }
        (0x80, 0) => {
            if let Some(pad) = note_to_session_pad(d1) {
                DawMessage::PadNoteOff { pad, velocity: d2 }
            } else {
                DawMessage::Unknown
            }
        }
        (0x90, DRUM_CHANNEL) => {
            if let Some(pad) = note_to_drum_pad(d1) {
                if d2 > 0 {
                    DawMessage::PadNoteOn { pad, velocity: d2 }
                } else {
                    DawMessage::PadNoteOff { pad, velocity: 0 }
                }
            } else {
                DawMessage::Unknown
            }
        }
        (0x80, DRUM_CHANNEL) => {
            if let Some(pad) = note_to_drum_pad(d1) {
                DawMessage::PadNoteOff { pad, velocity: d2 }
            } else {
                DawMessage::Unknown
            }
        }
        (0xA0, 0) => {
            if let Some(pad) = note_to_session_pad(d1) {
                DawMessage::PadPolyAftertouch { pad, pressure: d2 }
            } else {
                DawMessage::Unknown
            }
        }
        (0xA0, DRUM_CHANNEL) => {
            if let Some(pad) = note_to_drum_pad(d1) {
                DawMessage::PadPolyAftertouch { pad, pressure: d2 }
            } else {
                DawMessage::Unknown
            }
        }
        (0xB0, ch) => {
            if model.is_mk4() {
                if ch == MK4_FEATURE_CHANNEL {
                    if d1 == MK4_CC_PAD_MODE {
                        if let Some(layout) = PadLayout::from_mk4_byte(d2) {
                            return DawMessage::PadLayoutChanged(layout);
                        }
                    } else if d1 == MK4_CC_ENCODER_MODE {
                        if let Some(mode) = PotMode::from_mk4_byte(d2) {
                            return DawMessage::PotModeChanged(mode);
                        }
                    } else if d1 == MK4_CC_FADER_MODE {
                        if let Some(mode) = FaderMode::from_mk4_byte(d2) {
                            return DawMessage::FaderModeChanged(mode);
                        }
                    }
                } else if ch == DAW_CHANNEL {
                    if let Some(pot) = cc_to_pot(d1) {
                        return DawMessage::PotChange { pot, value: d2 };
                    }
                    if let Some(pot) = cc_to_rel_pot(d1) {
                        let delta = (d2 as i8) - (POT_REL_PIVOT as i8);
                        return DawMessage::PotRelative { pot, delta };
                    }
                    if let Some(fader) = cc_to_fader(d1) {
                        return DawMessage::FaderChange { fader, value: d2 };
                    }
                }
            } else if ch == DAW_CHANNEL {
                if d1 == CC_POT_MODE {
                    if let Some(mode) = PotMode::from_mk3_byte(d2) {
                        return DawMessage::PotModeChanged(mode);
                    }
                } else if d1 == CC_FADER_LAYOUT_MK3 && model.has_faders() {
                    if let Some(mode) = FaderMode::from_mk3_byte(d2) {
                        return DawMessage::FaderModeChanged(mode);
                    }
                } else if d1 == CC_PAD_LAYOUT {
                    if let Some(layout) = PadLayout::from_byte(d2) {
                        return DawMessage::PadLayoutChanged(layout);
                    }
                } else if let Some(pot) = cc_to_pot(d1) {
                    return DawMessage::PotChange { pot, value: d2 };
                } else if model.has_faders() {
                    if let Some(fader) = cc_to_mk3_fader(d1) {
                        return DawMessage::FaderChange { fader, value: d2 };
                    }
                }
            }

            if let Some(button) = buttons.lookup(ch, d1) {
                DawMessage::Button {
                    button,
                    pressed: d2 > 0,
                    value: d2,
                }
            } else {
                DawMessage::Unknown
            }
        }
        _ => DawMessage::Unknown,
    }
}

/// Target for an LED state update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum LedTarget {
    Pad(u8),
    Button(ButtonAddress),
}

/// Mode + palette index (`0..=127`) + optional 24-bit RGB override for an LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LedState {
    pub mode: LedMode,
    pub color: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<(u8, u8, u8)>,
}

impl LedState {
    #[inline]
    pub const fn new(mode: LedMode, color: u8) -> Self {
        Self {
            mode,
            color: color & 0x7F,
            rgb: None,
        }
    }

    #[inline]
    pub fn rgb(mode: LedMode, r: u8, g: u8, b: u8) -> Self {
        Self {
            mode,
            color: nearest_palette_index(r, g, b),
            rgb: Some((r, g, b)),
        }
    }

    #[inline]
    pub const fn solid(color: u8) -> Self {
        Self::new(LedMode::Solid, color)
    }

    #[inline]
    pub const fn off() -> Self {
        Self::solid(0)
    }
}

/// Tracks the last transmitted `LedState` per pad and control button to
/// suppress redundant MIDI writes, with `flush_all()` for initial paint and hotplug recovery.
#[derive(Debug, Clone, Default)]
pub struct LedCache {
    pads: [Option<LedState>; PAD_COUNT],
    buttons: BTreeMap<ButtonAddress, (ButtonLedKind, LedState)>,
}

impl LedCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all cached pad and button states.
    pub fn clear(&mut self) {
        self.pads = [None; PAD_COUNT];
        self.buttons.clear();
    }

    /// Clear cached pad states (e.g. when switching between Session and Drum pad layouts).
    pub fn clear_pads(&mut self) {
        self.pads = [None; PAD_COUNT];
    }

    /// Update the desired LED state for a target. Returns `Some([u8; 3])` only when the
    /// state changed compared to the last cached transmission.
    pub fn set(&mut self, target: LedTarget, state: LedState) -> Option<[u8; 3]> {
        let normalized = LedState {
            mode: state.mode,
            color: state.color & 0x7F,
            rgb: state.rgb,
        };
        match target {
            LedTarget::Pad(pad) => {
                let idx = usize::from(pad);
                if idx >= PAD_COUNT {
                    return None;
                }
                if self.pads[idx] == Some(normalized) {
                    return None;
                }
                self.pads[idx] = Some(normalized);
                encode_pad_led(pad, normalized.mode, normalized.color)
            }
            LedTarget::Button(addr) => {
                let kind = self.buttons.get(&addr).map_or_else(
                    || {
                        if addr.channel == 0 {
                            ButtonLedKind::Rgb
                        } else {
                            ButtonLedKind::DirectChannel
                        }
                    },
                    |(k, _)| *k,
                );
                self.set_button_with_kind(addr, kind, normalized.mode, normalized.color)
            }
        }
    }

    /// Update a pad LED with full `LedState` (including optional 24-bit RGB) for `model` and `layout`.
    pub fn set_pad_state(
        &mut self,
        model: DeviceModel,
        layout: PadLayout,
        pad: u8,
        state: LedState,
    ) -> Option<Vec<u8>> {
        let idx = usize::from(pad);
        if idx >= PAD_COUNT {
            return None;
        }
        let normalized = LedState {
            mode: state.mode,
            color: state.color & 0x7F,
            rgb: state.rgb,
        };
        if self.pads[idx] == Some(normalized) {
            return None;
        }
        self.pads[idx] = Some(normalized);
        encode_pad_led_message(model, pad, layout, normalized)
    }

    /// Update a control button LED with full `LedState` and `ButtonLedKind` for `model`.
    pub fn set_button_state_with_kind(
        &mut self,
        model: DeviceModel,
        addr: ButtonAddress,
        kind: ButtonLedKind,
        state: LedState,
    ) -> Option<Vec<u8>> {
        let normalized = LedState {
            mode: state.mode,
            color: state.color & 0x7F,
            rgb: state.rgb,
        };
        if self.buttons.get(&addr) == Some(&(kind, normalized)) {
            return None;
        }
        self.buttons.insert(addr, (kind, normalized));
        encode_button_led_message(model, addr, kind, normalized)
    }

    /// Convenience helper for updating a Session pad LED.
    #[inline]
    pub fn set_pad(&mut self, pad: u8, mode: LedMode, color: u8) -> Option<[u8; 3]> {
        self.set(LedTarget::Pad(pad), LedState::new(mode, color))
    }

    /// Convenience helper for updating a control button LED (inferring RGB vs DirectChannel).
    #[inline]
    pub fn set_button(&mut self, addr: ButtonAddress, mode: LedMode, color: u8) -> Option<[u8; 3]> {
        self.set(LedTarget::Button(addr), LedState::new(mode, color))
    }

    /// Update a control button LED with an explicit `ButtonLedKind` (supporting MK4 monochrome).
    pub fn set_button_with_kind(
        &mut self,
        addr: ButtonAddress,
        kind: ButtonLedKind,
        mode: LedMode,
        color: u8,
    ) -> Option<[u8; 3]> {
        let normalized = LedState::new(mode, color);
        if self.buttons.get(&addr) == Some(&(kind, normalized)) {
            return None;
        }
        self.buttons.insert(addr, (kind, normalized));
        encode_button_led_for_kind(addr, kind, normalized.mode, normalized.color)
    }

    /// Read the cached state of a target, if any.
    pub fn get(&self, target: LedTarget) -> Option<LedState> {
        match target {
            LedTarget::Pad(pad) => self.pads.get(usize::from(pad)).copied().flatten(),
            LedTarget::Button(addr) => self.buttons.get(&addr).map(|(_, st)| *st),
        }
    }

    /// Snapshot of all 16 pad LED states as `(LedMode, color)` pairs (defaulting uncached pads to off).
    pub fn pad_snapshot(&self) -> [(LedMode, u8); PAD_COUNT] {
        let mut out = [(LedMode::Solid, 0u8); PAD_COUNT];
        for (dst, slot) in out.iter_mut().zip(self.pads.iter()) {
            if let Some(st) = slot {
                *dst = (st.mode, st.color);
            }
        }
        out
    }

    /// Snapshot of optional 24-bit RGB overrides for all 16 pads.
    pub fn pad_rgb_snapshot(&self) -> [Option<(u8, u8, u8)>; PAD_COUNT] {
        let mut out = [None; PAD_COUNT];
        for (dst, slot) in out.iter_mut().zip(self.pads.iter()) {
            if let Some(st) = slot {
                *dst = st.rgb;
            }
        }
        out
    }

    /// Invoke `f` with the encoded MIDI message for every cached LED (zero allocation).
    pub fn for_each_flush(&self, mut f: impl FnMut([u8; 3])) {
        for (idx, slot) in self.pads.iter().enumerate() {
            if let Some(state) = slot {
                if let Some(bytes) = encode_pad_led(idx as u8, state.mode, state.color) {
                    f(bytes);
                }
            }
        }
        for (&addr, &(kind, state)) in &self.buttons {
            if let Some(bytes) = encode_button_led_for_kind(addr, kind, state.mode, state.color) {
                f(bytes);
            }
        }
    }

    /// Invoke `f` with the encoded MIDI/SysEx message for every cached LED using `model` and `layout`.
    pub fn for_each_flush_for_model(
        &self,
        model: DeviceModel,
        layout: PadLayout,
        mut f: impl FnMut(&[u8]),
    ) {
        for (idx, slot) in self.pads.iter().enumerate() {
            if let Some(state) = slot {
                if let Some(bytes) = encode_pad_led_message(model, idx as u8, layout, *state) {
                    f(&bytes);
                }
            }
        }
        for (&addr, &(kind, state)) in &self.buttons {
            if let Some(bytes) = encode_button_led_message(model, addr, kind, state) {
                f(&bytes);
            }
        }
    }

    /// Return all cached LED MIDI messages for initial paint or hotplug recovery.
    pub fn flush_all(&self) -> Vec<[u8; 3]> {
        let mut out = Vec::with_capacity(PAD_COUNT + self.buttons.len());
        self.for_each_flush(|msg| out.push(msg));
        out
    }
}

/// Resolve a Launchkey palette name to its `0..=127` index.
pub fn named_palette_color(name: &str) -> Option<u8> {
    match name.to_ascii_lowercase().as_str() {
        "off" | "black" => Some(0),
        "dim_white" | "gray" | "grey" => Some(1),
        "white" => Some(3),
        "red" => Some(5),
        "dim_red" => Some(7),
        "orange" => Some(9),
        "amber" | "yellow" => Some(13),
        "lime" => Some(17),
        "green" => Some(21),
        "dim_green" => Some(23),
        "mint" => Some(29),
        "cyan" => Some(37),
        "sky" => Some(41),
        "blue" => Some(45),
        "dim_blue" => Some(47),
        "purple" => Some(49),
        "violet" | "magenta" => Some(53),
        "pink" => Some(57),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daw_init_and_exit_bytes() {
        assert_eq!(DAW_MODE_ENTER, [0x9F, 0x0C, 0x7F]);
        assert_eq!(DAW_MODE_EXIT, [0x9F, 0x0C, 0x00]);
        assert_eq!(encode_pad_layout(PadLayout::Custom), [0xBF, 0x03, 0x00]);
        assert_eq!(encode_pad_layout(PadLayout::Drum), [0xBF, 0x03, 0x01]);
        assert_eq!(encode_pad_layout(PadLayout::Session), [0xBF, 0x03, 0x02]);
        assert_eq!(encode_pot_mode(PotMode::Volume), [0xBF, 0x09, 0x01]);
        assert_eq!(encode_pot_mode(PotMode::Device), [0xBF, 0x09, 0x02]);
        assert_eq!(encode_pot_mode(PotMode::Pan), [0xBF, 0x09, 0x03]);
        assert_eq!(encode_pot_mode(PotMode::SendA), [0xBF, 0x09, 0x04]);
        assert_eq!(encode_pot_mode(PotMode::SendB), [0xBF, 0x09, 0x05]);
    }

    #[test]
    fn mk4_mode_encoding_and_decoding() {
        assert_eq!(
            encode_pad_layout_for_model(DeviceModel::MiniMk4, PadLayout::Session),
            [0xB6, 0x1D, 0x02]
        );
        assert_eq!(
            encode_pot_mode_for_model(DeviceModel::Mk4Full, PotMode::Device),
            Some([0xB6, 0x1E, 0x02])
        );
        assert_eq!(
            encode_pot_mode_for_model(DeviceModel::Mk4Full, PotMode::Volume),
            Some([0xB6, 0x1E, 0x01])
        );
        assert_eq!(
            encode_pot_mode_for_model(DeviceModel::Mk4Full, PotMode::Transport),
            Some([0xB6, 0x1E, 0x05])
        );
        assert_eq!(
            encode_pot_mode_for_model(DeviceModel::Mk4Full, PotMode::Custom),
            Some([0xB6, 0x1E, 0x06])
        );
        assert_eq!(
            encode_pot_mode_for_model(DeviceModel::Mk4Full, PotMode::Pan),
            None
        );
        assert_eq!(encode_fader_mode(FaderMode::Volume), [0xB6, 0x1F, 0x01]);
        assert_eq!(encode_fader_mode(FaderMode::Custom4), [0xB6, 0x1F, 0x09]);
        assert_eq!(encode_pot_value_feedback(0, 64), Some([0xBF, 21, 64]));
        assert_eq!(encode_pot_value_feedback(8, 64), None);

        let map = ButtonMap::for_model(DeviceModel::Mk4Full);
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB6, 0x1E, 0x05], &map),
            DawMessage::PotModeChanged(PotMode::Transport)
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB6, 0x1F, 0x01], &map),
            DawMessage::FaderModeChanged(FaderMode::Volume)
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB6, 0x1D, 0x02], &map),
            DawMessage::PadLayoutChanged(PadLayout::Session)
        );
    }

    #[test]
    fn mk4_button_maps_relative_encoders_and_faders() {
        // Mini MK4 swaps TrackLeft (102) and TrackRight (103) compared to Regular MK4.
        let mini_map = ButtonMap::for_model(DeviceModel::MiniMk4);
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk4, &[0xB0, 102, 127], &mini_map),
            DawMessage::Button {
                button: ControlButton::TrackLeft,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk4, &[0xB0, 103, 127], &mini_map),
            DawMessage::Button {
                button: ControlButton::TrackRight,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk4, &[0xB0, 51, 127], &mini_map),
            DawMessage::Button {
                button: ControlButton::EncoderUp,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk4, &[0xB6, 63, 127], &mini_map),
            DawMessage::Button {
                button: ControlButton::Shift,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk4, &[0xB6, 72, 127], &mini_map),
            DawMessage::Button {
                button: ControlButton::Shift,
                pressed: true,
                value: 127
            }
        );

        let full_map = ButtonMap::for_model(DeviceModel::Mk4Full);
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB0, 103, 127], &full_map),
            DawMessage::Button {
                button: ControlButton::TrackLeft,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB0, 37, 127], &full_map),
            DawMessage::Button {
                button: ControlButton::FaderButton1,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xB0, 45, 127], &full_map),
            DawMessage::Button {
                button: ControlButton::FaderButtonMode,
                pressed: true,
                value: 127
            }
        );

        // Relative encoders (CC 85..=92, pivot 64)
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xBF, 85, 65], &full_map),
            DawMessage::PotRelative { pot: 0, delta: 1 }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xBF, 92, 62], &full_map),
            DawMessage::PotRelative { pot: 7, delta: -2 }
        );

        // Faders (CC 5..=13)
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xBF, 5, 100], &full_map),
            DawMessage::FaderChange {
                fader: 0,
                value: 100
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xBF, 13, 127], &full_map),
            DawMessage::FaderChange {
                fader: 8,
                value: 127
            }
        );

        // Device inquiry reply
        let inquiry = [
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x20, 0x29, 0x45, 0x01, 0x00, 0x00, 0xF7,
        ];
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Compact, &inquiry, &full_map),
            DawMessage::DeviceInquiryReply(DeviceModel::Mk4Full)
        );
    }

    #[test]
    fn session_pad_note_bijection() {
        let expected_top: Vec<u8> = (96..=103).collect();
        let expected_bottom: Vec<u8> = (112..=119).collect();

        for pad in 0..16u8 {
            let note = session_pad_to_note(pad).expect("valid pad index");
            if pad < 8 {
                assert_eq!(note, expected_top[pad as usize]);
            } else {
                assert_eq!(note, expected_bottom[(pad - 8) as usize]);
            }
            assert_eq!(note_to_session_pad(note), Some(pad));
        }

        assert_eq!(session_pad_to_note(16), None);
        assert_eq!(session_pad_to_note(255), None);
        for note in 0..=127u8 {
            let valid = (96..=103).contains(&note) || (112..=119).contains(&note);
            assert_eq!(note_to_session_pad(note).is_some(), valid);
        }
    }

    #[test]
    fn note_names_match_standard_convention() {
        assert_eq!(midi_note_name(0), "C-1");
        assert_eq!(midi_note_name(36), "C2");
        assert_eq!(midi_note_name(60), "C4");
        assert_eq!(midi_note_name(69), "A4");
        assert_eq!(midi_note_name(127), "G9");
    }

    #[test]
    fn led_channel_encoding_and_mk4_monochrome() {
        assert_eq!(
            encode_pad_led(0, LedMode::Solid, 21),
            Some([0x90, 0x60, 21])
        );
        assert_eq!(
            encode_pad_led(0, LedMode::Flashing, 5),
            Some([0x91, 0x60, 5])
        );
        assert_eq!(
            encode_pad_led(0, LedMode::Pulsing, 45),
            Some([0x92, 0x60, 45])
        );
        assert_eq!(
            encode_pad_led(15, LedMode::Solid, 0xFF),
            Some([0x90, 0x77, 0x7F])
        );
        assert_eq!(encode_pad_led(16, LedMode::Solid, 5), None);

        assert_eq!(
            encode_button_led(BTN_SCENE_LAUNCH, LedMode::Solid, 21),
            [0xB0, 104, 21]
        );
        assert_eq!(
            encode_button_led(BTN_SCENE_LAUNCH, LedMode::Flashing, 21),
            [0xB1, 104, 21]
        );
        assert_eq!(
            encode_button_led(BTN_STOP_SOLO_MUTE, LedMode::Pulsing, 5),
            [0xB2, 105, 5]
        );
        assert_eq!(
            encode_button_led(BTN_PLAY, LedMode::Solid, 127),
            [0xBF, 115, 127]
        );

        // MK4 monochrome button LEDs use Channel 4 (0xB3) for solid brightness (0/32/127)
        let play_mk4 = ButtonAddress {
            channel: 0,
            cc: 115,
        };
        assert_eq!(
            encode_button_led_for_kind(play_mk4, ButtonLedKind::Monochrome, LedMode::Solid, 0),
            Some([0xB3, 115, 0])
        );
        assert_eq!(
            encode_button_led_for_kind(play_mk4, ButtonLedKind::Monochrome, LedMode::Solid, 23),
            Some([0xB3, 115, 32]) // dim_green -> dim
        );
        assert_eq!(
            encode_button_led_for_kind(play_mk4, ButtonLedKind::Monochrome, LedMode::Solid, 21),
            Some([0xB3, 115, 127]) // bright green -> full
        );
        assert_eq!(
            encode_button_led_for_kind(play_mk4, ButtonLedKind::Monochrome, LedMode::Flashing, 5),
            Some([0xB1, 115, 127])
        );
        assert_eq!(
            encode_button_led_for_kind(play_mk4, ButtonLedKind::None, LedMode::Solid, 21),
            None
        );
    }

    #[test]
    fn led_cache_diffing_and_flush() {
        let mut cache = LedCache::new();

        assert_eq!(cache.set_pad(0, LedMode::Solid, 21), Some([0x90, 0x60, 21]));
        assert_eq!(cache.set_pad(0, LedMode::Solid, 21), None);
        assert_eq!(
            cache.set_pad(0, LedMode::Flashing, 21),
            Some([0x91, 0x60, 21])
        );
        assert_eq!(cache.set_pad(0, LedMode::Flashing, 21), None);
        assert_eq!(
            cache.set_pad(0, LedMode::Flashing, 5),
            Some([0x91, 0x60, 5])
        );
        assert_eq!(
            cache.set_pad(8, LedMode::Pulsing, 45),
            Some([0x92, 0x70, 45])
        );
        assert_eq!(
            cache.set_button(BTN_SCENE_LAUNCH, LedMode::Solid, 13),
            Some([0xB0, 104, 13])
        );
        assert_eq!(cache.set_button(BTN_SCENE_LAUNCH, LedMode::Solid, 13), None);
        assert_eq!(
            cache.set_button_with_kind(
                ButtonAddress {
                    channel: 0,
                    cc: 115
                },
                ButtonLedKind::Monochrome,
                LedMode::Solid,
                21
            ),
            Some([0xB3, 115, 127])
        );

        assert_eq!(
            cache.flush_all(),
            vec![
                [0x91, 0x60, 5],
                [0x92, 0x70, 45],
                [0xB0, 104, 13],
                [0xB3, 115, 127]
            ]
        );
    }

    #[test]
    fn decode_daw_messages_and_button_overrides() {
        let mut map = ButtonMap::default();
        assert_eq!(
            decode_daw_message(&[0x90, 0x60, 100], &map),
            DawMessage::PadNoteOn {
                pad: 0,
                velocity: 100
            }
        );
        assert_eq!(
            decode_daw_message(&[0x90, 0x60, 0], &map),
            DawMessage::PadNoteOff {
                pad: 0,
                velocity: 0
            }
        );
        assert_eq!(
            decode_daw_message(&[0x80, 0x77, 64], &map),
            DawMessage::PadNoteOff {
                pad: 15,
                velocity: 64
            }
        );
        assert_eq!(
            decode_daw_message(&[0xBF, 21, 64], &map),
            DawMessage::PotChange { pot: 0, value: 64 }
        );
        assert_eq!(
            decode_daw_message(&[0xBF, 28, 127], &map),
            DawMessage::PotChange { pot: 7, value: 127 }
        );
        assert_eq!(
            decode_daw_message(&[0xBF, 0x09, 0x03], &map),
            DawMessage::PotModeChanged(PotMode::Pan)
        );
        assert_eq!(
            decode_daw_message(&[0xBF, 115, 127], &map),
            DawMessage::Button {
                button: ControlButton::Play,
                pressed: true,
                value: 127,
            }
        );

        map.set(ControlButton::Play, ButtonAddress { channel: 0, cc: 50 });
        assert_eq!(
            decode_daw_message(&[0xBF, 115, 127], &map),
            DawMessage::Unknown
        );
        assert_eq!(
            decode_daw_message(&[0xB0, 50, 127], &map),
            DawMessage::Button {
                button: ControlButton::Play,
                pressed: true,
                value: 127,
            }
        );
    }

    #[test]
    fn mk3_full_faders_buttons_drum_aftertouch_and_rgb_sysex() {
        let mk3_full_map = ButtonMap::for_model(DeviceModel::Mk3Full);
        // MK3 fader layout (CC 10) and faders (CC 53..=61)
        assert_eq!(
            encode_fader_mode_for_model(DeviceModel::Mk3Full, FaderMode::Pan),
            Some([0xBF, 0x0A, 0x03])
        );
        assert_eq!(
            encode_fader_mode_for_model(DeviceModel::Mk3Compact, FaderMode::Volume),
            None
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk3Full, &[0xBF, 0x0A, 0x01], &mk3_full_map),
            DawMessage::FaderModeChanged(FaderMode::Volume)
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk3Full, &[0xBF, 53, 80], &mk3_full_map),
            DawMessage::FaderChange {
                fader: 0,
                value: 80
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk3Full, &[0xBF, 61, 127], &mk3_full_map),
            DawMessage::FaderChange {
                fader: 8,
                value: 127
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk3Full, &[0xBF, 37, 127], &mk3_full_map),
            DawMessage::Button {
                button: ControlButton::FaderButton1,
                pressed: true,
                value: 127
            }
        );
        assert_eq!(
            mk3_full_map.led_kind(ControlButton::FaderButton1),
            ButtonLedKind::Rgb
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk3Full, &[0xBF, 51, 127], &mk3_full_map),
            DawMessage::Button {
                button: ControlButton::DeviceSelect,
                pressed: true,
                value: 127
            }
        );

        // Drum layout bijection & Ch 10..12 LED encoding
        assert_eq!(drum_pad_to_note(0), Some(40));
        assert_eq!(drum_pad_to_note(8), Some(36));
        assert_eq!(note_to_drum_pad(36), Some(8));
        assert_eq!(note_to_drum_pad(51), Some(7));
        assert_eq!(
            encode_pad_led_for_layout(8, PadLayout::Drum, LedMode::Solid, 21),
            Some([0x99, 36, 21])
        );
        assert_eq!(
            encode_pad_led_for_layout(0, PadLayout::Drum, LedMode::Flashing, 5),
            Some([0x9A, 40, 5])
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0x99, 36, 100], &mk3_full_map),
            DawMessage::PadNoteOn {
                pad: 8,
                velocity: 100
            }
        );

        // Polyphonic Aftertouch (Session & Drum) and Channel Pressure
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xA0, 0x60, 77], &mk3_full_map),
            DawMessage::PadPolyAftertouch {
                pad: 0,
                pressure: 77
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::Mk4Full, &[0xA9, 36, 88], &mk3_full_map),
            DawMessage::PadPolyAftertouch {
                pad: 8,
                pressure: 88
            }
        );
        assert_eq!(
            decode_daw_message_for_model(DeviceModel::MiniMk3, &[0xD0, 64], &mk3_full_map),
            DawMessage::PadChannelPressure { pressure: 64 }
        );

        // MK4 24-bit RGB SysEx vs MK3 palette fallback
        let rgb_state = LedState::rgb(LedMode::Solid, 255, 128, 64);
        assert_eq!(
            encode_pad_led_message(DeviceModel::MiniMk4, 0, PadLayout::Session, rgb_state),
            Some(vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x13, 0x01, 0x43, 0x60, 0x7F, 0x40, 0x20, 0xF7
            ])
        );
        let mk3_msg =
            encode_pad_led_message(DeviceModel::MiniMk3, 0, PadLayout::Session, rgb_state).unwrap();
        assert_eq!(mk3_msg.len(), 3);
        assert_eq!(mk3_msg[0], 0x90);
        assert_eq!(mk3_msg[1], 0x60);
    }
}
