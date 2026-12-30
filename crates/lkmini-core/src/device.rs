use serde::{Deserialize, Serialize};
use std::fmt;

use crate::protocol::{FaderMode, PotMode};

/// Universal Non-Realtime MIDI Device Inquiry request (`F0 7E 7F 06 01 F7`).
pub const UNIVERSAL_DEVICE_INQUIRY: [u8; 6] = [0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7];

/// SysEx header for Launchkey MK3 regular models (25, 37, 49 & 61 keys).
pub const MK3_REGULAR_SYSEX_HEADER: [u8; 6] = [0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F];

/// SysEx header for Launchkey MK3 88.
pub const MK3_88_SYSEX_HEADER: [u8; 6] = [0xF0, 0x00, 0x20, 0x29, 0x02, 0x12];

/// SysEx header for Launchkey Mini MK4 (25 & 37 keys).
pub const MK4_MINI_SYSEX_HEADER: [u8; 6] = [0xF0, 0x00, 0x20, 0x29, 0x02, 0x13];

/// SysEx header for regular Launchkey MK4 models (25, 37, 49, 61 & 88 keys).
pub const MK4_REGULAR_SYSEX_HEADER: [u8; 6] = [0xF0, 0x00, 0x20, 0x29, 0x02, 0x14];

/// Supported Novation Launchkey hardware models.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DeviceModel {
    /// Novation Launchkey Mini MK3.
    #[default]
    MiniMk3,
    /// Novation Launchkey MK3 Compact (25 / 37 keys, 2x16 LCD, no faders).
    Mk3Compact,
    /// Novation Launchkey MK3 Full (49 / 61 keys, 2x16 LCD, 9 faders + 9 fader buttons).
    Mk3Full,
    /// Novation Launchkey MK3 88 (88 keys, 2x16 LCD `02 12`, 9 faders + 9 fader buttons).
    Mk3Full88,
    /// Novation Launchkey Mini MK4 (25 / 37 keys).
    MiniMk4,
    /// Novation Launchkey MK4 Compact (25 / 37 keys, no faders).
    Mk4Compact,
    /// Novation Launchkey MK4 Full (49 / 61 / 88 keys, 9 faders + 9 fader buttons).
    Mk4Full,
}

impl DeviceModel {
    pub const ALL: [Self; 7] = [
        Self::MiniMk3,
        Self::Mk3Compact,
        Self::Mk3Full,
        Self::Mk3Full88,
        Self::MiniMk4,
        Self::Mk4Compact,
        Self::Mk4Full,
    ];

    /// Returns `true` for any Launchkey MK4 model.
    #[inline]
    pub const fn is_mk4(self) -> bool {
        matches!(self, Self::MiniMk4 | Self::Mk4Compact | Self::Mk4Full)
    }

    /// Returns `true` for any Launchkey MK3 model.
    #[inline]
    pub const fn is_mk3(self) -> bool {
        !self.is_mk4()
    }

    /// Returns `true` if the hardware includes the 128x64 OLED display (MK4).
    #[inline]
    pub const fn has_oled(self) -> bool {
        self.is_mk4()
    }

    /// Returns `true` if the hardware includes the 2x16 character LCD display (MK3 25–88).
    #[inline]
    pub const fn has_mk3_lcd(self) -> bool {
        matches!(self, Self::Mk3Compact | Self::Mk3Full | Self::Mk3Full88)
    }

    /// Returns `true` if the hardware has any host-programmable text screen (MK3 LCD or MK4 OLED).
    #[inline]
    pub const fn has_display(self) -> bool {
        self.has_oled() || self.has_mk3_lcd()
    }

    /// Returns `true` if the hardware includes the 9-fader mixer bank (49/61/88 keys).
    #[inline]
    pub const fn has_faders(self) -> bool {
        matches!(self, Self::Mk3Full | Self::Mk3Full88 | Self::Mk4Full)
    }

