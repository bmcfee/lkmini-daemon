# lkmini-daemon

A standalone Linux MIDI/OSC daemon and visual desktop editor written in Rust for the **Novation Launchkey MK3** (Mini, 25/37, 49/61, 88) and **Launchkey MK4** (Mini 25/37, 25/37, 49/61/88) family, designed for DAW-agnostic control of REAPER, Renoise, and other Linux audio software via ALSA virtual MIDI ports and bidirectional UDP OSC.

## Overview

Launchkey MK3 and MK4 devices expose two USB MIDI ports on Linux:

1. **Port 1 (`Launchkey ... MIDI`)**: keyboard, pitch/mod wheels or strips, sustain pedal, hardware arpeggiator, and Custom-mode controls. `lkmini-daemon` **never touches Port 1**, leaving it directly available to your DAW or synths with zero added latency.
2. **Port 2 (`Launchkey ... DAW`)**: DAW-mode pads (Session and Drum layouts + aftertouch), rotary pots/encoders, faders (49/61/88), transport/navigation buttons, RGB/monochrome LEDs, MK3 2×16 LCD, and MK4 OLED display feedback. `lkmini-daemon` binds exclusively to Port 2, translates controls according to your TOML configuration, and drives LEDs and displays from local state and DAW feedback.

```mermaid
flowchart LR
    HW1["Launchkey Port 1 (MIDI)"] --> DAW["DAW / Synth (REAPER, Renoise, etc.)"]
    HW2["Launchkey Port 2 (DAW)"] <--> Daemon["lkmini-daemon"]
    Daemon --> VOut["ALSA Virtual Out (lkmini-daemon Out)"]
    VOut --> DAW
    DAW --> VIn["ALSA Virtual In (lkmini-daemon Clock/In)"]
    VIn --> Daemon
    Daemon <--> OSC["Bidirectional UDP OSC (Control + Feedback)"]
    OSC <--> DAW
    Daemon <--> GUI["lkmini-gui (Unix Socket IPC)"]
```

### Supported Hardware

| Model | Detection | Controls |
| --- | --- | --- |
| **Launchkey Mini MK3** | Port name / Device Inquiry (`0x02`) | 16 RGB pads, 8 pots (`0xBF` modes), 10 control buttons |
| **Launchkey MK3 (25 / 37)** | Port name / Device Inquiry (`0x34`/`0x35`) | 16 RGB pads, 8 pots, 2×16 LCD (`02 0F` SysEx), full MK3 transport, workflow, and `device_select`/`device_lock`/`pad_up`/`pad_down` buttons |
| **Launchkey MK3 (49 / 61)** | Port name / Device Inquiry (`0x36`/`0x37`) | Same as MK3 25/37 plus 9 faders (`CC 53..=61`) and 9 fader buttons (`CC 37..=45`) |
| **Launchkey MK3 (88)** | Port name / Device Inquiry (`0x40`) | Same as MK3 49/61 with `02 12` 2×16 LCD SysEx header |
| **Launchkey Mini MK4 (25 / 37)** | Port name / Device Inquiry (`0x41`/`0x42`) | 16 RGB pads, 8 endless encoders (`0xB6` modes), OLED display, MK4 Mini nav/transport buttons |
| **Launchkey MK4 (25 / 37)** | Port name / Device Inquiry (`0x43`/`0x44`) | 16 RGB pads, 8 endless encoders, OLED display, full MK4 transport & workflow button cluster |
| **Launchkey MK4 (49 / 61 / 88)** | Port name / Device Inquiry (`0x45`–`0x47`) | Same as MK4 25/37 plus 9 faders (`CC 5..=13`) and 9 RGB fader buttons (`CC 37..=45`) |

### Features

