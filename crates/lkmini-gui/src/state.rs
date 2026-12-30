use lkmini_core::config::{
    ButtonAction, Color, Config, FaderBankConfig, PadAction, PotAction, ProfileConfig,
};
use lkmini_core::device::DeviceModel;
use lkmini_core::error::Result;
use lkmini_core::ipc::{atomic_write_config, DaemonToGui, GuiToDaemon, PotTelemetry};
use lkmini_core::oled::format_static_display_lines;
use lkmini_core::palette::palette_rgb;
use lkmini_core::protocol::{
    midi_note_name, ControlButton, FaderMode, LedMode, LedTarget, PadLayout, PotMode, FADER_COUNT,
    PAD_COUNT, POT_COUNT,
};
use std::path::PathBuf;

use crate::client::{ClientEvent, IpcClient};

/// Which control is currently focused in the Inspector panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedControl {
    Pad(u8),
    Pot(u8),
    Fader(u8),
    Button(ControlButton),
}

/// Key identifying the last hardware LED preview request sent to the daemon.
pub type LedPreviewKey = (LedTarget, LedMode, u8, Option<(u8, u8, u8)>);

/// Pure application state for `lkmini-gui` (unit-testable without a display or daemon).
pub struct GuiState {
    pub daemon_connected: bool,
    pub device_connected: bool,
    pub device_port_name: Option<String>,
    pub device_model: DeviceModel,
    pub offline_preview_model: DeviceModel,
    pub config_path: PathBuf,
    pub committed_config: Config,
    pub draft_config: Config,
    pub active_profile: String,
    pub active_bank: String,
    pub active_pot_mode: PotMode,
    pub active_fader_mode: FaderMode,
    pub active_pad_layout: PadLayout,
    pub shift_held: bool,
    pub shift_inspect: bool,
    pub pad_leds: [(LedMode, u8); PAD_COUNT],
    pub pad_rgb: [Option<(u8, u8, u8)>; PAD_COUNT],
    pub pad_pressed: [bool; PAD_COUNT],
    pub pots: [PotTelemetry; POT_COUNT],
    pub faders: [PotTelemetry; FADER_COUNT],
    pub oled_lines: [String; 3],
    pub selected: SelectedControl,
    pub follow_hardware: bool,
    pub hud_mode: bool,
    pub show_settings: bool,
    pub status_banner: Option<(String, bool)>,
    pub preview_active: bool,
    pub last_previewed: Option<LedPreviewKey>,
    pub palette_picker_open: Option<PalettePickerSlot>,
    pub simulated_pad_down: Option<u8>,
    pub rename_bank_buf: Option<String>,
    pub port_match_buf: Option<String>,
}

/// Identifies which color field's 16x8 RGB swatch popup is currently open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PalettePickerSlot {
    PadIdle,
    PadActive,
    ButtonIdle,
    ButtonActive,
}

impl GuiState {
    /// Initialize state in Offline Mode by loading `config_path` (or loading the bundled starter config).
    pub fn new_offline(config_path: PathBuf, hud_mode: bool) -> Self {
        let (config, banner) = if config_path.exists() {
            match Config::load(&config_path) {
                Ok(cfg) => (
                    cfg,
                    Some((
                        "Daemon offline — start with: systemctl --user enable --now lkmini-daemon"
                            .to_string(),
                        false,
                    )),
                ),
                Err(err) => (
                    Config::combined_starter().unwrap_or_else(|_| Config::minimal_default()),
                    Some((
                        format!("Failed to load config ({err}); loaded starter template"),
                        true,
                    )),
                ),
            }
        } else {
            (
                Config::combined_starter().unwrap_or_else(|_| Config::minimal_default()),
                Some((
                    format!(
                        "Loaded starter template — click Save to create {} (or start lkmini-daemon)",
                        config_path.display()
                    ),
                    false,
                )),
            )
        };

        let active_profile = config
            .resolve_initial_profile(None)
            .unwrap_or_else(|_| "default".to_string());
        let (active_bank, active_pot_mode, active_pad_layout) =
            config.profiles.get(&active_profile).map_or_else(
                || (String::new(), PotMode::Device, PadLayout::Session),
                |p| {
                    let b_idx = p.initial_bank_index();
                    (
                        p.banks
                            .get(b_idx)
                            .map(|b| b.name.clone())
                            .unwrap_or_default(),
                        p.default_pot_mode,
                        p.default_pad_layout,
                    )
                },
            );

        let offline_preview_model = config
            .midi
            .device_model
            .explicit_model()
            .unwrap_or(DeviceModel::MiniMk3);

        let mut state = Self {
            daemon_connected: false,
            device_connected: false,
            device_port_name: None,
            device_model: offline_preview_model,
            offline_preview_model,
            config_path,
            committed_config: config.clone(),
            draft_config: config,
            active_profile,
            active_bank,
            active_pot_mode,
            active_fader_mode: FaderMode::Volume,
            active_pad_layout,
            shift_held: false,
            shift_inspect: false,
            pad_leds: [(LedMode::Solid, 0); PAD_COUNT],
            pad_rgb: [None; PAD_COUNT],
            pad_pressed: [false; PAD_COUNT],
            pots: std::array::from_fn(|i| PotTelemetry::empty(i as u8)),
            faders: std::array::from_fn(|i| PotTelemetry::empty(i as u8)),
            oled_lines: [String::new(), String::new(), String::new()],
            selected: SelectedControl::Pad(0),
            follow_hardware: true,
            hud_mode,
            show_settings: false,
            status_banner: banner,
            preview_active: false,
            last_previewed: None,
            palette_picker_open: None,
            simulated_pad_down: None,
            rename_bank_buf: None,
            port_match_buf: None,
        };
        state.refresh_offline_leds();
        state.refresh_offline_oled();
        state
    }

