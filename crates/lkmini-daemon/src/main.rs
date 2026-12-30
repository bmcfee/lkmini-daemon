use clap::Parser;
use crossbeam_channel::Sender;
use lkmini_core::config::{default_config_path, Config, MidiConfig};
use lkmini_core::device::{DeviceModel, DeviceModelSetting, UNIVERSAL_DEVICE_INQUIRY};
use lkmini_core::error::Result;
use lkmini_core::ipc::default_socket_path;
use lkmini_core::protocol::{
    decode_daw_message_for_model, encode_pad_layout_for_model, DawMessage, PadLayout,
    DAW_MODE_ENTER,
};
use lkmini_daemon::ipc_server::start_ipc_server;
use lkmini_daemon::midi::{list_ports, start_midi_subsystem, try_connect_hardware};
use lkmini_daemon::osc::{start_osc_bridge, NoopOscSink, OscSink};
use lkmini_daemon::router::{Event, Router};
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

/// Standalone headless Linux MIDI/OSC daemon for Novation Launchkey MK3 & MK4.
#[derive(Debug, Parser)]
#[command(name = "lkmini-daemon", version, about)]
struct Cli {
    /// Path to TOML configuration file (default: ~/.config/lkmini-daemon/config.toml).
    #[arg(short, long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Profile name to activate at startup (overrides config `default_profile`).
    #[arg(short, long, value_name = "NAME")]
    profile: Option<String>,

    /// Override hardware Port 2 ALSA port substring match.
    #[arg(long, value_name = "MATCH")]
    port: Option<String>,

    /// Path to Unix domain socket for `lkmini-gui` IPC (default: $XDG_RUNTIME_DIR/lkmini-daemon.sock).
    #[arg(long, value_name = "PATH")]
    socket: Option<PathBuf>,

    /// Disable the Unix domain socket IPC server.
    #[arg(long)]
    no_ipc: bool,

    /// Print all ALSA MIDI input/output port names and exit.
    #[arg(long)]
    list_ports: bool,

    /// Enter DAW mode on Port 2, print every raw hex + decoded message to stdout,
    /// and exit cleanly on Ctrl+C leaving DAW mode off.
    #[arg(long)]
    dump_daw: bool,

    /// Enable debug logging (overridden by `RUST_LOG` if set).
    #[arg(short, long)]
    verbose: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_tracing(cli.verbose);

