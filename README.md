<div align="center">
  <img src="data/io.github.irelandqlan.Pilot.svg" width="120" height="120" alt="Pilot Logo">

  # Pilot

  Use your Google Chromecast remote with GNOME as both a keyboard and mouse.

  <p>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2021-ea6344?style=flat&logo=rust&logoColor=white" alt="Rust"></a>
    <a href="https://gtk.org/"><img src="https://img.shields.io/badge/GTK-4-3584e4?style=flat&logo=gnome&logoColor=white" alt="GTK4"></a>
    <a href="https://gnome.pages.gitlab.gnome.org/libadwaita/"><img src="https://img.shields.io/badge/Libadwaita-1.x-3584e4?style=flat" alt="Libadwaita"></a>
    <a href="https://www.python.org/"><img src="https://img.shields.io/badge/Python-3.11+-3776ab?style=flat&logo=python&logoColor=white" alt="Python"></a>
  </p>

  <p>
    <a href="docs/INSTALL.md">Install</a> &bull;
    <a href="docs/DEVELOPMENT.md">Development</a> &bull;
    <a href="docs/SERVICES.md">Services Architecture</a> &bull;
    <a href="https://github.com/irelandqlan/pilot/issues">Issues</a>
  </p>
</div>

<br>

> [!NOTE]
> Just designed for the **Chromecast with Google TV Voice Remote** (over Bluetooth) on GNOME / Linux. If you're dedicated enough to compile (or use AI to get, I'm not bothered) of all the device keycodes and quirks of another remote that you think would fit well in this app, feel free to make an issue request with that.

---

## About

**Pilot** gives you the ability to map the buttons on your chromecast remote to things that are actually useful. I noticed at one point that it was possible to pair it via bluetooth to my system, and thus i went down a bit of a rabbit hole figuring out exactly what it _can_ do, and what properties it exposes. Turns out, quite a lot! The assistant button has the weird quirk of sending strange codes that allow you to use the remote as a microphone when pressed (none of the other buttons can do this). Also every other button sends _relatively_ normal keycodes (the technical names are a bit misleading, though), so they're remappable! 


## Features

- Automatic remote detection etc (from what i've seen it should just work, feel free to make an issue in the issue tracker if it doesn't)
- Written in Rust for hopefully a faster experience (startup time should be FAST)
- Layers for extended controls, with visual/audio feedback
- Voice typing with the Assistant button and a local Whisper model
- Direct mouse control
- Stable, notices when your remote disconnects/reconnects
- Optional GNOME shell integration for context based actions (smart actions, GNOME OSD)
- Little remote tester to look at the buttons on your remote and click them to remap them (with hold/doubletap/press actions and all the customizability you could want)

## Installation

### Flatpak
Build and install Pilot into your user Flatpak environment:
```bash
git clone https://github.com/irelandqlan/pilot.git
cd pilot

just flatpak build
# or build a standalone bundle in dist/
just flatpak bundle
```
Run with:
```bash
flatpak run io.github.irelandqlan.Pilot
# or via command runner
just flatpak run
```

For full setup instructions and hardware permissions, see the [Installation Guide](docs/INSTALL.md).