    /// Resolve which hardware model layout/capabilities the GUI should render.
    pub fn effective_device_model(&self) -> DeviceModel {
        if self.device_connected {
            self.device_model
        } else if let Some(explicit) = self.draft_config.midi.device_model.explicit_model() {
            explicit
        } else {
            self.offline_preview_model
        }
    }

    /// Returns `true` when `draft_config` differs from the last applied/saved `committed_config`.
    pub fn is_dirty(&self) -> bool {
        self.draft_config != self.committed_config
    }

    /// Whether the mockup/inspector should show Shift-layer button labels.
    pub fn effective_shift(&self) -> bool {
        self.shift_held || self.shift_inspect
    }

    /// Revert unsaved draft edits back to `committed_config`.
    pub fn revert(&mut self) {
        self.draft_config = self.committed_config.clone();
        self.port_match_buf = None;
        self.ensure_valid_selection();
        if !self.daemon_connected {
            self.refresh_offline_leds();
            self.refresh_offline_oled();
        }
        self.status_banner = Some(("Reverted unsaved changes".to_string(), false));
    }

    /// Persist `draft_config` directly to disk atomically (used in Offline Mode).
    pub fn save_offline(&mut self) -> Result<()> {
        atomic_write_config(&self.config_path, &self.draft_config)?;
        self.committed_config = self.draft_config.clone();
        self.refresh_offline_leds();
        self.refresh_offline_oled();
        self.status_banner = Some((
            format!("Saved config to {}", self.config_path.display()),
            false,
        ));
        Ok(())
    }

    /// Send `PreviewLed` only when the hovered `(target, mode, color, rgb)` actually changes.
    pub fn preview_led_if_changed(
        &mut self,
        client: &IpcClient,
        target: LedTarget,
        mode: LedMode,
        color: u8,
        rgb: Option<(u8, u8, u8)>,
    ) {
        if !self.daemon_connected {
            return;
        }
        let next = (target, mode, color, rgb);
        if self.last_previewed != Some(next) {
            client.send(GuiToDaemon::PreviewLed {
                target,
                mode,
                color,
                rgb,
            });
            self.last_previewed = Some(next);
            self.preview_active = true;
        }
    }

    /// Close any open RGB palette picker and restore hardware LEDs via `ClearLedPreview`.
    pub fn close_palette_picker(&mut self, client: &IpcClient) {
        self.palette_picker_open = None;
        self.last_previewed = None;
        if self.preview_active && self.daemon_connected {
            client.send(GuiToDaemon::ClearLedPreview);
        }
        self.preview_active = false;
    }

    /// Find or create an exact `(pot_mode, pad_bank)` pot bank slot. When creating a new
    /// narrower override from an existing `seed_from` bank, clones its takeover & pot entries
    /// so shared pot banks used by other pad banks are never mutated destructively.
    pub fn ensure_pot_bank_exact(
        &mut self,
        pot_mode: Option<PotMode>,
        pad_bank: Option<String>,
        seed_from: Option<usize>,
    ) -> Option<usize> {
        let profile = self.active_profile_mut()?;
        if let Some(existing) = profile
            .pot_banks
            .iter()
            .position(|pb| pb.pot_mode == pot_mode && pb.pad_bank == pad_bank)
        {
            return Some(existing);
        }
        let (takeover, pots) = seed_from
            .and_then(|idx| profile.pot_banks.get(idx))
            .map(|src| (src.takeover, src.pots.clone()))
            .unwrap_or_default();
        profile.pot_banks.push(lkmini_core::config::PotBankConfig {
            pot_mode,
            pad_bank,
            takeover,
            pots,
        });
        Some(profile.pot_banks.len() - 1)
    }

    /// Find or create an exact `(fader_mode, pad_bank)` fader bank slot.
    pub fn ensure_fader_bank_exact(
        &mut self,
        fader_mode: Option<FaderMode>,
        pad_bank: Option<String>,
        seed_from: Option<usize>,
    ) -> Option<usize> {
        let profile = self.active_profile_mut()?;
        if let Some(existing) = profile
            .fader_banks
            .iter()
            .position(|fb| fb.fader_mode == fader_mode && fb.pad_bank == pad_bank)
        {
            return Some(existing);
        }
        let (takeover, faders) = seed_from
            .and_then(|idx| profile.fader_banks.get(idx))
            .map(|src| (src.takeover, src.faders.clone()))
            .unwrap_or_default();
        profile.fader_banks.push(FaderBankConfig {
            fader_mode,
            pad_bank,
            takeover,
            faders,
        });
        Some(profile.fader_banks.len() - 1)
    }