    /// Returns `true` if rotary encoders are endless and accept DAW position feedback.
    #[inline]
    pub const fn has_endless_encoders(self) -> bool {
        self.is_mk4()
    }

    /// Returns `true` if the hardware supports 24-bit RGB LED SysEx (`01 43`).
    #[inline]
    pub const fn has_rgb_sysex(self) -> bool {
        self.is_mk4()
    }

    /// SysEx header bytes for models with a host-programmable display/RGB SysEx, or `None` for Mini MK3.
    #[inline]
    pub const fn sysex_header(self) -> Option<[u8; 6]> {
        match self {
            Self::MiniMk3 => None,
            Self::Mk3Compact | Self::Mk3Full => Some(MK3_REGULAR_SYSEX_HEADER),
            Self::Mk3Full88 => Some(MK3_88_SYSEX_HEADER),
            Self::MiniMk4 => Some(MK4_MINI_SYSEX_HEADER),
            Self::Mk4Compact | Self::Mk4Full => Some(MK4_REGULAR_SYSEX_HEADER),
        }
    }

    /// Full human-readable model name.
    #[inline]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::MiniMk3 => "Launchkey Mini MK3",
            Self::Mk3Compact => "Launchkey MK3 25/37",
            Self::Mk3Full => "Launchkey MK3 49/61",
            Self::Mk3Full88 => "Launchkey MK3 88",
            Self::MiniMk4 => "Launchkey Mini MK4",
            Self::Mk4Compact => "Launchkey MK4 25/37",
            Self::Mk4Full => "Launchkey MK4 49/61/88",
        }
    }

    /// Compact model badge for GUI toolbars and HUD.
    #[inline]
    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::MiniMk3 => "MK3",
            Self::Mk3Compact => "MK3 25/37",
            Self::Mk3Full => "MK3 49/61",
            Self::Mk3Full88 => "MK3 88",
            Self::MiniMk4 => "Mini MK4",
            Self::Mk4Compact => "MK4 25/37",
            Self::Mk4Full => "MK4 49/61",
        }
    }

    /// Ordered pot/encoder modes supported by this hardware model.
    #[inline]
    pub const fn supported_pot_modes(self) -> &'static [PotMode] {
        if self.is_mk4() {
            &PotMode::ALL_MK4
        } else {
            &PotMode::ALL_MK3
        }
    }

    /// Ordered fader modes supported by this hardware model (empty when no faders).
    #[inline]
    pub const fn supported_fader_modes(self) -> &'static [FaderMode] {
        match self {
            Self::Mk3Full | Self::Mk3Full88 => &FaderMode::ALL_MK3,
            Self::Mk4Full => &FaderMode::ALL_MK4,
            _ => &[],
        }
    }

    /// Infer the hardware model from an ALSA MIDI port name substring.
    pub fn from_port_name(port_name: &str) -> Option<Self> {
        let lower = port_name.to_ascii_lowercase();
        if lower.contains("mk4") {
            if lower.contains("mini") {
                Some(Self::MiniMk4)
            } else if lower.contains("49") || lower.contains("61") || lower.contains("88") {
                Some(Self::Mk4Full)
            } else {
                Some(Self::Mk4Compact)
            }
        } else if lower.contains("mk3") {
            if lower.contains("mini") {
                Some(Self::MiniMk3)
            } else if lower.contains("88") {
                Some(Self::Mk3Full88)
            } else if lower.contains("49") || lower.contains("61") {
                Some(Self::Mk3Full)
            } else {
                Some(Self::Mk3Compact)
            }
        } else if lower.contains("launchkey mini") {
            Some(Self::MiniMk3)
        } else {
            None
        }
    }

    /// Parse a MIDI Universal Device Inquiry reply (`F0 7E <dev> 06 02 00 20 29 <family_lsb> 01 ... F7`).
    pub fn from_device_inquiry(sysex: &[u8]) -> Option<Self> {
        if sysex.len() < 12
            || sysex[0] != 0xF0
            || sysex[1] != 0x7E
            || sysex[3] != 0x06
            || sysex[4] != 0x02
            || sysex[5..8] != [0x00, 0x20, 0x29]
            || sysex[9] != 0x01
        {
            return None;
        }
        match sysex[8] {
            0x02 => Some(Self::MiniMk3),
            0x34 | 0x35 => Some(Self::Mk3Compact),
            0x36 | 0x37 => Some(Self::Mk3Full),
            0x40 => Some(Self::Mk3Full88),
            0x41 | 0x42 => Some(Self::MiniMk4),
            0x43 | 0x44 => Some(Self::Mk4Compact),
            0x45..=0x47 => Some(Self::Mk4Full),
            _ => None,
        }
    }
}

