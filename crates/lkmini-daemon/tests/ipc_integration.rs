use lkmini_core::config::{Color, Config, PadAction, PadBankConfig, PadEntry, VelocityMode};
use lkmini_core::error::Result;
use lkmini_core::ipc::{encode_ndjson_line, read_ndjson_line, DaemonToGui, GuiToDaemon};
use lkmini_daemon::ipc_server::start_ipc_server;
use lkmini_daemon::midi::MidiSink;
use lkmini_daemon::osc::OscSink;
use lkmini_daemon::router::{Event, Router};
use rosc::OscMessage;
use std::io::{BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Default)]
struct DummyMidi;
impl MidiSink for DummyMidi {
    fn send_hardware(&mut self, _msg: &[u8]) -> Result<()> {
        Ok(())
    }
    fn send_virtual(&mut self, _msg: &[u8]) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct DummyOsc;
impl OscSink for DummyOsc {
    fn send_osc(&mut self, _msg: OscMessage) -> Result<()> {
        Ok(())
    }
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "lkmini-ipc-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn test_config() -> Config {
    let toml = r#"
default_profile = "main"

[profiles.main]
default_bank = "bank_a"

[[profiles.main.banks]]
name = "bank_a"

[[profiles.main.banks.pads]]
pad = 0
label = "Kick"
type = "note"
channel = 10
note = 36
color_idle = 5
color_active = 21

[[profiles.main.banks]]
name = "bank_b"

[[profiles.main.banks.pads]]
pad = 0
label = "Snare"
type = "note"
channel = 10
note = 38
color_idle = 9
color_active = 21
"#;
    Config::parse_str(toml, Path::new("ipc_test.toml")).expect("valid test config")
}

fn send_cmd(stream: &mut UnixStream, cmd: &GuiToDaemon) {
    let line = encode_ndjson_line(cmd).expect("encode command");
    stream.write_all(line.as_bytes()).expect("write command");
    stream.flush().expect("flush command");
}

#[test]
fn ipc_full_state_select_bank_apply_config_and_stale_socket_cleanup() {
    let dir = unique_temp_dir("roundtrip");
    let sock_path = dir.join("lkmini-daemon.sock");
    let config_path = dir.join("config.toml");

    // 1. Create a stale Unix socket file (bind and immediately drop listener without unlinking)
    {
        let _stale = UnixListener::bind(&sock_path).expect("bind stale socket");
    }
    assert!(sock_path.exists(), "stale socket should exist on disk");

    // 2. Starting IPC server must detect ConnectionRefused, unlink stale socket, and bind cleanly
    let (event_tx, event_rx) = crossbeam_channel::unbounded::<Event>();
    let shutdown = Arc::new(AtomicBool::new(false));
    let (broadcaster, server_guard) =
        start_ipc_server(sock_path.clone(), event_tx.clone(), Arc::clone(&shutdown))
            .expect("IPC server should clean up stale socket and bind");

    let mode = std::fs::metadata(&sock_path)
        .expect("socket metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "IPC socket must be owner-only (0600)");

    let mut router = Router::new(test_config(), "main")
        .expect("router")
        .with_ipc(Some(broadcaster), Some(config_path.clone()));

    let router_thread = thread::spawn(move || {
        let mut midi = DummyMidi;
        let mut osc = DummyOsc;
        router.run(&event_rx, &mut midi, &mut osc);
    });

    // 3. Connect client UnixStream and verify RequestFullState -> FullState
    let mut client = UnixStream::connect(&sock_path).expect("connect client");
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .expect("set read timeout");
    let mut reader = BufReader::new(client.try_clone().expect("clone client"));

    send_cmd(&mut client, &GuiToDaemon::RequestFullState);
    let msg: DaemonToGui = read_ndjson_line(&mut reader)
        .expect("read FullState")
        .expect("some FullState");
    match msg {
        DaemonToGui::FullState {
            active_profile,
            active_bank,
            ..
        } => {
            assert_eq!(active_profile, "main");
            assert_eq!(active_bank, "bank_a");
        }
        other => panic!("expected FullState, got {other:?}"),
    }

    // 4. SelectBank("bank_b") -> should receive ModeChanged (and updated FullState)
    send_cmd(&mut client, &GuiToDaemon::SelectBank("bank_b".to_string()));
    let mut saw_mode_changed = false;
    let mut saw_full_state_bank_b = false;
    for _ in 0..8 {
        let msg: DaemonToGui = read_ndjson_line(&mut reader)
            .expect("read after SelectBank")
            .expect("some msg");
        match msg {
            DaemonToGui::ModeChanged { active_bank, .. } if active_bank == "bank_b" => {
                saw_mode_changed = true;
            }
            DaemonToGui::FullState { active_bank, .. } if active_bank == "bank_b" => {
                saw_full_state_bank_b = true;
                break;
            }
            _ => {}
        }
    }
    assert!(saw_mode_changed, "expected ModeChanged for bank_b");
    assert!(saw_full_state_bank_b, "expected FullState for bank_b");

    // 5. ApplyConfig (invalid config) -> ConfigApplied { ok: false, error: Some(_) }
    let mut bad_cfg = test_config();
    bad_cfg.profiles.clear();
    send_cmd(
        &mut client,
        &GuiToDaemon::ApplyConfig {
            config: Box::new(bad_cfg),
            persist: false,
        },
    );
    let resp: DaemonToGui = read_ndjson_line(&mut reader)
        .expect("read invalid ConfigApplied")
        .expect("some msg");
    match resp {
        DaemonToGui::ConfigApplied { ok, error } => {
            assert!(!ok);
            assert!(error.is_some());
        }
        other => panic!("expected ConfigApplied(false), got {other:?}"),
    }

    // 6. ApplyConfig (valid config with persist = true) -> hot-swaps router + persists TOML atomically
    let mut updated = test_config();
    updated
        .profiles
        .get_mut("main")
        .unwrap()
        .banks
        .push(PadBankConfig {
            name: "bank_c".to_string(),
            pads: vec![PadEntry {
                pad: 1,
                label: Some("HiHat".to_string()),
                action: PadAction::Note {
                    channel: 10,
                    note: 42,
                    velocity_mode: VelocityMode::Passthrough,
                    fixed_velocity: 100,
                    color_idle: Color::Palette(37),
                    color_active: Color::Palette(3),
                },
            }],
        });
    send_cmd(
        &mut client,
        &GuiToDaemon::ApplyConfig {
            config: Box::new(updated),
            persist: true,
        },
    );

    let mut saw_applied_ok = false;
    let mut saw_new_bank_in_full_state = false;
    for _ in 0..8 {
        let msg: DaemonToGui = read_ndjson_line(&mut reader)
            .expect("read valid ApplyConfig")
            .expect("some msg");
        match msg {
            DaemonToGui::ConfigApplied { ok, error } => {
                assert!(ok, "unexpected error: {error:?}");
                saw_applied_ok = true;
            }
            DaemonToGui::FullState { config, .. } => {
                assert!(config.profiles["main"].find_bank_index("bank_c").is_some());
                saw_new_bank_in_full_state = true;
                break;
            }
            _ => {}
        }
    }
    assert!(saw_applied_ok);
    assert!(saw_new_bank_in_full_state);
    assert!(config_path.exists(), "persisted config.toml should exist");
    let reloaded = Config::load(&config_path).expect("reload persisted config");
    assert!(reloaded.profiles["main"]
        .find_bank_index("bank_c")
        .is_some());

    // 7. Clean shutdown unlinks the socket
    shutdown.store(true, Ordering::SeqCst);
    let _ = event_tx.send(Event::Shutdown);
    router_thread.join().expect("router join");
    drop(client);
    drop(reader);
    drop(server_guard);

    assert!(
        !sock_path.exists(),
        "IPC socket should be unlinked cleanly on server drop"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