    /// Delete the active bank (when > 1 bank exists) and clean up dangling `BankSelect` / `pot_banks`.
    pub fn delete_active_bank(&mut self) {
        let doomed = self.active_bank.clone();
        if let Some(profile) = self.active_profile_mut() {
            if profile.banks.len() <= 1 {
                return;
            }
            profile.banks.retain(|b| b.name != doomed);
            if profile.default_bank.as_deref() == Some(doomed.as_str()) {
                profile.default_bank = profile.banks.first().map(|b| b.name.clone());
            }
            // Drop pot & fader banks explicitly scoped to the deleted bank so they don't shadow general banks.
            profile
                .pot_banks
                .retain(|pb| pb.pad_bank.as_deref() != Some(doomed.as_str()));
            profile
                .fader_banks
                .retain(|fb| fb.pad_bank.as_deref() != Some(doomed.as_str()));
            // Remove dangling BankSelect pad & button actions targeting the deleted bank.
            for bank in &mut profile.banks {
                bank.pads.retain(|p| {
                    !matches!(&p.action, PadAction::BankSelect { target_bank, .. } if target_bank == &doomed)
                });
            }
            profile.buttons.retain(|_, entry| {
                !matches!(&entry.action, ButtonAction::BankSelect { target_bank } if target_bank == &doomed)
            });
        }
        self.ensure_valid_selection();
        self.refresh_offline_leds();
        self.refresh_offline_oled();
    }

    /// Delete the active profile (when > 1 profile exists) and clean up dangling `ProfileSelect` refs.
    pub fn delete_active_profile(&mut self) {
        if self.draft_config.profiles.len() <= 1 {
            return;
        }
        let doomed = self.active_profile.clone();
        self.draft_config.profiles.remove(&doomed);
        if self.draft_config.default_profile.as_deref() == Some(doomed.as_str()) {
            self.draft_config.default_profile = self.draft_config.profiles.keys().next().cloned();
        }
        for profile in self.draft_config.profiles.values_mut() {
            for bank in &mut profile.banks {
                bank.pads.retain(|p| {
                    !matches!(&p.action, PadAction::ProfileSelect { target_profile, .. } if target_profile == &doomed)
                });
            }
            profile.buttons.retain(|_, entry| {
                !matches!(&entry.action, ButtonAction::ProfileSelect { target_profile } if target_profile == &doomed)
            });
        }
        self.ensure_valid_selection();
        self.refresh_offline_leds();
        self.refresh_offline_oled();
    }

    /// Apply a `ClientEvent` received from the background IPC thread.
    pub fn apply_client_event(&mut self, event: ClientEvent) {
        match event {
            ClientEvent::Connected => {
                self.daemon_connected = true;
                self.status_banner = Some(("Connected to lkmini-daemon".to_string(), false));
            }
            ClientEvent::Disconnected => {
                self.daemon_connected = false;
                self.device_connected = false;
                self.device_port_name = None;
                self.shift_held = false;
                self.pad_pressed = [false; PAD_COUNT];
                self.preview_active = false;
                self.last_previewed = None;
                self.simulated_pad_down = None;
                self.refresh_offline_leds();
                self.refresh_offline_oled();
                self.status_banner = Some(("Daemon offline — editing locally".to_string(), false));
            }
            ClientEvent::Message(msg) => self.apply_daemon_message(*msg),
        }
    }

