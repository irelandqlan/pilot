use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists() || std::env::var("FLATPAK_ID").is_ok()
}

pub fn execute_host_command(cmd: &str) {
    if is_flatpak() {
        let _ = Command::new("flatpak-spawn")
            .args(["--host", "sh", "-c", cmd])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    } else {
        let _ = Command::new("sh")
            .args(["-c", cmd])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

pub fn parse_gnome_keybinding(binding: &str) -> Option<String> {
    let raw = binding.trim();
    if raw.is_empty() || raw.contains("[]") {
        return None;
    }
    let candidate = if let Some(first_quote) = raw.find(|c| c == '\'' || c == '"') {
        let quote_char = raw.as_bytes()[first_quote] as char;
        let rest = &raw[first_quote + 1..];
        if let Some(second_quote) = rest.find(quote_char) {
            &rest[..second_quote]
        } else {
            rest.trim_matches(|c| c == ']' || c == ' ')
        }
    } else {
        raw.trim_matches(|c| c == '[' || c == ']' || c == ' ')
    };

    if candidate.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    let mut remaining = candidate;
    while let Some(start) = remaining.find('<') {
        if let Some(end) = remaining[start..].find('>') {
            let modifier = &remaining[start + 1..start + end];
            match modifier.to_lowercase().as_str() {
                "super" => parts.push("KEY_LEFTMETA".to_string()),
                "ctrl" | "control" => parts.push("KEY_LEFTCTRL".to_string()),
                "alt" => parts.push("KEY_LEFTALT".to_string()),
                "shift" => parts.push("KEY_LEFTSHIFT".to_string()),
                _ => {}
            }
            remaining = &remaining[start + end + 1..];
        } else {
            break;
        }
    }
    let key_part = remaining.trim();
    if !key_part.is_empty() {
        let upper = key_part.to_uppercase();
        let key_str = match upper.as_str() {
            "ESC" | "ESCAPE" => "KEY_ESC".to_string(),
            "RETURN" | "ENTER" => "KEY_ENTER".to_string(),
            "SPACE" => "KEY_SPACE".to_string(),
            _ => format!("KEY_{}", upper),
        };
        parts.push(key_str);
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("+"))
    }
}

pub fn get_quick_settings_key_combo() -> String {
    let output = if is_flatpak() {
        Command::new("flatpak-spawn")
            .args([
                "--host",
                "gsettings",
                "get",
                "org.gnome.shell.keybindings",
                "toggle-quick-settings",
            ])
            .output()
            .ok()
    } else {
        Command::new("gsettings")
            .args([
                "get",
                "org.gnome.shell.keybindings",
                "toggle-quick-settings",
            ])
            .output()
            .ok()
    };

    if let Some(out) = output {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(combo) = parse_gnome_keybinding(&s) {
                return combo;
            }
        }
    }

    "KEY_LEFTMETA+KEY_S".to_string()
}