- **Zero-config first run & auto-detection**: On first start, `lkmini-daemon` automatically creates `~/.config/lkmini-daemon/config.toml` pre-populated with **REAPER** and **Renoise** profiles, and auto-detects all MK3 and MK4 SKUs via ALSA port names and MIDI Universal Device Inquiry (`F0 7E 7F 06 01 F7`) — overrideable via `midi.device_model`.
- **Interactive GUI & live HUD (`lkmini-gui`)**: Model-aware hardware mockups (Mini MK3, MK3 25/37, MK3 49/61/88, Mini MK4, MK4 25/37, MK4 49/61/88 with 9-fader mixer strips and live LCD/OLED preview), live telemetry, click-to-edit assignments, 128-color Novation palette picker + 24-bit `#RRGGBB` sRGB color picker with live hardware preview, Session/Drum pad layout switcher, compact `--hud` mode, and offline editing.
- **Hardware displays & feedback**: Drives both MK3 2×16 character LCDs (`02 0F` / `02 12` SysEx lines & `07h`/`08h` parameter popups) and MK4 OLEDs (`0x20` stationary + per-control popups), syncs DAW OSC/CC feedback directly back to MK4 endless encoders, and supports MK4 relative `Transport` encoders (`CC 85..=92`).
- **DAW Drum pad layout & pad aftertouch**: Switchable `Session` vs. `Drum` pad layout (`default_pad_layout`, `Ch 10` notes `36..=51`, MK4 `[0xB6, 0x54, 0x01]` Drum DAW enable) plus configurable Polyphonic Aftertouch (`0xA0`) and Channel Pressure (`0xD0`) forwarding via `midi.forward_aftertouch`.
- **Low-latency, predictable runtime**: Dedicated OS threads + `crossbeam-channel` with no async runtime; cleanly cancels MK3/MK4 display targets, restores MK4 Drum state, and exits DAW mode (`[9F 0C 00]`) on `SIGINT`, `SIGTERM`, and connection drop.
- **Persistent ALSA virtual ports**: Exposes `lkmini-daemon Out` (translated notes, chords, keyswitches, CCs, aftertouch) and `lkmini-daemon Clock/In` (forwards MIDI beat clock `0xF8`/`0xFA`/`0xFB`/`0xFC` to Port 2 for tempo-synced flashing LEDs and accepts optional MIDI LED/CC feedback).
- **Hotplug recovery**: Automatically detects USB disconnect/reconnect, releases held notes on unplug, re-initializes DAW mode, and replays cached LED & display state.
- **Soft-takeover engine**: Per-pot and per-fader `pickup`, `pass_through`, and `scale` modes that decouple cleanly on bank switches and incoming DAW OSC updates.

## Installation

### Option 1: Debian / Ubuntu `.deb` Package (Recommended)

