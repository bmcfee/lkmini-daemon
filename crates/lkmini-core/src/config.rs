use rosc::OscType;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use crate::device::{DeviceModel, DeviceModelSetting};
use crate::error::{DaemonError, Result};
use crate::ipc::atomic_write_config;
use crate::palette::{format_hex_rgb, nearest_palette_index, palette_rgb, parse_hex_rgb};
use crate::protocol::{
    named_palette_color, ButtonAddress, ButtonMap, ControlButton, FaderMode, LedMode, LedState,
    PadLayout, PotMode, FADER_COUNT, MAX_CHORD_NOTES, PAD_COUNT, POT_COUNT,
};

/// Bundled REAPER (`Default.ReaperOSC`) starter configuration.
pub const REAPER_STARTER_TOML: &str = include_str!("../../../examples/reaper.toml");
/// Bundled Renoise (`GlobalOscActions.lua`) starter configuration.
pub const RENOISE_STARTER_TOML: &str = include_str!("../../../examples/renoise.toml");

/// Configurable soft-takeover strategy for rotary pots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverMode {
    /// Suppress output until the physical knob reaches or crosses `target_value`.
    #[default]
    Pickup,
    /// Immediately emit hardware values without suppression.
    PassThrough,
    /// Smoothly interpolate from `target_value` toward endpoints until caught or at 0/127.
    Scale,
}

impl TakeoverMode {
    pub const ALL: [Self; 3] = [Self::Pickup, Self::PassThrough, Self::Scale];

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Pickup => "Pickup",
            Self::PassThrough => "Pass-Through",
            Self::Scale => "Scale",
        }
    }
}

/// Default configuration path: `$XDG_CONFIG_HOME/lkmini-daemon/config.toml` or
/// `$HOME/.config/lkmini-daemon/config.toml`.
pub fn default_config_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("lkmini-daemon").join("config.toml");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("lkmini-daemon")
            .join("config.toml");
    }
    PathBuf::from("config.toml")
}

/// Launchkey LED color: either a 128-entry palette index/name (`21`, `"green"`) or a
/// 24-bit RGB hex string (`"#FF8040"`). On MK4, custom RGB values emit native RGB SysEx;
/// on MK3, they automatically map to the closest Launchkey palette index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Palette(u8),
    Rgb(u8, u8, u8),
}

impl Default for Color {
    fn default() -> Self {
        Self::Palette(0)
    }
}

impl Color {
    #[inline]
    pub const fn palette(index: u8) -> Self {
        Self::Palette(index & 0x7F)
    }

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::Rgb(r, g, b)
    }

    #[inline]
    pub fn index(self) -> u8 {
        match self {
            Self::Palette(i) => i & 0x7F,
            Self::Rgb(r, g, b) => nearest_palette_index(r, g, b),
        }
    }

    #[inline]
    pub const fn to_rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Palette(i) => palette_rgb(i),
            Self::Rgb(r, g, b) => (r, g, b),
        }
    }

    #[inline]
    pub const fn custom_rgb(self) -> Option<(u8, u8, u8)> {
        match self {
            Self::Palette(_) => None,
            Self::Rgb(r, g, b) => Some((r, g, b)),
        }
    }

    #[inline]
    pub fn to_led_state(self, mode: LedMode) -> LedState {
        match self {
            Self::Palette(i) => LedState::new(mode, i),
            Self::Rgb(r, g, b) => LedState::rgb(mode, r, g, b),
        }
    }
}

impl Serialize for Color {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match *self {
            Self::Palette(idx) => serializer.serialize_u8(idx & 0x7F),
            Self::Rgb(r, g, b) => serializer.serialize_str(&format_hex_rgb(r, g, b)),
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ColorVisitor;

        impl Visitor<'_> for ColorVisitor {
            type Value = Color;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a palette index (0..=127), a named Launchkey color, or #RRGGBB hex")
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: de::Error,
            {
                if v <= 127 {
                    Ok(Color::Palette(v as u8))
                } else {
                    Err(E::custom(format!("color index {v} exceeds 127")))
                }
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: de::Error,
            {
                if (0..=127).contains(&v) {
                    Ok(Color::Palette(v as u8))
                } else {
                    Err(E::custom(format!("color index {v} out of range 0..=127")))
                }
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Self::Value, E>
            where
                E: de::Error,
            {
                if v.trim_start().starts_with('#') {
                    return parse_hex_rgb(v)
                        .map(|(r, g, b)| Color::Rgb(r, g, b))
                        .ok_or_else(|| E::custom(format!("invalid hex RGB color '{v}'")));
                }
                named_palette_color(v)
                    .map(Color::Palette)
                    .ok_or_else(|| E::custom(format!("unknown color name '{v}'")))
            }
        }

        deserializer.deserialize_any(ColorVisitor)
    }
}

/// Top-level daemon configuration loaded from TOML.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub midi: MidiConfig,
    #[serde(default)]
    pub osc: OscConfig,
    #[serde(default)]
    pub takeover: TakeoverConfig,
    /// Profile activated at startup unless overridden by `--profile`.
    #[serde(default)]
    pub default_profile: Option<String>,
    /// Named profiles switchable via CLI or button/pad actions.
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
}