pub fn execute_suspend() {
    let res = Command::new("gdbus")
        .args([
            "call",
            "--system",
            "--dest",
            "org.freedesktop.login1",
            "--object-path",
            "/org/freedesktop/login1",
            "--method",
            "org.freedesktop.login1.Manager.Suspend",
            "true",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    if res.is_err() || !res.unwrap().success() {
        if is_flatpak() {
            let _ = Command::new("flatpak-spawn")
                .args(["--host", "systemctl", "suspend"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        } else {
            let _ = Command::new("systemctl")
                .arg("suspend")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
}

pub fn execute_lock_screen() {
    let res = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.ScreenSaver",
            "--object-path",
            "/org/gnome/ScreenSaver",
            "--method",
            "org.gnome.ScreenSaver.Lock",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    if res.is_err() || !res.unwrap().success() {
        if is_flatpak() {
            let _ = Command::new("flatpak-spawn")
                .args(["--host", "loginctl", "lock-session"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        } else {
            let _ = Command::new("loginctl")
                .arg("lock-session")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
}

fn get_mutter_power_save_mode() -> Option<i32> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let res = bus
        .call_sync(
            Some("org.gnome.Mutter.DisplayConfig"),
            "/org/gnome/Mutter/DisplayConfig",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.gnome.Mutter.DisplayConfig", "PowerSaveMode").to_variant()),
            Some(glib::VariantTy::new("(v)").unwrap()),
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let inner = res.child_value(0).get::<glib::Variant>()?;
    inner.get::<i32>()
}

fn set_mutter_power_save_mode(mode: i32) -> bool {
    if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        let val = mode.to_variant();
        let res = bus.call_sync(
            Some("org.gnome.Mutter.DisplayConfig"),
            "/org/gnome/Mutter/DisplayConfig",
            "org.freedesktop.DBus.Properties",
            "Set",
            Some(&("org.gnome.Mutter.DisplayConfig", "PowerSaveMode", val).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        );
        if res.is_ok() {
            return true;
        }
    }

    let gdbus_val = format!("<int32 {mode}>");
    let res = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.Mutter.DisplayConfig",
            "--object-path",
            "/org/gnome/Mutter/DisplayConfig",
            "--method",
            "org.freedesktop.DBus.Properties.Set",
            "org.gnome.Mutter.DisplayConfig",
            "PowerSaveMode",
            &gdbus_val,
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    if res.is_ok() && res.unwrap().success() {
        return true;
    }

    let mode_str = mode.to_string();
    let fallback = if is_flatpak() {
        Command::new("flatpak-spawn")
            .args([
                "--host",
                "busctl",
                "--user",
                "set-property",
                "org.gnome.Mutter.DisplayConfig",
                "/org/gnome/Mutter/DisplayConfig",
                "org.gnome.Mutter.DisplayConfig",
                "PowerSaveMode",
                "i",
                &mode_str,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
    } else {
        Command::new("busctl")
            .args([
                "--user",
                "set-property",
                "org.gnome.Mutter.DisplayConfig",
                "/org/gnome/Mutter/DisplayConfig",
                "org.gnome.Mutter.DisplayConfig",
                "PowerSaveMode",
                "i",
                &mode_str,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
    };

    fallback.map(|s| s.success()).unwrap_or(false)
}

static SCREEN_OFF_FALLBACK: AtomicBool = AtomicBool::new(false);

/// Toggles monitors between On (PowerSaveMode 0) and Off (PowerSaveMode 3).
/// Returns `true` if monitors were turned back ON (so the caller can also nudge
/// virtual input to guarantee Mutter wakes from DPMS without softlocking).
pub fn execute_toggle_screen() -> bool {
    let currently_off = get_mutter_power_save_mode()
        .map(|mode| mode != 0)
        .unwrap_or_else(|| SCREEN_OFF_FALLBACK.load(Ordering::SeqCst));

    if currently_off {
        let _ = set_mutter_power_save_mode(0);
        SCREEN_OFF_FALLBACK.store(false, Ordering::SeqCst);
        true
    } else {
        let ok = set_mutter_power_save_mode(3);
        SCREEN_OFF_FALLBACK.store(ok, Ordering::SeqCst);
        false
    }
}

/// Ensures monitors are restored to On if Pilot previously blanked them (prevents
/// leaving displays stuck in PowerSaveMode 3 on daemon shutdown or crash recovery).
pub fn ensure_screen_on() {
    if SCREEN_OFF_FALLBACK.swap(false, Ordering::SeqCst) {
        let _ = set_mutter_power_save_mode(0);
    }
}

pub fn execute_control_center() {
    let res = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.Settings",
            "--object-path",
            "/org/gnome/Settings",
            "--method",
            "org.freedesktop.Application.Activate",
            "{}",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    if res.is_err() || !res.unwrap().success() {
        if is_flatpak() {
            let _ = Command::new("flatpak-spawn")
                .args(["--host", "gnome-control-center"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        } else {
            let _ = Command::new("gnome-control-center")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
}

pub fn request_portal_background() {
    let gdbus_res = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Background.RequestBackground",
            "",
            "{'reason': <'Managing Chromecast Remote and Voice Services'>}",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();

    if gdbus_res.is_err() {
        let _ = Command::new("busctl")
            .args([
                "--user",
                "call",
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Background",
                "RequestBackground",
                "sa{sv}",
                "",
                "1",
                "reason",
                "s",
                "Managing Chromecast Remote and Voice Services",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

pub fn set_portal_background_status(status: &str) {
    let msg = status.to_string();
    std::thread::spawn(move || {
        // 1. Try gdbus (standard in Flatpak GNOME runtime and desktop environments)
        let escaped = msg.replace('\\', "\\\\").replace('\'', "\\'");
        let gdbus_res = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.portal.Desktop",
                "--object-path",
                "/org/freedesktop/portal/desktop",
                "--method",
                "org.freedesktop.portal.Background.SetStatus",
                &format!("{{'message': <'{escaped}'>}}"),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        if gdbus_res.is_err() || !gdbus_res.unwrap().success() {
            // 2. Fallback to busctl on host systems
            let _ = Command::new("busctl")
                .args([
                    "--user",
                    "call",
                    "org.freedesktop.portal.Desktop",
                    "/org/freedesktop/portal/desktop",
                    "org.freedesktop.portal.Background",
                    "SetStatus",
                    "a{sv}",
                    "1",
                    "message",
                    "s",
                    &msg,
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_gnome_keybinding() {
        assert_eq!(
            parse_gnome_keybinding("['<Super>F12']"),
            Some("KEY_LEFTMETA+KEY_F12".to_string())
        );
        assert_eq!(
            parse_gnome_keybinding("['<Super>s']"),
            Some("KEY_LEFTMETA+KEY_S".to_string())
        );
        assert_eq!(
            parse_gnome_keybinding("['<Control><Alt>t']"),
            Some("KEY_LEFTCTRL+KEY_LEFTALT+KEY_T".to_string())
        );
        assert_eq!(parse_gnome_keybinding("@as []"), None);
        assert_eq!(parse_gnome_keybinding(""), None);
    }
}
