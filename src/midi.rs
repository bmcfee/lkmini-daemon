use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use midir::os::unix::{VirtualInput, VirtualOutput};
use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tracing::{debug, info, trace, warn};

use crate::config::MidiConfig;
use crate::error::{DaemonError, Result};
use crate::protocol::{DAW_MODE_ENTER, DAW_MODE_EXIT};
use crate::router::Event;

/// Trait abstraction for outbound MIDI messages so the router can be unit-tested without ALSA.
pub trait MidiSink {
    /// Send a raw MIDI message to Launchkey Mini MK3 hardware Port 2.
    fn send_hardware(&mut self, msg: &[u8]) -> Result<()>;
    /// Send a translated MIDI message to the ALSA virtual output port (`lkmini-daemon Out`).
    fn send_virtual(&mut self, msg: &[u8]) -> Result<()>;
}

/// Enumerate all available ALSA MIDI input and output port names.
pub fn list_ports() -> Result<(Vec<String>, Vec<String>)> {
    let midi_in =
        MidiInput::new("lkmini-daemon-list-in").map_err(|e| DaemonError::MidiInit(e.to_string()))?;
    let midi_out = MidiOutput::new("lkmini-daemon-list-out")
        .map_err(|e| DaemonError::MidiInit(e.to_string()))?;

    let inputs = midi_in
        .ports()
        .iter()
        .filter_map(|p| midi_in.port_name(p).ok())
        .collect();
    let outputs = midi_out
        .ports()
        .iter()
        .filter_map(|p| midi_out.port_name(p).ok())
        .collect();

    Ok((inputs, outputs))
}

/// Pure port-selection algorithm for Launchkey Mini MK3 Port 2.
///
/// Guarantees that Port 1 (`Launchkey Mini MK3 MIDI`) is never selected:
/// 1. Excludes our own virtual ports (`ignore_names`).
/// 2. If `override_match` is set, picks the first port containing that substring (case-insensitive).
/// 3. Otherwise, picks the first port containing every string in `match_terms` (e.g.,
///    `["Launchkey Mini MK3", "DAW"]`).
/// 4. Fallback for ALSA naming schemes that expose `"Launchkey Mini MK3 MIDI 1"` and
///    `"Launchkey Mini MK3 MIDI 2"` without `"DAW"`: selects the **second** port matching
///    `match_terms[0]` (Port 2), never Port 1.
pub fn find_hardware_port_index(
    port_names: &[String],
    override_match: Option<&str>,
    match_terms: &[String],
    ignore_names: &[&str],
) -> Option<usize> {
    let candidates: Vec<(usize, String)> = port_names
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            let lower = name.to_ascii_lowercase();
            !ignore_names
                .iter()
                .any(|ig| !ig.is_empty() && lower.contains(&ig.to_ascii_lowercase()))
        })
        .map(|(idx, name)| (idx, name.to_ascii_lowercase()))
        .collect();

    if let Some(ov) = override_match.filter(|s| !s.is_empty()) {
        let needle = ov.to_ascii_lowercase();
        return candidates
            .iter()
            .find(|(_, lower)| lower.contains(&needle))
            .map(|(idx, _)| *idx);
    }

    if match_terms.is_empty() {
        return None;
    }

    let lower_terms: Vec<String> = match_terms
        .iter()
        .map(|t| t.to_ascii_lowercase())
        .collect();

    // Primary match: contains all terms (e.g., "Launchkey Mini MK3" + "DAW").
    if let Some((idx, _)) = candidates
        .iter()
        .find(|(_, lower)| lower_terms.iter().all(|t| lower.contains(t)))
    {
        return Some(*idx);
    }

    // Fallback: second matching port for the primary device name (Port 2), never Port 1.
    let device_term = &lower_terms[0];
    let device_matches: Vec<usize> = candidates
        .iter()
        .filter(|(_, lower)| lower.contains(device_term))
        .map(|(idx, _)| *idx)
        .collect();

    device_matches.get(1).copied()
}

/// Hardware Port 2 output wrapper that guarantees `DAW_MODE_EXIT` is transmitted on `Drop`.
pub struct HardwareOut {
    conn: MidiOutputConnection,
    port_name: String,
    daw_mode_exited: bool,
}

impl HardwareOut {
    pub fn new(conn: MidiOutputConnection, port_name: String) -> Self {
        Self {
            conn,
            port_name,
            daw_mode_exited: false,
        }
    }

    pub fn port_name(&self) -> &str {
        &self.port_name
    }

    pub fn send(&mut self, msg: &[u8]) -> Result<()> {
        self.conn
            .send(msg)
            .map_err(|e| DaemonError::MidiSend(e.to_string()))?;
        if msg == DAW_MODE_EXIT {
            self.daw_mode_exited = true;
        } else if msg == DAW_MODE_ENTER {
            self.daw_mode_exited = false;
        }
        Ok(())
    }

