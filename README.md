# lkmini-daemon

A standalone Linux MIDI/OSC daemon written in Rust for the **Novation Launchkey Mini MK3**, designed for DAW-agnostic control of REAPER, Renoise, and other Linux audio software via ALSA virtual MIDI ports and bidirectional UDP OSC.

## Overview

The Launchkey Mini MK3 exposes two USB MIDI ports on Linux:

1. **Port 1 (`Launchkey Mini MK3 MIDI`)**: keyboard, pitch/mod touch strips, sustain pedal, and hardware arpeggiator. `lkmini-daemon` **never touches Port 1**, leaving it directly available to your DAW or synths with zero added latency.
2. **Port 2 (`Launchkey Mini MK3 DAW`)**: DAW-mode pads, rotary pots, transport/navigation buttons, and RGB LED feedback. `lkmini-daemon` binds exclusively to Port 2, translates controls according to a declarative TOML configuration, and drives RGB pad/button LEDs from local state and DAW feedback.

```mermaid
flowchart LR
    HW1["Launchkey Mini MK3 Port 1 (MIDI)"] --> DAW["DAW / Synth (REAPER, Renoise, etc.)"]
    HW2["Launchkey Mini MK3 Port 2 (DAW)"] <--> Daemon["lkmini-daemon"]
    Daemon --> VOut["ALSA Virtual Out (lkmini-daemon Out)"]
    VOut --> DAW
    DAW --> VIn["ALSA Virtual In (lkmini-daemon Clock/In)"]
    VIn --> Daemon
    Daemon <--> OSC["Bidirectional UDP OSC (Control + Feedback)"]
    OSC <--> DAW
```

### Features

- **Low-latency, predictable runtime**: Dedicated OS threads + `crossbeam-channel` with no async runtime; exits DAW mode cleanly (`[9F 0C 00]`) on `SIGINT`, `SIGTERM`, and connection drop.
- **Persistent ALSA virtual ports**: Exposes `lkmini-daemon Out` (translated notes, chords, keyswitches, CCs) and `lkmini-daemon Clock/In` (forwards MIDI beat clock `0xF8`/`0xFA`/`0xFB`/`0xFC` to Port 2 for tempo-synced flashing LEDs and accepts optional MIDI LED/CC feedback).
- **Hotplug recovery**: Automatically detects USB disconnect/reconnect, releases held notes on unplug, re-initializes DAW Session mode, and replays the cached LED state via `LedCache`.
- **Declarative TOML profiles & unlimited banks**: Map pads to MIDI notes (passthrough or fixed velocity), chords, momentary/toggle CCs, momentary/toggle OSC messages, or bank/profile switches; map rotary pots per hardware pot mode (`device`, `volume`, `pan`, `send_a`, `send_b`) and/or active pad bank.
- **Soft-takeover engine**: Per-pot, per-bank `pickup`, `pass_through`, and `scale` modes that decouple cleanly on bank switches and incoming DAW OSC updates.
- **Built-in hardware diagnostics**: `--list-ports` and `--dump-daw` for verifying ALSA port names and firmware button CCs against physical hardware.

## Installation

### Prerequisites

- Linux with ALSA development headers (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora, `alsa-lib` on Arch) and `pkg-config`.
- Rust toolchain (2021 edition, `rustc` and `cargo`).

On Debian/Ubuntu:

```bash
sudo apt install libasound2-dev pkg-config
```

### Build and Install

Clone the repository and install the headless daemon and/or desktop GUI to `~/.cargo/bin/`:

```bash
cargo install --path crates/lkmini-daemon
cargo install --path crates/lkmini-gui
```

Or build the entire workspace locally without installing:

```bash
cargo build --workspace --release
# Binaries are at ./target/release/lkmini-daemon and ./target/release/lkmini-gui
```

## Quick Start

1. **Create a configuration file** from one of the included examples:

```bash
mkdir -p ~/.config/lkmini-daemon
cp examples/reaper.toml ~/.config/lkmini-daemon/config.toml
# Or for Renoise:
# cp examples/renoise.toml ~/.config/lkmini-daemon/config.toml
```

