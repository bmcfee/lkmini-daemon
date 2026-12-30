use crossbeam_channel::Receiver;
use lkmini_core::config::{
    ButtonAction, Config, OscArgValue, PadAction, PotAction, ProfileConfig, TriggerMode,
    VelocityMode,
};
use lkmini_core::device::{DeviceModel, DeviceModelSetting, UNIVERSAL_DEVICE_INQUIRY};
use lkmini_core::error::Result;
use lkmini_core::ipc::{atomic_write_config, DaemonToGui, GuiToDaemon, PotTelemetry};
use lkmini_core::oled::{
    format_static_display_lines, OledCache, OLED_CONFIG_THREE_LINE, OLED_TARGET_ENCODER_START,
    OLED_TARGET_FADER_START, OLED_TARGET_STATIC,
};
use lkmini_core::protocol::{
    decode_daw_message_for_model, encode_button_led_message, encode_fader_mode_for_model,
    encode_pad_layout_for_model, encode_pad_led_message, encode_pot_mode_for_model,
    encode_pot_value_feedback, is_realtime_clock, note_to_drum_pad, note_to_session_pad, ButtonMap,
    ControlButton, DawMessage, FaderMode, LedCache, LedMode, LedState, LedTarget, PadLayout,
    PotMode, DAW_MODE_ENTER, DAW_MODE_EXIT, DRUM_CHANNEL, FADER_COUNT, MAX_CHORD_NOTES,
    MK4_DAW_DRUM_DISABLE, MK4_DAW_DRUM_ENABLE, PAD_COUNT, POT_COUNT,
};
use rosc::{OscMessage, OscType};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::ops::ControlFlow;
use std::path::PathBuf;
use tracing::{debug, info, trace, warn};

use crate::ipc_server::IpcBroadcaster;
use crate::midi::MidiSink;
use crate::osc::OscSink;
use crate::soft_takeover::SoftTakeoverEngine;

/// Events processed by the central single-threaded router.
#[derive(Debug, Clone)]
pub enum Event {
    HardwareMidi(Vec<u8>),
    VirtualMidiIn(Vec<u8>),
    OscIn(OscMessage),
    DeviceConnected {
        port_name: Option<String>,
    },
    DeviceDisconnected,
    IpcCommand {
        client_id: u64,
        command: GuiToDaemon,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default)]
struct ActivePadNotes {
    channel_0idx: u8,
    notes: [u8; MAX_CHORD_NOTES],
    len: u8,
}

impl ActivePadNotes {
    fn clear(&mut self) {
        self.len = 0;
    }

    fn set_single(&mut self, channel_0idx: u8, note: u8) {
        self.channel_0idx = channel_0idx;
        self.notes[0] = note;
        self.len = 1;
    }

    fn set_slice(&mut self, channel_0idx: u8, notes: &[u8]) {
        self.channel_0idx = channel_0idx;
        let count = notes.len().min(MAX_CHORD_NOTES);
        self.notes[..count].copy_from_slice(&notes[..count]);
        self.len = count as u8;
    }

    fn as_slice(&self) -> &[u8] {
        &self.notes[..usize::from(self.len)]
    }
}

/// Central single-threaded MIDI/OSC/IPC routing state machine.
pub struct Router {
    config: Config,
    device_model: DeviceModel,
    profile_names: Vec<String>,
    active_profile_idx: usize,
    active_bank_idx: usize,
    active_pot_mode: PotMode,
    active_pot_bank_idx: Option<usize>,
    active_fader_mode: FaderMode,
    active_fader_bank_idx: Option<usize>,
    active_pad_layout: PadLayout,
    shift_held: bool,
    button_map: ButtonMap,
    led_cache: LedCache,
    oled_cache: OledCache,
    takeover: SoftTakeoverEngine<(usize, usize), POT_COUNT>,
    fader_takeover: SoftTakeoverEngine<(usize, usize), FADER_COUNT>,
    pad_toggles: Vec<Vec<[bool; PAD_COUNT]>>,
    pad_pressed: [bool; PAD_COUNT],
    active_pad_notes: [ActivePadNotes; PAD_COUNT],
    button_toggles: Vec<BTreeMap<ControlButton, bool>>,
    connected: bool,
    device_port_name: Option<String>,
    ipc: Option<IpcBroadcaster>,
    config_path: Option<PathBuf>,
}

impl Router {
    pub fn new(config: Config, initial_profile: &str) -> Result<Self> {
        let profile_names: Vec<String> = config.profiles.keys().cloned().collect();
        let active_profile_idx = profile_names
            .iter()
            .position(|p| p == initial_profile)
            .ok_or_else(|| {
                lkmini_core::error::DaemonError::ConfigValidation(format!(
                    "initial profile '{initial_profile}' not found"
                ))
            })?;

        let device_model = config
            .midi
            .device_model
            .explicit_model()
            .unwrap_or(DeviceModel::MiniMk3);
        let button_map = config.build_button_map_for_model(device_model);
        let pad_toggles: Vec<Vec<[bool; PAD_COUNT]>> = profile_names
            .iter()
            .map(|name| {
                let bank_count = config.profiles[name].banks.len();
                vec![[false; PAD_COUNT]; bank_count]
            })
            .collect();
        let button_toggles = vec![BTreeMap::new(); profile_names.len()];

        let profile = &config.profiles[&profile_names[active_profile_idx]];
        let active_bank_idx = profile.initial_bank_index();
        let mut active_pot_mode = profile.default_pot_mode;
        if encode_pot_mode_for_model(device_model, active_pot_mode).is_none() {
            active_pot_mode = PotMode::Device;
        }
        let bank_name = &profile.banks[active_bank_idx].name;
        let active_pot_bank_idx = profile.resolve_pot_bank(active_pot_mode, bank_name);
        let active_fader_mode = FaderMode::Volume;
        let active_fader_bank_idx = profile.resolve_fader_bank(active_fader_mode, bank_name);
        let active_pad_layout = profile.default_pad_layout;

        let mut router = Self {
            config,
            device_model,
            profile_names,
            active_profile_idx,
            active_bank_idx,
            active_pot_mode,
            active_pot_bank_idx,
            active_fader_mode,
            active_fader_bank_idx,
            active_pad_layout,
            shift_held: false,
            button_map,
            led_cache: LedCache::new(),
            oled_cache: OledCache::new(),
            takeover: SoftTakeoverEngine::new(),
            fader_takeover: SoftTakeoverEngine::new(),
            pad_toggles,
            pad_pressed: [false; PAD_COUNT],
            active_pad_notes: [ActivePadNotes::default(); PAD_COUNT],
            button_toggles,
            connected: false,
            device_port_name: None,
            ipc: None,
            config_path: None,
        };
        router.clamp_modes_for_model();
        router.active_pot_bank_idx = router
            .active_profile()
            .resolve_pot_bank(router.active_pot_mode, router.active_bank_name());
        router.active_fader_bank_idx = router
            .active_profile()
            .resolve_fader_bank(router.active_fader_mode, router.active_bank_name());
        router.sync_led_cache_for_active_view();
        router.sync_oled_preview_only();
        Ok(router)
    }

    #[must_use]
    pub fn with_ipc(mut self, ipc: Option<IpcBroadcaster>, config_path: Option<PathBuf>) -> Self {
        self.ipc = ipc;
        self.config_path = config_path;
        self
    }

    pub fn active_profile_name(&self) -> &str {
        &self.profile_names[self.active_profile_idx]
    }

    pub fn active_bank_name(&self) -> &str {
        &self.active_profile().banks[self.active_bank_idx].name
    }

    pub fn active_pot_mode(&self) -> PotMode {
        self.active_pot_mode
    }

    pub fn active_fader_mode(&self) -> FaderMode {
        self.active_fader_mode
    }

    pub fn active_pad_layout(&self) -> PadLayout {
        self.active_pad_layout
    }

    pub fn device_model(&self) -> DeviceModel {
        self.device_model
    }

    pub fn led_cache(&self) -> &LedCache {
        &self.led_cache
    }

    fn active_profile(&self) -> &ProfileConfig {
        &self.config.profiles[&self.profile_names[self.active_profile_idx]]
    }

    fn pot_telemetry(&self, pot: u8) -> PotTelemetry {
        continuous_telemetry(
            &self.takeover,
            self.active_profile_idx,
            self.active_pot_bank_idx,
            pot,
        )
    }

    fn fader_telemetry(&self, fader: u8) -> PotTelemetry {
        continuous_telemetry(
            &self.fader_takeover,
            self.active_profile_idx,
            self.active_fader_bank_idx,
            fader,
        )
    }

    fn clamp_modes_for_model(&mut self) {
        if encode_pot_mode_for_model(self.device_model, self.active_pot_mode).is_none() {
            self.active_pot_mode = PotMode::Device;
        }
        if self.device_model.has_faders()
            && encode_fader_mode_for_model(self.device_model, self.active_fader_mode).is_none()
        {
            self.active_fader_mode = FaderMode::Volume;
        }
    }

    fn send_pad_layout(&self, midi: &mut dyn MidiSink, send_mk4_disable: bool) {
        let _ = midi.send_hardware(&encode_pad_layout_for_model(
            self.device_model,
            self.active_pad_layout,
        ));
        if self.device_model.is_mk4() {
            if self.active_pad_layout == PadLayout::Drum {
                let _ = midi.send_hardware(&MK4_DAW_DRUM_ENABLE);
            } else if send_mk4_disable {
                let _ = midi.send_hardware(&MK4_DAW_DRUM_DISABLE);
            }
        }
    }

    fn send_hardware_modes(&self, midi: &mut dyn MidiSink, send_mk4_disable: bool) {
        self.send_pad_layout(midi, send_mk4_disable);
        if let Some(bytes) = encode_pot_mode_for_model(self.device_model, self.active_pot_mode) {
            let _ = midi.send_hardware(&bytes);
        }
        if self.device_model.has_faders() {
            if let Some(bytes) =
                encode_fader_mode_for_model(self.device_model, self.active_fader_mode)
            {
                let _ = midi.send_hardware(&bytes);
            }
        }
    }

    pub fn build_full_state(&self) -> DaemonToGui {
        let pots = std::array::from_fn(|i| self.pot_telemetry(i as u8));
        let faders = std::array::from_fn(|i| self.fader_telemetry(i as u8));
        DaemonToGui::FullState {
            device_connected: self.connected,
            port_name: self.device_port_name.clone(),
            device_model: self.device_model,
            config: Box::new(self.config.clone()),
            active_profile: self.active_profile_name().to_string(),
            active_bank: self.active_bank_name().to_string(),
            active_pot_mode: self.active_pot_mode,
            active_fader_mode: self.active_fader_mode,
            active_pad_layout: self.active_pad_layout,
            shift_held: self.shift_held,
            pad_leds: self.led_cache.pad_snapshot(),
            pad_rgb: self.led_cache.pad_rgb_snapshot(),
            pad_pressed: self.pad_pressed,
            pots,
            faders,
            oled_lines: self.oled_cache.static_lines(),
        }
    }

    fn emit_ipc(&self, msg: &DaemonToGui) {
        if let Some(ref ipc) = self.ipc {
            ipc.broadcast(msg);
        }
    }

    fn emit_mode_changed(&self) {
        self.emit_ipc(&DaemonToGui::ModeChanged {
            active_profile: self.active_profile_name().to_string(),
            active_bank: self.active_bank_name().to_string(),
            active_pot_mode: self.active_pot_mode,
            active_fader_mode: self.active_fader_mode,
            active_pad_layout: self.active_pad_layout,
            shift_held: self.shift_held,
        });
    }

    /// Run the blocking event loop until `Event::Shutdown` or channel disconnection.
    pub fn run(&mut self, rx: &Receiver<Event>, midi: &mut dyn MidiSink, osc: &mut dyn OscSink) {
        while let Ok(event) = rx.recv() {
            if self.handle_event(event, midi, osc).is_break() {
                break;
            }
        }
    }

