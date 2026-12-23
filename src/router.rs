use crossbeam_channel::Receiver;
use rosc::{OscMessage, OscType};
use std::collections::BTreeMap;
use std::ops::ControlFlow;
use tracing::{debug, info, trace, warn};

use crate::config::{
    ButtonAction, Config, OscArgValue, PadAction, PotAction, ProfileConfig, TriggerMode,
    VelocityMode,
};
use crate::error::Result;
use crate::midi::MidiSink;
use crate::osc::OscSink;
use crate::protocol::{
    decode_daw_message, encode_pad_layout, encode_pot_mode, is_realtime_clock, note_to_session_pad,
    ButtonMap, ControlButton, DawMessage, LedCache, LedMode, LedState, PadLayout, PotMode,
    DAW_MODE_ENTER, DAW_MODE_EXIT, MAX_CHORD_NOTES, PAD_COUNT,
};
use crate::soft_takeover::SoftTakeoverEngine;

/// Events processed by the central single-threaded router.
#[derive(Debug, Clone)]
pub enum Event {
    HardwareMidi(Vec<u8>),
    VirtualMidiIn(Vec<u8>),
    OscIn(OscMessage),
    DeviceConnected,
    DeviceDisconnected,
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

/// Central single-threaded MIDI/OSC routing state machine.
pub struct Router {
    config: Config,
    profile_names: Vec<String>,
    active_profile_idx: usize,
    active_bank_idx: usize,
    active_pot_mode: PotMode,
    active_pot_bank_idx: Option<usize>,
    button_map: ButtonMap,
    led_cache: LedCache,
    takeover: SoftTakeoverEngine<(usize, usize)>,
    pad_toggles: Vec<Vec<[bool; PAD_COUNT]>>,
    pad_pressed: [bool; PAD_COUNT],
    active_pad_notes: [ActivePadNotes; PAD_COUNT],
    button_toggles: Vec<BTreeMap<ControlButton, bool>>,
    connected: bool,
}

impl Router {
    pub fn new(config: Config, initial_profile: &str) -> Result<Self> {
        let profile_names: Vec<String> = config.profiles.keys().cloned().collect();
        let active_profile_idx = profile_names
            .iter()
            .position(|p| p == initial_profile)
            .ok_or_else(|| {
                crate::error::DaemonError::ConfigValidation(format!(
                    "initial profile '{initial_profile}' not found"
                ))
            })?;

        let button_map = config.build_button_map();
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
        let active_pot_mode = profile.default_pot_mode;
        let bank_name = &profile.banks[active_bank_idx].name;
        let active_pot_bank_idx = profile.resolve_pot_bank(active_pot_mode, bank_name);

        Ok(Self {
            config,
            profile_names,
            active_profile_idx,
            active_bank_idx,
            active_pot_mode,
            active_pot_bank_idx,
            button_map,
            led_cache: LedCache::new(),
            takeover: SoftTakeoverEngine::new(),
            pad_toggles,
            pad_pressed: [false; PAD_COUNT],
            active_pad_notes: [ActivePadNotes::default(); PAD_COUNT],
            button_toggles,
            connected: false,
        })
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

    pub fn led_cache(&self) -> &LedCache {
        &self.led_cache
    }

    fn active_profile(&self) -> &ProfileConfig {
        &self.config.profiles[&self.profile_names[self.active_profile_idx]]
    }

    /// Run the blocking event loop until `Event::Shutdown` or channel disconnection.
    pub fn run(
        &mut self,
        rx: &Receiver<Event>,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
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
            Event::DeviceConnected => {
                self.connected = true;
                self.initialize_hardware(midi);
            }
            Event::DeviceDisconnected => {
                self.connected = false;
                self.release_all_active_notes(midi);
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
            Event::Shutdown => {
                info!("router shutting down");
                self.release_all_active_notes(midi);
                if self.connected {
                    let _ = midi.send_hardware(&DAW_MODE_EXIT);
                    self.connected = false;
                }
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    fn initialize_hardware(&mut self, midi: &mut dyn MidiSink) {
        info!(
            profile = %self.active_profile_name(),
            bank = %self.active_bank_name(),
            pot_mode = %self.active_pot_mode,
            "initializing Launchkey Mini MK3 DAW mode"
        );
        let _ = midi.send_hardware(&DAW_MODE_ENTER);
        let _ = midi.send_hardware(&encode_pad_layout(PadLayout::Session));
        let _ = midi.send_hardware(&encode_pot_mode(self.active_pot_mode));

        self.sync_led_cache_for_active_view();
        self.led_cache.for_each_flush(|msg| {
            let _ = midi.send_hardware(&msg);
        });
    }

    fn handle_hardware_midi(
        &mut self,
        bytes: &[u8],
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        match decode_daw_message(bytes, &self.button_map) {
            DawMessage::PadNoteOn { pad, velocity } => {
                self.handle_pad_press(pad, velocity, midi, osc);
            }
            DawMessage::PadNoteOff { pad, .. } => {
                self.handle_pad_release(pad, midi, osc);
            }
            DawMessage::PotChange { pot, value } => {
                self.handle_pot_change(pot, value, midi, osc);
            }
            DawMessage::PotModeChanged(mode) => {
                self.handle_pot_mode_change(mode);
            }
            DawMessage::PadLayoutChanged(layout) => {
                debug!(?layout, "hardware reported pad layout change");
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

        // Look up the pad action in the active bank without cloning on the MIDI note hot path.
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
                let active_color = color_active.index();
                self.write_pad_led(pad, LedMode::Solid, active_color, midi);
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
                let active_color = color_active.index();
                self.write_pad_led(pad, LedMode::Solid, active_color, midi);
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
                let idle = color_idle.index();
                let active = color_active.index();
                let active_mode = *led_mode_active;

                match mode {
                    TriggerMode::Momentary => {
                        let msg = [0xB0 | ch0, cc_num, on_val];
                        let _ = midi.send_virtual(&msg);
                        self.write_pad_led(pad, active_mode, active, midi);
                    }
                    TriggerMode::Toggle => {
                        let next = !self.pad_toggles[profile_idx][bank_idx][pad_idx];
                        self.pad_toggles[profile_idx][bank_idx][pad_idx] = next;
                        let val = if next { on_val } else { off_val };
                        let msg = [0xB0 | ch0, cc_num, val];
                        let _ = midi.send_virtual(&msg);
                        if next {
                            self.write_pad_led(pad, active_mode, active, midi);
                        } else {
                            self.write_pad_led(pad, LedMode::Solid, idle, midi);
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
                let addr = address.clone();
                let on_args = args.clone();
                let off_args = off_args.clone();
                let mode = *mode;
                let idle = color_idle.index();
                let active = color_active.index();
                let active_mode = *led_mode_active;

                match mode {
                    TriggerMode::Momentary => {
                        let osc_msg = OscMessage {
                            addr,
                            args: convert_osc_args(&on_args),
                        };
                        if let Err(err) = osc.send_osc(osc_msg) {
                            warn!(error = %err, "failed to send pad OSC message");
                        }
                        self.write_pad_led(pad, active_mode, active, midi);
                    }
                    TriggerMode::Toggle => {
                        let next = !self.pad_toggles[profile_idx][bank_idx][pad_idx];
                        self.pad_toggles[profile_idx][bank_idx][pad_idx] = next;
                        let out_args = toggle_osc_args(next, &on_args, off_args.as_deref());
                        let osc_msg = OscMessage {
                            addr,
                            args: out_args,
                        };
                        if let Err(err) = osc.send_osc(osc_msg) {
                            warn!(error = %err, "failed to send pad toggle OSC message");
                        }
                        if next {
                            self.write_pad_led(pad, active_mode, active, midi);
                        } else {
                            self.write_pad_led(pad, LedMode::Solid, idle, midi);
                        }
                    }
                }
            }
            PadAction::BankSelect { target_bank, .. } => {
                let target = target_bank.clone();
                self.switch_bank_by_name(&target, midi);
            }
            PadAction::NextBank { color_active, .. } => {
                let active = color_active.index();
                self.write_pad_led(pad, LedMode::Solid, active, midi);
                self.step_bank(1, midi);
            }
            PadAction::PrevBank { color_active, .. } => {
                let active = color_active.index();
                self.write_pad_led(pad, LedMode::Solid, active, midi);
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

        // Always release any notes originally triggered by this pad (prevents stuck notes across bank switches).
        let active_notes = self.active_pad_notes[pad_idx];
        if active_notes.len > 0 {
            for &n in active_notes.as_slice() {
                let msg = [0x80 | active_notes.channel_0idx, n, 0];
                let _ = midi.send_virtual(&msg);
            }
            self.active_pad_notes[pad_idx].clear();
        }

        // If a bank or profile switch cleared `pad_pressed`, do not fire release actions on the new bank.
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
                let idle = color_idle.index();
                self.write_pad_led(pad, LedMode::Solid, idle, midi);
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
                let idle = color_idle.index();
                self.write_pad_led(pad, LedMode::Solid, idle, midi);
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
                let idle = color_idle.index();
                let active = color_active.index();
                let active_mode = *led_mode_active;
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
                    self.write_pad_led(pad, active_mode, active, midi);
                } else {
                    self.write_pad_led(pad, LedMode::Solid, idle, midi);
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
            return;
        };
        let profile_idx = self.active_profile_idx;
        let profile = &self.config.profiles[&self.profile_names[profile_idx]];
        let pot_bank = &profile.pot_banks[pb_idx];
        let mode = pot_bank.takeover.unwrap_or(self.config.takeover.mode);

        let Some(entry) = pot_bank.pots.iter().find(|p| p.pot == pot) else {
            return;
        };

        let Some(norm) = self
            .takeover
            .process_hw((profile_idx, pb_idx), pot, value, mode)
        else {
            trace!(pot, value, "pot output suppressed by soft takeover");
            return;
        };

        match &entry.action {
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
                    warn!(error = %err, "failed to send pot OSC message");
                }
            }
        }
    }

    fn handle_pot_mode_change(&mut self, mode: PotMode) {
        if mode == self.active_pot_mode {
            return;
        }
        debug!(from = %self.active_pot_mode, to = %mode, "pot mode changed");
        self.active_pot_mode = mode;
        self.refresh_active_pot_bank();
    }

    fn handle_button(
        &mut self,
        button: ControlButton,
        pressed: bool,
        midi: &mut dyn MidiSink,
        osc: &mut dyn OscSink,
    ) {
        let profile_idx = self.active_profile_idx;
        let Some(action) = self
            .config
            .profiles
            .get(&self.profile_names[profile_idx])
            .and_then(|p| p.buttons.get(&button))
            .cloned()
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
                        self.write_button_led(button, led_mode_active, color_active.index(), midi);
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
                                led_mode_active,
                                color_active.index(),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                LedMode::Solid,
                                color_idle.index(),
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
                        self.write_button_led(button, led_mode_active, color_active.index(), midi);
                    } else {
                        self.write_button_led(button, LedMode::Solid, color_idle.index(), midi);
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
                                led_mode_active,
                                color_active.index(),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                LedMode::Solid,
                                color_idle.index(),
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
                                led_mode_active,
                                color_active.index(),
                                midi,
                            );
                        } else {
                            self.write_button_led(
                                button,
                                LedMode::Solid,
                                color_idle.index(),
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
            // Direct Session pad LED feedback on Ch 1 (solid), Ch 2 (flashing), Ch 3 (pulsing)
            0x90 if ch0 <= 2 => {
                if let Some(pad) = note_to_session_pad(d1) {
                    let mode = match ch0 {
                        0 => LedMode::Solid,
                        1 => LedMode::Flashing,
                        _ => LedMode::Pulsing,
                    };
                    self.write_pad_led(pad, mode, d2, midi);
                }
            }
            0x80 if ch0 <= 2 => {
                if let Some(pad) = note_to_session_pad(d1) {
                    self.write_pad_led(pad, LedMode::Solid, 0, midi);
                }
            }
            // MIDI CC feedback: update matching CC toggle pads and CC pot takeover targets
            0xB0 => {
                let ch1 = ch0 + 1;
                let profile_idx = self.active_profile_idx;
                let active_bank_idx = self.active_bank_idx;
                let mut pad_led_updates: Vec<(u8, LedMode, u8)> = Vec::new();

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
                                        if is_on {
                                            pad_led_updates.push((
                                                entry.pad,
                                                *led_mode_active,
                                                color_active.index(),
                                            ));
                                        } else {
                                            pad_led_updates.push((
                                                entry.pad,
                                                LedMode::Solid,
                                                color_idle.index(),
                                            ));
                                        }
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
                                    self.takeover
                                        .update_target((profile_idx, pb_idx), entry.pot, norm);
                                }
                            }
                        }
                    }
                }

                for (pad, mode, color) in pad_led_updates {
                    self.write_pad_led(pad, mode, color, midi);
                }
            }
            _ => {}
        }
    }