2. **Inspect available ALSA MIDI ports**:

```bash
lkmini-daemon --list-ports
```

You should see both Launchkey ports listed (for example `Launchkey Mini MK3 MIDI Port` and `Launchkey Mini MK3 DAW Port`). By default, `lkmini-daemon` selects Port 2 by matching `"Launchkey Mini MK3"` + `"DAW"` (falling back to the second matching port if `"DAW"` is absent from the ALSA name).

3. **Run the daemon** (and optionally launch the visual editor / live HUD):

```bash
lkmini-daemon
# In another terminal (or offline without the daemon):
lkmini-gui
# Compact live HUD mode:
lkmini-gui --hud
```

Press `Ctrl+C` to stop the daemon cleanly and exit DAW mode.

## CLI Reference

### `lkmini-daemon`

| Flag | Description |
| --- | --- |
| `-c, --config <PATH>` | Path to TOML config file (default: `$XDG_CONFIG_HOME/lkmini-daemon/config.toml` or `~/.config/lkmini-daemon/config.toml`). |
| `-p, --profile <NAME>` | Activate a specific profile from the config (overrides `default_profile`). |
| `--port <MATCH>` | Override the Port 2 ALSA port substring match. |
| `--socket <PATH>` | Path to Unix domain socket for `lkmini-gui` IPC (default: `$XDG_RUNTIME_DIR/lkmini-daemon.sock`). |
| `--no-ipc` | Disable the Unix domain socket IPC server. |
| `--list-ports` | Print all ALSA MIDI input and output port names and exit. |
| `--dump-daw` | Enter DAW mode on Port 2, print every raw hex message and its decoded representation to stdout, and exit DAW mode cleanly on `Ctrl+C`. |
| `-v, --verbose` | Enable debug logging (overridden if `RUST_LOG` is set). |

### `lkmini-gui`

| Flag | Description |
| --- | --- |
| `-c, --config <PATH>` | Path to TOML config file (used for Offline Mode direct editing/saving when the daemon is not running). |
| `-s, --socket <PATH>` | Path to `lkmini-daemon` Unix domain socket. |
| `--hud` | Launch directly in compact live HUD mode (hides the Inspector panel). |

> [!TIP]
> Use `lkmini-daemon --dump-daw` to verify control button channels and CC numbers on your hardware. If a firmware revision differs from the defaults, add an entry under `[midi.button_overrides.<button>]` in `config.toml` without recompiling.

## DAW Setup

### REAPER (7.x)

The [examples/reaper.toml](examples/reaper.toml) config targets REAPER's built-in `Default.ReaperOSC` pattern and includes a 16-pad GM drum bank (`drums`), a C-minor chord and articulation keyswitch bank (`keys_keyswitches`), an OSC mixer bank (`mixer`), and pot banks for `device` (FX params), `volume`, `pan`, `send_a`, and `send_b`.

Start `lkmini-daemon` **before** opening REAPER (or click **Reset all MIDI devices** in REAPER after starting it) so REAPER discovers the virtual ALSA ports.

1. **OSC**: Open **Options -> Preferences -> Control/OSC/web -> Add**, set **Control surface mode** to **OSC (Open Sound Control)**:
   - **Pattern config**: `Default`
   - **Mode**: `Configure device IP+local port`
   - Check **Receive on port**: `8000` (matches `osc.target_addr` in `config.toml`)
   - Check **Send to port**: `9000` (matches `osc.listen_addr` in `config.toml`)
   - **Device IP**: `127.0.0.1`
   - Optional: Check **Allow binding messages to REAPER actions and FX learn** if you want to bind OSC controls via REAPER's **Param -> Learn**.
2. **MIDI Inputs**: Open **Options -> Preferences -> Audio -> MIDI Inputs**:
   - Right-click `Launchkey Mini MK3 MIDI` (Port 1) and enable input (for keyboard, pitch/mod, arp, and Custom-mode knobs).
   - Right-click `lkmini-daemon Out` and enable input (for pad drums, chords, keyswitches, and daemon-emitted MIDI CCs). Also enable control messages if you map CCs to REAPER actions.
   - Leave `Launchkey Mini MK3 DAW` (Port 2) **disabled** in REAPER so `lkmini-daemon` owns it exclusively.
