use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::device::DeviceModel;
use crate::error::{DaemonError, Result};
use crate::protocol::{
    ControlButton, FaderMode, LedMode, LedTarget, PadLayout, PotMode, FADER_COUNT, PAD_COUNT,
    POT_COUNT,
};

/// Current NDJSON IPC wire protocol version.
pub const IPC_PROTOCOL_VERSION: u32 = 1;
/// Hard cap on a single NDJSON message line (1 MiB) to protect against malformed/runaway frames.
pub const MAX_IPC_LINE_BYTES: usize = 1024 * 1024;

/// Live telemetry snapshot for a single rotary pot (`0..=7`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PotTelemetry {
    pub index: u8,
    pub hw_value: Option<u8>,
    pub target_value: Option<f32>,
    pub caught: bool,
}

impl PotTelemetry {
    pub const fn empty(index: u8) -> Self {
        Self {
            index,
            hw_value: None,
            target_value: None,
            caught: true,
        }
    }
}

/// Versioned NDJSON envelope serialized on the Unix domain socket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcFrame<T> {
    pub version: u32,
    #[serde(flatten)]
    pub payload: T,
}

impl<T> IpcFrame<T> {
    pub const fn new(payload: T) -> Self {
        Self {
            version: IPC_PROTOCOL_VERSION,
            payload,
        }
    }
}

/// Messages sent from `lkmini-daemon` to connected `lkmini-gui` clients.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum DaemonToGui {
    FullState {
        device_connected: bool,
        port_name: Option<String>,
        #[serde(default)]
        device_model: DeviceModel,
        config: Box<Config>,
        active_profile: String,
        active_bank: String,
        active_pot_mode: PotMode,
        #[serde(default)]
        active_fader_mode: FaderMode,
        #[serde(default)]
        active_pad_layout: PadLayout,
        shift_held: bool,
        pad_leds: [(LedMode, u8); PAD_COUNT],
        #[serde(default)]
        pad_rgb: [Option<(u8, u8, u8)>; PAD_COUNT],
        pad_pressed: [bool; PAD_COUNT],
        pots: [PotTelemetry; POT_COUNT],
        #[serde(default = "default_faders")]
        faders: [PotTelemetry; FADER_COUNT],
        #[serde(default)]
        oled_lines: [String; 3],
    },
    DeviceStatus {
        connected: bool,
        port_name: Option<String>,
        #[serde(default)]
        device_model: DeviceModel,
    },
    PadActivity {
        index: u8,
        pressed: bool,
        velocity: u8,
    },
    ButtonActivity {
        button: ControlButton,
        pressed: bool,
    },
    PotUpdate(PotTelemetry),
    FaderUpdate(PotTelemetry),
    OledUpdate {
        lines: [String; 3],
    },
    LedUpdate {
        target: LedTarget,
        mode: LedMode,
        color: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rgb: Option<(u8, u8, u8)>,
    },
    ModeChanged {
        active_profile: String,
        active_bank: String,
        active_pot_mode: PotMode,
        #[serde(default)]
        active_fader_mode: FaderMode,
        #[serde(default)]
        active_pad_layout: PadLayout,
        shift_held: bool,
    },
    ConfigApplied {
        ok: bool,
        error: Option<String>,
    },
}

fn default_faders() -> [PotTelemetry; FADER_COUNT] {
    std::array::from_fn(|i| PotTelemetry::empty(i as u8))
}

impl DaemonToGui {
    /// Telemetry messages that can be safely dropped if a slow GUI client's queue fills up.
    pub const fn is_droppable_telemetry(&self) -> bool {
        matches!(
            self,
            Self::PadActivity { .. }
                | Self::ButtonActivity { .. }
                | Self::PotUpdate(_)
                | Self::FaderUpdate(_)
                | Self::OledUpdate { .. }
                | Self::LedUpdate { .. }
        )
    }
}

/// Commands sent from `lkmini-gui` to `lkmini-daemon`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum GuiToDaemon {
    RequestFullState,
    ApplyConfig {
        config: Box<Config>,
        persist: bool,
    },
    SelectProfile(String),
    SelectBank(String),
    SelectPotMode(PotMode),
    SelectFaderMode(FaderMode),
    SelectPadLayout(PadLayout),
    PreviewLed {
        target: LedTarget,
        mode: LedMode,
        color: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rgb: Option<(u8, u8, u8)>,
    },
    ClearLedPreview,
    SimulatePad {
        index: u8,
        pressed: bool,
    },
}

/// Resolve the default Unix domain socket path:
/// `$XDG_RUNTIME_DIR/lkmini-daemon.sock`, falling back to `/tmp/lkmini-daemon-<uid>.sock`.
pub fn default_socket_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("lkmini-daemon.sock");
        }
    }
    let uid = std::fs::metadata("/proc/self").map_or(0, |m| m.uid());
    PathBuf::from(format!("/tmp/lkmini-daemon-{uid}.sock"))
}