impl Config {
    /// Construct a minimal valid configuration (used when starting GUI offline without a file).
    pub fn minimal_default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert(
            "default".to_string(),
            ProfileConfig {
                default_bank: Some("bank_1".to_string()),
                default_pot_mode: PotMode::Device,
                default_pad_layout: PadLayout::Session,
                banks: vec![PadBankConfig {
                    name: "bank_1".to_string(),
                    pads: Vec::new(),
                }],
                pot_banks: Vec::new(),
                fader_banks: Vec::new(),
                buttons: BTreeMap::new(),
            },
        );
        Self {
            midi: MidiConfig::default(),
            osc: OscConfig::default(),
            takeover: TakeoverConfig::default(),
            default_profile: Some("default".to_string()),
            profiles,
        }
    }

    /// Load the bundled REAPER starter configuration.
    pub fn reaper_starter() -> Result<Self> {
        Self::parse_str(REAPER_STARTER_TOML, Path::new("examples/reaper.toml"))
    }

    /// Load the bundled Renoise starter configuration.
    pub fn renoise_starter() -> Result<Self> {
        Self::parse_str(RENOISE_STARTER_TOML, Path::new("examples/renoise.toml"))
    }

    /// Build the default combined starter configuration containing both `reaper` and `renoise`
    /// profiles so first-time users can switch DAWs without copying files manually.
    pub fn combined_starter() -> Result<Self> {
        let mut cfg = Self::reaper_starter()?;
        let renoise = Self::renoise_starter()?;
        for (name, profile) in renoise.profiles {
            cfg.profiles.entry(name).or_insert(profile);
        }
        cfg.default_profile = Some("reaper".to_string());
        cfg.validate()?;
        Ok(cfg)
    }

    /// Load `path` if it exists, or atomically create a combined starter config at `path`
    /// on first run. Returns `(config, created)`.
    pub fn load_or_init_default(path: &Path) -> Result<(Self, bool)> {
        if path.exists() {
            return Ok((Self::load(path)?, false));
        }
        let cfg = Self::combined_starter()?;
        atomic_write_config(path, &cfg)?;
        Ok((cfg, true))
    }

    /// Load and validate a configuration file from disk.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).map_err(|source| DaemonError::ConfigRead {
            path: path.to_path_buf(),
            source,
        })?;
        let cfg = Self::parse_str(&raw, path)?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Parse TOML from a string without touching the filesystem (useful for tests).
    pub fn parse_str(raw: &str, path_for_err: &Path) -> Result<Self> {
        let cfg: Self = toml::from_str(raw).map_err(|source| DaemonError::ConfigParse {
            path: path_for_err.to_path_buf(),
            source,
        })?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Build the effective `ButtonMap` for `model` by merging defaults with `midi.button_overrides`.
    pub fn build_button_map_for_model(&self, model: DeviceModel) -> ButtonMap {
        let mut map = ButtonMap::for_model(model);
        for (&btn, ov) in &self.midi.button_overrides {
            map.set(
                btn,
                ButtonAddress {
                    channel: ov.channel.saturating_sub(1),
                    cc: ov.cc,
                },
            );
        }
        map
    }

    /// Resolve the initial profile name, applying an optional CLI override.
    pub fn resolve_initial_profile(&self, cli_override: Option<&str>) -> Result<String> {
        if let Some(name) = cli_override {
            if self.profiles.contains_key(name) {
                return Ok(name.to_string());
            }
            return Err(DaemonError::ConfigValidation(format!(
                "requested profile '{name}' does not exist"
            )));
        }
        if let Some(ref name) = self.default_profile {
            if self.profiles.contains_key(name) {
                return Ok(name.clone());
            }
        }
        self.profiles
            .keys()
            .next()
            .cloned()
            .ok_or_else(|| DaemonError::ConfigValidation("no profiles configured".into()))
    }

    /// Validate all structural, range, and cross-reference invariants.
    pub fn validate(&self) -> Result<()> {
        if self.profiles.is_empty() {
            return Err(DaemonError::ConfigValidation(
                "at least one profile must be defined under [profiles.<name>]".into(),
            ));
        }

        if let Some(ref def) = self.default_profile {
            if !self.profiles.contains_key(def) {
                return Err(DaemonError::ConfigValidation(format!(
                    "default_profile '{def}' not found in profiles"
                )));
            }
        }

        if self.osc.enabled {
            self.osc.listen_addr.parse::<SocketAddr>().map_err(|e| {
                DaemonError::ConfigValidation(format!(
                    "invalid osc.listen_addr '{}': {e}",
                    self.osc.listen_addr
                ))
            })?;
            self.osc.target_addr.parse::<SocketAddr>().map_err(|e| {
                DaemonError::ConfigValidation(format!(
                    "invalid osc.target_addr '{}': {e}",
                    self.osc.target_addr
                ))
            })?;
        }

        if !self.midi.relative_step_size.is_finite()
            || !(0.001..=0.5).contains(&self.midi.relative_step_size)
        {
            return Err(DaemonError::ConfigValidation(format!(
                "midi.relative_step_size ({}) must be finite and in 0.001..=0.5",
                self.midi.relative_step_size
            )));
        }

        for (btn, ov) in &self.midi.button_overrides {
            validate_channel(ov.channel, &format!("midi.button_overrides.{btn}"))?;
            validate_u7(ov.cc, &format!("midi.button_overrides.{btn}.cc"))?;
        }

        for (profile_name, profile) in &self.profiles {
            self.validate_profile(profile_name, profile)?;
        }

        Ok(())
    }

    fn validate_profile(&self, name: &str, profile: &ProfileConfig) -> Result<()> {
        if profile.default_pad_layout == PadLayout::Custom {
            return Err(DaemonError::ConfigValidation(format!(
                "profile '{name}' default_pad_layout must be \"session\" or \"drum\""
            )));
        }
        if profile.banks.is_empty() {
            return Err(DaemonError::ConfigValidation(format!(
                "profile '{name}' must define at least one pad bank"
            )));
        }

        let mut bank_names = HashSet::new();
        for bank in &profile.banks {
            if bank.name.trim().is_empty() {
                return Err(DaemonError::ConfigValidation(format!(
                    "profile '{name}' contains a bank with an empty name"
                )));
            }
            if !bank_names.insert(bank.name.as_str()) {
                return Err(DaemonError::ConfigValidation(format!(
                    "profile '{name}' has duplicate bank name '{}'",
                    bank.name
                )));
            }
        }

        if let Some(ref def_bank) = profile.default_bank {
            if !bank_names.contains(def_bank.as_str()) {
                return Err(DaemonError::ConfigValidation(format!(
                    "profile '{name}' default_bank '{def_bank}' does not exist"
                )));
            }
        }

        for bank in &profile.banks {
            let mut seen_pads = [false; PAD_COUNT];
            for entry in &bank.pads {
                let ctx = format!("profile '{name}' bank '{}' pad {}", bank.name, entry.pad);
                if usize::from(entry.pad) >= PAD_COUNT {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: pad index must be in 0..=15"
                    )));
                }
                if seen_pads[usize::from(entry.pad)] {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: duplicate pad definition"
                    )));
                }
                seen_pads[usize::from(entry.pad)] = true;
                self.validate_pad_action(&entry.action, &bank_names, &ctx)?;
            }
        }

        for (idx, pot_bank) in profile.pot_banks.iter().enumerate() {
            let bctx = format!("profile '{name}' pot_banks[{idx}]");
            if let Some(ref pb) = pot_bank.pad_bank {
                if !bank_names.contains(pb.as_str()) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{bctx}: referenced pad_bank '{pb}' does not exist"
                    )));
                }
            }
            let mut seen_pots = [false; POT_COUNT];
            for entry in &pot_bank.pots {
                let ctx = format!("{bctx} pot {}", entry.pot);
                if usize::from(entry.pot) >= POT_COUNT {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: pot index must be in 0..=7"
                    )));
                }
                if seen_pots[usize::from(entry.pot)] {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: duplicate pot definition"
                    )));
                }
                seen_pots[usize::from(entry.pot)] = true;
                validate_pot_action(&entry.action, &ctx)?;
            }
        }

        for (idx, fader_bank) in profile.fader_banks.iter().enumerate() {
            let bctx = format!("profile '{name}' fader_banks[{idx}]");
            if let Some(ref pb) = fader_bank.pad_bank {
                if !bank_names.contains(pb.as_str()) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{bctx}: referenced pad_bank '{pb}' does not exist"
                    )));
                }
            }
            let mut seen_faders = [false; FADER_COUNT];
            for entry in &fader_bank.faders {
                let ctx = format!("{bctx} fader {}", entry.fader);
                if usize::from(entry.fader) >= FADER_COUNT {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: fader index must be in 0..=8"
                    )));
                }
                if seen_faders[usize::from(entry.fader)] {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: duplicate fader definition"
                    )));
                }
                seen_faders[usize::from(entry.fader)] = true;
                validate_pot_action(&entry.action, &ctx)?;
            }
        }

        for (btn, entry) in &profile.buttons {
            let ctx = format!("profile '{name}' button '{btn}'");
            self.validate_button_action(&entry.action, &bank_names, &ctx)?;
        }

        Ok(())
    }

    fn validate_pad_action(
        &self,
        action: &PadAction,
        bank_names: &HashSet<&str>,
        ctx: &str,
    ) -> Result<()> {
        match action {
            PadAction::Note {
                channel,
                note,
                fixed_velocity,
                ..
            } => {
                validate_channel(*channel, ctx)?;
                validate_u7(*note, &format!("{ctx}.note"))?;
                validate_u7(*fixed_velocity, &format!("{ctx}.fixed_velocity"))?;
            }
            PadAction::Chord {
                channel,
                notes,
                fixed_velocity,
                ..
            } => {
                validate_channel(*channel, ctx)?;
                if notes.is_empty() {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: chord must contain at least one note"
                    )));
                }
                if notes.len() > MAX_CHORD_NOTES {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: chord has {} notes, maximum supported is {MAX_CHORD_NOTES}",
                        notes.len()
                    )));
                }
                for &n in notes {
                    validate_u7(n, &format!("{ctx}.notes"))?;
                }
                validate_u7(*fixed_velocity, &format!("{ctx}.fixed_velocity"))?;
            }
            PadAction::Cc {
                channel,
                cc,
                on_value,
                off_value,
                ..
            } => {
                validate_channel(*channel, ctx)?;
                validate_u7(*cc, &format!("{ctx}.cc"))?;
                validate_u7(*on_value, &format!("{ctx}.on_value"))?;
                validate_u7(*off_value, &format!("{ctx}.off_value"))?;
            }
            PadAction::Osc {
                address,
                feedback_address,
                ..
            } => {
                validate_osc_address(address, &format!("{ctx}.address"))?;
                if let Some(ref fb) = feedback_address {
                    validate_osc_address(fb, &format!("{ctx}.feedback_address"))?;
                }
            }
            PadAction::BankSelect { target_bank, .. } => {
                if !bank_names.contains(target_bank.as_str()) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: target_bank '{target_bank}' does not exist"
                    )));
                }
            }
            PadAction::ProfileSelect { target_profile, .. } => {
                if !self.profiles.contains_key(target_profile) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: target_profile '{target_profile}' does not exist"
                    )));
                }
            }
            PadAction::NextBank { .. } | PadAction::PrevBank { .. } => {}
        }
        Ok(())
    }

    fn validate_button_action(
        &self,
        action: &ButtonAction,
        bank_names: &HashSet<&str>,
        ctx: &str,
    ) -> Result<()> {
        match action {
            ButtonAction::Osc {
                address,
                feedback_address,
                ..
            } => {
                validate_osc_address(address, &format!("{ctx}.address"))?;
                if let Some(ref fb) = feedback_address {
                    validate_osc_address(fb, &format!("{ctx}.feedback_address"))?;
                }
            }
            ButtonAction::Cc {
                channel,
                cc,
                on_value,
                off_value,
                ..
            } => {
                validate_channel(*channel, ctx)?;
                validate_u7(*cc, &format!("{ctx}.cc"))?;
                validate_u7(*on_value, &format!("{ctx}.on_value"))?;
                validate_u7(*off_value, &format!("{ctx}.off_value"))?;
            }
            ButtonAction::BankSelect { target_bank } => {
                if !bank_names.contains(target_bank.as_str()) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: target_bank '{target_bank}' does not exist"
                    )));
                }
            }
            ButtonAction::ProfileSelect { target_profile } => {
                if !self.profiles.contains_key(target_profile) {
                    return Err(DaemonError::ConfigValidation(format!(
                        "{ctx}: target_profile '{target_profile}' does not exist"
                    )));
                }
            }
            ButtonAction::NextBank
            | ButtonAction::PrevBank
            | ButtonAction::NextProfile
            | ButtonAction::PrevProfile => {}
        }
        Ok(())
    }
}

