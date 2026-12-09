# Changelog

All notable changes to **Pilot** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-09

### Added
- **Instant-Apply Settings & Diff-Based Supervisor**: Settings now save automatically (debounced) and hot-reload in 0ms via shared `RwLock` state. Only the specific worker affected by a change restarts on a background thread—keeping Whisper warm in VRAM and the BLE microphone connected during button, mouse, or behavior edits.
- **Anti-Softlock Monitor Toggle**: `action:screen_off` (and `action:toggle_screen`) now queries Mutter's `PowerSaveMode` over D-Bus to toggle monitors between On and Off, emits a virtual input nudge when waking, and restores displays on daemon shutdown so monitors never remain stuck blank.
- **Optional GNOME Shell Extension Bridge**: Added `src/shell_bridge.rs` for automatic detection of the optional companion GNOME Shell extension (`io.github.irelandqlan.Pilot.Shell`), enabling context-aware `Smart OK` / `Smart Back`, native GNOME OSD feedback, and `Toggle TV Mode`—with full standalone fallbacks when the extension is not installed.
- **Extension Status & Smart Apps UI**: Added a *GNOME Shell Extension* status row under *Service Daemons*, an independent *On-Screen Display* toggle, and a collapsed *Context-Aware Apps* section for customizing media players and browsers.
- **Continuous Hold-to-Scroll & Deferred Double-Tap**: Holding scroll actions scrolls continuously until release, and buttons with both tap and double-tap bindings wait out the double-tap window so single-tap does not fire prematurely.
- **Flatpak Host & System Actions**: Added D-Bus talk permissions and `flatpak-spawn --host` fallbacks for suspend, lock screen, monitor toggle, and GNOME Settings.

### Changed
- **Modular Rust Architecture**: Split the monolithic `src/main.rs` and `src/remote.rs` into dedicated `config.rs`, `mouse.rs`, `system_actions.rs`, `shell_bridge.rs`, `remote.rs`, `supervisor.rs`, and `ui.rs` modules.
- **GNOME HIG Polish**: Removed the manual Save button and Unsaved Changes banner in favor of instant-apply, moved units out of SpinRow titles into subtitles, and tightened Voice settings copy.
- **Independent OSD & Notification Toggles**: Turning off On-Screen Display while keeping Desktop Notifications enabled now properly shows standard desktop notifications even when the GNOME Shell extension is active.

### Removed
- Removed the non-functional `clipboard` (`wl-copy`) text entry mode from the Voice settings UI and `voice_daemon.py` in favor of direct virtual `uinput` keystrokes (existing configs containing `paste_method` remain backwards-compatible).

### Fixed
- **Single-Instance Startup**: Secondary Pilot launches now forward activation to the primary window without spawning duplicate background workers.
- **Voice Daemon Resilience**: Hardened `voice_daemon.py` with unique per-recording temp files, stale `pw-record` recovery, transcription locking, and wildcard D-Bus signal matching that survives `atvvoice` restarts.
- **Safe Supervisor Clones**: Removed `Drop` from the cloneable `WorkerSupervisor` handle so dropping UI closures cannot inadvertently stop background workers.

## [0.2.1] - 2026-10-05

### Added
- Dynamic GNOME Background Apps status subtitle (`Connected` vs `Searching for remote...`) via `org.freedesktop.portal.Background.SetStatus`.
- GitHub Actions release workflow for automated Fedora RPM and standalone Flatpak bundle builds.
- Modular `Justfile` subcommands (`just run`, `just pkg`, `just release`, `just service`).

### Fixed
- Bundled `nvidia-cublas` in Flatpak with dynamic CUDA loader and automatic CPU fallback.
- Fixed PyAV 19 `metadata_errors` incompatibility, virtual keyboard `ID_INPUT_KEYBOARD` udev tagging, and YouTube/Netflix keycode mapping.
- Fixed D-Bus own-name policy in Flatpak manifest and kernel-enforced child termination to prevent VRAM leaks.

## [0.1.0] - 2026-10-04

### Added
- Initial release of Pilot with native Rust remote controller engine, customizable multi-layer profiles, accelerated virtual mouse, faster-whisper push-to-talk voice dictation, and GTK4/Libadwaita Settings UI.