    /// Apply a `DaemonToGui` protocol message to GUI state.
    pub fn apply_daemon_message(&mut self, msg: DaemonToGui) {
        match msg {
            DaemonToGui::FullState {
                device_connected,
                port_name,
                device_model,
                config,
                active_profile,
                active_bank,
                active_pot_mode,
                active_fader_mode,
                active_pad_layout,
                shift_held,
                pad_leds,
                pad_rgb,
                pad_pressed,
                pots,
                faders,
                oled_lines,
            } => {
                let was_dirty = self.is_dirty();
                self.device_connected = device_connected;
                self.device_port_name = port_name;
                self.device_model = device_model;
                self.committed_config = (*config).clone();
                if !was_dirty {
                    self.draft_config = *config;
                    self.port_match_buf = None;
                    self.active_profile = active_profile;
                    self.active_bank = active_bank;
                }
                self.active_pot_mode = active_pot_mode;
                self.active_fader_mode = active_fader_mode;
                self.active_pad_layout = active_pad_layout;
                self.shift_held = shift_held;
                self.pad_leds = pad_leds;
                self.pad_rgb = pad_rgb;
                self.pad_pressed = pad_pressed;
                self.pots = pots;
                self.faders = faders;
                self.oled_lines = oled_lines;
                self.ensure_valid_selection();
            }
            DaemonToGui::DeviceStatus {
                connected,
                port_name,
                device_model,
            } => {
                self.device_connected = connected;
                self.device_port_name = port_name;
                self.device_model = device_model;
                if !connected {
                    self.shift_held = false;
                    self.pad_pressed = [false; PAD_COUNT];
                }
            }
            DaemonToGui::PadActivity {
                index,
                pressed,
                velocity: _,
            } => {
                if let Some(slot) = self.pad_pressed.get_mut(usize::from(index)) {
                    *slot = pressed;
                }
                if pressed && self.follow_hardware {
                    self.selected = SelectedControl::Pad(index);
                }
            }
            DaemonToGui::ButtonActivity { button, pressed } => {
                if pressed && self.follow_hardware && button != ControlButton::Shift {
                    self.selected = SelectedControl::Button(button);
                    if matches!(
                        button,
                        ControlButton::ShiftSceneUp
                            | ControlButton::ShiftSceneDown
                            | ControlButton::CaptureMidi
                    ) {
                        self.shift_inspect = true;
                    }
                }
            }
            DaemonToGui::PotUpdate(telemetry) => {
                let idx = usize::from(telemetry.index);
                if idx < POT_COUNT {
                    let hw_changed = self.pots[idx].hw_value != telemetry.hw_value
                        && telemetry.hw_value.is_some();
                    self.pots[idx] = telemetry;
                    if hw_changed && self.follow_hardware {
                        self.selected = SelectedControl::Pot(telemetry.index);
                    }
                }
            }
            DaemonToGui::FaderUpdate(telemetry) => {
                let idx = usize::from(telemetry.index);
                if idx < FADER_COUNT {
                    let hw_changed = self.faders[idx].hw_value != telemetry.hw_value
                        && telemetry.hw_value.is_some();
                    self.faders[idx] = telemetry;
                    if hw_changed && self.follow_hardware {
                        self.selected = SelectedControl::Fader(telemetry.index);
                    }
                }
            }
            DaemonToGui::OledUpdate { lines } => {
                self.oled_lines = lines;
            }
            DaemonToGui::LedUpdate {
                target,
                mode,
                color,
                rgb,
            } => {
                if let LedTarget::Pad(pad) = target {
                    let idx = usize::from(pad);
                    if let Some(slot) = self.pad_leds.get_mut(idx) {
                        *slot = (mode, color);
                    }
                    if let Some(rgb_slot) = self.pad_rgb.get_mut(idx) {
                        *rgb_slot = rgb;
                    }
                }
            }
            DaemonToGui::ModeChanged {
                active_profile,
                active_bank,
                active_pot_mode,
                active_fader_mode,
                active_pad_layout,
                shift_held,
            } => {
                self.active_profile = active_profile;
                self.active_bank = active_bank;
                self.active_pot_mode = active_pot_mode;
                self.active_fader_mode = active_fader_mode;
                self.active_pad_layout = active_pad_layout;
                self.shift_held = shift_held;
                self.ensure_valid_selection();
                if !self.daemon_connected {
                    self.refresh_offline_oled();
                }
            }
            DaemonToGui::ConfigApplied { ok, error } => {
                if ok {
                    self.committed_config = self.draft_config.clone();
                    self.status_banner = Some(("Configuration applied".to_string(), false));
                } else {
                    self.status_banner = Some((
                        format!(
                            "Apply failed: {}",
                            error.unwrap_or_else(|| "unknown error".to_string())
                        ),
                        true,
                    ));
                }
            }
        }
    }

    /// Ensure `active_profile` and `active_bank` always point to valid entries in `draft_config`.
    pub fn ensure_valid_selection(&mut self) {
        if !self
            .draft_config
            .profiles
            .contains_key(&self.active_profile)
        {
            if let Ok(p) = self.draft_config.resolve_initial_profile(None) {
                self.active_profile = p;
            }
        }
        if let Some(profile) = self.draft_config.profiles.get(&self.active_profile) {
            if profile.find_bank_index(&self.active_bank).is_none() {
                if let Some(first) = profile.banks.first() {
                    self.active_bank = first.name.clone();
                }
            }
        }
        let model = self.effective_device_model();
        if !model.supported_pot_modes().contains(&self.active_pot_mode) {
            self.active_pot_mode = PotMode::Device;
        }
        if model.has_faders()
            && !model
                .supported_fader_modes()
                .contains(&self.active_fader_mode)
        {
            self.active_fader_mode = FaderMode::Volume;
        }
        if !model.has_faders() && matches!(self.selected, SelectedControl::Fader(_)) {
            self.selected = SelectedControl::Pad(0);
        }
    }

    /// Recompute the 3-line display status preview from current local state (used offline).
    pub fn refresh_offline_oled(&mut self) {
        let model = self.effective_device_model();
        self.oled_lines = format_static_display_lines(
            model,
            &self.active_profile,
            &self.active_bank,
            self.active_pot_mode,
        );
    }

    pub fn active_profile_ref(&self) -> Option<&ProfileConfig> {
        self.draft_config.profiles.get(&self.active_profile)
    }

    pub fn active_profile_mut(&mut self) -> Option<&mut ProfileConfig> {
        self.draft_config.profiles.get_mut(&self.active_profile)
    }

    /// Apply the currently selected profile's default bank, pot mode, and pad layout.
    pub fn apply_profile_defaults(&mut self) {
        if let Some(profile) = self.draft_config.profiles.get(&self.active_profile) {
            let b_idx = profile.initial_bank_index();
            self.active_bank = profile
                .banks
                .get(b_idx)
                .map(|b| b.name.clone())
                .unwrap_or_default();
            self.active_pot_mode = profile.default_pot_mode;
            self.active_pad_layout = profile.default_pad_layout;
        }
        self.ensure_valid_selection();
    }