fn validate_channel(ch: u8, ctx: &str) -> Result<()> {
    if (1..=16).contains(&ch) {
        Ok(())
    } else {
        Err(DaemonError::ConfigValidation(format!(
            "{ctx}: MIDI channel {ch} must be in 1..=16"
        )))
    }
}

fn validate_u7(val: u8, ctx: &str) -> Result<()> {
    if val <= 127 {
        Ok(())
    } else {
        Err(DaemonError::ConfigValidation(format!(
            "{ctx}: MIDI data byte {val} must be in 0..=127"
        )))
    }
}

fn validate_osc_address(addr: &str, ctx: &str) -> Result<()> {
    if addr.starts_with('/') && addr.len() > 1 {
        Ok(())
    } else {
        Err(DaemonError::ConfigValidation(format!(
            "{ctx}: OSC address '{addr}' must start with '/'"
        )))
    }
}

fn validate_pot_action(action: &PotAction, ctx: &str) -> Result<()> {
    match action {
        PotAction::Cc {
            channel,
            cc,
            min,
            max,
        } => {
            validate_channel(*channel, ctx)?;
            validate_u7(*cc, &format!("{ctx}.cc"))?;
            validate_u7(*min, &format!("{ctx}.min"))?;
            validate_u7(*max, &format!("{ctx}.max"))?;
        }
        PotAction::Osc {
            address,
            min,
            max,
            feedback_address,
        } => {
            validate_osc_address(address, &format!("{ctx}.address"))?;
            if let Some(ref fb) = feedback_address {
                validate_osc_address(fb, &format!("{ctx}.feedback_address"))?;
            }
            if (max - min).abs() <= f32::EPSILON {
                return Err(DaemonError::ConfigValidation(format!(
                    "{ctx}: OSC min ({min}) and max ({max}) must differ"
                )));
            }
        }
    }
    Ok(())
}

