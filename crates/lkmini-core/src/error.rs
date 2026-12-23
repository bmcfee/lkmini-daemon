use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, DaemonError>;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("failed to read configuration file {path}: {source}")]
    ConfigRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write configuration file {path}: {source}")]
    ConfigWrite {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse configuration file {path}: {source}")]
    ConfigParse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("failed to serialize configuration: {0}")]
    ConfigSerialize(String),

    #[error("configuration validation error: {0}")]
    ConfigValidation(String),

    #[error("MIDI subsystem initialization failed: {0}")]
    MidiInit(String),

    #[error("MIDI port connection failed: {0}")]
    MidiConnect(String),

    #[error("MIDI transmit error: {0}")]
    MidiSend(String),

    #[error("hardware MIDI port not found matching criteria: {0}")]
    PortNotFound(String),

    #[error("OSC socket error on {addr}: {source}")]
    OscSocket {
        addr: String,
        #[source]
        source: std::io::Error,
    },

    #[error("OSC encode/decode error: {0}")]
    OscCodec(String),

    #[error("IPC error: {0}")]
    Ipc(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
