use clap::Parser;
use eframe::egui;
use lkmini_core::config::default_config_path;
use lkmini_core::ipc::default_socket_path;
use lkmini_gui::app::{LkminiGuiApp, FULL_WINDOW_SIZE, HUD_WINDOW_SIZE};
use std::path::PathBuf;
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;

/// Visual editor and live HUD for `lkmini-daemon` (Novation Launchkey Mini MK3 & Launchkey MK4).
#[derive(Debug, Parser)]
#[command(name = "lkmini-gui", version, about)]
struct Cli {
    /// Path to TOML configuration file (used for Offline Mode fallback).
    #[arg(short, long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Path to `lkmini-daemon` Unix domain socket (default: $XDG_RUNTIME_DIR/lkmini-daemon.sock).
    #[arg(short, long, value_name = "PATH")]
    socket: Option<PathBuf>,

    /// Launch directly in compact live HUD mode (hides Inspector panel).
    #[arg(long)]
    hud: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("lkmini_gui=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let config_path = cli.config.unwrap_or_else(default_config_path);
    let socket_path = cli.socket.unwrap_or_else(default_socket_path);
    let initial_size = if cli.hud {
        HUD_WINDOW_SIZE
    } else {
        FULL_WINDOW_SIZE
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("lkmini-gui")
            .with_title("lkmini-gui — Novation Launchkey")
            .with_inner_size(initial_size)
            .with_min_inner_size([680.0, 300.0]),
        ..Default::default()
    };

    match eframe::run_native(
        "lkmini-gui",
        options,
        Box::new(move |cc| {
            Ok(Box::new(LkminiGuiApp::new(
                cc,
                config_path,
                socket_path,
                cli.hud,
            )))
        }),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error launching lkmini-gui: {err}");
            ExitCode::FAILURE
        }
    }
}