/// MIDI subsystem configuration.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct MidiConfig {
    /// Hardware device model selection (`auto` detects from port name & MIDI Device Inquiry).
    #[serde(default)]
    pub device_model: DeviceModelSetting,
    /// Enable SysEx OLED display feedback on MK4 models.
    #[serde(default = "default_true")]
    pub oled_enabled: bool,
    /// Normalized step increment per relative encoder tick (MK4 Transport mode).
    #[serde(default = "default_relative_step_size")]
    pub relative_step_size: f32,
    /// Substrings used to match Launchkey Port 2 (case-insensitive).
    #[serde(default = "default_hardware_match")]
    pub hardware_port_match: Vec<String>,
    /// Optional explicit port substring override (CLI `--port` takes precedence).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_port_override: Option<String>,
    /// Name of the ALSA virtual output port exposed to DAWs.
    #[serde(default = "default_virtual_out_name")]
    pub virtual_out_name: String,
    /// Name of the ALSA virtual input port for MIDI clock and feedback from DAWs.
    #[serde(default = "default_virtual_in_name")]
    pub virtual_in_name: String,
    /// Hotplug poll interval in milliseconds.
    #[serde(default = "default_poll_interval_ms")]
    pub poll_interval_ms: u64,
    /// Forward MIDI clock (`0xF8`/`0xFA`/`0xFB`/`0xFC`) from virtual input to hardware Port 2.
    #[serde(default = "default_true")]
    pub forward_clock: bool,
    /// Forward pad polyphonic aftertouch (`0xA0`) and channel pressure (`0xD0`) to virtual output.
    #[serde(default = "default_true")]
    pub forward_aftertouch: bool,
    /// Optional overrides for Port 2 control button `(channel, cc)` addresses.
    #[serde(default)]
    pub button_overrides: BTreeMap<ControlButton, ButtonOverrideConfig>,
}

