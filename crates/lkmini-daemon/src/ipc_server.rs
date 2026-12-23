use crossbeam_channel::{Receiver, Sender, TrySendError};
use lkmini_core::error::{DaemonError, Result};
use lkmini_core::ipc::{encode_ndjson_line, read_ndjson_line, DaemonToGui, GuiToDaemon};
use std::io::{BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tracing::{debug, info, trace, warn};

use crate::router::Event;

/// Bounded per-client outbound message queue capacity so the router thread never blocks on GUI I/O.
const CLIENT_QUEUE_CAPACITY: usize = 64;

struct ClientSlot {
    id: u64,
    tx: Sender<DaemonToGui>,
}

/// Non-blocking handle held by the router to send or broadcast `DaemonToGui` messages.
#[derive(Clone, Default)]
pub struct IpcBroadcaster {
    clients: Arc<Mutex<Vec<ClientSlot>>>,
}

impl IpcBroadcaster {
    /// Broadcast `msg` to all connected GUI clients without ever blocking.
    pub fn broadcast(&self, msg: &DaemonToGui) {
        let Ok(mut clients) = self.clients.lock() else {
            return;
        };
        let droppable = msg.is_droppable_telemetry();
        clients.retain(|slot| match slot.tx.try_send(msg.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                if droppable {
                    trace!(
                        client_id = slot.id,
                        "dropping telemetry for slow IPC client"
                    );
                    true
                } else {
                    warn!(
                        client_id = slot.id,
                        "disconnecting stalled IPC client (outbound queue full)"
                    );
                    false
                }
            }
            Err(TrySendError::Disconnected(_)) => false,
        });
    }

    /// Send `msg` to a specific GUI client without blocking.
    pub fn send_to(&self, client_id: u64, msg: DaemonToGui) {
        let Ok(mut clients) = self.clients.lock() else {
            return;
        };
        let droppable = msg.is_droppable_telemetry();
        let mut remove_idx = None;
        for (idx, slot) in clients.iter().enumerate() {
            if slot.id == client_id {
                match slot.tx.try_send(msg) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        if droppable {
                            trace!(client_id, "dropping telemetry for slow IPC client");
                        } else {
                            warn!(client_id, "disconnecting stalled IPC client");
                            remove_idx = Some(idx);
                        }
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        remove_idx = Some(idx);
                    }
                }
                break;
            }
        }
        if let Some(idx) = remove_idx {
            clients.remove(idx);
        }
    }

    fn register(&self, id: u64, tx: Sender<DaemonToGui>) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.push(ClientSlot { id, tx });
        }
    }

    fn unregister(&self, id: u64) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.retain(|c| c.id != id);
        }
    }

    fn clear(&self) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.clear();
        }
    }
}

/// Owns the Unix domain socket listener thread and unlinks the socket cleanly on `Drop`.
pub struct IpcServerGuard {
    socket_path: PathBuf,
    shutdown: Arc<AtomicBool>,
    broadcaster: IpcBroadcaster,
    accept_handle: Option<JoinHandle<()>>,
}

impl Drop for IpcServerGuard {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.accept_handle.take() {
            let _ = handle.join();
        }
        self.broadcaster.clear();
        if self.socket_path.exists() {
            if let Err(err) = std::fs::remove_file(&self.socket_path) {
                debug!(
                    path = %self.socket_path.display(),
                    error = %err,
                    "failed to unlink IPC socket on shutdown"
                );
            } else {
                info!(path = %self.socket_path.display(), "unlinked IPC socket");
            }
        }
    }
}

