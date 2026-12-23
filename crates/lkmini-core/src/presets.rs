use crate::config::{OscArgValue, TriggerMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscPresetGroup {
    Reaper,
    Renoise,
}

impl OscPresetGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Reaper => "REAPER (Default.ReaperOSC)",
            Self::Renoise => "Renoise (GlobalOscActions)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OscPresetKind {
    PadOrButton,
    Pot,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StaticOscArg {
    Bool(bool),
    Int(i32),
    Float(f32),
    Str(&'static str),
}

impl StaticOscArg {
    pub fn to_arg_value(self) -> OscArgValue {
        match self {
            Self::Bool(b) => OscArgValue::Bool(b),
            Self::Int(i) => OscArgValue::Int(i),
            Self::Float(f) => OscArgValue::Float(f),
            Self::Str(s) => OscArgValue::String(s.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OscPreset {
    pub group: OscPresetGroup,
    pub kind: OscPresetKind,
    pub name: &'static str,
    pub address: &'static str,
    pub args: &'static [StaticOscArg],
    pub off_args: Option<&'static [StaticOscArg]>,
    pub mode: TriggerMode,
    pub feedback_address: Option<&'static str>,
    pub min: f32,
    pub max: f32,
}

impl OscPreset {
    pub fn default_args(&self) -> Vec<OscArgValue> {
        self.args
            .iter()
            .copied()
            .map(StaticOscArg::to_arg_value)
            .collect()
    }

    pub fn default_off_args(&self) -> Option<Vec<OscArgValue>> {
        self.off_args.map(|slice| {
            slice
                .iter()
                .copied()
                .map(StaticOscArg::to_arg_value)
                .collect()
        })
    }
}

const FLOAT_ONE: &[StaticOscArg] = &[StaticOscArg::Float(1.0)];
const BOOL_TRUE: &[StaticOscArg] = &[StaticOscArg::Bool(true)];
const BOOL_FALSE: &[StaticOscArg] = &[StaticOscArg::Bool(false)];
const INT_ONE: &[StaticOscArg] = &[StaticOscArg::Int(1)];

/// Static catalog of protocol-level OSC presets for REAPER and Renoise.
pub const OSC_PRESETS: &[OscPreset] = &[
    // --- REAPER: Transport & Actions ---
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Play",
        address: "/play",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/play"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Stop",
        address: "/stop",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/stop"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Record",
        address: "/record",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/record"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Loop / Repeat",
        address: "/repeat",
        args: FLOAT_ONE,
        off_args: Some(FLOAT_ONE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/repeat"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Metronome / Click",
        address: "/click",
        args: FLOAT_ONE,
        off_args: Some(FLOAT_ONE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/click"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Trigger Action ID (e.g. 40044)",
        address: "/action/40044",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Previous Track",
        address: "/device/track/-",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Next Track",
        address: "/device/track/+",
        args: FLOAT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Track 1 Mute Toggle",
        address: "/track/1/mute/toggle",
        args: FLOAT_ONE,
        off_args: Some(FLOAT_ONE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/track/1/mute"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Track 1 Solo Toggle",
        address: "/track/1/solo/toggle",
        args: FLOAT_ONE,
        off_args: Some(FLOAT_ONE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/track/1/solo"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::PadOrButton,
        name: "Track 1 Record Arm Toggle",
        address: "/track/1/recarm/toggle",
        args: FLOAT_ONE,
        off_args: Some(FLOAT_ONE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/track/1/recarm"),
        min: 0.0,
        max: 1.0,
    },
    // --- REAPER: Continuous Pots ---
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::Pot,
        name: "Track 1 Volume",
        address: "/track/1/volume",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/track/1/volume"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::Pot,
        name: "Track 1 Pan",
        address: "/track/1/pan",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/track/1/pan"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::Pot,
        name: "Track 1 Send 1 Volume",
        address: "/track/1/send/1/volume",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/track/1/send/1/volume"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Reaper,
        kind: OscPresetKind::Pot,
        name: "Focused FX Param 1",
        address: "/fxparam/1/value",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/fxparam/1/value"),
        min: 0.0,
        max: 1.0,
    },
    // --- Renoise: Transport, Pattern & Tracks ---
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Transport Start",
        address: "/renoise/transport/start",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Transport Stop",
        address: "/renoise/transport/stop",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Transport Continue",
        address: "/renoise/transport/continue",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Edit Mode Toggle",
        address: "/renoise/song/edit_mode",
        args: BOOL_TRUE,
        off_args: Some(BOOL_FALSE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/renoise/song/edit_mode"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Pattern Loop Toggle",
        address: "/renoise/transport/loop/pattern",
        args: BOOL_TRUE,
        off_args: Some(BOOL_FALSE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/renoise/transport/loop/pattern"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Metronome Toggle",
        address: "/renoise/transport/record/metronome",
        args: BOOL_TRUE,
        off_args: Some(BOOL_FALSE),
        mode: TriggerMode::Toggle,
        feedback_address: Some("/renoise/transport/record/metronome"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Trigger Sequence Slot 1",
        address: "/renoise/song/sequence/trigger",
        args: INT_ONE,
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Track 1 Mute",
        address: "/renoise/song/track/1/mute",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Track 1 Solo",
        address: "/renoise/song/track/1/solo",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::PadOrButton,
        name: "Audio/MIDI Panic",
        address: "/renoise/transport/panic",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: None,
        min: 0.0,
        max: 1.0,
    },
    // --- Renoise: Continuous Pots ---
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::Pot,
        name: "Track 1 Pre-FX Volume",
        address: "/renoise/song/track/1/prefx_volume",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/renoise/song/track/1/prefx_volume"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::Pot,
        name: "Track 1 Pre-FX Panning",
        address: "/renoise/song/track/1/prefx_panning",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/renoise/song/track/1/prefx_panning"),
        min: 0.0,
        max: 1.0,
    },
    OscPreset {
        group: OscPresetGroup::Renoise,
        kind: OscPresetKind::Pot,
        name: "Track 1 Device 1 Param 1",
        address: "/renoise/song/track/1/device/1/parameter/1",
        args: &[],
        off_args: None,
        mode: TriggerMode::Momentary,
        feedback_address: Some("/renoise/song/track/1/device/1/parameter/1"),
        min: 0.0,
        max: 1.0,
    },
];

pub fn presets_for(kind: OscPresetKind) -> impl Iterator<Item = &'static OscPreset> {
    OSC_PRESETS.iter().filter(move |p| p.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_osc_presets_have_valid_addresses_and_ranges() {
        assert!(!OSC_PRESETS.is_empty());
        for preset in OSC_PRESETS {
            assert!(!preset.name.is_empty());
            assert!(
                preset.address.starts_with('/') && preset.address.len() > 1,
                "invalid preset address: {}",
                preset.address
            );
            if let Some(fb) = preset.feedback_address {
                assert!(
                    fb.starts_with('/') && fb.len() > 1,
                    "invalid feedback address: {fb}"
                );
            }
            assert!(
                (preset.max - preset.min).abs() > f32::EPSILON,
                "preset {} must have non-zero range",
                preset.name
            );
        }

        assert!(presets_for(OscPresetKind::PadOrButton).count() >= 10);
        assert!(presets_for(OscPresetKind::Pot).count() >= 5);
    }
}