    fn draft_pad_color(&self, pad: u8, include_press: bool) -> Color {
        let idx = usize::from(pad);
        let Some(profile) = self.draft_config.profiles.get(&self.active_profile) else {
            return Color::Palette(0);
        };
        let Some(bank) = profile.banks.iter().find(|b| b.name == self.active_bank) else {
            return Color::Palette(0);
        };
        let Some(entry) = bank.pads.iter().find(|e| e.pad == pad) else {
            return Color::Palette(0);
        };
        let (idle, active) = entry.action.colors();
        let is_active = (include_press && idx < PAD_COUNT && self.pad_pressed[idx])
            || matches!(
                &entry.action,
                PadAction::BankSelect { target_bank, .. } if target_bank == &self.active_bank
            )
            || matches!(
                &entry.action,
                PadAction::ProfileSelect { target_profile, .. } if target_profile == &self.active_profile
            );
        if is_active {
            active
        } else {
            idle
        }
    }

    /// Compute pad LEDs from `draft_config`'s configured `color_idle` (for Offline Mode or live editing).
    pub fn refresh_offline_leds(&mut self) {
        let mut leds = [(LedMode::Solid, 0u8); PAD_COUNT];
        let mut rgbs = [None; PAD_COUNT];
        for pad in 0..PAD_COUNT as u8 {
            let chosen = self.draft_pad_color(pad, false);
            leds[usize::from(pad)] = (LedMode::Solid, chosen.index());
            rgbs[usize::from(pad)] = chosen.custom_rgb();
        }
        self.pad_leds = leds;
        self.pad_rgb = rgbs;
    }

    /// Effective `(LedMode, color_index)` to render on pad `pad` in the mockup.
    pub fn display_pad_led(&self, pad: u8) -> (LedMode, u8) {
        let idx = usize::from(pad);
        if idx >= PAD_COUNT {
            return (LedMode::Solid, 0);
        }
        if self.daemon_connected && !self.is_dirty() {
            return self.pad_leds[idx];
        }
        (LedMode::Solid, self.draft_pad_color(pad, true).index())
    }

    /// Effective RGB color to render on pad `pad` in the mockup (supporting 24-bit `#RRGGBB`).
    pub fn display_pad_rgb(&self, pad: u8) -> (u8, u8, u8) {
        let idx = usize::from(pad);
        if idx >= PAD_COUNT {
            return (0, 0, 0);
        }
        if self.daemon_connected && !self.is_dirty() {
            if let Some(rgb) = self.pad_rgb[idx] {
                return rgb;
            }
            return palette_rgb(self.pad_leds[idx].1);
        }
        self.draft_pad_color(pad, true).to_rgb()
    }

    /// Primary label and compact technical subtitle for pad `pad`.
    pub fn pad_labels(&self, pad: u8) -> (String, String) {
        let Some(profile) = self.draft_config.profiles.get(&self.active_profile) else {
            return (String::new(), String::new());
        };
        let Some(bank) = profile.banks.iter().find(|b| b.name == self.active_bank) else {
            return (String::new(), String::new());
        };
        let Some(entry) = bank.pads.iter().find(|e| e.pad == pad) else {
            return (String::new(), String::new());
        };

        let auto_sub = match &entry.action {
            PadAction::Note { note, .. } => midi_note_name(*note),
            PadAction::Chord { notes, .. } => {
                if let Some(&root) = notes.first() {
                    format!("{} ({}n)", midi_note_name(root), notes.len())
                } else {
                    "Chord".to_string()
                }
            }
            PadAction::Cc { cc, .. } => format!("CC {cc}"),
            PadAction::Osc { address, .. } => short_osc_label(address),
            PadAction::BankSelect { target_bank, .. } => format!("-> {target_bank}"),
            PadAction::NextBank { .. } => "Next Bank".to_string(),
            PadAction::PrevBank { .. } => "Prev Bank".to_string(),
            PadAction::ProfileSelect { target_profile, .. } => format!("Prof:{target_profile}"),
        };

        if let Some(ref lbl) = entry.label {
            if !lbl.trim().is_empty() {
                return (lbl.clone(), auto_sub);
            }
        }
        (auto_sub, String::new())
    }

    /// Primary label and compact technical subtitle for pot `pot` (`0..=7`).
    pub fn pot_labels(&self, pot: u8) -> (String, String) {
        let prefix = if self.effective_device_model().has_endless_encoders() {
            "Enc"
        } else {
            "Pot"
        };
        let default_title = format!("{prefix} {}", pot + 1);
        let Some(profile) = self.draft_config.profiles.get(&self.active_profile) else {
            return (default_title, "Unassigned".to_string());
        };
        let Some(pb_idx) = profile.resolve_pot_bank(self.active_pot_mode, &self.active_bank) else {
            return (default_title, "Unassigned".to_string());
        };
        let Some(entry) = profile.pot_banks[pb_idx].pots.iter().find(|p| p.pot == pot) else {
            return (default_title, "Unassigned".to_string());
        };
        format_continuous_labels(entry.label.as_deref(), &entry.action, default_title)
    }