    /// Explicitly transmit DAW mode exit `[0x9F, 0x0C, 0x00]`.
    pub fn exit_daw_mode(&mut self) {
        if !self.daw_mode_exited {
            self.daw_mode_exited = true;
            if let Err(err) = self.conn.send(&DAW_MODE_EXIT) {
                debug!(
                    error = %err,
                    "failed to send DAW_MODE_EXIT (device may already be disconnected)"
                );
            } else {
                info!(port = %self.port_name, "sent DAW mode exit [9F 0C 00]");
            }
        }
    }
}

impl Drop for HardwareOut {
    fn drop(&mut self) {
        self.exit_daw_mode();
    }
}

/// Live ALSA MIDI sink backing the router.
pub struct AlsaMidiSink {
    virtual_out: MidiOutputConnection,
    hardware_out: Arc<Mutex<Option<HardwareOut>>>,
}

impl AlsaMidiSink {
    /// Ensure DAW mode exit is sent to hardware Port 2 if currently connected.
    pub fn exit_daw_mode(&mut self) {
        if let Ok(mut guard) = self.hardware_out.lock() {
            if let Some(ref mut hw) = *guard {
                hw.exit_daw_mode();
            }
        }
    }
}

impl MidiSink for AlsaMidiSink {
    fn send_hardware(&mut self, msg: &[u8]) -> Result<()> {
        let mut guard = self
            .hardware_out
            .lock()
            .map_err(|_| DaemonError::MidiSend("hardware output mutex poisoned".into()))?;
        if let Some(ref mut hw) = *guard {
            if let Err(err) = hw.send(msg) {
                warn!(error = %err, "hardware MIDI write failed; marking disconnected");
                // Mark exited so Drop doesn't attempt another failing write on a dead port.
                hw.daw_mode_exited = true;
                *guard = None;
                return Err(err);
            }
        } else {
            trace!("hardware Port 2 disconnected; dropping outbound hardware write");
        }
        Ok(())
    }

    fn send_virtual(&mut self, msg: &[u8]) -> Result<()> {
        self.virtual_out
            .send(msg)
            .map_err(|e| DaemonError::MidiSend(e.to_string()))
    }
}

/// Holds ALSA virtual ports and the hotplug monitor thread.
pub struct MidiGuard {
    _virtual_in: MidiInputConnection<()>,
    hardware_out: Arc<Mutex<Option<HardwareOut>>>,
    stop_tx: Sender<()>,
    monitor_handle: Option<JoinHandle<()>>,
}

impl Drop for MidiGuard {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(());
        if let Some(handle) = self.monitor_handle.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.hardware_out.lock() {
            // Dropping HardwareOut sends DAW_MODE_EXIT if not already sent.
            *guard = None;
        }
    }
}

/// Start the ALSA MIDI subsystem:
/// - Creates persistent virtual output (`lkmini-daemon Out`) and virtual input (`lkmini-daemon Clock/In`).
/// - Spawns a hotplug monitor thread that auto-discovers and connects Launchkey Mini MK3 Port 2,
///   emitting `Event::DeviceConnected` / `Event::DeviceDisconnected` on state transitions.
pub fn start_midi_subsystem(
    cfg: &MidiConfig,
    cli_port_override: Option<String>,
    event_tx: Sender<Event>,
) -> Result<(AlsaMidiSink, MidiGuard)> {
    let vout_client = MidiOutput::new("lkmini-daemon")
        .map_err(|e| DaemonError::MidiInit(e.to_string()))?;
    let virtual_out = vout_client
        .create_virtual(&cfg.virtual_out_name)
        .map_err(|e| DaemonError::MidiConnect(format!("virtual out: {e}")))?;
    info!(port = %cfg.virtual_out_name, "created ALSA virtual MIDI output port");

    let vin_client = MidiInput::new("lkmini-daemon")
        .map_err(|e| DaemonError::MidiInit(e.to_string()))?;
    let vin_tx = event_tx.clone();
    let virtual_in = vin_client
        .create_virtual(
            &cfg.virtual_in_name,
            move |_stamp, msg, _| {
                if !msg.is_empty() {
                    let _ = vin_tx.send(Event::VirtualMidiIn(msg.to_vec()));
                }
            },
            (),
        )
        .map_err(|e| DaemonError::MidiConnect(format!("virtual in: {e}")))?;
    info!(port = %cfg.virtual_in_name, "created ALSA virtual MIDI input port");

    let hardware_out = Arc::new(Mutex::new(None));
    let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(1);

    let monitor_cfg = cfg.clone();
    let effective_override = cli_port_override.or_else(|| cfg.hardware_port_override.clone());
    let monitor_hw_out = Arc::clone(&hardware_out);
    let monitor_handle = thread::Builder::new()
        .name("midi-hotplug".to_string())
        .spawn(move || {
            run_hotplug_monitor(
                monitor_cfg,
                effective_override,
                monitor_hw_out,
                event_tx,
                stop_rx,
            );
        })?;

    let sink = AlsaMidiSink {
        virtual_out,
        hardware_out: Arc::clone(&hardware_out),
    };
    let guard = MidiGuard {
        _virtual_in: virtual_in,
        hardware_out,
        stop_tx,
        monitor_handle: Some(monitor_handle),
    };

    Ok((sink, guard))
}

