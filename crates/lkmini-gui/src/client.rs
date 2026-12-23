use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use eframe::egui;
use lkmini_core::error::DaemonError;
use lkmini_core::ipc::{encode_ndjson_line, read_ndjson_line, DaemonToGui, GuiToDaemon};
use std::io::{BufReader, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tracing::{debug, trace, warn};

const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);
const CMD_QUEUE_CAPACITY: usize = 64;

/// Events delivered from the background IPC client thread to the GUI thread.
#[derive(Debug, Clone)]
pub enum ClientEvent {
    Connected,
    Disconnected,
    Message(Box<DaemonToGui>),
}

/// Non-blocking Unix domain socket IPC client for `lkmini-gui`.
pub struct IpcClient {
    cmd_tx: Sender<GuiToDaemon>,
    evt_rx: Receiver<ClientEvent>,
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl IpcClient {
    /// Start the background IPC connection/reconnect thread.
    pub fn start(socket_path: PathBuf, ctx: Option<egui::Context>) -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded::<GuiToDaemon>(CMD_QUEUE_CAPACITY);
        let (evt_tx, evt_rx) = crossbeam_channel::unbounded::<ClientEvent>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = Arc::clone(&shutdown);

        let handle = thread::Builder::new()
            .name("gui-ipc-client".to_string())
            .spawn(move || {
                run_client_loop(
                    &socket_path,
                    &cmd_rx,
                    &evt_tx,
                    &thread_shutdown,
                    ctx.as_ref(),
                );
            })
            .ok();

        Self {
            cmd_tx,
            evt_rx,
            shutdown,
            handle,
        }
    }

    /// Queue a command to send to the daemon (non-blocking).
    pub fn send(&self, cmd: GuiToDaemon) {
        if self.cmd_tx.try_send(cmd).is_err() {
            warn!("GUI outbound IPC command queue full or closed");
        }
    }

    /// Drain all pending inbound events from the background thread without blocking.
    pub fn drain_events(&self) -> Vec<ClientEvent> {
        let mut out = Vec::new();
        while let Ok(evt) = self.evt_rx.try_recv() {
            out.push(evt);
        }
        out
    }
}

impl Drop for IpcClient {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn notify(evt_tx: &Sender<ClientEvent>, ctx: Option<&egui::Context>, evt: ClientEvent) {
    let _ = evt_tx.send(evt);
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn run_client_loop(
    socket_path: &PathBuf,
    cmd_rx: &Receiver<GuiToDaemon>,
    evt_tx: &Sender<ClientEvent>,
    shutdown: &Arc<AtomicBool>,
    ctx: Option<&egui::Context>,
) {
    let mut was_connected = false;

    while !shutdown.load(Ordering::Relaxed) {
        match UnixStream::connect(socket_path) {
            Ok(stream) => {
                debug!(path = %socket_path.display(), "connected to lkmini-daemon IPC socket");
                was_connected = true;
                notify(evt_tx, ctx, ClientEvent::Connected);

                run_connected_session(stream, cmd_rx, evt_tx, shutdown, ctx);

                if !shutdown.load(Ordering::Relaxed) {
                    debug!("disconnected from lkmini-daemon IPC socket");
                    was_connected = false;
                    notify(evt_tx, ctx, ClientEvent::Disconnected);
                }
            }
            Err(_) => {
                if was_connected {
                    was_connected = false;
                    notify(evt_tx, ctx, ClientEvent::Disconnected);
                }
                // Drop stale queued commands while offline so they don't replay unexpectedly later.
                while cmd_rx.try_recv().is_ok() {}
            }
        }

        // Wait up to RECONNECT_INTERVAL while checking shutdown frequently.
        let step = Duration::from_millis(100);
        let mut waited = Duration::ZERO;
        while waited < RECONNECT_INTERVAL && !shutdown.load(Ordering::Relaxed) {
            thread::sleep(step);
            waited += step;
        }
    }
}

fn run_connected_session(
    stream: UnixStream,
    cmd_rx: &Receiver<GuiToDaemon>,
    evt_tx: &Sender<ClientEvent>,
    shutdown: &Arc<AtomicBool>,
    ctx: Option<&egui::Context>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let Ok(mut write_stream) = stream.try_clone() else {
        return;
    };

    // Request initial FullState immediately on connect.
    if let Ok(line) = encode_ndjson_line(&GuiToDaemon::RequestFullState) {
        if write_stream.write_all(line.as_bytes()).is_err() || write_stream.flush().is_err() {
            return;
        }
    }

    let conn_alive = Arc::new(AtomicBool::new(true));
    let w_alive = Arc::clone(&conn_alive);
    let w_shutdown = Arc::clone(shutdown);
    let w_rx = cmd_rx.clone();

    let writer_handle = thread::Builder::new()
        .name("gui-ipc-tx".to_string())
        .spawn(move || {
            while w_alive.load(Ordering::Relaxed) && !w_shutdown.load(Ordering::Relaxed) {
                match w_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(cmd) => match encode_ndjson_line(&cmd) {
                        Ok(line) => {
                            if write_stream.write_all(line.as_bytes()).is_err()
                                || write_stream.flush().is_err()
                            {
                                w_alive.store(false, Ordering::SeqCst);
                                break;
                            }
                        }
                        Err(err) => {
                            warn!(error = %err, "failed to encode GuiToDaemon command");
                        }
                    },
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .ok();

    let mut reader = BufReader::new(stream);
    while conn_alive.load(Ordering::Relaxed) && !shutdown.load(Ordering::Relaxed) {
        match read_ndjson_line::<_, DaemonToGui>(&mut reader) {
            Ok(Some(msg)) => {
                trace!(?msg, "received DaemonToGui");
                notify(evt_tx, ctx, ClientEvent::Message(Box::new(msg)));
            }
            Ok(None) => break,
            Err(DaemonError::Io(ref err))
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(err) => {
                debug!(error = %err, "IPC client read error");
                break;
            }
        }
    }

    conn_alive.store(false, Ordering::SeqCst);
    if let Some(h) = writer_handle {
        let _ = h.join();
    }
}
