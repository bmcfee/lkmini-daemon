use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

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

/// CC number on Ch 16 to select pad layout.
pub const CC_PAD_LAYOUT: u8 = 0x03;
/// CC number on Ch 16 to select or report pot mode.
pub const CC_POT_MODE: u8 = 0x09;

/// First CC number for rotary pots 1..=8 in DAW modes (Ch 16, CC 21..=28).
pub const POT_CC_START: u8 = 0x15; // 21
/// Last CC number for rotary pots 1..=8 in DAW modes (Ch 16, CC 21..=28).
pub const POT_CC_END: u8 = 0x1C; // 28
/// Total number of hardware rotary pots.
pub const POT_COUNT: usize = 8;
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

/// Named control buttons on the Launchkey Mini MK3.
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
        };
        f.write_str(name)
    }
}

/// Runtime-overridable mapping between `ControlButton` names and Port 2 `(channel, cc)` pairs.
#[derive(Debug, Clone)]
pub struct ButtonMap {
    by_button: BTreeMap<ControlButton, ButtonAddress>,
    by_addr: BTreeMap<ButtonAddress, ControlButton>,
}

impl Default for ButtonMap {
    fn default() -> Self {
        let mut map = Self {
            by_button: BTreeMap::new(),
            by_addr: BTreeMap::new(),
        };
        let defaults = [
            (ControlButton::Play, BTN_PLAY),
            (ControlButton::Record, BTN_RECORD),
            (ControlButton::CaptureMidi, BTN_CAPTURE_MIDI),
            (ControlButton::SceneLaunch, BTN_SCENE_LAUNCH),
            (ControlButton::StopSoloMute, BTN_STOP_SOLO_MUTE),
            (ControlButton::TrackLeft, BTN_TRACK_LEFT),
            (ControlButton::TrackRight, BTN_TRACK_RIGHT),
            (ControlButton::ShiftSceneUp, BTN_SHIFT_SCENE_UP),
            (ControlButton::ShiftSceneDown, BTN_SHIFT_SCENE_DOWN),
            (ControlButton::Shift, BTN_SHIFT),
        ];
        for (btn, addr) in defaults {
            map.set(btn, addr);
        }
        map
    }
}

impl ButtonMap {
    /// Override or insert a button's `(channel, cc)` address.
    pub fn set(&mut self, button: ControlButton, addr: ButtonAddress) {
        if let Some(old_addr) = self.by_button.insert(button, addr) {
            if self.by_addr.get(&old_addr) == Some(&button) {
                self.by_addr.remove(&old_addr);
            }
        }
        self.by_addr.insert(addr, button);
    }

    /// Look up the logical control button for an incoming CC on `(channel, cc)`.
    pub fn lookup(&self, channel: u8, cc: u8) -> Option<ControlButton> {
        self.by_addr.get(&ButtonAddress { channel, cc }).copied()
    }

    /// Look up the hardware `(channel, cc)` address for a control button.
    pub fn address(&self, button: ControlButton) -> Option<ButtonAddress> {
        self.by_button.get(&button).copied()
    }
}

/// Hardware pad layout mode (`[0xBF, 0x03, mode]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PadLayout {
    Custom = 0x00,
    Drum = 0x01,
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
}

/// Hardware rotary pot mode (`[0xBF, 0x09, mode]`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PotMode {
    Custom = 0x00,
    Volume = 0x01,
    #[default]
    Device = 0x02,
    Pan = 0x03,
    SendA = 0x04,
    SendB = 0x05,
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

    pub fn from_byte(val: u8) -> Option<Self> {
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

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Volume => "Volume",
            Self::Device => "Device",
            Self::Pan => "Pan",
            Self::SendA => "Send A",
            Self::SendB => "Send B",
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
        };
        f.write_str(name)
    }
}

/// LED lighting mode for Launchkey Mini MK3 Session pads and Ch 1 buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedMode {
    /// Channel 1 (`0x90` / `0xB0`): static color.
    #[default]
    Solid,
    /// Channel 2 (`0x91` / `0xB1`): tempo-synced flashing.
    Flashing,
    /// Channel 3 (`0x92` / `0xB2`): smooth pulsing.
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

/// Encode pad layout selection message `[0xBF, 0x03, mode]`.
#[inline]
pub const fn encode_pad_layout(layout: PadLayout) -> [u8; 3] {
    [STATUS_CC_CH16, CC_PAD_LAYOUT, layout as u8]
}

/// Encode pot mode selection message `[0xBF, 0x09, mode]`.
#[inline]
pub const fn encode_pot_mode(mode: PotMode) -> [u8; 3] {
    [STATUS_CC_CH16, CC_POT_MODE, mode as u8]
}

/// Map Session pad index (`0..=15`) to its hardware MIDI note number.
///
/// - Top row (pads `0..=7`): notes `96..=103` (`0x60..=0x67`)
/// - Bottom row (pads `8..=15`): notes `112..=119` (`0x70..=0x77`)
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