3. **MIDI Outputs** (optional, for tempo-synced flashing LEDs): Open **Options -> Preferences -> Audio -> MIDI Outputs**:
   - Right-click `lkmini-daemon Clock/In` and enable output + **Send clock to this device**.

> [!TIP]
> **Using Synth Plugin MIDI Learn (e.g., Vital, Surge, Diva) While the Daemon Is Running**
>
> When `lkmini-daemon` enters DAW mode, the Launchkey Mini MK3 switches its 8 rotary pots into `Device` mode (Port 2), which [examples/reaper.toml](examples/reaper.toml) routes to **REAPER OSC** (`/fxparam/1..8/value`) rather than track MIDI CCs. A synth plugin's built-in **Learn MIDI Assignment** (such as Vital's right-click MIDI Learn) only listens to MIDI CCs on the track input, so it will not see DAW-mode OSC knobs.
>
> You have three ways to control plugins:
> 1. **Switch the hardware pots to Custom mode (`Shift` + `Custom` pot pad)**: The 8 knobs immediately transmit MIDI CCs (default CC 21–28 on Ch 1) directly on Port 1 (`Launchkey Mini MK3 MIDI`) into Vital's MIDI Learn, while all DAW pads, transport buttons, and LEDs stay active on Port 2. (You can also set `default_pot_mode = "custom"` in your profile if you prefer Custom pots on startup.)
> 2. **Map a daemon pot bank to MIDI CCs (`type = "cc"`)**: Route knobs through `lkmini-daemon Out` with soft takeover enabled, and set the plugin track's MIDI input to **All MIDI Inputs** (or `lkmini-daemon Out`).
> 3. **Use REAPER's own FX Learn**: In REAPER's plugin wrapper, click **Param -> FX parameter list -> Learn...** (with **Allow binding messages to REAPER actions and FX learn** enabled in REAPER's OSC settings) to bind DAW-mode OSC knobs directly.

### Renoise

The [examples/renoise.toml](examples/renoise.toml) config targets Renoise's `GlobalOscActions.lua` and includes a low-latency sample-slice MIDI pad bank (`slices`), a pattern/track OSC control bank (`pattern_control`), MIDI CC macro pots (`device`), and OSC mixer pots (`volume`, `pan`).

1. **OSC**: Open **Edit -> Preferences -> OSC**:
   - Check **Enable Server**
   - Protocol: `UDP`, Port: `8000` (matches `osc.target_addr`)
2. **MIDI**: Open **Edit -> Preferences -> MIDI**:
   - Select `Launchkey Mini MK3 MIDI` (Port 1) as Master Keyboard.
   - Add `lkmini-daemon Out` as an additional MIDI input for low-latency pad triggering and MIDI-mapped macros.
   - Optional: Enable MIDI clock output to `lkmini-daemon Clock/In`.

## Configuration Reference

### Pad Indexing

In Session layout, the 16 pads are indexed `0..=15`:

- **Top row**: `0..=7` (hardware notes `96..=103` / `0x60..=0x67`)
- **Bottom row**: `8..=15` (hardware notes `112..=119` / `0x70..=0x77`)

### Pad Action Types

Each `[[profiles.<name>.banks.pads]]` entry sets `pad = 0..15` and `type`:

| `type` | Key Fields | Description |
| --- | --- | --- |
| `note` | `channel`, `note`, `velocity_mode` (`passthrough` \| `fixed`), `fixed_velocity`, `color_idle`, `color_active` | Sends Note On/Off to `lkmini-daemon Out`. |
| `chord` | `channel`, `notes` (array), `velocity_mode`, `fixed_velocity`, `color_idle`, `color_active` | Sends simultaneous Note On/Off messages to `lkmini-daemon Out`. |
| `cc` | `channel`, `cc`, `mode` (`momentary` \| `toggle`), `on_value`, `off_value`, `color_idle`, `color_active`, `led_mode_active` | Sends MIDI CC to `lkmini-daemon Out`. |
| `osc` | `address`, `args`, `off_args`, `mode` (`momentary` \| `toggle`), `feedback_address`, `color_idle`, `color_active`, `led_mode_active` | Sends UDP OSC; updates state and LED on matching `feedback_address`. |
| `bank_select` | `target_bank`, `color_idle`, `color_active` | Switches to `target_bank` in the current profile. |
| `next_bank` / `prev_bank` | `color_idle`, `color_active` | Cycles through pad banks in the current profile. |
| `profile_select` | `target_profile`, `color_idle`, `color_active` | Switches to another configured profile at runtime. |

### Pot Banks and Soft Takeover

Define pot banks with `[[profiles.<name>.pot_banks]]`, optionally scoped by `pot_mode` (`device`, `volume`, `pan`, `send_a`, `send_b`, `custom`) and/or `pad_bank` (bank name). When both are present, resolution prefers an exact `(pot_mode, pad_bank)` match, then `pot_mode`-only, then `pad_bank`-only, then wildcard.

Each `[[profiles.<name>.pot_banks.pots]]` sets `pot = 0..7` and `type`:

- `cc`: `channel` (`1..=16`), `cc` (`0..=127`), optional `min`/`max` (`0..=127`).
- `osc`: `address`, optional `min`/`max` (`f32`, default `0.0..1.0`), optional `feedback_address`.

Configure soft takeover globally under `[takeover]` or override per pot bank via `takeover = "..."`:

- `pickup` (default): suppresses output until the physical knob reaches or crosses the target value.
- `scale`: smoothly interpolates toward the endpoints (`0.0`/`1.0`) without sudden jumps until caught.
- `pass_through`: emits hardware values immediately.

### Control Buttons and Overrides

Bind buttons under `[profiles.<name>.buttons.<button>]` using `type` = `osc`, `cc`, `next_bank`, `prev_bank`, `bank_select`, `next_profile`, `prev_profile`, or `profile_select`.

| Button Name | Default Channel (1-indexed) | Default CC |
| --- | --- | --- |
| `play` | `16` | `115` |
| `record` | `16` | `117` |
| `capture_midi` | `16` | `116` |
| `scene_launch` | `1` | `104` |
| `stop_solo_mute` | `1` | `105` |
| `track_left` | `16` | `103` |
| `track_right` | `16` | `102` |
| `shift_scene_up` | `16` | `104` |
| `shift_scene_down` | `16` | `105` |
| `shift` | `16` | `108` |

To override a button address in `config.toml`:

```toml
[midi.button_overrides.play]
channel = 16
cc = 115
```

### Colors and LED Modes

`color_idle` and `color_active` accept either a Launchkey palette integer (`0..=127`) or a named color (`off`, `dim_white`, `white`, `red`, `dim_red`, `orange`, `amber`, `yellow`, `lime`, `green`, `dim_green`, `mint`, `cyan`, `sky`, `blue`, `dim_blue`, `purple`, `violet`, `magenta`, `pink`).

`led_mode_active` accepts `solid` (default, Ch 1), `flashing` (Ch 2, tempo-synced when MIDI clock is sent to `lkmini-daemon Clock/In`), or `pulsing` (Ch 3).

## Running as a systemd User Service

An example user service unit is provided at [contrib/lkmini-daemon.service](contrib/lkmini-daemon.service).

```bash
mkdir -p ~/.config/systemd/user
cp contrib/lkmini-daemon.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now lkmini-daemon.service
```

Check service status and logs:

```bash
systemctl --user status lkmini-daemon.service
journalctl --user -u lkmini-daemon.service -f
```

> [!NOTE]
> The unit file assumes the binary is installed at `~/.cargo/bin/lkmini-daemon` (via `cargo install --path .`) and the config lives at `~/.config/lkmini-daemon/config.toml`. Adjust `ExecStart` if you installed elsewhere.

## Development and Testing

Run the workspace tests, formatter, and linter:

```bash
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```