    /// Process a single event. Returns `ControlFlow::Break(())` on `Event::Shutdown`.
    pub fn handle_event(
        &mut self,
        event: Event,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) -> ControlFlow<()> {
        match event {
            Event::DeviceConnected { port_name } => {
                self.connected = true;
                self.device_port_name.clone_from(&port_name);
                let detected = self
                    .config
                    .midi
                    .device_model
                    .explicit_model()
                    .or_else(|| port_name.as_deref().and_then(DeviceModel::from_port_name))
                    .unwrap_or(DeviceModel::MiniMk3);
                self.device_model = detected;
                self.button_map = self.config.build_button_map_for_model(self.device_model);
                self.led_cache.clear();
                self.oled_cache = OledCache::new();
                self.initialize_hardware(midi);
                self.emit_ipc(&DaemonToGui::DeviceStatus {
                    connected: true,
                    port_name,
                    device_model: self.device_model,
                });
                self.emit_ipc(&self.build_full_state());
            }
            Event::DeviceDisconnected => {
                self.connected = false;
                self.device_port_name = None;
                self.shift_held = false;
                self.release_all_active_notes(midi);
                self.emit_ipc(&DaemonToGui::DeviceStatus {
                    connected: false,
                    port_name: None,
                    device_model: self.device_model,
                });
            }
            Event::HardwareMidi(bytes) => {
                self.handle_hardware_midi(&bytes, midi, osc);
            }
            Event::VirtualMidiIn(bytes) => {
                self.handle_virtual_midi_in(&bytes, midi);
            }
            Event::OscIn(msg) => {
                self.handle_osc_in(&msg, midi);
            }
            Event::IpcCommand { client_id, command } => {
                self.handle_ipc_command(client_id, command, midi, osc);
            }
            Event::Shutdown => {
                info!("router shutting down");
                self.release_all_active_notes(midi);
                if self.connected {
                    if self.device_model.has_display() && self.config.midi.oled_enabled {
                        for frame in self.oled_cache.clear_all(self.device_model) {
                            let _ = midi.send_hardware(&frame);
                        }
                    }
                    if self.device_model.is_mk4() && self.active_pad_layout == PadLayout::Drum {
                        let _ = midi.send_hardware(&MK4_DAW_DRUM_DISABLE);
                    }
                    let _ = midi.send_hardware(&DAW_MODE_EXIT);
                    self.connected = false;
                }
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    fn handle_ipc_command(
        &mut self,
        client_id: u64,
        command: GuiToDaemon,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        match command {
            GuiToDaemon::RequestFullState => {
                if let Some(ref ipc) = self.ipc {
                    ipc.send_to(client_id, self.build_full_state());
                }
            }
            GuiToDaemon::ApplyConfig { config, persist } => {
                let res = self.apply_config(*config, persist, midi, osc);
                match res {
                    Ok(()) => {
                        if let Some(ref ipc) = self.ipc {
                            ipc.send_to(
                                client_id,
                                DaemonToGui::ConfigApplied {
                                    ok: true,
                                    error: None,
                                },
                            );
                        }
                        self.emit_ipc(&self.build_full_state());
                    }
                    Err(err) => {
                        warn!(error = %err, "rejected IPC ApplyConfig");
                        if let Some(ref ipc) = self.ipc {
                            ipc.send_to(
                                client_id,
                                DaemonToGui::ConfigApplied {
                                    ok: false,
                                    error: Some(err.to_string()),
                                },
                            );
                        }
                    }
                }
            }
            GuiToDaemon::SelectProfile(name) => {
                if self.profile_names.iter().any(|p| p == &name) {
                    self.switch_profile_by_name(&name, midi);
                    self.emit_ipc(&self.build_full_state());
                }
            }
            GuiToDaemon::SelectBank(name) => {
                if self.active_profile().find_bank_index(&name).is_some() {
                    self.switch_bank_by_name(&name, midi);
                    self.emit_ipc(&self.build_full_state());
                }
            }
            GuiToDaemon::SelectPotMode(mode) => {
                if mode != self.active_pot_mode
                    && encode_pot_mode_for_model(self.device_model, mode).is_some()
                {
                    self.active_pot_mode = mode;
                    if self.connected {
                        if let Some(bytes) = encode_pot_mode_for_model(self.device_model, mode) {
                            let _ = midi.send_hardware(&bytes);
                        }
                    }
                    self.refresh_active_pot_bank();
                    if self.device_model.has_endless_encoders() {
                        self.sync_mk4_encoder_positions(midi);
                    }
                    self.sync_oled_all(midi);
                    self.emit_mode_changed();
                    self.emit_ipc(&self.build_full_state());
                }
            }
            GuiToDaemon::SelectFaderMode(mode) => {
                if mode != self.active_fader_mode
                    && self.device_model.supported_fader_modes().contains(&mode)
                {
                    self.active_fader_mode = mode;
                    if self.connected && self.device_model.has_faders() {
                        if let Some(bytes) = encode_fader_mode_for_model(self.device_model, mode) {
                            let _ = midi.send_hardware(&bytes);
                        }
                    }
                    self.refresh_active_fader_bank();
                    self.sync_oled_all(midi);
                    self.emit_mode_changed();
                    self.emit_ipc(&self.build_full_state());
                }
            }
            GuiToDaemon::SelectPadLayout(layout) => {
                if layout != self.active_pad_layout
                    && matches!(layout, PadLayout::Session | PadLayout::Drum)
                {
                    self.active_pad_layout = layout;
                    if self.connected {
                        let _ = midi
                            .send_hardware(&encode_pad_layout_for_model(self.device_model, layout));
                        if self.device_model.is_mk4() {
                            let msg = if layout == PadLayout::Drum {
                                MK4_DAW_DRUM_ENABLE
                            } else {
                                MK4_DAW_DRUM_DISABLE
                            };
                            let _ = midi.send_hardware(&msg);
                        }
                    }
                    self.led_cache.clear_pads();
                    self.repaint_leds_diff(midi);
                    self.sync_oled_all(midi);
                    self.emit_mode_changed();
                    self.emit_ipc(&self.build_full_state());
                }
            }
            GuiToDaemon::PreviewLed {
                target,
                mode,
                color,
                rgb,
            } => {
                if self.connected {
                    let state = LedState {
                        mode,
                        color: color & 0x7F,
                        rgb,
                    };
                    let bytes = match target {
                        LedTarget::Pad(pad) => encode_pad_led_message(
                            self.device_model,
                            pad,
                            self.active_pad_layout,
                            state,
                        ),
                        LedTarget::Button(addr) => {
                            let kind = self.button_map.led_kind_for_addr(addr);
                            encode_button_led_message(self.device_model, addr, kind, state)
                        }
                    };
                    if let Some(bytes) = bytes {
                        let _ = midi.send_hardware(&bytes);
                    }
                }
            }
            GuiToDaemon::ClearLedPreview => {
                if self.connected {
                    self.led_cache.for_each_flush_for_model(
                        self.device_model,
                        self.active_pad_layout,
                        |msg| {
                            let _ = midi.send_hardware(msg);
                        },
                    );
                }
            }
            GuiToDaemon::SimulatePad { index, pressed } => {
                if pressed {
                    self.handle_pad_press(index, 100, midi, osc);
                } else {
                    self.handle_pad_release(index, midi, osc);
                }
            }
        }
    }

    fn apply_config(
        &mut self,
        new_config: Config,
        persist: bool,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) -> Result<()> {
        new_config.validate()?;
        if persist {
            if let Some(ref path) = self.config_path {
                atomic_write_config(path, &new_config)?;
                info!(path = %path.display(), "persisted updated configuration atomically");
            }
        }
        if new_config.osc.enabled {
            if let Ok(target) = new_config.osc.target_addr.parse::<SocketAddr>() {
                osc.set_target(target);
            }
        }

        let prev_profile = self.active_profile_name().to_string();
        let prev_bank = self.active_bank_name().to_string();

        self.release_all_active_notes(midi);
        self.pad_pressed = [false; PAD_COUNT];

        let new_profile_names: Vec<String> = new_config.profiles.keys().cloned().collect();
        let next_profile_idx = new_profile_names
            .iter()
            .position(|p| p == &prev_profile)
            .or_else(|| {
                new_config
                    .default_profile
                    .as_deref()
                    .and_then(|d| new_profile_names.iter().position(|p| p == d))
            })
            .unwrap_or(0);

        let next_profile = &new_config.profiles[&new_profile_names[next_profile_idx]];
        let next_bank_idx = next_profile
            .find_bank_index(&prev_bank)
            .unwrap_or_else(|| next_profile.initial_bank_index());

        let new_pad_toggles: Vec<Vec<[bool; PAD_COUNT]>> = new_profile_names
            .iter()
            .map(|pname| {
                let banks = &new_config.profiles[pname].banks;
                let old_p_idx = self.profile_names.iter().position(|p| p == pname);
                banks
                    .iter()
                    .map(|b| {
                        if let Some(op) = old_p_idx {
                            if let Some(ob) = self.config.profiles[pname].find_bank_index(&b.name) {
                                return self.pad_toggles[op][ob];
                            }
                        }
                        [false; PAD_COUNT]
                    })
                    .collect()
            })
            .collect();

        let new_button_toggles: Vec<BTreeMap<ControlButton, bool>> = new_profile_names
            .iter()
            .map(|pname| {
                if let Some(op) = self.profile_names.iter().position(|p| p == pname) {
                    self.button_toggles[op].clone()
                } else {
                    BTreeMap::new()
                }
            })
            .collect();

        let prev_model = self.device_model;
        let prev_oled_enabled = self.config.midi.oled_enabled;
        let prev_layout = self.active_pad_layout;
        let prev_profile_default_layout = self.config.profiles[&prev_profile].default_pad_layout;

        if let Some(explicit) = new_config.midi.device_model.explicit_model() {
            self.device_model = explicit;
        } else if new_config.midi.device_model == DeviceModelSetting::Auto
            && self.config.midi.device_model != DeviceModelSetting::Auto
        {
            self.device_model = self
                .device_port_name
                .as_deref()
                .and_then(DeviceModel::from_port_name)
                .unwrap_or(DeviceModel::MiniMk3);
        }

        if prev_oled_enabled
            && !new_config.midi.oled_enabled
            && self.connected
            && prev_model.has_display()
        {
            for frame in self.oled_cache.clear_all(prev_model) {
                let _ = midi.send_hardware(&frame);
            }
        }

        if next_profile_idx != self.active_profile_idx
            || next_profile.default_pad_layout != prev_profile_default_layout
        {
            self.active_pad_layout = next_profile.default_pad_layout;
        }

        let model_changed = self.device_model != prev_model;
        let layout_changed = self.active_pad_layout != prev_layout;
        if model_changed {
            self.led_cache.clear();
            self.oled_cache = OledCache::new();
        } else if layout_changed {
            self.led_cache.clear_pads();
        }

        self.button_map = new_config.build_button_map_for_model(self.device_model);
        self.config = new_config;
        self.profile_names = new_profile_names;
        self.active_profile_idx = next_profile_idx;
        self.active_bank_idx = next_bank_idx;
        self.clamp_modes_for_model();
        self.pad_toggles = new_pad_toggles;
        self.button_toggles = new_button_toggles;
        self.takeover.clear_banks();
        self.fader_takeover.clear_banks();
        self.refresh_active_pot_bank();
        self.refresh_active_fader_bank();

        if model_changed || layout_changed {
            if self.connected {
                self.send_hardware_modes(midi, prev_layout == PadLayout::Drum);
                if model_changed && self.config.midi.device_model == DeviceModelSetting::Auto {
                    let _ = midi.send_hardware(&UNIVERSAL_DEVICE_INQUIRY);
                }
            }
            if model_changed {
                self.sync_led_cache_for_active_view();
                if self.connected {
                    self.led_cache.for_each_flush_for_model(
                        self.device_model,
                        self.active_pad_layout,
                        |msg| {
                            let _ = midi.send_hardware(msg);
                        },
                    );
                }
            } else {
                self.repaint_leds_diff(midi);
            }
        } else {
            self.repaint_leds_diff(midi);
        }

        if self.device_model.has_endless_encoders() {
            self.sync_mk4_encoder_positions(midi);
        }
        self.sync_oled_all(midi);
        if model_changed || layout_changed {
            self.emit_mode_changed();
        }
        Ok(())
    }

    fn initialize_hardware(&mut self, midi: &mut dyn MidiSink) {
        self.clamp_modes_for_model();
        self.refresh_active_pot_bank();
        self.refresh_active_fader_bank();
        info!(
            model = %self.device_model,
            profile = %self.active_profile_name(),
            bank = %self.active_bank_name(),
            pot_mode = %self.active_pot_mode,
            pad_layout = ?self.active_pad_layout,
            "initializing Launchkey DAW mode"
        );
        let _ = midi.send_hardware(&DAW_MODE_ENTER);
        self.send_hardware_modes(midi, false);
        if self.config.midi.device_model == DeviceModelSetting::Auto {
            let _ = midi.send_hardware(&UNIVERSAL_DEVICE_INQUIRY);
        }

        self.sync_led_cache_for_active_view();
        self.led_cache
            .for_each_flush_for_model(self.device_model, self.active_pad_layout, |msg| {
                let _ = midi.send_hardware(msg);
            });
        if self.device_model.has_endless_encoders() {
            self.sync_mk4_encoder_positions(midi);
        }
        self.sync_oled_all(midi);
    }

    fn handle_hardware_midi(
        &mut self,
        bytes: &[u8],
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        match decode_daw_message_for_model(self.device_model, bytes, &self.button_map) {
            DawMessage::DeviceInquiryReply(detected) => {
                if self.config.midi.device_model == DeviceModelSetting::Auto
                    && detected != self.device_model
                {
                    info!(
                        from = %self.device_model,
                        to = %detected,
                        "detected Launchkey hardware model via Device Inquiry"
                    );
                    self.device_model = detected;
                    self.button_map = self.config.build_button_map_for_model(detected);
                    self.led_cache.clear();
                    self.oled_cache = OledCache::new();
                    self.clamp_modes_for_model();
                    self.refresh_active_pot_bank();
                    self.refresh_active_fader_bank();
                    self.send_hardware_modes(midi, false);
                    self.sync_led_cache_for_active_view();
                    self.led_cache.for_each_flush_for_model(
                        detected,
                        self.active_pad_layout,
                        |msg| {
                            let _ = midi.send_hardware(msg);
                        },
                    );
                    if detected.has_endless_encoders() {
                        self.sync_mk4_encoder_positions(midi);
                    }
                    self.sync_oled_all(midi);
                    self.emit_ipc(&DaemonToGui::DeviceStatus {
                        connected: true,
                        port_name: self.device_port_name.clone(),
                        device_model: detected,
                    });
                    self.emit_ipc(&self.build_full_state());
                }
            }
            DawMessage::PadNoteOn { pad, velocity } => {
                self.handle_pad_press(pad, velocity, midi, osc);
            }
            DawMessage::PadNoteOff { pad, .. } => {
                self.handle_pad_release(pad, midi, osc);
            }
            DawMessage::PadPolyAftertouch { pad, pressure } => {
                if self.config.midi.forward_aftertouch {
                    let pad_idx = usize::from(pad);
                    if pad_idx < PAD_COUNT {
                        let active = self.active_pad_notes[pad_idx];
                        for &note in active.as_slice() {
                            let _ = midi.send_virtual(&[
                                0xA0 | active.channel_0idx,
                                note,
                                pressure & 0x7F,
                            ]);
                        }
                    }
                }
            }
            DawMessage::PadChannelPressure { pressure } => {
                if self.config.midi.forward_aftertouch {
                    let mut ch_mask = 0u16;
                    for slot in &self.active_pad_notes {
                        if slot.len > 0 {
                            let bit = 1u16 << (slot.channel_0idx & 0x0F);
                            if (ch_mask & bit) == 0 {
                                ch_mask |= bit;
                                let _ = midi.send_virtual(&[
                                    0xD0 | (slot.channel_0idx & 0x0F),
                                    pressure & 0x7F,
                                ]);
                            }
                        }
                    }
                }
            }
            DawMessage::PotChange { pot, value } => {
                self.handle_pot_change(pot, value, midi, osc);
            }
            DawMessage::PotRelative { pot, delta } => {
                self.handle_pot_relative(pot, delta, midi, osc);
            }
            DawMessage::FaderChange { fader, value } => {
                self.handle_fader_change(fader, value, midi, osc);
            }
            DawMessage::PotModeChanged(mode) => {
                self.handle_pot_mode_change(mode, midi);
            }
            DawMessage::FaderModeChanged(mode) => {
                self.handle_fader_mode_change(mode, midi);
            }
            DawMessage::PadLayoutChanged(layout) => {
                debug!(?layout, "hardware reported pad layout change");
                if layout != self.active_pad_layout
                    && matches!(layout, PadLayout::Session | PadLayout::Drum)
                {
                    self.active_pad_layout = layout;
                    if self.connected && self.device_model.is_mk4() {
                        let msg = if layout == PadLayout::Drum {
                            MK4_DAW_DRUM_ENABLE
                        } else {
                            MK4_DAW_DRUM_DISABLE
                        };
                        let _ = midi.send_hardware(&msg);
                    }
                    self.led_cache.clear_pads();
                    self.repaint_leds_diff(midi);
                    self.sync_oled_all(midi);
                    self.emit_mode_changed();
                }
            }
            DawMessage::Button {
                button, pressed, ..
            } => {
                self.handle_button(button, pressed, midi, osc);
            }
            DawMessage::Unknown => {
                trace!(raw = ?bytes, "unhandled Port 2 MIDI message");
            }
        }
    }

    fn handle_pad_press(
        &mut self,
        pad: u8,
        velocity: u8,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        let pad_idx = usize::from(pad);
        if pad_idx >= PAD_COUNT {
            return;
        }
        self.pad_pressed[pad_idx] = true;
        self.emit_ipc(&DaemonToGui::PadActivity {
            index: pad,
            pressed: true,
            velocity,
        });

        let bank_idx = self.active_bank_idx;
        let profile_idx = self.active_profile_idx;
        let profile_name = &self.profile_names[profile_idx];
        let bank = &self.config.profiles[profile_name].banks[bank_idx];
        let Some(entry) = bank.pads.iter().find(|e| e.pad == pad) else {
            return;
        };

        match &entry.action {
            PadAction::Note {
                channel,
                note,
                velocity_mode,
                fixed_velocity,
                color_active,
                ..
            } => {
                let ch0 = channel - 1;
                let vel = match velocity_mode {
                    VelocityMode::Passthrough => velocity,
                    VelocityMode::Fixed => *fixed_velocity,
                };
                let msg = [0x90 | ch0, *note, vel];
                let _ = midi.send_virtual(&msg);
                self.active_pad_notes[pad_idx].set_single(ch0, *note);
                let active_state = color_active.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, active_state, midi);
            }
            PadAction::Chord {
                channel,
                notes,
                velocity_mode,
                fixed_velocity,
                color_active,
                ..
            } => {
                let ch0 = channel - 1;
                let vel = match velocity_mode {
                    VelocityMode::Passthrough => velocity,
                    VelocityMode::Fixed => *fixed_velocity,
                };
                for &n in notes {
                    let msg = [0x90 | ch0, n, vel];
                    let _ = midi.send_virtual(&msg);
                }
                self.active_pad_notes[pad_idx].set_slice(ch0, notes);
                let active_state = color_active.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, active_state, midi);
            }
            PadAction::Cc {
                channel,
                cc,
                mode,
                on_value,
                off_value,
                color_idle,
                color_active,
                led_mode_active,
            } => {
                let ch0 = channel - 1;
                let cc_num = *cc;
                let on_val = *on_value;
                let off_val = *off_value;
                let idle_state = color_idle.to_led_state(LedMode::Solid);
                let active_state = color_active.to_led_state(*led_mode_active);

                match mode {
                    TriggerMode::Momentary => {
                        let msg = [0xB0 | ch0, cc_num, on_val];
                        let _ = midi.send_virtual(&msg);
                        self.write_pad_led(pad, active_state, midi);
                    }
                    TriggerMode::Toggle => {
                        let next = !self.pad_toggles[profile_idx][bank_idx][pad_idx];
                        self.pad_toggles[profile_idx][bank_idx][pad_idx] = next;
                        let val = if next { on_val } else { off_val };
                        let msg = [0xB0 | ch0, cc_num, val];
                        let _ = midi.send_virtual(&msg);
                        if next {
                            self.write_pad_led(pad, active_state, midi);
                        } else {
                            self.write_pad_led(pad, idle_state, midi);
                        }
                    }
                }
            }
            PadAction::Osc {
                address,
                args,
                off_args,
                mode,
                color_idle,
                color_active,
                led_mode_active,
                ..
            } => {
                let idle_state = color_idle.to_led_state(LedMode::Solid);
                let active_state = color_active.to_led_state(*led_mode_active);

                match mode {
                    TriggerMode::Momentary => {
                        let osc_msg = OscMessage {
                            addr: address.clone(),
                            args: convert_osc_args(args),
                        };
                        if let Err(err) = osc.send_osc(osc_msg) {
                            warn!(error = %err, "failed to send pad OSC message");
                        }
                        self.write_pad_led(pad, active_state, midi);
                    }
                    TriggerMode::Toggle => {
                        let next = !self.pad_toggles[profile_idx][bank_idx][pad_idx];
                        self.pad_toggles[profile_idx][bank_idx][pad_idx] = next;
                        let osc_msg = OscMessage {
                            addr: address.clone(),
                            args: toggle_osc_args(next, args, off_args.as_deref()),
                        };
                        if let Err(err) = osc.send_osc(osc_msg) {
                            warn!(error = %err, "failed to send pad toggle OSC message");
                        }
                        if next {
                            self.write_pad_led(pad, active_state, midi);
                        } else {
                            self.write_pad_led(pad, idle_state, midi);
                        }
                    }
                }
            }
            PadAction::BankSelect { target_bank, .. } => {
                let target = target_bank.clone();
                self.switch_bank_by_name(&target, midi);
            }
            PadAction::NextBank { color_active, .. } => {
                let active_state = color_active.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, active_state, midi);
                self.step_bank(1, midi);
            }
            PadAction::PrevBank { color_active, .. } => {
                let active_state = color_active.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, active_state, midi);
                self.step_bank(-1, midi);
            }
            PadAction::ProfileSelect { target_profile, .. } => {
                let target = target_profile.clone();
                self.switch_profile_by_name(&target, midi);
            }
        }
    }

    fn handle_pad_release(&mut self, pad: u8, midi: &mut dyn MidiSink, osc: &mut dyn OscSink) {
        let pad_idx = usize::from(pad);
        if pad_idx >= PAD_COUNT {
            return;
        }
        let was_pressed = self.pad_pressed[pad_idx];
        self.pad_pressed[pad_idx] = false;
        self.emit_ipc(&DaemonToGui::PadActivity {
            index: pad,
            pressed: false,
            velocity: 0,
        });

        let active_notes = self.active_pad_notes[pad_idx];
        if active_notes.len > 0 {
            for &n in active_notes.as_slice() {
                let msg = [0x80 | active_notes.channel_0idx, n, 0];
                let _ = midi.send_virtual(&msg);
            }
            self.active_pad_notes[pad_idx].clear();
        }

        if !was_pressed {
            return;
        }

        let profile_idx = self.active_profile_idx;
        let bank_idx = self.active_bank_idx;
        let profile_name = &self.profile_names[profile_idx];
        let bank = &self.config.profiles[profile_name].banks[bank_idx];
        let Some(entry) = bank.pads.iter().find(|e| e.pad == pad) else {
            return;
        };

        match &entry.action {
            PadAction::Note { color_idle, .. }
            | PadAction::Chord { color_idle, .. }
            | PadAction::NextBank { color_idle, .. }
            | PadAction::PrevBank { color_idle, .. } => {
                let idle_state = color_idle.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, idle_state, midi);
            }
            PadAction::Cc {
                channel,
                cc,
                mode: TriggerMode::Momentary,
                off_value,
                color_idle,
                ..
            } => {
                let msg = [0xB0 | (channel - 1), *cc, *off_value];
                let _ = midi.send_virtual(&msg);
                let idle_state = color_idle.to_led_state(LedMode::Solid);
                self.write_pad_led(pad, idle_state, midi);
            }
            PadAction::Osc {
                address,
                off_args,
                mode: TriggerMode::Momentary,
                color_idle,
                color_active,
                led_mode_active,
                ..
            } => {
                let feedback_active = self.pad_toggles[profile_idx][bank_idx][pad_idx];
                let idle_state = color_idle.to_led_state(LedMode::Solid);
                let active_state = color_active.to_led_state(*led_mode_active);
                if let Some(oa) = off_args {
                    let osc_msg = OscMessage {
                        addr: address.clone(),
                        args: convert_osc_args(oa),
                    };
                    if let Err(err) = osc.send_osc(osc_msg) {
                        warn!(error = %err, "failed to send momentary release OSC message");
                    }
                }
                if feedback_active {
                    self.write_pad_led(pad, active_state, midi);
                } else {
                    self.write_pad_led(pad, idle_state, midi);
                }
            }
            PadAction::Cc {
                mode: TriggerMode::Toggle,
                ..
            }
            | PadAction::Osc {
                mode: TriggerMode::Toggle,
                ..
            }
            | PadAction::BankSelect { .. }
            | PadAction::ProfileSelect { .. } => {}
        }
    }

    fn handle_pot_change(
        &mut self,
        pot: u8,
        value: u8,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        let Some(pb_idx) = self.active_pot_bank_idx else {
            self.takeover.record_physical_hw(pot, value);
            self.emit_ipc(&DaemonToGui::PotUpdate(self.pot_telemetry(pot)));
            return;
        };
        let profile_idx = self.active_profile_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        let pot_bank = &profile.pot_banks[pb_idx];
        let mode = pot_bank.takeover.unwrap_or(self.config.takeover.mode);

        let Some(entry) = pot_bank.pots.iter().find(|p| p.pot == pot) else {
            self.takeover.record_physical_hw(pot, value);
            self.emit_ipc(&DaemonToGui::PotUpdate(self.pot_telemetry(pot)));
            return;
        };
        let action = entry.action.clone();

        let output = self
            .takeover
            .process_hw((profile_idx, pb_idx), pot, value, mode);
        let telemetry = self.pot_telemetry(pot);

        if let Some(norm) = output {
            emit_continuous_action(&action, norm, midi, osc);
            self.sync_single_encoder_oled(pot, midi);
        } else {
            trace!(pot, value, "pot output suppressed by soft takeover");
        }

        self.emit_ipc(&DaemonToGui::PotUpdate(telemetry));
    }

    fn handle_pot_relative(
        &mut self,
        pot: u8,
        delta: i8,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        if delta == 0 {
            return;
        }
        let Some(pb_idx) = self.active_pot_bank_idx else {
            return;
        };
        let profile_idx = self.active_profile_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        let Some(entry) = profile.pot_banks[pb_idx].pots.iter().find(|p| p.pot == pot) else {
            return;
        };
        let action = entry.action.clone();
        let norm = self.takeover.apply_relative_delta(
            (profile_idx, pb_idx),
            pot,
            delta,
            self.config.midi.relative_step_size,
        );
        emit_continuous_action(&action, norm, midi, osc);
        self.sync_single_encoder_oled(pot, midi);
        self.emit_ipc(&DaemonToGui::PotUpdate(self.pot_telemetry(pot)));
    }

    fn handle_fader_change(
        &mut self,
        fader: u8,
        value: u8,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        let Some(fb_idx) = self.active_fader_bank_idx else {
            self.fader_takeover.record_physical_hw(fader, value);
            self.emit_ipc(&DaemonToGui::FaderUpdate(self.fader_telemetry(fader)));
            return;
        };
        let profile_idx = self.active_profile_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        let fader_bank = &profile.fader_banks[fb_idx];
        let mode = fader_bank.takeover.unwrap_or(self.config.takeover.mode);

        let Some(entry) = fader_bank.faders.iter().find(|f| f.fader == fader) else {
            self.fader_takeover.record_physical_hw(fader, value);
            self.emit_ipc(&DaemonToGui::FaderUpdate(self.fader_telemetry(fader)));
            return;
        };
        let action = entry.action.clone();

        let output = self
            .fader_takeover
            .process_hw((profile_idx, fb_idx), fader, value, mode);
        let telemetry = self.fader_telemetry(fader);

        if let Some(norm) = output {
            emit_continuous_action(&action, norm, midi, osc);
            self.sync_single_fader_oled(fader, midi);
        } else {
            trace!(fader, value, "fader output suppressed by soft takeover");
        }

        self.emit_ipc(&DaemonToGui::FaderUpdate(telemetry));
    }

    fn handle_pot_mode_change(&mut self, mode: PotMode, midi: &mut dyn MidiSink) {
        if mode == self.active_pot_mode {
            return;
        }
        debug!(from = %self.active_pot_mode, to = %mode, "pot mode changed");
        self.active_pot_mode = mode;
        self.refresh_active_pot_bank();
        if self.device_model.has_endless_encoders() {
            self.sync_mk4_encoder_positions(midi);
        }
        self.sync_oled_all(midi);
        self.emit_mode_changed();
        for pot in 0..POT_COUNT as u8 {
            self.emit_ipc(&DaemonToGui::PotUpdate(self.pot_telemetry(pot)));
        }
    }

    fn handle_fader_mode_change(&mut self, mode: FaderMode, midi: &mut dyn MidiSink) {
        if mode == self.active_fader_mode {
            return;
        }
        debug!(from = %self.active_fader_mode, to = %mode, "fader mode changed");
        self.active_fader_mode = mode;
        self.refresh_active_fader_bank();
        self.sync_oled_all(midi);
        self.emit_mode_changed();
        for fader in 0..FADER_COUNT as u8 {
            self.emit_ipc(&DaemonToGui::FaderUpdate(self.fader_telemetry(fader)));
        }
    }

    fn handle_button(
        &mut self,
        button: ControlButton,
        pressed: bool,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        if button == ControlButton::Shift {
            if self.shift_held != pressed {
                self.shift_held = pressed;
                self.emit_mode_changed();
            }
            return;
        }

        self.emit_ipc(&DaemonToGui::ButtonActivity { button, pressed });

        let profile_idx = self.active_profile_idx;
        let Some(action) = self
            .config
            .profiles
            .get(&self.profile_names[profile_idx])
            .and_then(|p| p.buttons.get(&button))
            .map(|e| e.action.clone())
        else {
            return;
        };

        match action {
            ButtonAction::Osc {
                address,
                args,
                off_args,
                mode,
                color_idle,
                color_active,
                led_mode_active,
                ..
            } => match mode {
                TriggerMode::Momentary => {
                    if pressed {
                        let osc_msg = OscMessage {
                            addr: address,
                            args: convert_osc_args(&args),
                        };
                        let _ = osc.send_osc(osc_msg);
                        self.write_button_led(
                            button,
                            color_active.to_led_state(led_mode_active),
                            midi,
                        );
                    } else {
                        if let Some(oa) = off_args {
                            let _ = osc.send_osc(OscMessage {
                                addr: address,
                                args: convert_osc_args(&oa),
                            });
                        }
                        let feedback_active = self.button_toggles[profile_idx]
                            .get(&button)
                            .copied()
                            .unwrap_or(false);
                        if feedback_active {
                            self.write_button_led(
                                button,
                                color_active.to_led_state(led_mode_active),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                color_idle.to_led_state(LedMode::Solid),
                                midi,
                            );
                        }
                    }
                }
                TriggerMode::Toggle => {
                    if !pressed {
                        return;
                    }
                    let entry = self.button_toggles[profile_idx]
                        .entry(button)
                        .or_insert(false);
                    *entry = !*entry;
                    let next = *entry;
                    let osc_msg = OscMessage {
                        addr: address,
                        args: toggle_osc_args(next, &args, off_args.as_deref()),
                    };
                    let _ = osc.send_osc(osc_msg);
                    if next {
                        self.write_button_led(
                            button,
                            color_active.to_led_state(led_mode_active),
                            midi,
                        );
                    } else {
                        self.write_button_led(
                            button,
                            color_idle.to_led_state(LedMode::Solid),
                            midi,
                        );
                    }
                }
            },
            ButtonAction::Cc {
                channel,
                cc,
                mode,
                on_value,
                off_value,
                color_idle,
                color_active,
                led_mode_active,
            } => {
                let ch0 = channel - 1;
                match mode {
                    TriggerMode::Momentary => {
                        let val = if pressed { on_value } else { off_value };
                        let _ = midi.send_virtual(&[0xB0 | ch0, cc, val]);
                        if pressed {
                            self.write_button_led(
                                button,
                                color_active.to_led_state(led_mode_active),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                color_idle.to_led_state(LedMode::Solid),
                                midi,
                            );
                        }
                    }
                    TriggerMode::Toggle => {
                        if !pressed {
                            return;
                        }
                        let entry = self.button_toggles[profile_idx]
                            .entry(button)
                            .or_insert(false);
                        *entry = !*entry;
                        let next = *entry;
                        let val = if next { on_value } else { off_value };
                        let _ = midi.send_virtual(&[0xB0 | ch0, cc, val]);
                        if next {
                            self.write_button_led(
                                button,
                                color_active.to_led_state(led_mode_active),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                color_idle.to_led_state(LedMode::Solid),
                                midi,
                            );
                        }
                    }
                }
            }
            ButtonAction::NextBank => {
                if pressed {
                    self.step_bank(1, midi);
                }
            }
            ButtonAction::PrevBank => {
                if pressed {
                    self.step_bank(-1, midi);
                }
            }
            ButtonAction::BankSelect { target_bank } => {
                if pressed {
                    self.switch_bank_by_name(&target_bank, midi);
                }
            }
            ButtonAction::NextProfile => {
                if pressed {
                    self.step_profile(1, midi);
                }
            }
            ButtonAction::PrevProfile => {
                if pressed {
                    self.step_profile(-1, midi);
                }
            }
            ButtonAction::ProfileSelect { target_profile } => {
                if pressed {
                    self.switch_profile_by_name(&target_profile, midi);
                }
            }
        }
    }

    fn handle_virtual_midi_in(&mut self, bytes: &[u8], midi: &mut dyn MidiSink) {
        if is_realtime_clock(bytes) {
            if self.config.midi.forward_clock && self.connected {
                let _ = midi.send_hardware(bytes);
            }
            return;
        }

        if bytes.len() < 3 {
            return;
        }

        let status = bytes[0];
        let kind = status & 0xF0;
        let ch0 = status & 0x0F;
        let d1 = bytes[1] & 0x7F;
        let d2 = bytes[2] & 0x7F;

        match kind {
            0x90 => {
                let pad_and_mode = if self.active_pad_layout == PadLayout::Session && ch0 <= 2 {
                    note_to_session_pad(d1).map(|pad| {
                        let mode = match ch0 {
                            0 => LedMode::Solid,
                            1 => LedMode::Flashing,
                            _ => LedMode::Pulsing,
                        };
                        (pad, mode)
                    })
                } else if self.active_pad_layout == PadLayout::Drum
                    && (DRUM_CHANNEL..=DRUM_CHANNEL + 2).contains(&ch0)
                {
                    note_to_drum_pad(d1).map(|pad| {
                        let mode = match ch0 - DRUM_CHANNEL {
                            0 => LedMode::Solid,
                            1 => LedMode::Flashing,
                            _ => LedMode::Pulsing,
                        };
                        (pad, mode)
                    })
                } else {
                    None
                };
                if let Some((pad, mode)) = pad_and_mode {
                    self.write_pad_led(pad, LedState::new(mode, d2), midi);
                }
            }
            0x80 => {
                let pad = if self.active_pad_layout == PadLayout::Session && ch0 <= 2 {
                    note_to_session_pad(d1)
                } else if self.active_pad_layout == PadLayout::Drum
                    && (DRUM_CHANNEL..=DRUM_CHANNEL + 2).contains(&ch0)
                {
                    note_to_drum_pad(d1)
                } else {
                    None
                };
                if let Some(pad) = pad {
                    self.write_pad_led(pad, LedState::off(), midi);
                }
            }
            0xB0 => {
                let ch1 = ch0 + 1;
                let profile_idx = self.active_profile_idx;
                let active_bank_idx = self.active_bank_idx;
                let mut pad_led_updates: Vec<(u8, LedState)> = Vec::new();
                let mut updated_active_pots: Vec<(u8, f32)> = Vec::new();
                let mut updated_active_faders: Vec<u8> = Vec::new();

                {
                    let profile = &self.config.profiles[&self.profile_names[profile_idx]];
                    for (b_idx, bank) in profile.banks.iter().enumerate() {
                        for entry in &bank.pads {
                            if let PadAction::Cc {
                                channel,
                                cc,
                                mode: TriggerMode::Toggle,
                                on_value,
                                off_value,
                                color_idle,
                                color_active,
                                led_mode_active,
                            } = &entry.action
                            {
                                if *channel == ch1 && *cc == d1 {
                                    let is_on = if on_value >= off_value {
                                        d2 > *off_value
                                    } else {
                                        d2 == *on_value
                                    };
                                    self.pad_toggles[profile_idx][b_idx][usize::from(entry.pad)] =
                                        is_on;
                                    if b_idx == active_bank_idx {
                                        let st = if is_on {
                                            color_active.to_led_state(*led_mode_active)
                                        } else {
                                            color_idle.to_led_state(LedMode::Solid)
                                        };
                                        pad_led_updates.push((entry.pad, st));
                                    }
                                }
                            }
                        }
                    }

                    for (pb_idx, pb) in profile.pot_banks.iter().enumerate() {
                        for entry in &pb.pots {
                            if let PotAction::Cc {
                                channel,
                                cc,
                                min,
                                max,
                            } = &entry.action
                            {
                                if *channel == ch1 && *cc == d1 && min != max {
                                    let norm = ((f32::from(d2) - f32::from(*min))
                                        / (f32::from(*max) - f32::from(*min)))
                                    .clamp(0.0, 1.0);
                                    let is_active_bank = self.active_pot_bank_idx == Some(pb_idx);
                                    if is_active_bank
                                        && self.device_model.has_endless_encoders()
                                        && !self.active_pot_mode.is_mk4_relative()
                                    {
                                        self.takeover.sync_external_caught(
                                            (profile_idx, pb_idx),
                                            entry.pot,
                                            norm,
                                        );
                                    } else {
                                        self.takeover.update_target(
                                            (profile_idx, pb_idx),
                                            entry.pot,
                                            norm,
                                        );
                                    }
                                    if is_active_bank {
                                        updated_active_pots.push((entry.pot, norm));
                                    }
                                }
                            }
                        }
                    }

                    for (fb_idx, fb) in profile.fader_banks.iter().enumerate() {
                        for entry in &fb.faders {
                            if let PotAction::Cc {
                                channel,
                                cc,
                                min,
                                max,
                            } = &entry.action
                            {
                                if *channel == ch1 && *cc == d1 && min != max {
                                    let norm = ((f32::from(d2) - f32::from(*min))
                                        / (f32::from(*max) - f32::from(*min)))
                                    .clamp(0.0, 1.0);
                                    self.fader_takeover.update_target(
                                        (profile_idx, fb_idx),
                                        entry.fader,
                                        norm,
                                    );
                                    if self.active_fader_bank_idx == Some(fb_idx) {
                                        updated_active_faders.push(entry.fader);
                                    }
                                }
                            }
                        }
                    }
                }

                self.flush_external_feedback(
                    pad_led_updates,
                    Vec::new(),
                    updated_active_pots,
                    updated_active_faders,
                    midi,
                );
            }
            _ => {}
        }
    }

    fn handle_osc_in(&mut self, msg: &OscMessage, midi: &mut dyn MidiSink) {
        let numeric_val = extract_osc_scalar(&msg.args);
        let is_on = numeric_val.is_some_and(|v| v > 0.0);

        let profile_idx = self.active_profile_idx;
        let active_bank_idx = self.active_bank_idx;
        let mut pad_led_updates: Vec<(u8, LedState)> = Vec::new();
        let mut btn_led_updates: Vec<(ControlButton, LedState)> = Vec::new();
        let mut updated_active_pots: Vec<(u8, f32)> = Vec::new();
        let mut updated_active_faders: Vec<u8> = Vec::new();

        {
            let profile = &self.config.profiles[&self.profile_names[profile_idx]];

            for (b_idx, bank) in profile.banks.iter().enumerate() {
                for entry in &bank.pads {
                    if let PadAction::Osc {
                        feedback_address: Some(fb),
                        color_idle,
                        color_active,
                        led_mode_active,
                        ..
                    } = &entry.action
                    {
                        if fb == &msg.addr {
                            self.pad_toggles[profile_idx][b_idx][usize::from(entry.pad)] = is_on;
                            if b_idx == active_bank_idx {
                                let st = if is_on {
                                    color_active.to_led_state(*led_mode_active)
                                } else {
                                    color_idle.to_led_state(LedMode::Solid)
                                };
                                pad_led_updates.push((entry.pad, st));
                            }
                        }
                    }
                }
            }

            for (&btn, entry) in &profile.buttons {
                if let ButtonAction::Osc {
                    feedback_address: Some(fb),
                    color_idle,
                    color_active,
                    led_mode_active,
                    ..
                } = &entry.action
                {
                    if fb == &msg.addr {
                        self.button_toggles[profile_idx].insert(btn, is_on);
                        let st = if is_on {
                            color_active.to_led_state(*led_mode_active)
                        } else {
                            color_idle.to_led_state(LedMode::Solid)
                        };
                        btn_led_updates.push((btn, st));
                    }
                }
            }

            if let Some(raw) = numeric_val {
                for (pb_idx, pb) in profile.pot_banks.iter().enumerate() {
                    for entry in &pb.pots {
                        if let PotAction::Osc {
                            min,
                            max,
                            feedback_address: Some(fb),
                            ..
                        } = &entry.action
                        {
                            if fb == &msg.addr && (max - min).abs() > f32::EPSILON {
                                let norm = ((raw - min) / (max - min)).clamp(0.0, 1.0);
                                let is_active_bank = self.active_pot_bank_idx == Some(pb_idx);
                                if is_active_bank
                                    && self.device_model.has_endless_encoders()
                                    && !self.active_pot_mode.is_mk4_relative()
                                {
                                    self.takeover.sync_external_caught(
                                        (profile_idx, pb_idx),
                                        entry.pot,
                                        norm,
                                    );
                                } else {
                                    self.takeover.update_target(
                                        (profile_idx, pb_idx),
                                        entry.pot,
                                        norm,
                                    );
                                }
                                if is_active_bank {
                                    updated_active_pots.push((entry.pot, norm));
                                }
                                trace!(
                                    addr = %msg.addr,
                                    pot = entry.pot,
                                    norm,
                                    "updated soft-takeover target from OSC feedback"
                                );
                            }
                        }
                    }
                }

                for (fb_idx, fb_bank) in profile.fader_banks.iter().enumerate() {
                    for entry in &fb_bank.faders {
                        if let PotAction::Osc {
                            min,
                            max,
                            feedback_address: Some(fb),
                            ..
                        } = &entry.action
                        {
                            if fb == &msg.addr && (max - min).abs() > f32::EPSILON {
                                let norm = ((raw - min) / (max - min)).clamp(0.0, 1.0);
                                self.fader_takeover.update_target(
                                    (profile_idx, fb_idx),
                                    entry.fader,
                                    norm,
                                );
                                if self.active_fader_bank_idx == Some(fb_idx) {
                                    updated_active_faders.push(entry.fader);
                                }
                            }
                        }
                    }
                }
            }
        }

        self.flush_external_feedback(
            pad_led_updates,
            btn_led_updates,
            updated_active_pots,
            updated_active_faders,
            midi,
        );
    }

    fn flush_external_feedback(
        &mut self,
        pad_led_updates: Vec<(u8, LedState)>,
        btn_led_updates: Vec<(ControlButton, LedState)>,
        updated_active_pots: Vec<(u8, f32)>,
        updated_active_faders: Vec<u8>,
        midi: &mut dyn MidiSink,
    ) {
        for (pad, state) in pad_led_updates {
            self.write_pad_led(pad, state, midi);
        }
        for (btn, state) in btn_led_updates {
            self.write_button_led(btn, state, midi);
        }
        for (pot, norm) in updated_active_pots {
            self.send_mk4_encoder_feedback(pot, norm, midi);
            self.sync_single_encoder_oled(pot, midi);
            self.emit_ipc(&DaemonToGui::PotUpdate(self.pot_telemetry(pot)));
        }
        for fader in updated_active_faders {
            self.sync_single_fader_oled(fader, midi);
            self.emit_ipc(&DaemonToGui::FaderUpdate(self.fader_telemetry(fader)));
        }
    }

    fn send_mk4_encoder_feedback(&self, pot: u8, norm: f32, midi: &mut dyn MidiSink) {
        if self.connected
            && self.device_model.has_endless_encoders()
            && !self.active_pot_mode.is_mk4_relative()
        {
            let hw = (norm.clamp(0.0, 1.0) * 127.0).round().clamp(0.0, 127.0) as u8;
            if let Some(bytes) = encode_pot_value_feedback(pot, hw) {
                let _ = midi.send_hardware(&bytes);
            }
        }
    }

    fn switch_bank_by_name(&mut self, target_bank: &str, midi: &mut dyn MidiSink) {
        if let Some(idx) = self.active_profile().find_bank_index(target_bank) {
            self.set_active_bank(idx, midi);
        }
    }

    fn step_bank(&mut self, delta: isize, midi: &mut dyn MidiSink) {
        let len = self.active_profile().banks.len();
        if len <= 1 {
            return;
        }
        let next = (self.active_bank_idx as isize + delta).rem_euclid(len as isize) as usize;
        self.set_active_bank(next, midi);
    }

    fn set_active_bank(&mut self, next_idx: usize, midi: &mut dyn MidiSink) {
        if next_idx == self.active_bank_idx {
            return;
        }
        self.pad_pressed = [false; PAD_COUNT];
        self.active_bank_idx = next_idx;
        info!(
            profile = %self.active_profile_name(),
            bank = %self.active_bank_name(),
            "switched pad bank"
        );
        self.refresh_active_pot_bank();
        self.refresh_active_fader_bank();
        if self.device_model.has_endless_encoders() {
            self.sync_mk4_encoder_positions(midi);
        }
        self.repaint_leds_diff(midi);
        self.sync_oled_all(midi);
        if self.connected && self.device_model.has_oled() && self.config.midi.oled_enabled {
            let bank = self.active_bank_name().to_string();
            for frame in self
                .oled_cache
                .trigger_temp(self.device_model, "Bank", &bank)
            {
                let _ = midi.send_hardware(&frame);
            }
        }
        self.emit_mode_changed();
    }

    fn switch_profile_by_name(&mut self, target_profile: &str, midi: &mut dyn MidiSink) {
        if let Some(idx) = self.profile_names.iter().position(|n| n == target_profile) {
            self.set_active_profile(idx, midi);
        }
    }

    fn step_profile(&mut self, delta: isize, midi: &mut dyn MidiSink) {
        let len = self.profile_names.len();
        if len <= 1 {
            return;
        }
        let next = (self.active_profile_idx as isize + delta).rem_euclid(len as isize) as usize;
        self.set_active_profile(next, midi);
    }

    fn set_active_profile(&mut self, next_idx: usize, midi: &mut dyn MidiSink) {
        if next_idx == self.active_profile_idx {
            return;
        }
        self.release_all_active_notes(midi);
        self.pad_pressed = [false; PAD_COUNT];
        self.active_profile_idx = next_idx;
        let profile = &self.config.profiles[&self.profile_names[next_idx]];
        self.active_bank_idx = profile.initial_bank_index();
        self.active_pot_mode = profile.default_pot_mode;
        let next_layout = profile.default_pad_layout;
        self.clamp_modes_for_model();
        let layout_changed = next_layout != self.active_pad_layout;
        self.active_pad_layout = next_layout;
        info!(
            profile = %self.active_profile_name(),
            bank = %self.active_bank_name(),
            pot_mode = %self.active_pot_mode,
            pad_layout = ?self.active_pad_layout,
            "switched profile"
        );
        if self.connected {
            if layout_changed {
                self.send_pad_layout(midi, true);
            }
            if let Some(bytes) = encode_pot_mode_for_model(self.device_model, self.active_pot_mode)
            {
                let _ = midi.send_hardware(&bytes);
            }
            if self.device_model.has_faders() {
                if let Some(bytes) =
                    encode_fader_mode_for_model(self.device_model, self.active_fader_mode)
                {
                    let _ = midi.send_hardware(&bytes);
                }
            }
        }
        if layout_changed {
            self.led_cache.clear_pads();
        }
        self.refresh_active_pot_bank();
        self.refresh_active_fader_bank();
        if self.device_model.has_endless_encoders() {
            self.sync_mk4_encoder_positions(midi);
        }
        self.repaint_leds_diff(midi);
        self.sync_oled_all(midi);
        if self.connected && self.device_model.has_oled() && self.config.midi.oled_enabled {
            let prof = self.active_profile_name().to_string();
            for frame in self
                .oled_cache
                .trigger_temp(self.device_model, "Profile", &prof)
            {
                let _ = midi.send_hardware(&frame);
            }
        }
        self.emit_mode_changed();
    }

    fn refresh_active_pot_bank(&mut self) {
        let profile = &self.config.profiles[&self.profile_names[self.active_profile_idx]];
        let bank_name = &profile.banks[self.active_bank_idx].name;
        let next_pb = profile.resolve_pot_bank(self.active_pot_mode, bank_name);
        if next_pb != self.active_pot_bank_idx {
            self.active_pot_bank_idx = next_pb;
            if let Some(pb_idx) = next_pb {
                self.takeover
                    .on_bank_switch(&(self.active_profile_idx, pb_idx));
            }
        }
    }

    fn refresh_active_fader_bank(&mut self) {
        let profile = &self.config.profiles[&self.profile_names[self.active_profile_idx]];
        let bank_name = &profile.banks[self.active_bank_idx].name;
        let next_fb = profile.resolve_fader_bank(self.active_fader_mode, bank_name);
        if next_fb != self.active_fader_bank_idx {
            self.active_fader_bank_idx = next_fb;
            if let Some(fb_idx) = next_fb {
                self.fader_takeover
                    .on_bank_switch(&(self.active_profile_idx, fb_idx));
            }
        }
    }

    fn sync_mk4_encoder_positions(&mut self, midi: &mut dyn MidiSink) {
        if !self.connected
            || !self.device_model.has_endless_encoders()
            || self.active_pot_mode.is_mk4_relative()
        {
            return;
        }
        let Some(pb_idx) = self.active_pot_bank_idx else {
            return;
        };
        let profile_idx = self.active_profile_idx;
        let entries: Vec<u8> = self.config.profiles[&self.profile_names[profile_idx]].pot_banks
            [pb_idx]
            .pots
            .iter()
            .map(|p| p.pot)
            .collect();
        for pot in entries {
            if let Some(st) = self.takeover.state(&(profile_idx, pb_idx), pot) {
                if let Some(target) = st.target_value {
                    self.send_mk4_encoder_feedback(pot, target, midi);
                    self.takeover
                        .sync_external_caught((profile_idx, pb_idx), pot, target);
                }
            }
        }
    }

    fn sync_oled_preview_only(&mut self) {
        let [l1, l2, l3] = format_static_display_lines(
            self.device_model,
            self.active_profile_name(),
            self.active_bank_name(),
            self.active_pot_mode,
        );
        let _ = self.oled_cache.set_target(
            DeviceModel::MiniMk3,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &[&l1, &l2, &l3],
            false,
        );
    }

    fn sync_oled_all(&mut self, midi: &mut dyn MidiSink) {
        let [l1, l2, l3] = format_static_display_lines(
            self.device_model,
            self.active_profile_name(),
            self.active_bank_name(),
            self.active_pot_mode,
        );
        let effective_model = if self.config.midi.oled_enabled {
            self.device_model
        } else {
            DeviceModel::MiniMk3
        };
        let prev = self.oled_cache.static_lines();
        let frames = self.oled_cache.set_target(
            effective_model,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &[&l1, &l2, &l3],
            true,
        );
        if self.connected && self.config.midi.oled_enabled {
            for frame in frames {
                let _ = midi.send_hardware(&frame);
            }
        }
        let next = self.oled_cache.static_lines();
        if next != prev {
            self.emit_ipc(&DaemonToGui::OledUpdate { lines: next });
        }

        if self.connected && self.device_model.has_display() && self.config.midi.oled_enabled {
            for pot in 0..POT_COUNT as u8 {
                self.sync_single_encoder_oled(pot, midi);
            }
            if self.device_model.has_faders() {
                for fader in 0..FADER_COUNT as u8 {
                    self.sync_single_fader_oled(fader, midi);
                }
            }
        }
    }

    fn sync_single_encoder_oled(&mut self, pot: u8, midi: &mut dyn MidiSink) {
        if !self.connected
            || !self.device_model.has_display()
            || !self.config.midi.oled_enabled
            || pot >= POT_COUNT as u8
        {
            return;
        }
        let title = self
            .active_pot_mode
            .display_label_for(self.device_model)
            .to_string();
        let default_prefix = if self.device_model.has_endless_encoders() {
            "Enc"
        } else {
            "Pot"
        };
        let (name, val) = if let Some(pb_idx) = self.active_pot_bank_idx {
            let profile_idx = self.active_profile_idx;
            let profile = &self.config.profiles[&self.profile_names[profile_idx]];
            if let Some(entry) = profile.pot_banks[pb_idx].pots.iter().find(|p| p.pot == pot) {
                let lbl = entry
                    .label
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map_or_else(
                        || format!("{default_prefix} {}", pot + 1),
                        ToString::to_string,
                    );
                let tgt = self
                    .takeover
                    .state(&(profile_idx, pb_idx), pot)
                    .and_then(|st| st.target_value);
                (lbl, format_action_value(&entry.action, tgt))
            } else {
                (
                    format!("{default_prefix} {}", pot + 1),
                    "Unassigned".to_string(),
                )
            }
        } else {
            (
                format!("{default_prefix} {}", pot + 1),
                "Unassigned".to_string(),
            )
        };
        let frames = self.oled_cache.set_target(
            self.device_model,
            OLED_TARGET_ENCODER_START + pot,
            OLED_CONFIG_THREE_LINE,
            &[&title, &name, &val],
            false,
        );
        for frame in frames {
            let _ = midi.send_hardware(&frame);
        }
    }

    fn sync_single_fader_oled(&mut self, fader: u8, midi: &mut dyn MidiSink) {
        if !self.connected
            || !self.device_model.has_display()
            || !self.device_model.has_faders()
            || !self.config.midi.oled_enabled
            || fader >= FADER_COUNT as u8
        {
            return;
        }
        let title = self
            .active_fader_mode
            .display_label_for(self.device_model)
            .to_string();
        let (name, val) = if let Some(fb_idx) = self.active_fader_bank_idx {
            let profile_idx = self.active_profile_idx;
            let profile = &self.config.profiles[&self.profile_names[profile_idx]];
            if let Some(entry) = profile.fader_banks[fb_idx]
                .faders
                .iter()
                .find(|f| f.fader == fader)
            {
                let default_name = if fader == 8 {
                    "Master".to_string()
                } else {
                    format!("Fader {}", fader + 1)
                };
                let lbl = entry
                    .label
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map_or(default_name, ToString::to_string);
                let tgt = self
                    .fader_takeover
                    .state(&(profile_idx, fb_idx), fader)
                    .and_then(|st| st.target_value);
                (lbl, format_action_value(&entry.action, tgt))
            } else {
                (format!("Fader {}", fader + 1), "Unassigned".to_string())
            }
        } else {
            (format!("Fader {}", fader + 1), "Unassigned".to_string())
        };
        let frames = self.oled_cache.set_target(
            self.device_model,
            OLED_TARGET_FADER_START + fader,
            OLED_CONFIG_THREE_LINE,
            &[&title, &name, &val],
            false,
        );
        for frame in frames {
            let _ = midi.send_hardware(&frame);
        }
    }

    fn release_all_active_notes(&mut self, midi: &mut dyn MidiSink) {
        for slot in &mut self.active_pad_notes {
            if slot.len > 0 {
                for &n in slot.as_slice() {
                    let _ = midi.send_virtual(&[0x80 | slot.channel_0idx, n, 0]);
                }
                slot.clear();
            }
        }
    }

    fn compute_pad_led(&self, pad: u8) -> LedState {
        let profile_idx = self.active_profile_idx;
        let bank_idx = self.active_bank_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        let bank = &profile.banks[bank_idx];
        let Some(entry) = bank.pads.iter().find(|e| e.pad == pad) else {
            return LedState::off();
        };

        let pad_idx = usize::from(pad);
        let toggled = self.pad_toggles[profile_idx][bank_idx][pad_idx];
        let pressed = self.pad_pressed[pad_idx];

        match &entry.action {
            PadAction::Note {
                color_idle,
                color_active,
                ..
            }
            | PadAction::Chord {
                color_idle,
                color_active,
                ..
            }
            | PadAction::NextBank {
                color_idle,
                color_active,
            }
            | PadAction::PrevBank {
                color_idle,
                color_active,
            } => {
                if pressed {
                    color_active.to_led_state(LedMode::Solid)
                } else {
                    color_idle.to_led_state(LedMode::Solid)
                }
            }
            PadAction::Cc {
                mode,
                color_idle,
                color_active,
                led_mode_active,
                ..
            }
            | PadAction::Osc {
                mode,
                color_idle,
                color_active,
                led_mode_active,
                ..
            } => {
                let active = match mode {
                    TriggerMode::Momentary => pressed || toggled,
                    TriggerMode::Toggle => toggled,
                };
                if active {
                    color_active.to_led_state(*led_mode_active)
                } else {
                    color_idle.to_led_state(LedMode::Solid)
                }
            }
            PadAction::BankSelect {
                target_bank,
                color_idle,
                color_active,
            } => {
                if bank.name == *target_bank {
                    color_active.to_led_state(LedMode::Solid)
                } else {
                    color_idle.to_led_state(LedMode::Solid)
                }
            }
            PadAction::ProfileSelect {
                target_profile,
                color_idle,
                color_active,
            } => {
                if self.profile_names[profile_idx] == *target_profile {
                    color_active.to_led_state(LedMode::Solid)
                } else {
                    color_idle.to_led_state(LedMode::Solid)
                }
            }
        }
    }

    fn collect_button_leds(&self) -> Vec<(ControlButton, LedState)> {
        let profile_idx = self.active_profile_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        profile
            .buttons
            .iter()
            .filter_map(|(&btn, entry)| {
                let toggled = self.button_toggles[profile_idx]
                    .get(&btn)
                    .copied()
                    .unwrap_or(false);
                match &entry.action {
                    ButtonAction::Osc {
                        color_idle,
                        color_active,
                        led_mode_active,
                        ..
                    }
                    | ButtonAction::Cc {
                        color_idle,
                        color_active,
                        led_mode_active,
                        ..
                    } => {
                        let st = if toggled {
                            color_active.to_led_state(*led_mode_active)
                        } else {
                            color_idle.to_led_state(LedMode::Solid)
                        };
                        Some((btn, st))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn sync_led_cache_for_active_view(&mut self) {
        for pad in 0..PAD_COUNT as u8 {
            let state = self.compute_pad_led(pad);
            let _ =
                self.led_cache
                    .set_pad_state(self.device_model, self.active_pad_layout, pad, state);
        }

        for (btn, st) in self.collect_button_leds() {
            if let Some(addr) = self.button_map.address(btn) {
                let kind = self.button_map.led_kind(btn);
                let _ =
                    self.led_cache
                        .set_button_state_with_kind(self.device_model, addr, kind, st);
            }
        }
    }

    fn repaint_leds_diff(&mut self, midi: &mut dyn MidiSink) {
        for pad in 0..PAD_COUNT as u8 {
            let state = self.compute_pad_led(pad);
            self.write_pad_led(pad, state, midi);
        }

        for (btn, st) in self.collect_button_leds() {
            self.write_button_led(btn, st, midi);
        }
    }

    fn write_pad_led(&mut self, pad: u8, state: LedState, midi: &mut dyn MidiSink) {
        if let Some(msg) =
            self.led_cache
                .set_pad_state(self.device_model, self.active_pad_layout, pad, state)
        {
            if self.connected {
                let _ = midi.send_hardware(&msg);
            }
            self.emit_ipc(&DaemonToGui::LedUpdate {
                target: LedTarget::Pad(pad),
                mode: state.mode,
                color: state.color & 0x7F,
                rgb: state.rgb,
            });
        }
    }

    fn write_button_led(
        &mut self,
        button: ControlButton,
        state: LedState,
        midi: &mut dyn MidiSink,
    ) {
        if let Some(addr) = self.button_map.address(button) {
            let kind = self.button_map.led_kind(button);
            if let Some(msg) =
                self.led_cache
                    .set_button_state_with_kind(self.device_model, addr, kind, state)
            {
                if self.connected {
                    let _ = midi.send_hardware(&msg);
                }
                self.emit_ipc(&DaemonToGui::LedUpdate {
                    target: LedTarget::Button(addr),
                    mode: state.mode,
                    color: state.color & 0x7F,
                    rgb: state.rgb,
                });
            }
        }
    }
}

fn continuous_telemetry<const N: usize>(
    engine: &SoftTakeoverEngine<(usize, usize), N>,
    profile_idx: usize,
    bank_idx: Option<usize>,
    index: u8,
) -> PotTelemetry {
    let hw_value = engine.physical_hw(index);
    if let Some(b_idx) = bank_idx {
        if let Some(st) = engine.state(&(profile_idx, b_idx), index) {
            return PotTelemetry {
                index,
                hw_value: hw_value.or(st.last_hw_value),
                target_value: st.target_value,
                caught: st.caught,
            };
        }
    }
    PotTelemetry {
        index,
        hw_value,
        target_value: None,
        caught: true,
    }
}

fn emit_continuous_action(
    action: &PotAction,
    norm: f32,
    midi: &mut dyn MidiSink,
    osc: &mut dyn OscSink,
) {
    match action {
        PotAction::Cc {
            channel,
            cc,
            min,
            max,
        } => {
            let min_f = f32::from(*min);
            let max_f = f32::from(*max);
            let scaled = (min_f + norm * (max_f - min_f)).round().clamp(0.0, 127.0) as u8;
            let msg = [0xB0 | (channel - 1), *cc, scaled];
            let _ = midi.send_virtual(&msg);
        }
        PotAction::Osc {
            address, min, max, ..
        } => {
            let scaled = min + norm * (max - min);
            let osc_msg = OscMessage {
                addr: address.clone(),
                args: vec![OscType::Float(scaled)],
            };
            if let Err(err) = osc.send_osc(osc_msg) {
                warn!(error = %err, "failed to send continuous OSC message");
            }
        }
    }
}

fn format_action_value(action: &PotAction, target: Option<f32>) -> String {
    let Some(norm) = target else {
        return "-".to_string();
    };
    match action {
        PotAction::Cc { min, max, .. } => {
            let v = (f32::from(*min) + norm * (f32::from(*max) - f32::from(*min))).round() as i32;
            format!("{v}")
        }
        PotAction::Osc { min, max, .. } => {
            if min.abs() < 1e-4 && (max - 1.0).abs() < 1e-4 {
                format!("{}%", (norm * 100.0).round() as i32)
            } else {
                format!("{:.2}", min + norm * (max - min))
            }
        }
    }
}

fn convert_osc_args(args: &[OscArgValue]) -> Vec<OscType> {
    args.iter().map(OscArgValue::to_osc_type).collect()
}

fn toggle_osc_args(
    next_state: bool,
    on_args: &[OscArgValue],
    off_args: Option<&[OscArgValue]>,
) -> Vec<OscType> {
    if next_state {
        if on_args.is_empty() && off_args.is_none() {
            vec![OscType::Float(1.0)]
        } else {
            convert_osc_args(on_args)
        }
    } else if let Some(oa) = off_args {
        convert_osc_args(oa)
    } else {
        vec![OscType::Float(0.0)]
    }
}

#[allow(clippy::cast_precision_loss)]
fn extract_osc_scalar(args: &[OscType]) -> Option<f32> {
    match args.first()? {
        OscType::Float(f) => Some(*f),
        OscType::Double(d) => Some(*d as f32),
        OscType::Int(i) => Some(*i as f32),
        OscType::Long(l) => Some(*l as f32),
        OscType::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lkmini_core::protocol::{
        encode_pad_layout_for_model, encode_pad_led_for_layout, encode_pot_mode_for_model,
        session_pad_to_note,
    };
    fn mk3_pad_led(pad: u8, mode: LedMode, color: u8) -> Vec<u8> {
        encode_pad_led_for_layout(pad, PadLayout::Session, mode, color)
            .unwrap()
            .to_vec()
    }
    use std::path::Path;

    #[derive(Default)]
    struct MockMidi {
        hw: Vec<Vec<u8>>,
        virt: Vec<Vec<u8>>,
    }

    impl MidiSink for MockMidi {
        fn send_hardware(&mut self, msg: &[u8]) -> Result<()> {
            self.hw.push(msg.to_vec());
            Ok(())
        }
        fn send_virtual(&mut self, msg: &[u8]) -> Result<()> {
            self.virt.push(msg.to_vec());
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockOsc {
        sent: Vec<OscMessage>,
    }

    impl OscSink for MockOsc {
        fn send_osc(&mut self, msg: OscMessage) -> Result<()> {
            self.sent.push(msg);
            Ok(())
        }
    }

    fn test_config() -> Config {
        let toml = r#"
default_profile = "studio"

[takeover]
mode = "pickup"

[profiles.studio]
default_bank = "perf"
default_pot_mode = "device"

[[profiles.studio.banks]]
name = "perf"

[[profiles.studio.banks.pads]]
pad = 0
type = "note"
channel = 10
note = 36
velocity_mode = "passthrough"
color_idle = 9
color_active = 21

[[profiles.studio.banks.pads]]
pad = 1
type = "chord"
channel = 1
notes = [60, 64, 67]
velocity_mode = "fixed"
fixed_velocity = 90
color_idle = 45
color_active = 3

[[profiles.studio.banks.pads]]
pad = 2
type = "cc"
channel = 2
cc = 64
mode = "toggle"
on_value = 127
off_value = 0
color_idle = 7
color_active = 5
led_mode_active = "flashing"

[[profiles.studio.banks.pads]]
pad = 3
type = "osc"
address = "/track/1/mute"
mode = "toggle"
feedback_address = "/track/1/mute"
color_idle = 1
color_active = 5
led_mode_active = "pulsing"

[[profiles.studio.banks.pads]]
pad = 7
type = "bank_select"
target_bank = "mixer"
color_idle = 47
color_active = 45

[[profiles.studio.banks]]
name = "mixer"

[[profiles.studio.banks.pads]]
pad = 0
type = "osc"
address = "/play"
mode = "momentary"
feedback_address = "/play"
color_idle = 23
color_active = 21

[[profiles.studio.banks.pads]]
pad = 7
type = "bank_select"
target_bank = "perf"
color_idle = 47
color_active = 45

[[profiles.studio.pot_banks]]
pot_mode = "device"

[[profiles.studio.pot_banks.pots]]
pot = 0
type = "osc"
address = "/fxparam/1/value"
min = 0.0
max = 1.0
feedback_address = "/fxparam/1/value"

[[profiles.studio.pot_banks]]
pot_mode = "volume"

[[profiles.studio.pot_banks.pots]]
pot = 0
type = "cc"
channel = 1
cc = 7
min = 0
max = 127
"#;
        Config::parse_str(toml, Path::new("test.toml")).expect("valid test config")
    }

    #[test]
    fn end_to_end_note_chord_toggle_bank_and_osc_feedback() {
        let cfg = test_config();
        let mut router = Router::new(cfg, "studio").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey Mini MK3 DAW".to_string())
                },
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(midi.hw[0], DAW_MODE_ENTER);
        assert_eq!(
            midi.hw[1],
            encode_pad_layout_for_model(DeviceModel::MiniMk3, PadLayout::Session)
        );
        assert_eq!(
            midi.hw[2],
            encode_pot_mode_for_model(DeviceModel::MiniMk3, PotMode::Device).unwrap()
        );
        assert!(midi.hw.contains(&mk3_pad_led(0, LedMode::Solid, 9)));
        midi.hw.clear();

        let pad0_note = session_pad_to_note(0).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad0_note, 112]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0x99, 36, 112]]);
        assert_eq!(midi.hw, vec![mk3_pad_led(0, LedMode::Solid, 21)]);
        midi.virt.clear();
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x80, pad0_note, 0]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0x89, 36, 0]]);
        assert_eq!(midi.hw, vec![mk3_pad_led(0, LedMode::Solid, 9)]);
        midi.virt.clear();
        midi.hw.clear();

        let pad1_note = session_pad_to_note(1).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad1_note, 40]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(
            midi.virt,
            vec![vec![0x90, 60, 90], vec![0x90, 64, 90], vec![0x90, 67, 90]]
        );
        midi.virt.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x80, pad1_note, 0]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(
            midi.virt,
            vec![vec![0x80, 60, 0], vec![0x80, 64, 0], vec![0x80, 67, 0]]
        );
        midi.virt.clear();
        midi.hw.clear();

        let pad2_note = session_pad_to_note(2).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad2_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB1, 64, 127]]);
        assert_eq!(midi.hw, vec![mk3_pad_led(2, LedMode::Flashing, 5)]);
        midi.virt.clear();
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad2_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB1, 64, 0]]);
        assert_eq!(midi.hw, vec![mk3_pad_led(2, LedMode::Solid, 7)]);
        midi.virt.clear();
        midi.hw.clear();

        let pad3_note = session_pad_to_note(3).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad3_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/track/1/mute");
        assert_eq!(osc.sent[0].args, vec![OscType::Float(1.0)]);
        assert_eq!(midi.hw, vec![mk3_pad_led(3, LedMode::Pulsing, 5)]);
        osc.sent.clear();
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/track/1/mute".to_string(),
                    args: vec![OscType::Float(0.0)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.hw, vec![mk3_pad_led(3, LedMode::Solid, 1)]);
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/fxparam/1/value".to_string(),
                    args: vec![OscType::Float(0.5)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());

        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 20]), &mut midi, &mut osc)
            .is_continue());
        assert!(osc.sent.is_empty());

        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 65]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/fxparam/1/value");
        osc.sent.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 0x09, 0x01]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(router.active_pot_mode(), PotMode::Volume);
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 21, 100]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 100]]);
        midi.virt.clear();

        let pad7_note = session_pad_to_note(7).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad7_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.active_bank_name(), "mixer");
        assert!(midi.hw.contains(&mk3_pad_led(0, LedMode::Solid, 23)));
        midi.hw.clear();

        assert!(router
            .handle_event(Event::VirtualMidiIn(vec![0xF8]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.hw, vec![vec![0xF8]]);
        midi.hw.clear();

        let flow = router.handle_event(Event::Shutdown, &mut midi, &mut osc);
        assert!(flow.is_break());
        assert_eq!(midi.hw, vec![DAW_MODE_EXIT.to_vec()]);
    }

    #[test]
    fn hotplug_reconnect_releases_held_notes_and_replays_led_cache() {
        let cfg = test_config();
        let mut router = Router::new(cfg, "studio").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc
            )
            .is_continue());

        let pad2_note = session_pad_to_note(2).unwrap();
        let pad0_note = session_pad_to_note(0).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad2_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad0_note, 100]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.virt.clear();
        midi.hw.clear();

        assert!(router
            .handle_event(Event::DeviceDisconnected, &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0x89, 36, 0]]);
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(midi.hw[0], DAW_MODE_ENTER);
        assert_eq!(
            midi.hw[1],
            encode_pad_layout_for_model(DeviceModel::MiniMk3, PadLayout::Session)
        );
        assert!(midi.hw.contains(&mk3_pad_led(2, LedMode::Flashing, 5)));
    }

    #[test]
    fn momentary_osc_release_preserves_daw_feedback_led() {
        let toml = r#"
default_profile = "reaper"

[profiles.reaper]
default_bank = "main"

[profiles.reaper.buttons.play]
type = "osc"
address = "/play"
args = [1.0]
mode = "momentary"
feedback_address = "/play"
color_idle = 23
color_active = 21

[[profiles.reaper.banks]]
name = "main"

[[profiles.reaper.banks.pads]]
pad = 0
type = "osc"
address = "/record"
args = [1.0]
mode = "momentary"
feedback_address = "/record"
color_idle = 7
color_active = 5
led_mode_active = "flashing"
"#;
        let cfg = Config::parse_str(toml, Path::new("feedback.toml")).unwrap();
        let mut router = Router::new(cfg, "reaper").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc
            )
            .is_continue());
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 115, 127]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/play".to_string(),
                    args: vec![OscType::Float(1.0)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.hw.clear();

        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 115, 0]), &mut midi, &mut osc)
            .is_continue());
        assert!(midi.hw.is_empty());

        let pad0_note = session_pad_to_note(0).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad0_note, 127]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/record".to_string(),
                    args: vec![OscType::Float(1.0)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.hw.clear();

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x80, pad0_note, 0]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(midi.hw.is_empty());
    }

    #[test]
    fn bank_switch_pad_release_does_not_trigger_new_bank_action() {
        let toml = r#"
default_profile = "test"

[profiles.test]
default_bank = "a"

[[profiles.test.banks]]
name = "a"

[[profiles.test.banks.pads]]
pad = 7
type = "bank_select"
target_bank = "b"
color_idle = 47
color_active = 45

[[profiles.test.banks]]
name = "b"

[[profiles.test.banks.pads]]
pad = 7
type = "cc"
channel = 1
cc = 64
mode = "momentary"
on_value = 127
off_value = 0
color_idle = 9
color_active = 21
"#;
        let cfg = Config::parse_str(toml, Path::new("bank_switch.toml")).unwrap();
        let mut router = Router::new(cfg, "test").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc
            )
            .is_continue());
        midi.hw.clear();
        midi.virt.clear();

        let pad7_note = session_pad_to_note(7).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad7_note, 127]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(router.active_bank_name(), "b");
        assert!(midi.hw.contains(&mk3_pad_led(7, LedMode::Solid, 9)));
        assert!(!midi.hw.contains(&mk3_pad_led(7, LedMode::Solid, 21)));

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x80, pad7_note, 0]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(midi.virt.is_empty());
    }

    #[test]
    fn unmapped_pot_mode_tracks_physical_hw_for_soft_takeover() {
        let cfg = test_config();
        let mut router = Router::new(cfg, "studio").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        // Switch to Volume (mapped to Ch1 CC 7) and set pot 0 to 20
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 0x09, 0x01]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 20]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 20]]);
        midi.virt.clear();

        // Switch to SendB (unmapped in test_config) and move physical pot 0 up to 100
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 0x09, 0x05]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 21, 100]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(midi.virt.is_empty());

        // Switch back to Volume: pot 0 target is 20, physical position must be known as 100
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 0x09, 0x01]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        // Nudging 100 -> 102 must NOT jump or falsely cross 20
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 21, 102]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert!(midi.virt.is_empty());

        // Turning down past 20 catches smoothly
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 18]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 18]]);
    }

    #[test]
    fn mk4_connect_device_inquiry_upgrade_oled_and_faders() {
        let toml = r#"
default_profile = "mk4"

[midi]
device_model = "auto"
oled_enabled = true
relative_step_size = 0.05

[profiles.mk4]
default_bank = "main"
default_pot_mode = "plugin"

[profiles.mk4.buttons.play]
type = "osc"
address = "/play"
mode = "momentary"
color_idle = 23
color_active = 21

[profiles.mk4.buttons.fader_button_1]
type = "osc"
address = "/track/1/recarm"
mode = "toggle"
color_idle = 7
color_active = 5

[[profiles.mk4.banks]]
name = "main"

[[profiles.mk4.banks.pads]]
pad = 0
type = "note"
channel = 10
note = 36
color_idle = 9
color_active = 21

[[profiles.mk4.pot_banks]]
pot_mode = "plugin"

[[profiles.mk4.pot_banks.pots]]
pot = 0
label = "Cutoff"
type = "osc"
address = "/fxparam/1/value"
feedback_address = "/fxparam/1/value"

[[profiles.mk4.pot_banks]]
pot_mode = "transport"

[[profiles.mk4.pot_banks.pots]]
pot = 0
label = "Jog"
type = "osc"
address = "/jog"

[[profiles.mk4.fader_banks]]
fader_mode = "volume"

[[profiles.mk4.fader_banks.faders]]
fader = 0
label = "Vol 1"
type = "osc"
address = "/track/1/volume"
feedback_address = "/track/1/volume"

[[profiles.mk4.fader_banks.faders]]
fader = 8
label = "Master"
type = "cc"
channel = 1
cc = 7
"#;
        let cfg = Config::parse_str(toml, Path::new("mk4_router.toml")).unwrap();
        let mut router = Router::new(cfg, "mk4").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        // Generic MK4 port name initially infers Mk4Compact
        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey MK4 DAW".to_string())
                },
                &mut midi,
                &mut osc
            )
            .is_continue());
        assert_eq!(router.device_model(), DeviceModel::Mk4Compact);
        assert_eq!(midi.hw[0], DAW_MODE_ENTER);
        assert!(midi.hw.contains(&UNIVERSAL_DEVICE_INQUIRY.to_vec()));
        assert!(midi.hw.contains(&vec![0xB6, 0x1D, 0x02])); // DAW pad mode
        assert!(midi.hw.contains(&vec![0xB6, 0x1E, 0x02])); // Plugin encoder mode
        assert!(midi.hw.contains(&vec![0xB3, 115, 32])); // Monochrome dim Play button LED
        midi.hw.clear();

        // Device Inquiry reply identifies Launchkey MK4 49 (0x45) -> upgrades to Mk4Full
        let reply_49 = vec![
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x20, 0x29, 0x45, 0x01, 0x00, 0x00, 0xF7,
        ];
        assert!(router
            .handle_event(Event::HardwareMidi(reply_49), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(router.device_model(), DeviceModel::Mk4Full);
        assert!(midi.hw.contains(&vec![0xB6, 0x1F, 0x01])); // Volume fader mode sent on upgrade
        assert!(midi.hw.contains(&vec![0xB0, 37, 7])); // FaderButton1 RGB LED painted
                                                       // OLED stationary display SysEx emitted with Regular MK4 header (02 14)
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x04, 0x20])));
        midi.hw.clear();

        // OSC feedback in Plugin mode syncs MK4 endless encoder hardware position directly (no pickup needed!)
        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/fxparam/1/value".to_string(),
                    args: vec![OscType::Float(0.5)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(midi.hw.contains(&vec![0xBF, 21, 64]));
        midi.hw.clear();

        // Switch encoder mode to Transport (Ch 7 CC 30 = 5) and send relative delta (+2 -> 66)
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xB6, 30, 5]), &mut midi, &mut osc,)
            .is_continue());
        assert_eq!(router.active_pot_mode(), PotMode::Transport);
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 85, 66]), &mut midi, &mut osc,)
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/jog");
        if let OscType::Float(v) = osc.sent[0].args[0] {
            assert!((v - 0.6).abs() < 1e-4);
        } else {
            panic!("expected Float");
        }
        osc.sent.clear();

        // Fader 0 soft-takeover + Master fader 8 (CC 13) emission
        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/track/1/volume".to_string(),
                    args: vec![OscType::Float(0.5)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 5, 20]), &mut midi, &mut osc)
            .is_continue());
        assert!(osc.sent.is_empty()); // suppressed until crossing 0.5
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 5, 64]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/track/1/volume");

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 13, 100]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 100]]);
        midi.hw.clear();

        // Clean shutdown cancels OLED targets before DAW_MODE_EXIT
        assert!(router
            .handle_event(Event::Shutdown, &mut midi, &mut osc)
            .is_break());
        let last = midi.hw.last().unwrap();
        assert_eq!(*last, DAW_MODE_EXIT.to_vec());
        assert!(midi.hw.len() >= 2);
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x04])));
    }

    #[test]
    fn mk3_full_and_88_faders_lcd_and_buttons() {
        let toml = r#"
[midi]
device_model = "auto"

[osc]
enabled = true
target_addr = "127.0.0.1:8000"

[profiles.mk3.buttons.fader_button_1]
type = "cc"
channel = 1
cc = 48
mode = "toggle"
color_idle = "amber"
color_active = "green"

[profiles.mk3.buttons.pad_up]
type = "next_bank"

[[profiles.mk3.banks]]
name = "bank_1"

[[profiles.mk3.fader_banks]]
fader_mode = "volume"

[[profiles.mk3.fader_banks.faders]]
fader = 0
label = "Vox"
type = "osc"
address = "/track/1/volume"
feedback_address = "/track/1/volume"
min = 0.0
max = 1.0

[[profiles.mk3.fader_banks.faders]]
fader = 8
label = "Master"
type = "cc"
channel = 1
cc = 7

[[profiles.mk3.fader_banks]]
fader_mode = "send_a"

[[profiles.mk3.fader_banks.faders]]
fader = 0
label = "Delay"
type = "osc"
address = "/track/1/send/1"
min = 0.0
max = 1.0
"#;
        let cfg = Config::parse_str(toml, Path::new("mk3_full.toml")).unwrap();
        let mut router = Router::new(cfg, "mk3").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        // Port name infers Mk3Full initially
        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey MK3 49 DAW".to_string())
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.device_model(), DeviceModel::Mk3Full);
        assert!(midi.hw.contains(&vec![0xBF, 10, 1])); // MK3 Volume fader mode (Ch 16 CC 10 = 1)
        assert!(midi.hw.contains(&vec![0xB0, 37, 13])); // FaderButton1 RGB LED (amber = 13)
                                                        // 2x16 LCD SysEx with 02 0F header emitted
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F, 0x04])));
        midi.hw.clear();

        // Device Inquiry reply for MK3 88 (0x40) upgrades to Mk3Full88 -> uses 02 12 SysEx header
        let reply_88 = vec![
            0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x20, 0x29, 0x40, 0x01, 0x00, 0x00, 0xF7,
        ];
        assert!(router
            .handle_event(Event::HardwareMidi(reply_88), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(router.device_model(), DeviceModel::Mk3Full88);
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x12, 0x04])));
        midi.hw.clear();

        // Switch MK3 fader mode via IPC to SendA (Ch 16 CC 10 = 4)
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::SelectFaderMode(FaderMode::SendA),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.active_fader_mode(), FaderMode::SendA);
        assert!(midi.hw.contains(&vec![0xBF, 10, 4]));
        midi.hw.clear();

        // MK3 faders 0 (CC 53) and 8 (CC 61) + fader button 1 (Ch 16 CC 37)
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 61, 90]), &mut midi, &mut osc,)
            .is_continue());
        // Switch back to Volume bank so Master fader 8 (mapped in volume bank) fires MIDI CC
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::SelectFaderMode(FaderMode::Volume),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 61, 90]), &mut midi, &mut osc,)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 90]]);
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 37, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt[1], vec![0xB0, 48, 127]);
        assert!(midi.hw.contains(&vec![0xB0, 37, 21])); // toggled green RGB LED

        // Switching back to SendA resolves the dedicated send_a bank
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::SelectFaderMode(FaderMode::SendA),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        osc.sent.clear();
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 53, 64]), &mut midi, &mut osc,)
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/track/1/send/1");
    }

    #[test]
    fn daw_drum_layout_and_aftertouch_and_rgb_sysex() {
        let toml = r##"
[midi]
device_model = "mini_mk4"
forward_aftertouch = true

[osc]
enabled = false

[profiles.main]
default_pot_mode = "plugin"
default_pad_layout = "session"

[[profiles.main.banks]]
name = "bank_1"

[[profiles.main.banks.pads]]
pad = 0
type = "note"
channel = 10
note = 36
color_idle = "#FF8000"
color_active = "#00FF80"

[[profiles.main.banks.pads]]
pad = 1
type = "chord"
channel = 2
notes = [60, 64]
color_idle = "blue"
color_active = "red"
"##;
        let cfg = Config::parse_str(toml, Path::new("drum_at_rgb.toml")).unwrap();
        let mut router = Router::new(cfg, "main").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey Mini MK4 25 DAW".to_string()),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        // Pad 0 idle #FF8000 emits MK4 24-bit RGB SysEx on Session note 96 (0x60)
        assert!(midi.hw.contains(&vec![
            0xF0, 0x00, 0x20, 0x29, 0x02, 0x13, 0x01, 0x43, 0x60, 0x7F, 0x40, 0x00, 0xF7,
        ]));
        midi.hw.clear();

        // Switch to Drum layout -> emits MK4_DAW_DRUM_ENABLE + Drum pad mode + repaints pad 0 on Drum note 40 (top-left)
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::SelectPadLayout(PadLayout::Drum),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.active_pad_layout(), PadLayout::Drum);
        assert!(midi.hw.contains(&MK4_DAW_DRUM_ENABLE.to_vec()));
        assert!(midi.hw.contains(&vec![0xB6, 0x1D, 0x01]));
        assert!(midi.hw.contains(&vec![
            0xF0, 0x00, 0x20, 0x29, 0x02, 0x13, 0x01, 0x43, 40, 0x7F, 0x40, 0x00, 0xF7,
        ]));
        midi.hw.clear();

        // Virtual MIDI LED feedback on Ch 10 (0x99) for Drum pad 1 (Drum note 41)
        assert!(router
            .handle_event(
                Event::VirtualMidiIn(vec![0x99, 41, 21]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(midi.hw.contains(&vec![0x99, 41, 21]));
        midi.hw.clear();

        // Press Drum pad 0 (Ch 10 Note 40) + send Poly Aftertouch & Channel Pressure
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x99, 40, 100]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        // Active RGB #00FF80 on Drum note 40
        assert!(midi.hw.contains(&vec![
            0xF0, 0x00, 0x20, 0x29, 0x02, 0x13, 0x01, 0x43, 40, 0x00, 0x7F, 0x40, 0xF7,
        ]));
        midi.virt.clear();

        // Poly AT on Drum Ch 10 note 40 -> forwarded as configured note 36 Poly AT [0xA9, 36, 77]
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xA9, 40, 77]), &mut midi, &mut osc,)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xA9, 36, 77]]);
        midi.virt.clear();

        // Press Pad 1 (Drum note 41, Chord on Ch 2 notes 60, 64), send Channel Pressure -> forwarded on both active channels
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x99, 41, 90]), &mut midi, &mut osc,)
            .is_continue());
        midi.virt.clear();
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xD9, 55]), &mut midi, &mut osc)
            .is_continue());
        assert!(midi.virt.contains(&vec![0xD1, 55]));
        assert!(midi.virt.contains(&vec![0xD9, 55]));

        // Release both pads
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x89, 40, 0]), &mut midi, &mut osc)
            .is_continue());
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x89, 41, 0]), &mut midi, &mut osc)
            .is_continue());
        midi.hw.clear();

        // Shutdown restores DAW Drum disable before DAW exit
        assert!(router
            .handle_event(Event::Shutdown, &mut midi, &mut osc)
            .is_break());
        assert!(midi.hw.contains(&MK4_DAW_DRUM_DISABLE.to_vec()));
        assert_eq!(midi.hw.last().unwrap(), &DAW_MODE_EXIT.to_vec());
    }

    #[test]
    fn forward_aftertouch_disabled_suppresses_pressure_and_mk3_uses_palette() {
        let toml = r##"
[midi]
device_model = "mini_mk3"
forward_aftertouch = false

[osc]
enabled = false

[[profiles.main.banks]]
name = "bank_1"

[[profiles.main.banks.pads]]
pad = 0
type = "note"
channel = 1
note = 60
color_idle = "#FF0000"
color_active = "#00FF00"
"##;
        let cfg = Config::parse_str(toml, Path::new("no_at_mk3.toml")).unwrap();
        let expected_idle = lkmini_core::palette::nearest_palette_index(255, 0, 0);
        let mut router = Router::new(cfg, "main").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        // MK3 uses nearest palette 3-byte Note On rather than MK4 RGB SysEx
        assert!(midi.hw.contains(&vec![0x90, 96, expected_idle]));
        assert!(!midi.hw.iter().any(|m| m.contains(&0x43)));

        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, 96, 100]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.virt.clear();
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xA0, 96, 80]), &mut midi, &mut osc,)
            .is_continue());
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xD0, 80]), &mut midi, &mut osc)
            .is_continue());
        assert!(midi.virt.is_empty());
    }

    #[test]
    fn apply_config_live_resync_and_display_clear() {
        let toml = r#"
[midi]
device_model = "mk4_full"
oled_enabled = true

[osc]
enabled = false

[[profiles.main.banks]]
name = "bank_1"
"#;
        let cfg = Config::parse_str(toml, Path::new("live_resync.toml")).unwrap();
        let mut router = Router::new(cfg.clone(), "main").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey MK4 49 DAW".to_string())
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.hw.clear();

        // Disabling oled_enabled live clears active MK4 OLED targets cleanly
        let mut no_oled = cfg.clone();
        no_oled.midi.oled_enabled = false;
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::ApplyConfig {
                        config: Box::new(no_oled.clone()),
                        persist: false,
                    },
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x04])));
        midi.hw.clear();

        // Changing device_model live from mk4_full -> mk3_full resends MK3 modes + 2x16 LCD
        let mut to_mk3 = cfg;
        to_mk3.midi.device_model = DeviceModelSetting::Mk3Full;
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::ApplyConfig {
                        config: Box::new(to_mk3),
                        persist: false,
                    },
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.device_model(), DeviceModel::Mk3Full);
        assert!(midi.hw.contains(&vec![0xBF, 10, 1])); // MK3 volume fader mode
        assert!(midi
            .hw
            .iter()
            .any(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F, 0x04])));
    }

    #[test]
    fn mk3_bank_switch_updates_lcd_without_trigger_temp_overwrite() {
        let toml = r#"
[midi]
device_model = "mk3_compact"
oled_enabled = true

[osc]
enabled = false

[[profiles.main.banks]]
name = "bank_1"

[[profiles.main.banks.pads]]
pad = 7
type = "next_bank"

[[profiles.main.banks]]
name = "mixer"
"#;
        let cfg = Config::parse_str(toml, Path::new("mk3_lcd_bank.toml")).unwrap();
        let mut router = Router::new(cfg, "main").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected { port_name: None },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        midi.hw.clear();

        // Switch to bank "mixer" via IPC -> should write only line 1 ("Bank: mixer") cleanly
        assert!(router
            .handle_event(
                Event::IpcCommand {
                    client_id: 1,
                    command: GuiToDaemon::SelectBank("mixer".to_string()),
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());
        let expected_line1 =
            lkmini_core::oled::encode_mk3_lcd_line(DeviceModel::Mk3Compact, 1, "Bank: mixer")
                .unwrap();
        let line_frames: Vec<&Vec<u8>> = midi
            .hw
            .iter()
            .filter(|m| m.starts_with(&[0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F, 0x04]))
            .collect();
        assert_eq!(line_frames, vec![&expected_line1]);
    }

    #[test]
    fn inactive_mk4_pot_bank_feedback_does_not_clobber_active_encoder() {
        let toml = r#"
[midi]
device_model = "mk4_compact"

[osc]
enabled = false

[profiles.main]
default_pot_mode = "plugin"

[[profiles.main.banks]]
name = "bank_1"

[[profiles.main.pot_banks]]
pot_mode = "device"

[[profiles.main.pot_banks.pots]]
pot = 0
type = "osc"
address = "/fx/1"
feedback_address = "/fx/1"

[[profiles.main.pot_banks]]
pot_mode = "volume"

[[profiles.main.pot_banks.pots]]
pot = 0
type = "osc"
address = "/track/1/volume"
feedback_address = "/track/1/volume"
"#;
        let cfg = Config::parse_str(toml, Path::new("mk4_inactive_bank.toml")).unwrap();
        let mut router = Router::new(cfg, "main").unwrap();
        let mut midi = MockMidi::default();
        let mut osc = MockOsc::default();

        assert!(router
            .handle_event(
                Event::DeviceConnected {
                    port_name: Some("Launchkey MK4 37 DAW".to_string())
                },
                &mut midi,
                &mut osc,
            )
            .is_continue());

        // Turn encoder 0 on active Plugin/Device bank -> sets physical_hw = 100
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xBF, 21, 100]),
                &mut midi,
                &mut osc
            )
            .is_continue());
        midi.hw.clear();

        // Incoming OSC feedback for INACTIVE Volume bank (target = 0.25 -> ~32) must NOT overwrite
        // active encoder 0 physical_hw or emit [0xBF, 21, 32] on Plugin mode
        assert!(router
            .handle_event(
                Event::OscIn(OscMessage {
                    addr: "/track/1/volume".to_string(),
                    args: vec![OscType::Float(0.25)],
                }),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(!midi.hw.contains(&vec![0xBF, 21, 32]));
        assert_eq!(router.pot_telemetry(0).hw_value, Some(100));

        // Switching to Volume mode syncs hardware encoder 0 to 0.25 (hw = 32)
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0xB6, 30, 0x01]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert!(midi.hw.contains(&vec![0xBF, 21, 32]));
    }
}