/// Encode a Session pad RGB LED message: `[0x90 | mode, note, color & 0x7F]`.
#[inline]
pub const fn encode_pad_led(pad: u8, mode: LedMode, color: u8) -> Option<[u8; 3]> {
    match session_pad_to_note(pad) {
        Some(note) => Some([mode.pad_status_byte(), note, color & 0x7F]),
        None => None,
    }
}

/// Encode a control button LED message.
///
/// Ch 1 buttons (Scene Launch, Stop/Solo/Mute) support `LedMode` via Ch 1/2/3 (`0xB0`/`0xB1`/`0xB2`).
/// Other channels (such as Ch 16 transport/navigation buttons) transmit directly on their own channel.
#[inline]
pub const fn encode_button_led(addr: ButtonAddress, mode: LedMode, color: u8) -> [u8; 3] {
    let ch = if addr.channel == 0 {
        mode.channel_offset()
    } else {
        addr.channel & 0x0F
    };
    [0xB0 | ch, addr.cc & 0x7F, color & 0x7F]
}

/// Encode any `LedTarget` update into its 3-byte MIDI message.
#[inline]
pub const fn encode_led_target(target: LedTarget, mode: LedMode, color: u8) -> Option<[u8; 3]> {
    match target {
        LedTarget::Pad(pad) => encode_pad_led(pad, mode, color),
        LedTarget::Button(addr) => Some(encode_button_led(addr, mode, color)),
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
    PotChange {
        pot: u8,
        value: u8,
    },
    PotModeChanged(PotMode),
    PadLayoutChanged(PadLayout),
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
            Self::PotChange { pot, value } => {
                write!(f, "PotChange(pot={}, val={value})", pot + 1)
            }
            Self::PotModeChanged(mode) => write!(f, "PotModeChanged({mode})"),
            Self::PadLayoutChanged(layout) => write!(f, "PadLayoutChanged({layout:?})"),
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
        (0xB0, ch) => {
            if ch == DAW_CHANNEL {
                if d1 == CC_POT_MODE {
                    if let Some(mode) = PotMode::from_byte(d2) {
                        return DawMessage::PotModeChanged(mode);
                    }
                } else if d1 == CC_PAD_LAYOUT {
                    if let Some(layout) = PadLayout::from_byte(d2) {
                        return DawMessage::PadLayoutChanged(layout);
                    }
                } else if let Some(pot) = cc_to_pot(d1) {
                    return DawMessage::PotChange { pot, value: d2 };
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

/// Mode + palette index (`0..=127`) for an LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LedState {
    pub mode: LedMode,
    pub color: u8,
}

impl LedState {
    #[inline]
    pub const fn new(mode: LedMode, color: u8) -> Self {
        Self {
            mode,
            color: color & 0x7F,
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

/// Tracks the last transmitted `(LedMode, color)` per pad and control button to
/// suppress redundant MIDI writes, with `flush_all()` for initial paint and hotplug recovery.
#[derive(Debug, Clone, Default)]
pub struct LedCache {
    pads: [Option<LedState>; PAD_COUNT],
    buttons: BTreeMap<ButtonAddress, LedState>,
}

impl LedCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update the desired LED state for a target. Returns `Some([u8; 3])` only when the
    /// state changed compared to the last cached transmission.
    pub fn set(&mut self, target: LedTarget, state: LedState) -> Option<[u8; 3]> {
        let normalized = LedState::new(state.mode, state.color);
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
                if self.buttons.get(&addr) == Some(&normalized) {
                    return None;
                }
                self.buttons.insert(addr, normalized);
                Some(encode_button_led(addr, normalized.mode, normalized.color))
            }
        }
    }

    /// Convenience helper for updating a Session pad LED.
    #[inline]
    pub fn set_pad(&mut self, pad: u8, mode: LedMode, color: u8) -> Option<[u8; 3]> {
        self.set(LedTarget::Pad(pad), LedState::new(mode, color))
    }

    /// Convenience helper for updating a control button LED.
    #[inline]
    pub fn set_button(&mut self, addr: ButtonAddress, mode: LedMode, color: u8) -> Option<[u8; 3]> {
        self.set(LedTarget::Button(addr), LedState::new(mode, color))
    }

    /// Read the cached state of a target, if any.
    pub fn get(&self, target: LedTarget) -> Option<LedState> {
        match target {
            LedTarget::Pad(pad) => self.pads.get(usize::from(pad)).copied().flatten(),
            LedTarget::Button(addr) => self.buttons.get(&addr).copied(),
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

    /// Invoke `f` with the encoded MIDI message for every cached LED (zero allocation).
    pub fn for_each_flush(&self, mut f: impl FnMut([u8; 3])) {
        for (idx, slot) in self.pads.iter().enumerate() {
            if let Some(state) = slot {
                if let Some(bytes) = encode_pad_led(idx as u8, state.mode, state.color) {
                    f(bytes);
                }
            }
        }
        for (&addr, &state) in &self.buttons {
            f(encode_button_led(addr, state.mode, state.color));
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
    fn led_channel_encoding() {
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
            cache.flush_all(),
            vec![[0x91, 0x60, 5], [0x92, 0x70, 45], [0xB0, 104, 13]]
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
}