Download the latest `.deb` for your architecture (`amd64` or `arm64`) from [GitHub Releases](https://github.com/bmcfee/lkmini-daemon/releases), then install and start the user service:

```bash
sudo apt install ./lkmini-daemon_*_amd64.deb
systemctl --user enable --now lkmini-daemon
```

That's it:

- Both `lkmini-daemon` and `lkmini-gui` are installed to `/usr/bin/`.
- The systemd user service is installed to `/usr/lib/systemd/user/lkmini-daemon.service` and starts automatically on login.
- A starter `~/.config/lkmini-daemon/config.toml` (with **REAPER** and **Renoise** profiles) is created automatically on first launch.
- **Novation Launchkey** (`lkmini-gui`) appears in your desktop application menu (right-click the launcher for **Launch Compact HUD**).

### Option 2: Pre-built Linux Tarball

Download `lkmini-daemon-<version>-<arch>.tar.gz` from [GitHub Releases](https://github.com/bmcfee/lkmini-daemon/releases), extract it, and install the binaries onto your `$PATH`:

```bash
tar -xzf lkmini-daemon-*.tar.gz
cd lkmini-daemon-*
install -Dm755 bin/lkmini-daemon ~/.local/bin/lkmini-daemon
install -Dm755 bin/lkmini-gui ~/.local/bin/lkmini-gui
```

Then follow [Desktop and systemd Integration](#desktop-and-systemd-integration) below.

### Option 3: Build from Source

Prerequisites: Linux with ALSA development headers (`libasound2-dev` and `pkg-config` on Debian/Ubuntu, `alsa-lib-devel` on Fedora, `alsa-lib` on Arch) and a Rust toolchain (2021 edition).

```bash
sudo apt install libasound2-dev pkg-config
cargo install --path crates/lkmini-daemon
cargo install --path crates/lkmini-gui
```

Or build the workspace locally without installing:

```bash
cargo build --workspace --release
# Binaries: ./target/release/lkmini-daemon and ./target/release/lkmini-gui
```

### Desktop and systemd Integration

The `.deb` package sets up the systemd service, desktop launcher, and icon automatically. If you installed from a tarball or built from source, install them for your user account:

1. **Install and enable the systemd user service**:

```bash
mkdir -p ~/.config/systemd/user
cp contrib/lkmini-daemon.service ~/.config/systemd/user/
```

If you installed `lkmini-daemon` to `~/.local/bin/` (instead of `~/.cargo/bin/`), update `ExecStart` in the copied unit file:

```bash
sed -i 's|%h/.cargo/bin/lkmini-daemon|%h/.local/bin/lkmini-daemon|' \
  ~/.config/systemd/user/lkmini-daemon.service
```

Then reload systemd and start the daemon:

```bash
systemctl --user daemon-reload
systemctl --user enable --now lkmini-daemon
```

2. **Install the desktop launcher and icon for `lkmini-gui`**:

```bash
install -Dm644 contrib/lkmini-gui.desktop ~/.local/share/applications/lkmini-gui.desktop
install -Dm644 contrib/lkmini-gui.svg ~/.local/share/icons/hicolor/scalable/apps/lkmini-gui.svg
update-desktop-database ~/.local/share/applications 2>/dev/null || true
gtk-update-icon-cache -q -t -f ~/.local/share/icons/hicolor 2>/dev/null || true
```

> [!NOTE]
> Graphical desktop sessions (GNOME/KDE) often do not source `~/.bashrc`, so `~/.cargo/bin` may not be in the GUI launcher's `$PATH`. If `lkmini-gui` was installed with `cargo install`, either symlink it into `~/.local/bin/lkmini-gui` or replace `Exec=lkmini-gui` with the full absolute path (e.g., `Exec=/home/<user>/.cargo/bin/lkmini-gui`, since `.desktop` files do not expand `$HOME` or `~`) in `~/.local/share/applications/lkmini-gui.desktop`.

## Daily Use

Once the systemd user service is enabled (`systemctl --user enable --now lkmini-daemon`):

1. **Plug in your Launchkey MK3 or MK4 anytime**: `lkmini-daemon` runs quietly in the background and automatically connects to Port 2, enters DAW Session mode, and paints your pad LEDs. Unplugging and replugging recovers automatically without restarting your DAW.
2. **Switch profiles or edit mappings live**: Open **Novation Launchkey** (`lkmini-gui`) from your application menu to switch between `reaper` and `renoise` profiles, edit pads/knobs/buttons, preview RGB pad colors live on the hardware, and click **Apply** (live test) or **Save** (persist to `config.toml`).
3. **Use the Compact HUD while performing**: Launch `lkmini-gui --hud` (or toggle **HUD Mode** in the toolbar) for a compact live legend showing your active bank, pad labels/colors, and soft-takeover knob catch indicators.
4. **MIDI Learn in synth plugins (e.g., Vital)**: Hold **`Shift` + press the `Custom` pot pad** on the hardware—or click **Custom** in the `lkmini-gui` Pot Mode bar—to send standard MIDI CCs directly on Port 1 into plugin MIDI Learn. Switch back to **Device**, **Volume**, or **Pan** for DAW OSC control.

## DAW Setup

### REAPER (7.x)

The bundled `reaper` profile ([examples/reaper.toml](examples/reaper.toml)) targets REAPER's built-in `Default.ReaperOSC` pattern with a 16-pad GM drum bank (`drums`), a C-minor chord and articulation keyswitch bank (`keys_keyswitches`), an OSC mixer bank (`mixer`), and pot banks for `device` (FX params), `volume`, `pan`, `send_a`, and `send_b`.

Start `lkmini-daemon` **before** opening REAPER (or click **Reset all MIDI devices** in REAPER) so REAPER discovers the virtual ALSA ports.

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
> In `Device`/`Volume`/`Pan`/`Send A`/`Send B` pot modes, the Launchkey routes its 8 knobs to Port 2 (DAW), which the REAPER profile maps to **REAPER OSC** (`/fxparam/1..8/value`). A plugin's internal right-click **Learn MIDI Assignment** only listens to MIDI CCs on the track input.
>
> Three ways to control plugins:
> 1. **Hardware `Custom` pot mode (`Shift` + `Custom` pot pad, or click `Custom` in `lkmini-gui`)**: Knobs immediately send standard MIDI CCs on Port 1 into Vital's MIDI Learn while DAW pads, buttons, and LEDs keep running on Port 2. (Set `default_pot_mode = "custom"` in your profile if you prefer Custom pots on startup.)
> 2. **Daemon-managed MIDI CC pot bank (`type = "cc"`)**: Emit MIDI CCs through `lkmini-daemon Out` with soft takeover enabled, and set the plugin track's input to **All MIDI Inputs** (or `lkmini-daemon Out`).
> 3. **REAPER's own FX Learn**: Click **Param -> FX parameter list -> Learn...** in REAPER's plugin header (with **Allow binding messages to REAPER actions and FX learn** enabled in REAPER's OSC settings) to bind DAW-mode OSC knobs directly.

### Renoise

Switch to the `renoise` profile in `lkmini-gui` (or set `default_profile = "renoise"` in `~/.config/lkmini-daemon/config.toml`). The bundled `renoise` profile ([examples/renoise.toml](examples/renoise.toml)) targets Renoise's `GlobalOscActions.lua` with a low-latency sample-slice MIDI pad bank (`slices`), a pattern/track OSC control bank (`pattern_control`), MIDI CC macro pots (`device`), and OSC mixer pots (`volume`, `pan`).

1. **OSC**: Open **Edit -> Preferences -> OSC**:
   - Check **Enable Server**
   - Protocol: `UDP`, Port: `8000` (matches `osc.target_addr`)
2. **MIDI**: Open **Edit -> Preferences -> MIDI**:
   - Select `Launchkey Mini MK3 MIDI` (Port 1) as Master Keyboard.
   - Add `lkmini-daemon Out` as an additional MIDI input for low-latency pad triggering and MIDI-mapped macros.
   - Optional: Enable MIDI clock output to `lkmini-daemon Clock/In`.

## CLI Reference

### `lkmini-daemon`

| Flag | Description |
| --- | --- |
| `-c, --config <PATH>` | Path to TOML config file (default: `$XDG_CONFIG_HOME/lkmini-daemon/config.toml` or `~/.config/lkmini-daemon/config.toml`; auto-created on first run if omitted). |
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

## Configuration Reference

### Pad Indexing and Layouts

In **Session** layout (`default_pad_layout = "session"`, default), the 16 pads use Session notes (`0x90`/`0x80` on Ch 1):

- **Top row (`0..=7`)**: notes `96..=103` (`0x60..=0x67`)
- **Bottom row (`8..=15`)**: notes `112..=119` (`0x70..=0x77`)

In **Drum** layout (`default_pad_layout = "drum"`, or switched live in `lkmini-gui`), pads use Drum Rack notes on MIDI Ch 10 (`0x99`/`0x89`) with LED feedback on Ch 10–12 (`36..=51`: bottom row `36..=39, 44..=47`, top row `40..=43, 48..=51`). On MK4 devices, DAW Drum control is automatically enabled/disabled via `[0xB6, 0x54, 0x01/0x00]`.

Pad **aftertouch** (Polyphonic Aftertouch `0xA0`/`0xA9` and Channel Pressure `0xD0`/`0xD9`) is forwarded to active pad Note/Chord channels on `lkmini-daemon Out` when `midi.forward_aftertouch = true` (default).

### Pad Action Types

Each `[[profiles.<name>.banks.pads]]` entry sets `pad = 0..15`, optional `label = "..."`, and `type`:

| `type` | Key Fields | Description |
| --- | --- | --- |
| `note` | `channel`, `note`, `velocity_mode` (`passthrough` \| `fixed`), `fixed_velocity`, `color_idle`, `color_active` | Sends Note On/Off to `lkmini-daemon Out`. |
| `chord` | `channel`, `notes` (array, up to 16 notes), `velocity_mode`, `fixed_velocity`, `color_idle`, `color_active` | Sends simultaneous Note On/Off messages to `lkmini-daemon Out`. |
| `cc` | `channel`, `cc`, `mode` (`momentary` \| `toggle`), `on_value`, `off_value`, `color_idle`, `color_active`, `led_mode_active` | Sends MIDI CC to `lkmini-daemon Out`. |
| `osc` | `address`, `args`, `off_args`, `mode` (`momentary` \| `toggle`), `feedback_address`, `color_idle`, `color_active`, `led_mode_active` | Sends UDP OSC; updates state and LED on matching `feedback_address`. |
| `bank_select` | `target_bank`, `color_idle`, `color_active` | Switches to `target_bank` in the current profile. |
| `next_bank` / `prev_bank` | `color_idle`, `color_active` | Cycles through pad banks in the current profile. |
| `profile_select` | `target_profile`, `color_idle`, `color_active` | Switches to another configured profile at runtime. |

### Pot / Encoder Banks, Fader Banks, and Soft Takeover

Define pot/encoder banks with `[[profiles.<name>.pot_banks]]`, optionally scoped by `pot_mode` (`device`/`plugin`, `volume`/`mixer`, `pan`, `send_a`/`sends`, `send_b`, `transport`, `custom`/`custom_1`, `custom_2`–`custom_4`) and/or `pad_bank` (bank name). Overlapping MK3 and MK4 mode names are aliased automatically so a single profile works on both generations. When both are present, resolution prefers an exact `(pot_mode, pad_bank)` match, then `pot_mode`-only, then `pad_bank`-only, then wildcard.

Each `[[profiles.<name>.pot_banks.pots]]` sets `pot = 0..7`, optional `label = "..."`, and `type`:

- `cc`: `channel` (`1..=16`), `cc` (`0..=127`), optional `min`/`max` (`0..=127`).
- `osc`: `address`, optional `min`/`max` (`f32`, default `0.0..1.0`), optional `feedback_address`.

For Launchkey MK3 49/61/88 (`CC 53..=61`) and MK4 49/61/88 (`CC 5..=13`), define fader banks with `[[profiles.<name>.fader_banks]]` (scoped by `fader_mode` and/or `pad_bank`) containing `[[profiles.<name>.fader_banks.faders]]` entries with `fader = 0..8` (`0..=7` track faders, `8` master fader) and the same `cc`/`osc` fields. Supported fader modes:

- **MK3 49/61/88 (`Ch 16 CC 10`)**: `device`, `volume`, `pan`, `send_a`, `send_b`, `custom_1` (`custom`)
- **MK4 49/61/88 (`Ch 7 CC 31`)**: `volume`, `custom_1` (`custom`)..`custom_4`

Configure soft takeover globally under `[takeover]` or override per pot/fader bank via `takeover = "..."`:

- `pickup` (default): suppresses output until the physical knob/fader reaches or crosses the target value.
- `scale`: smoothly interpolates toward the endpoints (`0.0`/`1.0`) without sudden jumps until caught.
- `pass_through`: emits hardware values immediately.

On MK4, absolute encoder modes (`plugin`, `mixer`, `sends`) automatically accept DAW OSC/CC position feedback (`[0xBF, 21+pot, val]`), while `transport` mode decodes relative offset-binary encoders (`CC 85..=92`) using `midi.relative_step_size` (default `1/64`). Under `[midi]`:

- `oled_enabled = true|false`: toggles MK3 2×16 LCD and MK4 OLED display SysEx feedback.
- `forward_aftertouch = true|false`: toggles Polyphonic Aftertouch and Channel Pressure forwarding.
- `device_model = "auto" | "mini_mk3" | "mk3_compact" | "mk3_full" | "mk3_full_88" | "mini_mk4" | "mk4_compact" | "mk4_full"`.

### Control Buttons and Overrides

Bind buttons under `[profiles.<name>.buttons.<button>]` using `type` = `osc`, `cc`, `next_bank`, `prev_bank`, `bank_select`, `next_profile`, `prev_profile`, or `profile_select`.

| Button Name | Mini MK3 (Ch / CC) | MK3 25–88 (Ch / CC) | MK4 Mini (Ch / CC) | MK4 25–88 (Ch / CC) |
| --- | --- | --- | --- | --- |
| `play` | `16` / `115` | `16` / `115` | `1` / `115` (mono) | `1` / `115` (mono) |
| `record` | `16` / `117` | `16` / `117` | `1` / `117` (mono) | `1` / `117` (mono) |
| `stop` | — | `16` / `116` | — | `1` / `116` (mono) |
| `loop` | — | `16` / `118` | — | `1` / `118` (mono) |
| `capture_midi` | `16` / `116` | `16` / `74` | — | `1` / `74` (mono) |
| `quantise` | — | `16` / `75` | — | `1` / `75` (mono) |
| `metronome` | — | `16` / `76` | — | `1` / `76` (mono) |
| `undo` | — | `16` / `77` | — | `1` / `77` (mono) |
| `scene_launch` | `1` / `104` (RGB) | `1` / `104` (RGB) | `1` / `104` (RGB) | `1` / `104` (RGB) |
| `stop_solo_mute` | `1` / `105` (RGB) | `1` / `105` (RGB) | `1` / `105` (RGB) | `1` / `105` (RGB) |
| `pad_up` / `pad_down` | — | `16` / `106`, `107` (RGB LED `Ch 1`) | `1` / `106`, `107` (mono) | `1` / `106`, `107` (mono) |
| `device_select` / `device_lock` | — | `16` / `51`, `52` | — | — |
| `encoder_up` / `encoder_down` | — | — | `1` / `51`, `52` (mono) | `1` / `51`, `52` (mono) |
| `track_left` / `track_right` | `16` / `103`, `102` | `16` / `103`, `102` | `1` / `102`, `103` (mono) | `1` / `103`, `102` (mono) |
| `shift_scene_up` / `shift_scene_down` | `16` / `104`, `105` | `16` / `104`, `105` | — | — |
| `fader_button_1`..`fader_button_8` | — | `16` / `37..=44` (RGB LED `Ch 1`, 49/61/88) | — | `1` / `37..=44` (RGB, 49/61/88) |
| `fader_button_mode` | — | `16` / `45` (49/61/88) | — | `1` / `45` (RGB, 49/61/88) |
| `shift` | `16` / `108` | `16` / `108` | `7` / `63` (or `72`) | `7` / `63` (or `72`) |

To override a button address in `config.toml`:

```toml
[midi.button_overrides.play]
channel = 16
cc = 115
```

### Colors and LED Modes

`color_idle` and `color_active` accept:

- A Launchkey palette integer (`0..=127`)
- A named color (`off`, `dim_white`, `white`, `red`, `dim_red`, `orange`, `amber`, `yellow`, `lime`, `green`, `dim_green`, `mint`, `cyan`, `sky`, `blue`, `dim_blue`, `purple`, `violet`, `magenta`, `pink`)
- A 24-bit hex RGB string (`"#RRGGBB"`), which emits native 24-bit RGB SysEx (`01 43 ...`) on Launchkey MK4 pads and RGB fader buttons in `solid` mode, and automatically maps to the nearest Launchkey palette color on MK3 or animated (`flashing` / `pulsing`) modes.

`led_mode_active` accepts `solid` (default, Ch 1), `flashing` (Ch 2, tempo-synced when MIDI clock is sent to `lkmini-daemon Clock/In`), or `pulsing` (Ch 3).

## Managing the systemd User Service

If installed via the `.deb` package, the unit file is already installed at `/usr/lib/systemd/user/lkmini-daemon.service` (for tarball/source installs, see [Desktop and systemd Integration](#desktop-and-systemd-integration)).

```bash
# Enable on login and start immediately
systemctl --user enable --now lkmini-daemon

# Check status and follow logs
systemctl --user status lkmini-daemon
journalctl --user -u lkmini-daemon -f

# Restart or stop
systemctl --user restart lkmini-daemon
systemctl --user stop lkmini-daemon
```

## Development and Testing

Run the workspace formatter, linter, and unit/integration tests:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

## License

Licensed under the BSD 3-Clause License. See [LICENSE](LICENSE) for details.