/// Encode a message as a versioned NDJSON line (terminated with `\n`), enforcing the 1 MiB cap.
pub fn encode_ndjson_line<T: Serialize>(msg: &T) -> Result<String> {
    let frame = IpcFrame::new(msg);
    let mut line = serde_json::to_string(&frame)
        .map_err(|e| DaemonError::Ipc(format!("encode failed: {e}")))?;
    line.push('\n');
    if line.len() > MAX_IPC_LINE_BYTES {
        return Err(DaemonError::Ipc(format!(
            "encoded IPC frame ({} bytes) exceeds 1 MiB limit",
            line.len()
        )));
    }
    Ok(line)
}

/// Decode a single versioned NDJSON line into `T`, validating protocol version and 1 MiB cap.
pub fn decode_ndjson_line<T: DeserializeOwned>(line: &str) -> Result<T> {
    if line.len() > MAX_IPC_LINE_BYTES {
        return Err(DaemonError::Ipc(format!(
            "IPC frame ({} bytes) exceeds 1 MiB limit",
            line.len()
        )));
    }
    let frame: IpcFrame<T> = serde_json::from_str(line.trim_end_matches(['\r', '\n']))
        .map_err(|e| DaemonError::Ipc(format!("decode failed: {e}")))?;
    if frame.version != IPC_PROTOCOL_VERSION {
        return Err(DaemonError::Ipc(format!(
            "unsupported IPC protocol version {} (expected {IPC_PROTOCOL_VERSION})",
            frame.version
        )));
    }
    Ok(frame.payload)
}

/// Read the next NDJSON frame from a buffered reader with a strict 1 MiB line cap,
/// skipping empty/whitespace-only keepalive lines. Returns `Ok(None)` on clean EOF.
pub fn read_ndjson_line<R: BufRead, T: DeserializeOwned>(reader: &mut R) -> Result<Option<T>> {
    let mut buf = Vec::new();
    let max_read = (MAX_IPC_LINE_BYTES + 1) as u64;
    loop {
        buf.clear();
        let n = reader.take(max_read).read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        if buf.len() > MAX_IPC_LINE_BYTES {
            return Err(DaemonError::Ipc(format!(
                "incoming IPC line exceeded {MAX_IPC_LINE_BYTES} byte limit"
            )));
        }
        let text = std::str::from_utf8(&buf)
            .map_err(|e| DaemonError::Ipc(format!("invalid UTF-8 in IPC frame: {e}")))?;
        if text.trim().is_empty() {
            continue;
        }
        return decode_ndjson_line(text).map(Some);
    }
}