    if let Err(err) = run(cli) {
        error!(error = %err, "fatal error");
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn init_tracing(verbose: bool) {
    let default_level = if verbose { "debug" } else { "info" };
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("lkmini_daemon={default_level},warn")));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

fn run(cli: Cli) -> Result<()> {
    if cli.list_ports {
        return cmd_list_ports();
    }

    if cli.dump_daw {
        return cmd_dump_daw(&cli);
    }

    let (config_path, config) = if let Some(path) = cli.config {
        info!(path = %path.display(), "loading configuration");
        let cfg = Config::load(&path)?;
        (path, cfg)
    } else {
        let path = default_config_path();
        let (cfg, created) = Config::load_or_init_default(&path)?;
        if created {
            info!(
                path = %path.display(),
                "created starter configuration with REAPER and Renoise profiles"
            );
        } else {
            info!(path = %path.display(), "loading configuration");
        }
        (path, cfg)
    };
    let initial_profile = config.resolve_initial_profile(cli.profile.as_deref())?;
    info!(profile = %initial_profile, "selected profile");

    let (event_tx, event_rx) = crossbeam_channel::unbounded::<Event>();
    let shutdown = Arc::new(AtomicBool::new(false));
    let _signal_guard = spawn_signal_handler(event_tx.clone(), Arc::clone(&shutdown))?;

    let (ipc_broadcaster, _ipc_guard) = if cli.no_ipc {
        info!("IPC Unix socket server disabled (--no-ipc)");
        (None, None)
    } else {
        let sock_path = cli.socket.unwrap_or_else(default_socket_path);
        let (broadcaster, guard) =
            start_ipc_server(sock_path, event_tx.clone(), Arc::clone(&shutdown))?;
        (Some(broadcaster), Some(guard))
    };

    let (mut midi_sink, _midi_guard) =
        start_midi_subsystem(&config.midi, cli.port, event_tx.clone())?;

    let (mut osc_sink, _osc_guard): (Box<dyn OscSink>, Option<_>) = if config.osc.enabled {
        let (sender, guard) =
            start_osc_bridge(&config.osc, event_tx.clone(), Arc::clone(&shutdown))?;
        info!(
            listen = %config.osc.listen_addr,
            target = %config.osc.target_addr,
            "OSC UDP bridge ready"
        );
        (Box::new(sender), Some(guard))
    } else {
        info!("OSC bridge disabled by configuration");
        (Box::new(NoopOscSink), None)
    };

    let mut router =
        Router::new(config, &initial_profile)?.with_ipc(ipc_broadcaster, Some(config_path));
    info!("lkmini-daemon running (press Ctrl+C to exit)");
    router.run(&event_rx, &mut midi_sink, osc_sink.as_mut());

    midi_sink.exit_daw_mode();
    shutdown.store(true, Ordering::SeqCst);
    info!("lkmini-daemon exited cleanly");
    Ok(())
}

fn cmd_list_ports() -> Result<()> {
    let (inputs, outputs) = list_ports()?;
    println!("ALSA MIDI Inputs ({}):", inputs.len());
    for (idx, name) in inputs.iter().enumerate() {
        println!("  [{idx}] {name}");
    }
    println!();
    println!("ALSA MIDI Outputs ({}):", outputs.len());
    for (idx, name) in outputs.iter().enumerate() {
        println!("  [{idx}] {name}");
    }
    Ok(())
}

fn cmd_dump_daw(cli: &Cli) -> Result<()> {
    let config_opt = if let Some(path) = &cli.config {
        Some(Config::load(path)?)
    } else {
        let def_path = default_config_path();
        if def_path.exists() {
            Some(Config::load(&def_path)?)
        } else {
            None
        }
    };
    let midi_cfg = config_opt
        .as_ref()
        .map_or_else(MidiConfig::default, |c| c.midi.clone());

    let (event_tx, event_rx) = crossbeam_channel::unbounded::<Event>();
    let shutdown = Arc::new(AtomicBool::new(false));
    let _signal_guard = spawn_signal_handler(event_tx.clone(), Arc::clone(&shutdown))?;

    let effective_override = cli
        .port
        .as_deref()
        .or(midi_cfg.hardware_port_override.as_deref());
    let (_in_conn, mut hw_out, in_name) =
        try_connect_hardware(&midi_cfg, effective_override, event_tx)?;

    let mut model = midi_cfg
        .device_model
        .explicit_model()
        .or_else(|| DeviceModel::from_port_name(&in_name))
        .unwrap_or(DeviceModel::MiniMk3);
    let mut button_map = config_opt.as_ref().map_or_else(
        || lkmini_core::protocol::ButtonMap::for_model(model),
        |c| c.build_button_map_for_model(model),
    );

    println!("Connected to Port 2 ({model}):");
    println!("  IN : {in_name}");
    println!("  OUT: {}", hw_out.port_name());
    println!("Entering DAW mode (Session layout). Press Ctrl+C to exit cleanly.");

    hw_out.send(&DAW_MODE_ENTER)?;
    if midi_cfg.device_model == DeviceModelSetting::Auto {
        hw_out.send(&UNIVERSAL_DEVICE_INQUIRY)?;
    }
    hw_out.send(&encode_pad_layout_for_model(model, PadLayout::Session))?;

    while let Ok(event) = event_rx.recv() {
        match event {
            Event::HardwareMidi(bytes) => {
                let hex = bytes
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let decoded = decode_daw_message_for_model(model, &bytes, &button_map);
                if let DawMessage::DeviceInquiryReply(detected) = decoded {
                    if midi_cfg.device_model == DeviceModelSetting::Auto && detected != model {
                        model = detected;
                        button_map = config_opt.as_ref().map_or_else(
                            || lkmini_core::protocol::ButtonMap::for_model(model),
                            |c| c.build_button_map_for_model(model),
                        );
                        hw_out.send(&encode_pad_layout_for_model(model, PadLayout::Session))?;
                        println!("Detected hardware model: {model}");
                    }
                }
                println!("[{hex:<11}]  {decoded}");
                let _ = std::io::stdout().flush();
            }
            Event::Shutdown => break,
            _ => {}
        }
    }

    hw_out.exit_daw_mode();
    println!("Exited DAW mode cleanly.");
    Ok(())
}

struct SignalGuard {
    handle: signal_hook::iterator::Handle,
    thread: Option<JoinHandle<()>>,
}

impl Drop for SignalGuard {
    fn drop(&mut self) {
        self.handle.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn spawn_signal_handler(event_tx: Sender<Event>, shutdown: Arc<AtomicBool>) -> Result<SignalGuard> {
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    let handle = signals.handle();
    let thread = thread::Builder::new()
        .name("signal-handler".to_string())
        .spawn(move || {
            if let Some(sig) = signals.forever().next() {
                info!(signal = sig, "received termination signal");
                shutdown.store(true, Ordering::SeqCst);
                let _ = event_tx.send(Event::Shutdown);
            }
        })?;
    Ok(SignalGuard {
        handle,
        thread: Some(thread),
    })
}
