use crossbeam_channel::Sender;
use lkmini_core::config::OscConfig;
use lkmini_core::error::{DaemonError, Result};
use rosc::{OscMessage, OscPacket};
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tracing::{debug, trace, warn};

use crate::router::Event;

/// Trait abstraction for outbound OSC messages so the router can be unit-tested without UDP sockets.
pub trait OscSink {
    fn send_osc(&mut self, msg: OscMessage) -> Result<()>;

    /// Optionally update the remote OSC target address at runtime (e.g., on config hot-reload).
    fn set_target(&mut self, _target: SocketAddr) {}
}

/// No-op OSC sink used when OSC is disabled in configuration.
#[derive(Debug, Default)]
pub struct NoopOscSink;

impl OscSink for NoopOscSink {
    fn send_osc(&mut self, _msg: OscMessage) -> Result<()> {
        Ok(())
    }
}

/// Outbound UDP OSC sender.
pub struct UdpOscSender {
    socket: UdpSocket,
    target: SocketAddr,
}

impl UdpOscSender {
    pub fn target(&self) -> SocketAddr {
        self.target
    }
}

impl OscSink for UdpOscSender {
    fn send_osc(&mut self, msg: OscMessage) -> Result<()> {
        trace!(addr = %msg.addr, args = ?msg.args, target = %self.target, "sending OSC");
        let bytes = rosc::encoder::encode(&OscPacket::Message(msg))
            .map_err(|e| DaemonError::OscCodec(e.to_string()))?;
        self.socket
            .send_to(&bytes, self.target)
            .map_err(|source| DaemonError::OscSocket {
                addr: self.target.to_string(),
                source,
            })?;
        Ok(())
    }

    fn set_target(&mut self, target: SocketAddr) {
        self.target = target;
    }
}

/// Guard holding the OSC receiver thread; joins cleanly on drop.
pub struct OscReceiverGuard {
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for OscReceiverGuard {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Start the bidirectional UDP OSC bridge: binds `cfg.listen_addr`, spawns a receiver thread
/// pushing decoded messages into `event_tx`, and returns the sender + receiver thread guard.
pub fn start_osc_bridge(
    cfg: &OscConfig,
    event_tx: Sender<Event>,
    shutdown: Arc<AtomicBool>,
) -> Result<(UdpOscSender, OscReceiverGuard)> {
    let target: SocketAddr = cfg.target_addr.parse().map_err(|e| {
        DaemonError::ConfigValidation(format!(
            "invalid osc.target_addr '{}': {e}",
            cfg.target_addr
        ))
    })?;

    let rx_socket = UdpSocket::bind(&cfg.listen_addr).map_err(|source| DaemonError::OscSocket {
        addr: cfg.listen_addr.clone(),
        source,
    })?;
    rx_socket
        .set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(|source| DaemonError::OscSocket {
            addr: cfg.listen_addr.clone(),
            source,
        })?;

    let tx_socket = rx_socket
        .try_clone()
        .map_err(|source| DaemonError::OscSocket {
            addr: cfg.listen_addr.clone(),
            source,
        })?;

    let thread_shutdown = Arc::clone(&shutdown);
    let listen_label = cfg.listen_addr.clone();
    let handle = thread::Builder::new()
        .name("osc-rx".to_string())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            debug!(listen = %listen_label, "OSC UDP listener started");
            while !thread_shutdown.load(Ordering::Relaxed) {
                match rx_socket.recv_from(&mut buf) {
                    Ok((size, src)) => match rosc::decoder::decode_udp(&buf[..size]) {
                        Ok((_rem, packet)) => {
                            trace!(from = %src, bytes = size, "received OSC UDP packet");
                            dispatch_packet(packet, &event_tx);
                        }
                        Err(err) => {
                            warn!(from = %src, error = %err, "failed to decode OSC packet");
                        }
                    },
                    Err(err)
                        if err.kind() == ErrorKind::WouldBlock
                            || err.kind() == ErrorKind::TimedOut => {}
                    Err(err) => {
                        if !thread_shutdown.load(Ordering::Relaxed) {
                            warn!(error = %err, "OSC UDP recv error");
                        }
                    }
                }
            }
            debug!("OSC UDP listener stopped");
        })?;

    let sender = UdpOscSender {
        socket: tx_socket,
        target,
    };
    let guard = OscReceiverGuard {
        shutdown,
        handle: Some(handle),
    };
    Ok((sender, guard))
}

fn dispatch_packet(packet: OscPacket, tx: &Sender<Event>) {
    match packet {
        OscPacket::Message(msg) => {
            let _ = tx.send(Event::OscIn(msg));
        }
        OscPacket::Bundle(bundle) => {
            for item in bundle.content {
                dispatch_packet(item, tx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rosc::OscType;

    #[test]
    fn udp_osc_roundtrip() {
        let probe = UdpSocket::bind("127.0.0.1:0").expect("bind ephemeral port");
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let listen_addr = format!("127.0.0.1:{port}");
        let cfg = OscConfig {
            enabled: true,
            listen_addr: listen_addr.clone(),
            target_addr: listen_addr,
        };

        let (tx, rx) = crossbeam_channel::unbounded();
        let shutdown = Arc::new(AtomicBool::new(false));
        let (mut sender, _guard) = start_osc_bridge(&cfg, tx, shutdown).expect("start OSC bridge");

        sender
            .send_osc(OscMessage {
                addr: "/track/1/volume".to_string(),
                args: vec![OscType::Float(0.75)],
            })
            .expect("send OSC");

        let evt = rx
            .recv_timeout(Duration::from_secs(2))
            .expect("receive OSC event");
        match evt {
            Event::OscIn(msg) => {
                assert_eq!(msg.addr, "/track/1/volume");
                assert_eq!(msg.args, vec![OscType::Float(0.75)]);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