impl Default for MidiConfig {
    fn default() -> Self {
        Self {
            device_model: DeviceModelSetting::Auto,
            oled_enabled: true,
            relative_step_size: default_relative_step_size(),
            hardware_port_match: default_hardware_match(),
            hardware_port_override: None,
            virtual_out_name: default_virtual_out_name(),
            virtual_in_name: default_virtual_in_name(),
            poll_interval_ms: default_poll_interval_ms(),
            forward_clock: true,
            forward_aftertouch: true,
            button_overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct ButtonOverrideConfig {
    /// 1-indexed MIDI channel (`1..=16`).
    pub channel: u8,
    /// MIDI CC number (`0..=127`).
    pub cc: u8,
}

/// Bidirectional UDP OSC configuration.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct OscConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_osc_listen")]
    pub listen_addr: String,
    #[serde(default = "default_osc_target")]
    pub target_addr: String,
}

impl Default for OscConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            listen_addr: default_osc_listen(),
            target_addr: default_osc_target(),
        }
    }
}

/// Soft-takeover default configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
pub struct TakeoverConfig {
    #[serde(default)]
    pub mode: TakeoverMode,
}

/// A named profile containing pad banks, pot banks, fader banks, and control button bindings.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProfileConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_bank: Option<String>,
    #[serde(default)]
    pub default_pot_mode: PotMode,
    #[serde(default)]
    pub default_pad_layout: PadLayout,
    #[serde(default)]
    pub banks: Vec<PadBankConfig>,
    #[serde(default)]
    pub pot_banks: Vec<PotBankConfig>,
    #[serde(default)]
    pub fader_banks: Vec<FaderBankConfig>,
    #[serde(default)]
    pub buttons: BTreeMap<ControlButton, ButtonEntry>,
}

impl ProfileConfig {
    /// Resolve the initial pad bank index for this profile.
    pub fn initial_bank_index(&self) -> usize {
        if let Some(ref name) = self.default_bank {
            if let Some(idx) = self.banks.iter().position(|b| b.name == *name) {
                return idx;
            }
        }
        0
    }

    /// Find the index of a pad bank by name.
    pub fn find_bank_index(&self, name: &str) -> Option<usize> {
        self.banks.iter().position(|b| b.name == name)
    }

    /// Resolve the active pot bank index for `(pot_mode, pad_bank_name)` using specificity priority:
    /// 1. Exact `(Some(pot_mode), Some(pad_bank_name))`
    /// 2. `(Some(pot_mode), None)`
    /// 3. `(None, Some(pad_bank_name))`
    /// 4. `(None, None)`
    pub fn resolve_pot_bank(&self, pot_mode: PotMode, pad_bank_name: &str) -> Option<usize> {
        self.pot_banks
            .iter()
            .position(|pb| {
                pb.pot_mode == Some(pot_mode) && pb.pad_bank.as_deref() == Some(pad_bank_name)
            })
            .or_else(|| {
                self.pot_banks
                    .iter()
                    .position(|pb| pb.pot_mode == Some(pot_mode) && pb.pad_bank.is_none())
            })
            .or_else(|| {
                self.pot_banks.iter().position(|pb| {
                    pb.pot_mode.is_none() && pb.pad_bank.as_deref() == Some(pad_bank_name)
                })
            })
            .or_else(|| {
                self.pot_banks
                    .iter()
                    .position(|pb| pb.pot_mode.is_none() && pb.pad_bank.is_none())
            })
    }