    /// Primary label and compact technical subtitle for fader `fader` (`0..=8`).
    pub fn fader_labels(&self, fader: u8) -> (String, String) {
        let default_title = if fader == 8 {
            "Master".to_string()
        } else {
            format!("Fader {}", fader + 1)
        };
        let Some(profile) = self.draft_config.profiles.get(&self.active_profile) else {
            return (default_title, "Unassigned".to_string());
        };
        let Some(fb_idx) = profile.resolve_fader_bank(self.active_fader_mode, &self.active_bank)
        else {
            return (default_title, "Unassigned".to_string());
        };
        let Some(entry) = profile.fader_banks[fb_idx]
            .faders
            .iter()
            .find(|f| f.fader == fader)
        else {
            return (default_title, "Unassigned".to_string());
        };
        format_continuous_labels(entry.label.as_deref(), &entry.action, default_title)
    }

    /// Short display label for a control button binding.
    pub fn button_label(&self, button: ControlButton, fallback: &str) -> String {
        if let Some(profile) = self.draft_config.profiles.get(&self.active_profile) {
            if let Some(entry) = profile.buttons.get(&button) {
                if let Some(ref lbl) = entry.label {
                    if !lbl.trim().is_empty() {
                        return lbl.clone();
                    }
                }
                return match &entry.action {
                    ButtonAction::Osc { address, .. } => short_osc_label(address),
                    ButtonAction::Cc { cc, .. } => format!("CC {cc}"),
                    ButtonAction::NextBank => "Next Bank".to_string(),
                    ButtonAction::PrevBank => "Prev Bank".to_string(),
                    ButtonAction::BankSelect { target_bank } => format!("-> {target_bank}"),
                    ButtonAction::NextProfile => "Next Prof".to_string(),
                    ButtonAction::PrevProfile => "Prev Prof".to_string(),
                    ButtonAction::ProfileSelect { target_profile } => format!("P:{target_profile}"),
                };
            }
        }
        fallback.to_string()
    }
}

fn format_continuous_labels(
    label: Option<&str>,
    action: &PotAction,
    default_title: String,
) -> (String, String) {
    let sub = match action {
        PotAction::Cc { channel, cc, .. } => format!("Ch{channel} CC{cc}"),
        PotAction::Osc { address, .. } => short_osc_label(address),
    };
    let title = label
        .filter(|s| !s.trim().is_empty())
        .map_or(default_title, ToString::to_string);
    (title, sub)
}

