# Developer Guide

Welcome to developing **Pilot**.

## Project Architecture

```
pilot/
├── Cargo.toml / Cargo.lock       # Rust build specification
├── justfile                      # Command runner entry point + module imports
├── just/                         # Modular just recipes (flatpak, release, service)
├── io.github.irelandqlan.Pilot.yml  # Flatpak application manifest
├── config.toml                   # Master default configuration file
├── src/                          # Native Rust GUI & Remote Controller Engine
│   ├── main.rs                   # App entry point, resources & signal lifecycle
│   ├── config.rs                 # TOML config schema, presets & layer helpers
│   ├── mouse.rs                  # Virtual mouse physics & hold-to-scroll engine
│   ├── remote.rs                 # Native evdev grabber & uinput action dispatcher
│   ├── shell_bridge.rs           # Optional GNOME Shell extension D-Bus bridge
│   ├── supervisor.rs             # Diff-based background worker supervisor
│   ├── system_actions.rs         # Flatpak/host system actions & portal helpers
│   └── ui.rs                     # GTK4 / Libadwaita instant-apply Settings UI
├── data/                         # GResource bundle, icons, udev rule, & .desktop launcher
│   ├── resources.gresource.xml   # GResource manifest for bundled SVGs
│   ├── 70-pilot-uinput.rules     # Udev permission rule for /dev/uinput
│   ├── io.github.irelandqlan.Pilot.svg
│   ├── io.github.irelandqlan.Pilot.desktop
│   ├── io.github.irelandqlan.Pilot.metainfo.xml
│   └── icons/                    # Symbolic action icons
├── bin/                          # Native binaries & CLI management
│   ├── atvvoice                  # C/C++ BLE GATT microphone capture daemon
│   └── pilot-ctl                 # Command-line diagnostics and control tool
├── voice_daemon.py               # faster-whisper speech-to-text service
└── docs/                         # Extended documentation
```

---

## Development Workflows

We use [`just`](https://github.com/casey/just) as our primary task runner.

### Running Pilot Locally

Run the GUI directly with development config:
```bash
just run
```

### Running Tests

Execute the Rust unit test suite:
```bash
just test
```

### Fast Compiler Checks

```bash
just check
```

### Compiling Optimized Release

```bash
just build
```

---

## Packaging Workflows

### Flatpak
```bash
# Build and install locally for testing
just flatpak build

# Run the installed Flatpak
just flatpak run

# Build standalone distribution bundle (.flatpak file in dist/)
just flatpak bundle
```

---

## Managing Processes & Services

Inspect and control Pilot and background workers during development:

```bash
just service status   # Inspect active processes, Bluetooth status, and uinput permissions
just service start    # Start Pilot and background workers
just service restart  # Restart Pilot and background workers
just service stop     # Stop Pilot and background workers
just service logs     # Follow logs (systemd / journalctl)
```

---

## Git Workflow & Releases

Pilot follows the standard branching and release model:
- **`develop`**: Default branch for daily commits and iterative feature work.
- **`master`**: Production-ready code.

### Merging to Master

When changes on `develop` are verified:
```bash
just release sync
```

### Creating Releases

Automate version bumping across `Cargo.toml`, `Cargo.lock`, and AppStream metadata, with Git tagging and publishing:
```bash
just release create 0.3.0
```

To roll back an interrupted or failed release:
```bash
just release abort [version]
```