    /// Resolve the active fader bank index for `(fader_mode, pad_bank_name)` using the same
    /// 4-tier specificity priority as `resolve_pot_bank`.
    pub fn resolve_fader_bank(&self, fader_mode: FaderMode, pad_bank_name: &str) -> Option<usize> {
        self.fader_banks
            .iter()
            .position(|fb| {
                fb.fader_mode == Some(fader_mode) && fb.pad_bank.as_deref() == Some(pad_bank_name)
            })
            .or_else(|| {
                self.fader_banks
                    .iter()
                    .position(|fb| fb.fader_mode == Some(fader_mode) && fb.pad_bank.is_none())
            })
            .or_else(|| {
                self.fader_banks.iter().position(|fb| {
                    fb.fader_mode.is_none() && fb.pad_bank.as_deref() == Some(pad_bank_name)
                })
            })
            .or_else(|| {
                self.fader_banks
                    .iter()
                    .position(|fb| fb.fader_mode.is_none() && fb.pad_bank.is_none())
            })
    }
}

/// One 16-pad bank/page.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PadBankConfig {
    pub name: String,
    #[serde(default)]
    pub pads: Vec<PadEntry>,
}

/// A single pad assignment (`0..=15`) inside a `PadBankConfig`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PadEntry {
    pub pad: u8,
    /// Optional human-readable label displayed in `lkmini-gui`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub action: PadAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VelocityMode {
    #[default]
    Passthrough,
    Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerMode {
    #[default]
    Momentary,
    Toggle,
}

/// Typed OSC argument value representable in TOML and JSON.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum OscArgValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
}

impl OscArgValue {
    pub fn to_osc_type(&self) -> OscType {
        match self {
            Self::Bool(b) => OscType::Bool(*b),
            Self::Int(i) => OscType::Int(*i),
            Self::Float(f) => OscType::Float(*f),
            Self::String(s) => OscType::String(s.clone()),
        }
    }
}

/// Action executed when a Session pad (`0..=15`) is pressed/released.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PadAction {
    Note {
        #[serde(default = "default_channel")]
        channel: u8,
        note: u8,
        #[serde(default)]
        velocity_mode: VelocityMode,
        #[serde(default = "default_fixed_velocity")]
        fixed_velocity: u8,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
    Chord {
        #[serde(default = "default_channel")]
        channel: u8,
        notes: Vec<u8>,
        #[serde(default)]
        velocity_mode: VelocityMode,
        #[serde(default = "default_fixed_velocity")]
        fixed_velocity: u8,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
    Cc {
        #[serde(default = "default_channel")]
        channel: u8,
        cc: u8,
        #[serde(default)]
        mode: TriggerMode,
        #[serde(default = "default_cc_on")]
        on_value: u8,
        #[serde(default)]
        off_value: u8,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
        #[serde(default)]
        led_mode_active: LedMode,
    },
    Osc {
        address: String,
        #[serde(default)]
        args: Vec<OscArgValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off_args: Option<Vec<OscArgValue>>,
        #[serde(default)]
        mode: TriggerMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback_address: Option<String>,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
        #[serde(default)]
        led_mode_active: LedMode,
    },
    BankSelect {
        target_bank: String,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
    NextBank {
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
    PrevBank {
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
    ProfileSelect {
        target_profile: String,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
    },
}

impl PadAction {
    pub fn colors(&self) -> (Color, Color) {
        match self {
            Self::Note {
                color_idle,
                color_active,
                ..
            }
            | Self::Chord {
                color_idle,
                color_active,
                ..
            }
            | Self::Cc {
                color_idle,
                color_active,
                ..
            }
            | Self::Osc {
                color_idle,
                color_active,
                ..
            }
            | Self::BankSelect {
                color_idle,
                color_active,
                ..
            }
            | Self::NextBank {
                color_idle,
                color_active,
            }
            | Self::PrevBank {
                color_idle,
                color_active,
            }
            | Self::ProfileSelect {
                color_idle,
                color_active,
                ..
            } => (*color_idle, *color_active),
        }
    }

    pub fn colors_mut(&mut self) -> (&mut Color, &mut Color) {
        match self {
            Self::Note {
                color_idle,
                color_active,
                ..
            }
            | Self::Chord {
                color_idle,
                color_active,
                ..
            }
            | Self::Cc {
                color_idle,
                color_active,
                ..
            }
            | Self::Osc {
                color_idle,
                color_active,
                ..
            }
            | Self::BankSelect {
                color_idle,
                color_active,
                ..
            }
            | Self::NextBank {
                color_idle,
                color_active,
            }
            | Self::PrevBank {
                color_idle,
                color_active,
            }
            | Self::ProfileSelect {
                color_idle,
                color_active,
                ..
            } => (color_idle, color_active),
        }
    }
}

/// Rotary pot bank definition keyed by hardware `PotMode` and/or active pad bank name.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PotBankConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pot_mode: Option<PotMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_bank: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeover: Option<TakeoverMode>,
    #[serde(default)]
    pub pots: Vec<PotEntry>,
}

/// A single rotary pot assignment (`0..=7`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PotEntry {
    pub pot: u8,
    /// Optional human-readable label displayed in `lkmini-gui`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub action: PotAction,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PotAction {
    Cc {
        #[serde(default = "default_channel")]
        channel: u8,
        cc: u8,
        #[serde(default)]
        min: u8,
        #[serde(default = "default_cc_on")]
        max: u8,
    },
    Osc {
        address: String,
        #[serde(default)]
        min: f32,
        #[serde(default = "default_osc_max")]
        max: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback_address: Option<String>,
    },
}

/// Fader bank definition for MK4 49/61/88 keyed by hardware `FaderMode` and/or pad bank name.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FaderBankConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fader_mode: Option<FaderMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_bank: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeover: Option<TakeoverMode>,
    #[serde(default)]
    pub faders: Vec<FaderEntry>,
}

/// A single fader assignment (`0..=8`: `0..=7` track faders, `8` master fader).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FaderEntry {
    pub fader: u8,
    /// Optional human-readable label displayed in `lkmini-gui` and MK4 OLED.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub action: PotAction,
}