/// Bind the Unix domain socket IPC server, cleaning up any stale socket left by a prior crash.
pub fn start_ipc_server(
    socket_path: PathBuf,
    event_tx: Sender<Event>,
    shutdown: Arc<AtomicBool>,
) -> Result<(IpcBroadcaster, IpcServerGuard)> {
    if let Some(parent) = socket_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    // Stale socket detection: probe before unlinking so we don't clobber a live daemon.
    if socket_path.exists() {
        match UnixStream::connect(&socket_path) {
            Ok(_) => {
                return Err(DaemonError::Ipc(format!(
                    "another lkmini-daemon instance is already listening on {}",
                    socket_path.display()
                )));
            }
            Err(err)
                if err.kind() == ErrorKind::ConnectionRefused
                    || err.kind() == ErrorKind::NotFound =>
            {
                warn!(
                    path = %socket_path.display(),
                    "removing stale IPC socket from previous run"
                );
                let _ = std::fs::remove_file(&socket_path);
            }
            Err(err) => {
                return Err(DaemonError::Ipc(format!(
                    "failed probing existing socket {}: {err}",
                    socket_path.display()
                )));
            }
        }
    }

    let listener = UnixListener::bind(&socket_path).map_err(|e| {
        DaemonError::Ipc(format!(
            "failed to bind Unix socket {}: {e}",
            socket_path.display()
        ))
    })?;
    // Restrict socket to owner-only (0600), especially important when falling back to /tmp.
    std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    info!(path = %socket_path.display(), "IPC Unix socket server listening");

    let broadcaster = IpcBroadcaster::default();
    let thread_broadcaster = broadcaster.clone();
    let thread_shutdown = Arc::clone(&shutdown);
    let next_id = Arc::new(AtomicU64::new(1));

    let accept_handle = thread::Builder::new()
        .name("ipc-accept".to_string())
        .spawn(move || {
            while !thread_shutdown.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let client_id = next_id.fetch_add(1, Ordering::Relaxed);
                        spawn_client_threads(
                            client_id,
                            stream,
                            thread_broadcaster.clone(),
                            event_tx.clone(),
                            Arc::clone(&thread_shutdown),
                        );
                    }
                    Err(err) if err.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(err) => {
                        if !thread_shutdown.load(Ordering::Relaxed) {
                            warn!(error = %err, "IPC accept error");
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            }
            debug!("IPC accept thread stopped");
        })?;

    let guard = IpcServerGuard {
        socket_path,
        shutdown,
        broadcaster: broadcaster.clone(),
        accept_handle: Some(accept_handle),
    };

    Ok((broadcaster, guard))
}

fn spawn_client_threads(
    client_id: u64,
    stream: UnixStream,
    broadcaster: IpcBroadcaster,
    event_tx: Sender<Event>,
    shutdown: Arc<AtomicBool>,
) {
    if let Err(err) = stream.set_nonblocking(false) {
        warn!(client_id, error = %err, "failed to set IPC stream blocking");
        return;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let Ok(write_stream) = stream.try_clone() else {
        warn!(client_id, "failed to clone IPC stream");
        return;
    };

    let (tx, rx): (Sender<DaemonToGui>, Receiver<DaemonToGui>) =
        crossbeam_channel::bounded(CLIENT_QUEUE_CAPACITY);
    broadcaster.register(client_id, tx);
    debug!(client_id, "GUI client connected via IPC");

    // Writer thread
    let w_broadcaster = broadcaster.clone();
    let _ = thread::Builder::new()
        .name(format!("ipc-tx-{client_id}"))
        .spawn(move || {
            let mut writer = write_stream;
            while let Ok(msg) = rx.recv() {
                match encode_ndjson_line(&msg) {
                    Ok(line) => {
                        if writer.write_all(line.as_bytes()).is_err() || writer.flush().is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        warn!(client_id, error = %err, "failed to encode DaemonToGui frame");
                    }
                }
            }
            w_broadcaster.unregister(client_id);
            debug!(client_id, "IPC writer thread stopped");
        });

    // Reader thread
    let _ = thread::Builder::new()
        .name(format!("ipc-rx-{client_id}"))
        .spawn(move || {
            let mut reader = BufReader::new(stream);
            while !shutdown.load(Ordering::Relaxed) {
                match read_ndjson_line::<_, GuiToDaemon>(&mut reader) {
                    Ok(Some(command)) => {
                        trace!(client_id, ?command, "received IPC command from GUI");
                        if event_tx
                            .send(Event::IpcCommand { client_id, command })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Ok(None) => break, // clean EOF
                    Err(DaemonError::Io(ref err))
                        if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                    {
                        // Read timeout: re-check shutdown flag
                    }
                    Err(err) => {
                        debug!(client_id, error = %err, "IPC client read ended");
                        break;
                    }
                }
            }
            broadcaster.unregister(client_id);
            debug!(client_id, "GUI client disconnected");
        });
}