fn port_names_in(midi_in: &MidiInput) -> Vec<String> {
    midi_in
        .ports()
        .iter()
        .filter_map(|p| midi_in.port_name(p).ok())
        .collect()
}

fn port_names_out(midi_out: &MidiOutput) -> Vec<String> {
    midi_out
        .ports()
        .iter()
        .filter_map(|p| midi_out.port_name(p).ok())
        .collect()
}

fn run_hotplug_monitor(
    cfg: MidiConfig,
    port_override: Option<String>,
    hardware_out: Arc<Mutex<Option<HardwareOut>>>,
    event_tx: Sender<Event>,
    stop_rx: Receiver<()>,
) {
    let poll_interval = Duration::from_millis(cfg.poll_interval_ms.max(100));
    let mut hw_in_conn: Option<(MidiInputConnection<()>, String)> = None;
    let mut logged_waiting = false;

    // Keep persistent ALSA probe clients so periodic hotplug checks do not churn
    // ALSA sequencer client start/exit events across PipeWire/JACK/DAWs.
    let probe_in = match MidiInput::new("lkmini-daemon-probe-in") {
        Ok(p) => p,
        Err(err) => {
            warn!(error = %err, "failed to create MIDI input probe client");
            return;
        }
    };
    let probe_out = match MidiOutput::new("lkmini-daemon-probe-out") {
        Ok(p) => p,
        Err(err) => {
            warn!(error = %err, "failed to create MIDI output probe client");
            return;
        }
    };

    let ignore = [
        cfg.virtual_out_name.as_str(),
        cfg.virtual_in_name.as_str(),
        "lkmini-daemon",
    ];

    loop {
        let in_names = port_names_in(&probe_in);
        let out_names = port_names_out(&probe_out);

        if let Some((_, ref in_name)) = hw_in_conn {
            // Connected: verify both ports remain present in ALSA and output hasn't dropped.
            let out_name = hardware_out
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|h| h.port_name().to_string()));
            let still_present = out_name.is_some_and(|on| {
                in_names.iter().any(|n| n == in_name) && out_names.iter().any(|n| n == &on)
            });

            if !still_present {
                warn!(port = %in_name, "Launchkey Mini MK3 Port 2 disconnected");
                hw_in_conn = None;
                if let Ok(mut g) = hardware_out.lock() {
                    if let Some(ref mut hw) = *g {
                        hw.daw_mode_exited = true;
                    }
                    *g = None;
                }
                logged_waiting = false;
                let _ = event_tx.send(Event::DeviceDisconnected);
            }
        } else {
            // Disconnected: probe with persistent clients before opening connection clients.
            let found_in = find_hardware_port_index(
                &in_names,
                port_override.as_deref(),
                &cfg.hardware_port_match,
                &ignore,
            );
            let found_out = find_hardware_port_index(
                &out_names,
                port_override.as_deref(),
                &cfg.hardware_port_match,
                &ignore,
            );

            if found_in.is_some() && found_out.is_some() {
                match try_connect_hardware(&cfg, port_override.as_deref(), event_tx.clone()) {
                    Ok((in_conn, hw_out, in_name)) => {
                        info!(
                            in_port = %in_name,
                            out_port = %hw_out.port_name(),
                            "connected to Launchkey Mini MK3 Port 2"
                        );
                        if let Ok(mut g) = hardware_out.lock() {
                            *g = Some(hw_out);
                        }
                        hw_in_conn = Some((in_conn, in_name));
                        logged_waiting = false;
                        let _ = event_tx.send(Event::DeviceConnected);
                    }
                    Err(DaemonError::PortNotFound(_)) => {
                        if !logged_waiting {
                            info!("waiting for Launchkey Mini MK3 Port 2...");
                            logged_waiting = true;
                        }
                    }
                    Err(err) => {
                        warn!(error = %err, "error connecting to Launchkey Mini MK3 Port 2");
                    }
                }
            } else if !logged_waiting {
                info!("waiting for Launchkey Mini MK3 Port 2...");
                logged_waiting = true;
            }
        }

        match stop_rx.recv_timeout(poll_interval) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    drop(hw_in_conn);
    debug!("MIDI hotplug monitor stopped");
}