/// A single control button binding with an optional display label.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ButtonEntry {
    /// Optional human-readable label displayed in `lkmini-gui`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub action: ButtonAction,
}

/// Action bound to a transport or navigation control button.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ButtonAction {
    Osc {
        address: String,
        #[serde(default)]
        args: Vec<OscArgValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off_args: Option<Vec<OscArgValue>>,
        #[serde(default)]
        mode: TriggerMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        feedback_address: Option<String>,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
        #[serde(default)]
        led_mode_active: LedMode,
    },
    Cc {
        #[serde(default = "default_channel")]
        channel: u8,
        cc: u8,
        #[serde(default)]
        mode: TriggerMode,
        #[serde(default = "default_cc_on")]
        on_value: u8,
        #[serde(default)]
        off_value: u8,
        #[serde(default)]
        color_idle: Color,
        #[serde(default = "default_active_color")]
        color_active: Color,
        #[serde(default)]
        led_mode_active: LedMode,
    },
    NextBank,
    PrevBank,
    BankSelect {
        target_bank: String,
    },
    NextProfile,
    PrevProfile,
    ProfileSelect {
        target_profile: String,
    },
}

fn default_hardware_match() -> Vec<String> {
    vec!["Launchkey".to_string(), "DAW".to_string()]
}

const fn default_relative_step_size() -> f32 {
    1.0 / 64.0
}

fn default_virtual_out_name() -> String {
    "lkmini-daemon Out".to_string()
}

fn default_virtual_in_name() -> String {
    "lkmini-daemon Clock/In".to_string()
}

const fn default_poll_interval_ms() -> u64 {
    1000
}

const fn default_true() -> bool {
    true
}

fn default_osc_listen() -> String {
    "127.0.0.1:9000".to_string()
}

fn default_osc_target() -> String {
    "127.0.0.1:8000".to_string()
}

const fn default_channel() -> u8 {
    1
}

const fn default_fixed_velocity() -> u8 {
    100
}

const fn default_cc_on() -> u8 {
    127
}

const fn default_active_color() -> Color {
    Color::Palette(21) // bright green
}