impl fmt::Display for DeviceModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Configured device model preference (`auto` detects via port name & MIDI Device Inquiry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceModelSetting {
    #[default]
    Auto,
    MiniMk3,
    Mk3Compact,
    Mk3Full,
    Mk3Full88,
    MiniMk4,
    Mk4Compact,
    Mk4Full,
}

impl DeviceModelSetting {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::MiniMk3,
        Self::Mk3Compact,
        Self::Mk3Full,
        Self::Mk3Full88,
        Self::MiniMk4,
        Self::Mk4Compact,
        Self::Mk4Full,
    ];

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto-detect",
            Self::MiniMk3 => "Launchkey Mini MK3",
            Self::Mk3Compact => "Launchkey MK3 25/37",
            Self::Mk3Full => "Launchkey MK3 49/61",
            Self::Mk3Full88 => "Launchkey MK3 88",
            Self::MiniMk4 => "Launchkey Mini MK4",
            Self::Mk4Compact => "Launchkey MK4 25/37",
            Self::Mk4Full => "Launchkey MK4 49/61/88",
        }
    }

    pub const fn explicit_model(self) -> Option<DeviceModel> {
        match self {
            Self::Auto => None,
            Self::MiniMk3 => Some(DeviceModel::MiniMk3),
            Self::Mk3Compact => Some(DeviceModel::Mk3Compact),
            Self::Mk3Full => Some(DeviceModel::Mk3Full),
            Self::Mk3Full88 => Some(DeviceModel::Mk3Full88),
            Self::MiniMk4 => Some(DeviceModel::MiniMk4),
            Self::Mk4Compact => Some(DeviceModel::Mk4Compact),
            Self::Mk4Full => Some(DeviceModel::Mk4Full),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_inquiry(family_lsb: u8) -> Vec<u8> {
        vec![
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x20, 0x29, family_lsb, 0x01, 0x00, 0x00, 0x01,
            0x00, 0x02, 0x00, 0xF7,
        ]
    }

    #[test]
    fn parses_device_inquiry_for_all_supported_skus() {
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x02)),
            Some(DeviceModel::MiniMk3)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x34)),
            Some(DeviceModel::Mk3Compact)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x35)),
            Some(DeviceModel::Mk3Compact)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x36)),
            Some(DeviceModel::Mk3Full)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x37)),
            Some(DeviceModel::Mk3Full)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x40)),
            Some(DeviceModel::Mk3Full88)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x41)),
            Some(DeviceModel::MiniMk4)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x42)),
            Some(DeviceModel::MiniMk4)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x43)),
            Some(DeviceModel::Mk4Compact)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x44)),
            Some(DeviceModel::Mk4Compact)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x45)),
            Some(DeviceModel::Mk4Full)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x46)),
            Some(DeviceModel::Mk4Full)
        );
        assert_eq!(
            DeviceModel::from_device_inquiry(&mk_inquiry(0x47)),
            Some(DeviceModel::Mk4Full)
        );
    }

    #[test]
    fn rejects_invalid_or_non_novation_inquiries() {
        assert_eq!(DeviceModel::from_device_inquiry(&[0xF0, 0x7E, 0x00]), None);
        let other_mfg = [
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x01, 0x02, 0x41, 0x01, 0x00, 0x00, 0xF7,
        ];
        assert_eq!(DeviceModel::from_device_inquiry(&other_mfg), None);
        assert_eq!(DeviceModel::from_device_inquiry(&mk_inquiry(0x99)), None);
    }

    #[test]
    fn infers_model_from_alsa_port_names() {
        assert_eq!(
            DeviceModel::from_port_name("Launchkey Mini MK3:Launchkey Mini MK3 DAW 20:1"),
            Some(DeviceModel::MiniMk3)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK3 25:Launchkey MK3 25 DAW 20:1"),
            Some(DeviceModel::Mk3Compact)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK3 37:Launchkey MK3 37 DAW 20:1"),
            Some(DeviceModel::Mk3Compact)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK3 49:Launchkey MK3 49 DAW 20:1"),
            Some(DeviceModel::Mk3Full)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK3 61:Launchkey MK3 61 DAW 20:1"),
            Some(DeviceModel::Mk3Full)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK3 88:Launchkey MK3 88 DAW 20:1"),
            Some(DeviceModel::Mk3Full88)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey Mini MK4 25:Launchkey Mini MK4 25 DAW 24:1"),
            Some(DeviceModel::MiniMk4)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK4 25:Launchkey MK4 25 DAW 24:1"),
            Some(DeviceModel::Mk4Compact)
        );
        assert_eq!(
            DeviceModel::from_port_name("Launchkey MK4 49:Launchkey MK4 49 DAW 24:1"),
            Some(DeviceModel::Mk4Full)
        );
        assert_eq!(
            DeviceModel::from_port_name("Generic USB MIDI Device 16:0"),
            None
        );
    }

    #[test]
    fn model_capabilities_and_sysex_headers() {
        assert!(DeviceModel::MiniMk3.is_mk3());
        assert!(!DeviceModel::MiniMk3.has_display());
        assert!(!DeviceModel::MiniMk3.has_faders());
        assert_eq!(DeviceModel::MiniMk3.sysex_header(), None);

        assert!(DeviceModel::Mk3Compact.is_mk3());
        assert!(DeviceModel::Mk3Compact.has_mk3_lcd());
        assert!(DeviceModel::Mk3Compact.has_display());
        assert!(!DeviceModel::Mk3Compact.has_faders());
        assert_eq!(
            DeviceModel::Mk3Compact.sysex_header(),
            Some(MK3_REGULAR_SYSEX_HEADER)
        );

        assert!(DeviceModel::Mk3Full.has_mk3_lcd());
        assert!(DeviceModel::Mk3Full.has_faders());
        assert!(!DeviceModel::Mk3Full.has_rgb_sysex());
        assert_eq!(
            DeviceModel::Mk3Full.sysex_header(),
            Some(MK3_REGULAR_SYSEX_HEADER)
        );
        assert_eq!(
            DeviceModel::Mk3Full.supported_fader_modes(),
            &FaderMode::ALL_MK3
        );

        assert!(DeviceModel::Mk3Full88.has_mk3_lcd());
        assert!(DeviceModel::Mk3Full88.has_faders());
        assert_eq!(
            DeviceModel::Mk3Full88.sysex_header(),
            Some(MK3_88_SYSEX_HEADER)
        );

        assert!(DeviceModel::MiniMk4.is_mk4());
        assert!(DeviceModel::MiniMk4.has_oled());
        assert!(DeviceModel::MiniMk4.has_rgb_sysex());
        assert!(!DeviceModel::MiniMk4.has_faders());
        assert_eq!(
            DeviceModel::MiniMk4.sysex_header(),
            Some(MK4_MINI_SYSEX_HEADER)
        );

        assert!(DeviceModel::Mk4Full.has_oled());
        assert!(DeviceModel::Mk4Full.has_faders());
        assert!(DeviceModel::Mk4Full.has_endless_encoders());
        assert!(DeviceModel::Mk4Full.has_rgb_sysex());
        assert_eq!(
            DeviceModel::Mk4Full.supported_fader_modes(),
            &FaderMode::ALL_MK4
        );
    }
}