/// Directly connect to Launchkey Mini MK3 Port 2 (used by both the hotplug monitor and `--dump-daw`).
pub fn try_connect_hardware(
    cfg: &MidiConfig,
    port_override: Option<&str>,
    event_tx: Sender<Event>,
) -> Result<(MidiInputConnection<()>, HardwareOut, String)> {
    let ignore = [
        cfg.virtual_out_name.as_str(),
        cfg.virtual_in_name.as_str(),
        "lkmini-daemon",
    ];

    let midi_in =
        MidiInput::new("lkmini-daemon-hw-in").map_err(|e| DaemonError::MidiInit(e.to_string()))?;
    let in_ports = midi_in.ports();
    let in_names: Vec<String> = in_ports
        .iter()
        .map(|p| midi_in.port_name(p).unwrap_or_default())
        .collect();
    let in_idx = find_hardware_port_index(
        &in_names,
        port_override,
        &cfg.hardware_port_match,
        &ignore,
    )
    .ok_or_else(|| {
            DaemonError::PortNotFound(format!(
                "input port matching {:?} (override={port_override:?})",
                cfg.hardware_port_match
            ))
        })?;
    let in_name = in_names[in_idx].clone();

    let midi_out = MidiOutput::new("lkmini-daemon-hw-out")
        .map_err(|e| DaemonError::MidiInit(e.to_string()))?;
    let out_ports = midi_out.ports();
    let out_names: Vec<String> = out_ports
        .iter()
        .map(|p| midi_out.port_name(p).unwrap_or_default())
        .collect();
    let out_idx =
        find_hardware_port_index(&out_names, port_override, &cfg.hardware_port_match, &ignore)
            .ok_or_else(|| {
                DaemonError::PortNotFound(format!(
                    "output port matching {:?} (override={port_override:?})",
                    cfg.hardware_port_match
                ))
            })?;
    let out_name = out_names[out_idx].clone();

    let out_conn = midi_out
        .connect(&out_ports[out_idx], "lkmini-hw-out")
        .map_err(|e| DaemonError::MidiConnect(e.to_string()))?;
    let hw_out = HardwareOut::new(out_conn, out_name);

    let in_conn = midi_in
        .connect(
            &in_ports[in_idx],
            "lkmini-hw-in",
            move |_stamp, msg, _| {
                if !msg.is_empty() {
                    let _ = event_tx.send(Event::HardwareMidi(msg.to_vec()));
                }
            },
            (),
        )
        .map_err(|e| DaemonError::MidiConnect(e.to_string()))?;

    Ok((in_conn, hw_out, in_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_daw_port_and_ignores_port_1() {
        let ports = vec![
            "Midi Through:Midi Through Port-0 14:0".to_string(),
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 20:0".to_string(),
            "Launchkey Mini MK3:Launchkey Mini MK3 DAW 20:1".to_string(),
            "lkmini-daemon:lkmini-daemon Out 128:0".to_string(),
        ];
        let terms = vec!["Launchkey Mini MK3".to_string(), "DAW".to_string()];
        let ignore = ["lkmini-daemon Out", "lkmini-daemon Clock/In", "lkmini-daemon"];

        assert_eq!(find_hardware_port_index(&ports, None, &terms, &ignore), Some(2));
    }

    #[test]
    fn falls_back_to_second_matching_port_without_daw_label() {
        let ports = vec![
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 1 20:0".to_string(),
            "Launchkey Mini MK3:Launchkey Mini MK3 MIDI 2 20:1".to_string(),
        ];
        let terms = vec!["Launchkey Mini MK3".to_string(), "DAW".to_string()];
        assert_eq!(find_hardware_port_index(&ports, None, &terms, &[]), Some(1));

        // If only Port 1 is present, must NOT bind to Port 1!
        let only_port1 = vec!["Launchkey Mini MK3:Launchkey Mini MK3 MIDI 1 20:0".to_string()];
        assert_eq!(
            find_hardware_port_index(&only_port1, None, &terms, &[]),
            None
        );
    }

    #[test]
    fn honors_explicit_port_override() {
        let ports = vec![
            "Custom Controller Port A".to_string(),
            "Custom Controller Port B".to_string(),
        ];
        let terms = vec!["Launchkey Mini MK3".to_string(), "DAW".to_string()];
        assert_eq!(
            find_hardware_port_index(&ports, Some("Port B"), &terms, &[]),
            Some(1)
        );
    }
}