const fn default_osc_max() -> f32 {
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
    }

    #[test]
    fn parse_example_reaper_toml() {
        let path = workspace_root().join("examples/reaper.toml");
        let cfg = Config::load(&path).expect("examples/reaper.toml must parse and validate");
        assert!(cfg.profiles.contains_key("reaper"));
    }

    #[test]
    fn parse_example_renoise_toml() {
        let path = workspace_root().join("examples/renoise.toml");
        let cfg = Config::load(&path).expect("examples/renoise.toml must parse and validate");
        assert!(cfg.profiles.contains_key("renoise"));
    }

    #[test]
    fn combined_starter_and_first_run_init() {
        let combined = Config::combined_starter().expect("combined starter must validate");
        assert!(combined.profiles.contains_key("reaper"));
        assert!(combined.profiles.contains_key("renoise"));
        assert_eq!(combined.default_profile.as_deref(), Some("reaper"));

        let dir = std::env::temp_dir().join(format!("lkmini-init-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_path = dir.join("config.toml");

        let (created_cfg, created) =
            Config::load_or_init_default(&cfg_path).expect("first-run init");
        assert!(created);
        assert!(cfg_path.exists());
        assert_eq!(created_cfg, combined);

        let (reloaded_cfg, created_again) =
            Config::load_or_init_default(&cfg_path).expect("second load");
        assert!(!created_again);
        assert_eq!(reloaded_cfg, combined);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reject_invalid_pad_and_channel() {
        let bad_pad = r#"
[profiles.test]
[[profiles.test.banks]]
name = "b1"
[[profiles.test.banks.pads]]
pad = 16
type = "note"
channel = 1
note = 60
"#;
        assert!(Config::parse_str(bad_pad, Path::new("inline")).is_err());

        let bad_channel = r#"
[profiles.test]
[[profiles.test.banks]]
name = "b1"
[[profiles.test.banks.pads]]
pad = 0
type = "note"
channel = 17
note = 60
"#;
        assert!(Config::parse_str(bad_channel, Path::new("inline")).is_err());

        let bad_bank_ref = r#"
[profiles.test]
[[profiles.test.banks]]
name = "b1"
[[profiles.test.banks.pads]]
pad = 0
type = "bank_select"
target_bank = "nonexistent"
"#;
        assert!(Config::parse_str(bad_bank_ref, Path::new("inline")).is_err());

        let bad_osc_addr = r#"
[osc]
enabled = true
listen_addr = "not-an-ip"
target_addr = "127.0.0.1:8000"

[profiles.test]
[[profiles.test.banks]]
name = "b1"
"#;
        assert!(Config::parse_str(bad_osc_addr, Path::new("inline")).is_err());

        let oversized_chord = r#"
[profiles.test]
[[profiles.test.banks]]
name = "b1"
[[profiles.test.banks.pads]]
pad = 0
type = "chord"
channel = 1
notes = [48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64]
"#;
        assert!(Config::parse_str(oversized_chord, Path::new("inline")).is_err());
    }

    #[test]
    fn mk4_pot_aliases_fader_banks_and_validation() {
        let toml = r#"
[midi]
device_model = "mk4_full"
oled_enabled = true
relative_step_size = 0.02

[profiles.mk4]
default_bank = "main"
default_pot_mode = "plugin"

[[profiles.mk4.banks]]
name = "main"

[[profiles.mk4.pot_banks]]
pot_mode = "plugin"

[[profiles.mk4.pot_banks.pots]]
pot = 0
label = "Cutoff"
type = "osc"
address = "/fxparam/1/value"

[[profiles.mk4.pot_banks]]
pot_mode = "mixer"

[[profiles.mk4.pot_banks]]
pot_mode = "sends"

[[profiles.mk4.pot_banks]]
pot_mode = "transport"

[[profiles.mk4.pot_banks]]
pot_mode = "custom_1"

[[profiles.mk4.fader_banks]]
fader_mode = "volume"

[[profiles.mk4.fader_banks.faders]]
fader = 0
label = "Vol 1"
type = "osc"
address = "/track/1/volume"

[[profiles.mk4.fader_banks.faders]]
fader = 8
label = "Master"
type = "osc"
address = "/master/volume"

[profiles.mk4.buttons.stop]
type = "osc"
address = "/stop"

[profiles.mk4.buttons.fader_button_1]
type = "osc"
address = "/track/1/recarm/toggle"
"#;
        let cfg = Config::parse_str(toml, Path::new("mk4.toml")).expect("valid mk4 config");
        let prof = &cfg.profiles["mk4"];
        assert_eq!(prof.default_pot_mode, PotMode::Device);
        assert_eq!(prof.resolve_pot_bank(PotMode::Device, "main"), Some(0));
        assert_eq!(prof.resolve_pot_bank(PotMode::Volume, "main"), Some(1));
        assert_eq!(prof.resolve_pot_bank(PotMode::SendA, "main"), Some(2));
        assert_eq!(prof.resolve_pot_bank(PotMode::Transport, "main"), Some(3));
        assert_eq!(prof.resolve_pot_bank(PotMode::Custom, "main"), Some(4));
        assert_eq!(prof.resolve_fader_bank(FaderMode::Volume, "main"), Some(0));

        // Reject invalid fader index (>= 9)
        let bad_fader = r#"
[profiles.test]
[[profiles.test.banks]]
name = "b1"
[[profiles.test.fader_banks]]
fader_mode = "volume"
[[profiles.test.fader_banks.faders]]
fader = 9
type = "cc"
channel = 1
cc = 7
"#;
        assert!(Config::parse_str(bad_fader, Path::new("bad_fader.toml")).is_err());

        // Reject out-of-range relative_step_size
        let bad_step = r#"
[midi]
relative_step_size = 0.0
[profiles.test]
[[profiles.test.banks]]
name = "b1"
"#;
        assert!(Config::parse_str(bad_step, Path::new("bad_step.toml")).is_err());
    }

    #[test]
    fn custom_hex_rgb_color_roundtrips_and_maps_to_palette() {
        let toml = r##"
[midi]
device_model = "mk3_full"
forward_aftertouch = false

[profiles.p1]
default_pad_layout = "drum"

[[profiles.p1.banks]]
name = "b1"

[[profiles.p1.banks.pads]]
pad = 0
type = "note"
channel = 10
note = 36
color_idle = "#FF0000"
color_active = 21
"##;
        let cfg = Config::parse_str(toml, Path::new("rgb.toml")).expect("valid rgb config");
        assert!(!cfg.midi.forward_aftertouch);
        assert_eq!(cfg.profiles["p1"].default_pad_layout, PadLayout::Drum);
        let (idle, active) = cfg.profiles["p1"].banks[0].pads[0].action.colors();
        assert_eq!(idle, Color::Rgb(255, 0, 0));
        assert_eq!(idle.index(), 72);
        assert_eq!(active, Color::Palette(21));

        let serialized = toml::to_string(&cfg).expect("serialize");
        assert!(serialized.contains("\"#FF0000\""));
        let reparsed = Config::parse_str(&serialized, Path::new("re.toml")).expect("reparse");
        assert_eq!(reparsed, cfg);

        let bad_layout = r#"
[profiles.p1]
default_pad_layout = "custom"

[[profiles.p1.banks]]
name = "b1"
"#;
        assert!(Config::parse_str(bad_layout, Path::new("bad_layout.toml")).is_err());
    }
}