    fn handle_osc_in(&mut self, msg: &OscMessage, midi: &mut dyn MidiSink) {
        let numeric_val = extract_osc_scalar(&msg.args);
        let is_on = numeric_val.is_some_and(|v| v > 0.0);

        let profile_idx = self.active_profile_idx;
        let active_bank_idx = self.active_bank_idx;
        let mut pad_led_updates: Vec<(u8, LedMode, u8)> = Vec::new();
        let mut btn_led_updates: Vec<(ControlButton, LedMode, u8)> = Vec::new();

        {
            let profile = &self.config.profiles[&self.profile_names[profile_idx]];

            // 1. Update matching pad OSC feedback rules across all banks in the active profile.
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
                                if is_on {
                                    pad_led_updates.push((
                                        entry.pad,
                                        *led_mode_active,
                                        color_active.index(),
                                    ));
                                } else {
                                    pad_led_updates.push((
                                        entry.pad,
                                        LedMode::Solid,
                                        color_idle.index(),
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            // 2. Update matching button OSC feedback rules.
            for (&btn, action) in &profile.buttons {
                if let ButtonAction::Osc {
                    feedback_address: Some(fb),
                    color_idle,
                    color_active,
                    led_mode_active,
                    ..
                } = action
                {
                    if fb == &msg.addr {
                        self.button_toggles[profile_idx].insert(btn, is_on);
                        if is_on {
                            btn_led_updates.push((btn, *led_mode_active, color_active.index()));
                        } else {
                            btn_led_updates.push((btn, LedMode::Solid, color_idle.index()));
                        }
                    }
                }
            }

            // 3. Update matching pot OSC feedback targets in soft takeover.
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
                                self.takeover
                                    .update_target((profile_idx, pb_idx), entry.pot, norm);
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
            }
        }

        for (pad, mode, color) in pad_led_updates {
            self.write_pad_led(pad, mode, color, midi);
        }
        for (btn, mode, color) in btn_led_updates {
            self.write_button_led(btn, mode, color, midi);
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
        self.repaint_leds_diff(midi);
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
        info!(
            profile = %self.active_profile_name(),
            bank = %self.active_bank_name(),
            pot_mode = %self.active_pot_mode,
            "switched profile"
        );
        if self.connected {
            let _ = midi.send_hardware(&encode_pot_mode(self.active_pot_mode));
        }
        self.refresh_active_pot_bank();
        self.repaint_leds_diff(midi);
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
                    LedState::solid(color_active.index())
                } else {
                    LedState::solid(color_idle.index())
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
                    LedState::new(*led_mode_active, color_active.index())
                } else {
                    LedState::solid(color_idle.index())
                }
            }
            PadAction::BankSelect {
                target_bank,
                color_idle,
                color_active,
            } => {
                if bank.name == *target_bank {
                    LedState::solid(color_active.index())
                } else {
                    LedState::solid(color_idle.index())
                }
            }
            PadAction::ProfileSelect {
                target_profile,
                color_idle,
                color_active,
            } => {
                if self.profile_names[profile_idx] == *target_profile {
                    LedState::solid(color_active.index())
                } else {
                    LedState::solid(color_idle.index())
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
            .filter_map(|(&btn, action)| {
                let toggled = self.button_toggles[profile_idx]
                    .get(&btn)
                    .copied()
                    .unwrap_or(false);
                match action {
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
                            LedState::new(*led_mode_active, color_active.index())
                        } else {
                            LedState::solid(color_idle.index())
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
            let _ = self.led_cache.set_pad(pad, state.mode, state.color);
        }

        for (btn, st) in self.collect_button_leds() {
            if let Some(addr) = self.button_map.address(btn) {
                let _ = self.led_cache.set_button(addr, st.mode, st.color);
            }
        }
    }

    fn repaint_leds_diff(&mut self, midi: &mut dyn MidiSink) {
        for pad in 0..PAD_COUNT as u8 {
            let state = self.compute_pad_led(pad);
            self.write_pad_led(pad, state.mode, state.color, midi);
        }

        for (btn, st) in self.collect_button_leds() {
            self.write_button_led(btn, st.mode, st.color, midi);
        }
    }

    fn write_pad_led(&mut self, pad: u8, mode: LedMode, color: u8, midi: &mut dyn MidiSink) {
        if let Some(msg) = self.led_cache.set_pad(pad, mode, color) {
            if self.connected {
                let _ = midi.send_hardware(&msg);
            }
        }
    }

    fn write_button_led(
        &mut self,
        button: ControlButton,
        mode: LedMode,
        color: u8,
        midi: &mut dyn MidiSink,
    ) {
        if let Some(addr) = self.button_map.address(button) {
            if let Some(msg) = self.led_cache.set_button(addr, mode, color) {
                if self.connected {
                    let _ = midi.send_hardware(&msg);
                }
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
    use crate::protocol::{encode_pad_led, session_pad_to_note};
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

        // 1. Device connected: sends DAW init, Session layout, Device pot mode, and initial LEDs
        assert!(router
            .handle_event(Event::DeviceConnected, &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.hw[0], DAW_MODE_ENTER);
        assert_eq!(midi.hw[1], encode_pad_layout(PadLayout::Session));
        assert_eq!(midi.hw[2], encode_pot_mode(PotMode::Device));
        assert!(midi
            .hw
            .contains(&encode_pad_led(0, LedMode::Solid, 9).unwrap().to_vec()));
        midi.hw.clear();

        // 2. Pad 0 Note press & release (passthrough velocity on Ch 10)
        let pad0_note = session_pad_to_note(0).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad0_note, 112]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0x99, 36, 112]]);
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(0, LedMode::Solid, 21).unwrap().to_vec()]
        );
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
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(0, LedMode::Solid, 9).unwrap().to_vec()]
        );
        midi.virt.clear();
        midi.hw.clear();

        // 3. Pad 1 Chord press & release (fixed velocity 90 on Ch 1, C major triad)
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

        // 4. Pad 2 Toggle CC + flashing LED
        let pad2_note = session_pad_to_note(2).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad2_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB1, 64, 127]]);
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(2, LedMode::Flashing, 5).unwrap().to_vec()]
        );
        midi.virt.clear();
        midi.hw.clear();

        // Toggle off
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad2_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB1, 64, 0]]);
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(2, LedMode::Solid, 7).unwrap().to_vec()]
        );
        midi.virt.clear();
        midi.hw.clear();

        // 5. Pad 3 Toggle OSC + OSC feedback updating pad LED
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
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(3, LedMode::Pulsing, 5).unwrap().to_vec()]
        );
        osc.sent.clear();
        midi.hw.clear();

        // External DAW OSC feedback turns mute OFF -> pad 3 LED returns to idle (Solid 1)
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
        assert_eq!(
            midi.hw,
            vec![encode_pad_led(3, LedMode::Solid, 1).unwrap().to_vec()]
        );
        midi.hw.clear();

        // 6. OSC feedback updates pot 0 soft-takeover target to 0.5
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

        // Moving pot 0 below target (CC 21 = 20) is suppressed
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 20]), &mut midi, &mut osc)
            .is_continue());
        assert!(osc.sent.is_empty());

        // Crossing 0.5 at 65 catches and emits OSC
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 65]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(osc.sent.len(), 1);
        assert_eq!(osc.sent[0].addr, "/fxparam/1/value");
        osc.sent.clear();

        // 7. Switching pot mode to Volume routes pot 0 to virtual CC 7 on Ch 1
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 0x09, 0x01]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(router.active_pot_mode(), PotMode::Volume);
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 21, 100]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0xB0, 7, 100]]);
        midi.virt.clear();

        // 8. Bank switching via Pad 7 (`bank_select = "mixer"`) repaints LEDs
        let pad7_note = session_pad_to_note(7).unwrap();
        assert!(router
            .handle_event(
                Event::HardwareMidi(vec![0x90, pad7_note, 127]),
                &mut midi,
                &mut osc,
            )
            .is_continue());
        assert_eq!(router.active_bank_name(), "mixer");
        assert!(midi
            .hw
            .contains(&encode_pad_led(0, LedMode::Solid, 23).unwrap().to_vec()));
        midi.hw.clear();

        // 9. MIDI Beat Clock forwarding from virtual input to hardware Port 2
        assert!(router
            .handle_event(Event::VirtualMidiIn(vec![0xF8]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.hw, vec![vec![0xF8]]);
        midi.hw.clear();

        // 10. Clean Shutdown sends DAW_MODE_EXIT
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
            .handle_event(Event::DeviceConnected, &mut midi, &mut osc)
            .is_continue());

        // Toggle Pad 2 ON (flashing red) and hold Pad 0 Note ON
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

        // Unplug device: held Note 36 on Ch 10 is cleanly released
        assert!(router
            .handle_event(Event::DeviceDisconnected, &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.virt, vec![vec![0x89, 36, 0]]);
        midi.hw.clear();

        // Reconnect: re-enters DAW mode, Session layout, and replays Pad 2's flashing LED
        assert!(router
            .handle_event(Event::DeviceConnected, &mut midi, &mut osc)
            .is_continue());
        assert_eq!(midi.hw[0], DAW_MODE_ENTER);
        assert_eq!(midi.hw[1], encode_pad_layout(PadLayout::Session));
        assert!(midi
            .hw
            .contains(&encode_pad_led(2, LedMode::Flashing, 5).unwrap().to_vec()));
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
            .handle_event(Event::DeviceConnected, &mut midi, &mut osc)
            .is_continue());
        midi.hw.clear();

        // Press Play button (Ch 16 CC 115 = 127), receive DAW feedback /play 1.0, then release Play
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 115, 127]), &mut midi, &mut osc)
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

        // Releasing Play button must NOT revert LED to idle (23) while DAW feedback is active
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0xBF, 115, 0]), &mut midi, &mut osc)
            .is_continue());
        assert!(
            midi.hw.is_empty(),
            "Play LED was unexpectedly overwritten on button release: {:?}",
            midi.hw
        );

        // Same check for momentary OSC Pad 0 with flashing feedback LED
        let pad0_note = session_pad_to_note(0).unwrap();
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x90, pad0_note, 127]), &mut midi, &mut osc)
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
            .handle_event(Event::HardwareMidi(vec![0x80, pad0_note, 0]), &mut midi, &mut osc)
            .is_continue());
        assert!(
            midi.hw.is_empty(),
            "Record pad LED was unexpectedly overwritten on pad release: {:?}",
            midi.hw
        );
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
            .handle_event(Event::DeviceConnected, &mut midi, &mut osc)
            .is_continue());
        midi.hw.clear();
        midi.virt.clear();

        // Press Pad 7 on bank "a" -> switches to bank "b"; Pad 7 on bank "b" should paint idle (9), not active (21)
        let pad7_note = session_pad_to_note(7).unwrap();
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x90, pad7_note, 127]), &mut midi, &mut osc)
            .is_continue());
        assert_eq!(router.active_bank_name(), "b");
        assert!(midi
            .hw
            .contains(&encode_pad_led(7, LedMode::Solid, 9).unwrap().to_vec()));
        assert!(!midi
            .hw
            .contains(&encode_pad_led(7, LedMode::Solid, 21).unwrap().to_vec()));

        // Releasing Pad 7 must NOT emit bank "b"'s momentary CC 64 = 0
        assert!(router
            .handle_event(Event::HardwareMidi(vec![0x80, pad7_note, 0]), &mut midi, &mut osc)
            .is_continue());
        assert!(
            midi.virt.is_empty(),
            "Spurious CC emitted on new bank release: {:?}",
            midi.virt
        );
    }
}