fn short_osc_label(addr: &str) -> String {
    let parts: Vec<&str> = addr.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [] => addr.to_string(),
        [only] => format!("/{only}"),
        [.., prev, last] => format!("{prev}/{last}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lkmini_core::config::{Color, PadEntry, VelocityMode};
    use lkmini_core::palette::{contrasting_text_rgb, palette_rgb};

    #[test]
    fn offline_state_transitions_and_dirty_tracking() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_path = dir.join("config.toml");

        let mut st = GuiState::new_offline(cfg_path.clone(), false);
        assert!(!st.daemon_connected);
        assert!(!st.is_dirty());

        // Edit draft config -> dirty becomes true
        st.draft_config
            .profiles
            .get_mut(&st.active_profile)
            .unwrap()
            .banks[0]
            .pads
            .retain(|e| e.pad != 0);
        st.draft_config
            .profiles
            .get_mut(&st.active_profile)
            .unwrap()
            .banks[0]
            .pads
            .push(PadEntry {
                pad: 0,
                label: Some("Kick".to_string()),
                action: PadAction::Note {
                    channel: 10,
                    note: 36,
                    velocity_mode: VelocityMode::Passthrough,
                    fixed_velocity: 100,
                    color_idle: Color::Palette(5),
                    color_active: Color::Palette(21),
                },
            });
        assert!(st.is_dirty());
        assert_eq!(st.pad_labels(0), ("Kick".to_string(), "C2".to_string()));
        assert_eq!(st.display_pad_led(0), (LedMode::Solid, 5));

        // Save offline clears dirty flag and writes config
        st.save_offline().expect("offline save");
        assert!(!st.is_dirty());
        assert!(cfg_path.exists());

        // Edit and revert restores committed state
        st.draft_config.osc.enabled = false;
        assert!(st.is_dirty());
        st.revert();
        assert!(!st.is_dirty());
        assert!(st.draft_config.osc.enabled);

        // Simulate connecting to daemon, receiving telemetry, then disconnecting back to offline
        st.apply_client_event(ClientEvent::Connected);
        assert!(st.daemon_connected);
        st.apply_client_event(ClientEvent::Message(Box::new(DaemonToGui::PadActivity {
            index: 4,
            pressed: true,
            velocity: 100,
        })));
        assert!(st.pad_pressed[4]);
        assert_eq!(st.selected, SelectedControl::Pad(4));

        st.apply_client_event(ClientEvent::Disconnected);
        assert!(!st.daemon_connected);
        assert!(!st.pad_pressed[4]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_contrast_helper_handles_all_128_colors() {
        for idx in 0..128u8 {
            let bg = palette_rgb(idx);
            let fg = contrasting_text_rgb(bg);
            assert!(fg == (16, 18, 22) || fg == (244, 246, 250));
        }
    }

    #[test]
    fn follow_hardware_selects_buttons_and_delete_cleans_dangling_refs() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-del-{}", std::process::id()));
        let mut st = GuiState::new_offline(dir.join("missing.toml"), false);

        // ButtonActivity follows hardware selection
        st.apply_daemon_message(DaemonToGui::ButtonActivity {
            button: ControlButton::Play,
            pressed: true,
        });
        assert_eq!(st.selected, SelectedControl::Button(ControlButton::Play));

        // Add second bank and a BankSelect pad referencing it, plus a bank-scoped pot bank
        let profile = st.active_profile_mut().unwrap();
        profile.banks.clear();
        profile.pot_banks.clear();
        profile.banks.push(lkmini_core::config::PadBankConfig {
            name: "bank_1".to_string(),
            pads: Vec::new(),
        });
        profile.banks.push(lkmini_core::config::PadBankConfig {
            name: "bank_2".to_string(),
            pads: Vec::new(),
        });
        profile.default_bank = Some("bank_1".to_string());
        profile.banks[0].pads.push(PadEntry {
            pad: 7,
            label: None,
            action: PadAction::BankSelect {
                target_bank: "bank_2".to_string(),
                color_idle: Color::Palette(47),
                color_active: Color::Palette(45),
            },
        });
        profile.pot_banks.push(lkmini_core::config::PotBankConfig {
            pot_mode: Some(PotMode::Device),
            pad_bank: Some("bank_2".to_string()),
            takeover: None,
            pots: Vec::new(),
        });

        // FullState while dirty must preserve unsaved active_bank
        st.active_bank = "bank_2".to_string();
        assert!(st.is_dirty());
        st.apply_daemon_message(DaemonToGui::FullState {
            device_connected: true,
            port_name: None,
            device_model: DeviceModel::MiniMk3,
            config: Box::new(Config::minimal_default()),
            active_profile: "default".to_string(),
            active_bank: "bank_1".to_string(),
            active_pot_mode: PotMode::Device,
            active_fader_mode: FaderMode::Volume,
            active_pad_layout: PadLayout::Session,
            shift_held: false,
            pad_leds: [(LedMode::Solid, 0); PAD_COUNT],
            pad_rgb: [None; PAD_COUNT],
            pad_pressed: [false; PAD_COUNT],
            pots: std::array::from_fn(|i| PotTelemetry::empty(i as u8)),
            faders: std::array::from_fn(|i| PotTelemetry::empty(i as u8)),
            oled_lines: [String::new(), String::new(), String::new()],
        });
        assert_eq!(st.active_bank, "bank_2");

        // Deleting bank_2 removes dangling BankSelect & scoped pot bank so config validates cleanly
        st.delete_active_bank();
        assert_eq!(st.active_bank, "bank_1");
        assert!(st.draft_config.validate().is_ok());
        assert!(st.active_profile_ref().unwrap().pot_banks.is_empty());
        assert!(st.active_profile_ref().unwrap().banks[0].pads.is_empty());
    }

    #[test]
    fn ensure_pot_bank_exact_narrows_scope_without_mutating_shared_bank() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-potscope-{}", std::process::id()));
        let mut st = GuiState::new_offline(dir.join("missing.toml"), false);

        // Seed a shared Device pot bank
        let profile = st.active_profile_mut().unwrap();
        profile.pot_banks.clear();
        let shared_idx = st
            .ensure_pot_bank_exact(Some(PotMode::Device), None, None)
            .unwrap();
        st.active_profile_mut().unwrap().pot_banks[shared_idx]
            .pots
            .push(lkmini_core::config::PotEntry {
                pot: 0,
                label: Some("FX 1".to_string()),
                action: PotAction::Osc {
                    address: "/fxparam/1/value".to_string(),
                    min: 0.0,
                    max: 1.0,
                    feedback_address: None,
                },
            });

        // Narrow to (Device, bank_1) seeded from shared_idx -> creates a new bank without altering shared
        let bank_idx = st
            .ensure_pot_bank_exact(
                Some(PotMode::Device),
                Some("bank_1".to_string()),
                Some(shared_idx),
            )
            .unwrap();
        assert_ne!(bank_idx, shared_idx);
        let profile = st.active_profile_ref().unwrap();
        assert_eq!(profile.pot_banks.len(), 2);
        assert_eq!(profile.pot_banks[shared_idx].pad_bank, None);
        assert_eq!(
            profile.pot_banks[bank_idx].pad_bank.as_deref(),
            Some("bank_1")
        );
        assert_eq!(profile.pot_banks[bank_idx].pots.len(), 1);
    }

    #[test]
    fn mk4_model_selection_fader_telemetry_and_oled_state() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-mk4-{}", std::process::id()));
        let mut st = GuiState::new_offline(dir.join("missing.toml"), false);

        // Offline preview switches to Mk4Full and updates OLED preview
        st.offline_preview_model = DeviceModel::Mk4Full;
        st.refresh_offline_oled();
        assert_eq!(st.effective_device_model(), DeviceModel::Mk4Full);
        assert_eq!(st.oled_lines[2], "Enc: Plugin");

        // Create a fader bank and verify fader labels & FaderUpdate telemetry
        st.active_profile_mut().unwrap().fader_banks.clear();
        let fb_idx = st
            .ensure_fader_bank_exact(Some(FaderMode::Volume), None, None)
            .unwrap();
        st.active_profile_mut().unwrap().fader_banks[fb_idx]
            .faders
            .push(lkmini_core::config::FaderEntry {
                fader: 8,
                label: Some("Main".to_string()),
                action: PotAction::Osc {
                    address: "/master/volume".to_string(),
                    min: 0.0,
                    max: 1.0,
                    feedback_address: None,
                },
            });
        assert_eq!(
            st.fader_labels(8),
            ("Main".to_string(), "master/volume".to_string())
        );

        st.apply_daemon_message(DaemonToGui::DeviceStatus {
            connected: true,
            port_name: Some("Launchkey MK4 49 DAW".to_string()),
            device_model: DeviceModel::Mk4Full,
        });
        st.apply_daemon_message(DaemonToGui::FaderUpdate(PotTelemetry {
            index: 8,
            hw_value: Some(110),
            target_value: Some(0.86),
            caught: true,
        }));
        assert_eq!(st.faders[8].hw_value, Some(110));
        assert_eq!(st.selected, SelectedControl::Fader(8));

        st.apply_daemon_message(DaemonToGui::OledUpdate {
            lines: [
                "reaper".to_string(),
                "Bank: mixer".to_string(),
                "Enc: Sends".to_string(),
            ],
        });
        assert_eq!(st.oled_lines[1], "Bank: mixer");
    }

    #[test]
    fn mk3_full_fader_mode_validation_drum_layout_and_rgb_pads() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-mk3full-{}", std::process::id()));
        let mut st = GuiState::new_offline(dir.join("missing.toml"), false);

        // Switching offline model to Mk3Full updates line 3 prefix to Pot and restricts fader mode if invalid
        st.offline_preview_model = DeviceModel::Mk3Full;
        st.active_fader_mode = FaderMode::Custom2;
        st.ensure_valid_selection();
        assert_eq!(st.active_fader_mode, FaderMode::Volume);
        st.refresh_offline_oled();
        assert_eq!(st.oled_lines[2], "Pot: Device");

        // Offline custom 24-bit RGB pad color renders exact RGB
        let pads = &mut st
            .draft_config
            .profiles
            .get_mut(&st.active_profile)
            .unwrap()
            .banks[0]
            .pads;
        pads.retain(|e| e.pad != 2);
        pads.push(PadEntry {
            pad: 2,
            label: Some("CustomRGB".to_string()),
            action: PadAction::Note {
                channel: 1,
                note: 60,
                velocity_mode: VelocityMode::Passthrough,
                fixed_velocity: 100,
                color_idle: lkmini_core::config::Color::Rgb(12, 34, 56),
                color_active: lkmini_core::config::Color::Palette(21),
            },
        });
        assert_eq!(st.display_pad_rgb(2), (12, 34, 56));

        // Live ModeChanged + LedUpdate syncs PadLayout::Drum and 24-bit RGB override
        st.daemon_connected = true;
        st.committed_config = st.draft_config.clone();
        st.apply_daemon_message(DaemonToGui::ModeChanged {
            active_profile: st.active_profile.clone(),
            active_bank: st.active_bank.clone(),
            active_pot_mode: PotMode::Device,
            active_fader_mode: FaderMode::SendA,
            active_pad_layout: PadLayout::Drum,
            shift_held: false,
        });
        assert_eq!(st.active_pad_layout, PadLayout::Drum);
        st.apply_daemon_message(DaemonToGui::LedUpdate {
            target: LedTarget::Pad(2),
            mode: LedMode::Solid,
            color: 5,
            rgb: Some((200, 100, 50)),
        });
        assert_eq!(st.display_pad_rgb(2), (200, 100, 50));
    }

    #[test]
    fn apply_profile_defaults_and_model_aware_pot_labels() {
        let dir = std::env::temp_dir().join(format!("lkmini-gui-profdef-{}", std::process::id()));
        let mut st = GuiState::new_offline(dir.join("missing.toml"), false);

        // Add a custom profile with distinct default bank, pot mode, and pad layout
        st.draft_config.profiles.insert(
            "drum_live".to_string(),
            ProfileConfig {
                default_bank: Some("kit_b".to_string()),
                default_pot_mode: PotMode::Volume,
                default_pad_layout: PadLayout::Drum,
                banks: vec![
                    lkmini_core::config::PadBankConfig {
                        name: "kit_a".to_string(),
                        pads: Vec::new(),
                    },
                    lkmini_core::config::PadBankConfig {
                        name: "kit_b".to_string(),
                        pads: Vec::new(),
                    },
                ],
                pot_banks: Vec::new(),
                fader_banks: Vec::new(),
                buttons: std::collections::BTreeMap::new(),
            },
        );

        st.active_profile = "drum_live".to_string();
        st.apply_profile_defaults();
        assert_eq!(st.active_bank, "kit_b");
        assert_eq!(st.active_pot_mode, PotMode::Volume);
        assert_eq!(st.active_pad_layout, PadLayout::Drum);

        // Unassigned pot labels adapt between Pot (MK3) and Enc (MK4)
        st.offline_preview_model = DeviceModel::Mk3Compact;
        assert_eq!(
            st.pot_labels(7),
            ("Pot 8".to_string(), "Unassigned".to_string())
        );
        st.offline_preview_model = DeviceModel::Mk4Compact;
        assert_eq!(
            st.pot_labels(7),
            ("Enc 8".to_string(), "Unassigned".to_string())
        );
    }
}