/// Atomically validate and write `config` as TOML to `path`:
/// writes to a sibling `.tmp` file, calls `sync_all()`, and atomically renames over `path`.
pub fn atomic_write_config(path: &Path, config: &Config) -> Result<()> {
    config.validate()?;
    let serialized =
        toml::to_string_pretty(config).map_err(|e| DaemonError::ConfigSerialize(e.to_string()))?;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| DaemonError::ConfigWrite {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let pid = std::process::id();
    let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.tmp"));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(serialized.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(DaemonError::ConfigWrite {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ButtonAddress;
    use std::io::Cursor;

    #[test]
    fn ndjson_roundtrip_all_daemon_to_gui_variants() {
        let cfg = Config::minimal_default();
        let pots = std::array::from_fn(|i| PotTelemetry {
            index: i as u8,
            hw_value: Some((i * 10) as u8),
            target_value: Some(0.5),
            caught: i % 2 == 0,
        });
        let faders = std::array::from_fn(|i| PotTelemetry {
            index: i as u8,
            hw_value: Some((i * 12) as u8),
            target_value: Some(0.75),
            caught: i % 2 == 1,
        });
        let variants = vec![
            DaemonToGui::FullState {
                device_connected: true,
                port_name: Some("Launchkey MK4 49 DAW".to_string()),
                device_model: DeviceModel::Mk4Full,
                config: Box::new(cfg),
                active_profile: "default".to_string(),
                active_bank: "bank_1".to_string(),
                active_pot_mode: PotMode::Device,
                active_fader_mode: FaderMode::Volume,
                active_pad_layout: PadLayout::Session,
                shift_held: true,
                pad_leds: [(LedMode::Solid, 21); PAD_COUNT],
                pad_rgb: [None; PAD_COUNT],
                pad_pressed: [false; PAD_COUNT],
                pots,
                faders,
                oled_lines: [
                    "default".to_string(),
                    "Bank: bank_1".to_string(),
                    "Enc: Plugin".to_string(),
                ],
            },
            DaemonToGui::DeviceStatus {
                connected: false,
                port_name: None,
                device_model: DeviceModel::MiniMk4,
            },
            DaemonToGui::PadActivity {
                index: 5,
                pressed: true,
                velocity: 110,
            },
            DaemonToGui::ButtonActivity {
                button: ControlButton::Play,
                pressed: true,
            },
            DaemonToGui::PotUpdate(PotTelemetry {
                index: 2,
                hw_value: Some(64),
                target_value: Some(0.5),
                caught: false,
            }),
            DaemonToGui::FaderUpdate(PotTelemetry {
                index: 8,
                hw_value: Some(100),
                target_value: Some(0.8),
                caught: true,
            }),
            DaemonToGui::OledUpdate {
                lines: [
                    "reaper".to_string(),
                    "Bank: drums".to_string(),
                    "Enc: Plugin".to_string(),
                ],
            },
            DaemonToGui::LedUpdate {
                target: LedTarget::Pad(3),
                mode: LedMode::Flashing,
                color: 5,
                rgb: None,
            },
            DaemonToGui::LedUpdate {
                target: LedTarget::Button(ButtonAddress {
                    channel: 0,
                    cc: 104,
                }),
                mode: LedMode::Pulsing,
                color: 45,
                rgb: Some((24, 56, 255)),
            },
            DaemonToGui::ModeChanged {
                active_profile: "default".to_string(),
                active_bank: "bank_1".to_string(),
                active_pot_mode: PotMode::Volume,
                active_fader_mode: FaderMode::Custom1,
                active_pad_layout: PadLayout::Drum,
                shift_held: false,
            },
            DaemonToGui::ConfigApplied {
                ok: false,
                error: Some("bad osc".to_string()),
            },
        ];

        for msg in variants {
            let line = encode_ndjson_line(&msg).expect("encode");
            assert!(line.ends_with('\n'));
            let mut cursor = Cursor::new(line.as_bytes());
            let decoded: DaemonToGui = read_ndjson_line(&mut cursor).expect("read").expect("some");
            assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn ndjson_roundtrip_all_gui_to_daemon_variants() {
        let cfg = Config::minimal_default();
        let variants = vec![
            GuiToDaemon::RequestFullState,
            GuiToDaemon::ApplyConfig {
                config: Box::new(cfg),
                persist: true,
            },
            GuiToDaemon::SelectProfile("reaper".to_string()),
            GuiToDaemon::SelectBank("drums".to_string()),
            GuiToDaemon::SelectPotMode(PotMode::Pan),
            GuiToDaemon::SelectFaderMode(FaderMode::Custom2),
            GuiToDaemon::SelectPadLayout(PadLayout::Drum),
            GuiToDaemon::PreviewLed {
                target: LedTarget::Pad(7),
                mode: LedMode::Solid,
                color: 13,
                rgb: Some((255, 220, 0)),
            },
            GuiToDaemon::ClearLedPreview,
            GuiToDaemon::SimulatePad {
                index: 12,
                pressed: true,
            },
        ];

        for msg in variants {
            let line = encode_ndjson_line(&msg).expect("encode");
            let mut cursor = Cursor::new(line.as_bytes());
            let decoded: GuiToDaemon = read_ndjson_line(&mut cursor).expect("read").expect("some");
            assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn reject_oversized_ipc_line() {
        let huge = format!("{}\n", "a".repeat(MAX_IPC_LINE_BYTES + 16));
        let mut cursor = Cursor::new(huge.as_bytes());
        let res: Result<Option<GuiToDaemon>> = read_ndjson_line(&mut cursor);
        assert!(res.is_err());
    }

    #[test]
    fn read_ndjson_line_skips_blank_lines_until_eof() {
        let frame1 = encode_ndjson_line(&GuiToDaemon::RequestFullState).unwrap();
        let frame2 = encode_ndjson_line(&GuiToDaemon::ClearLedPreview).unwrap();
        let stream = format!("\n  \r\n{frame1}\n\n{frame2}\n  \n");
        let mut cursor = Cursor::new(stream.as_bytes());
        assert_eq!(
            read_ndjson_line::<_, GuiToDaemon>(&mut cursor).unwrap(),
            Some(GuiToDaemon::RequestFullState)
        );
        assert_eq!(
            read_ndjson_line::<_, GuiToDaemon>(&mut cursor).unwrap(),
            Some(GuiToDaemon::ClearLedPreview)
        );
        assert_eq!(
            read_ndjson_line::<_, GuiToDaemon>(&mut cursor).unwrap(),
            None
        );
    }

    #[test]
    fn atomic_config_save_roundtrip() {
        let dir = std::env::temp_dir().join(format!("lkmini-core-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");

        let cfg = Config::minimal_default();
        atomic_write_config(&path, &cfg).expect("atomic write");
        let loaded = Config::load(&path).expect("reload saved config");
        assert_eq!(loaded, cfg);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
