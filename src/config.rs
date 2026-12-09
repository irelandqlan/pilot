use gtk::glib;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

pub fn default_media_apps() -> Vec<String> {
    vec![
        "org.gnome.Showtime".into(),
        "showtime".into(),
        "mpv".into(),
        "vlc".into(),
        "io.github.celluloid_player.Celluloid".into(),
        "celluloid".into(),
        "org.gnome.Totem".into(),
        "totem".into(),
        "kodi".into(),
        "jellyfinmediaplayer".into(),
    ]
}

pub fn default_browser_apps() -> Vec<String> {
    vec![
        "firefox".into(),
        "org.mozilla.firefox".into(),
        "google-chrome".into(),
        "chromium".into(),
        "brave-browser".into(),
        "org.gnome.Epiphany".into(),
        "zen".into(),
        "vivaldi".into(),
        "org.gnome.Nautilus".into(),
        "nautilus".into(),
    ]
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct AppConfig {
    pub device: DeviceConfig,
    pub general: GeneralConfig,
    pub mouse: MouseConfig,
    pub voice: VoiceConfig,
    #[serde(default)]
    pub mode: toml::Table,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct DeviceConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub name_pattern: String,
    pub grab_device: bool,
    pub reconnect_poll_interval: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct GeneralConfig {
    pub initial_mode: String,
    pub long_press_threshold_sec: f64,
    pub notifications: bool,
    pub sound_feedback: bool,
    #[serde(default = "default_true")]
    pub hide_on_close: bool,
    #[serde(default = "default_true")]
    pub osd_feedback: bool,
    #[serde(default = "default_media_apps")]
    pub media_apps: Vec<String>,
    #[serde(default = "default_browser_apps")]
    pub browser_apps: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct MouseConfig {
    pub base_speed: f64,
    pub max_speed: f64,
    pub acceleration: f64,
    pub poll_rate_ms: u64,
    pub scroll_step: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct VoiceConfig {
    pub enabled: bool,
    pub model: String,
    pub min_duration_sec: f64,
    pub auto_spacing: bool,
    pub device: String,
    pub compute_type: String,
}

pub fn get_config_path() -> PathBuf {
    if let Ok(val) = std::env::var("PILOT_CONFIG") {
        return PathBuf::from(val);
    }
    if let Ok(val) = std::env::var("CHROMECAST_REMOTE_CONFIG") {
        return PathBuf::from(val);
    }
    let pilot_cfg = glib::user_config_dir().join("pilot").join("config.toml");
    let legacy_cfg = glib::user_config_dir()
        .join("chromecast-remote")
        .join("config.toml");

    // Automatically migrate legacy ~/.config/chromecast-remote/config.toml to ~/.config/pilot/config.toml
    if !pilot_cfg.exists() && legacy_cfg.exists() {
        if let Some(parent) = pilot_cfg.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::copy(&legacy_cfg, &pilot_cfg).is_ok() {
            eprintln!(
                "[Config] Migrated legacy config from {} to {}",
                legacy_cfg.display(),
                pilot_cfg.display()
            );
            return pilot_cfg;
        }
    }

    if pilot_cfg.exists() {
        return pilot_cfg;
    }
    if legacy_cfg.exists() {
        return legacy_cfg;
    }
    let dev_cfg = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/config.toml"));
    if dev_cfg.exists() {
        return dev_cfg;
    }
    pilot_cfg
}

pub fn load_config() -> Result<AppConfig, String> {
    let path = get_config_path();
    if !path.exists() {
        let app_cfg = PathBuf::from("/app/share/pilot/config.toml");
        let sys_cfg = PathBuf::from("/usr/share/pilot/config.toml");
        let fallback = if app_cfg.exists() {
            Some(app_cfg)
        } else if sys_cfg.exists() {
            Some(sys_cfg)
        } else {
            None
        };

        if let Some(src) = fallback {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&src, &path);
        } else {
            return Err(format!("Config file not found at {}", path.display()));
        }
    }
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    toml::from_str(&content).map_err(|e| e.to_string())
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    let path = get_config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let toml_str = toml::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(&path, toml_str).map_err(|e| e.to_string())
}

pub fn get_ui_socket_path() -> String {
    let runtime_dir = glib::user_runtime_dir();
    format!("{}/chromecast_remote_ui.sock", runtime_dir.display())
}

pub fn get_test_mode_path() -> PathBuf {
    glib::user_runtime_dir().join("chromecast_remote_test_mode")
}

pub fn set_test_mode_active(active: bool) {
    let path = get_test_mode_path();
    if active {
        let _ = fs::write(&path, "1");
    } else {
        let _ = fs::remove_file(&path);
    }
}

#[derive(Clone, Copy)]
pub struct ButtonOption {
    pub name: &'static str,
    pub key_code: &'static str,
}

pub const CONFIGURABLE_BUTTONS: &[ButtonOption] = &[
    ButtonOption { name: "Center (Select / OK)", key_code: "KEY_SELECT" },
    ButtonOption { name: "D-Pad Up", key_code: "KEY_UP" },
    ButtonOption { name: "D-Pad Down", key_code: "KEY_DOWN" },
    ButtonOption { name: "D-Pad Left", key_code: "KEY_LEFT" },
    ButtonOption { name: "D-Pad Right", key_code: "KEY_RIGHT" },
    ButtonOption { name: "Back Button", key_code: "KEY_BACK" },
    ButtonOption { name: "Home Button", key_code: "KEY_HOMEPAGE" },
    ButtonOption { name: "Mute Button", key_code: "KEY_MUTE" },
    ButtonOption { name: "YouTube Button", key_code: "KEY_KBDILLUMUP" },
    ButtonOption { name: "Netflix Button", key_code: "KEY_CAMERA_ACCESS_TOGGLE" },
    ButtonOption { name: "Power Button", key_code: "KEY_SCREENLOCK" },
    ButtonOption { name: "TV / Input Button", key_code: "KEY_TV" },
    ButtonOption { name: "Volume Up", key_code: "KEY_VOLUMEUP" },
    ButtonOption { name: "Volume Down", key_code: "KEY_VOLUMEDOWN" },
];

pub struct ActionPreset {
    pub name: &'static str,
    pub action_val: &'static str,
}

pub const ACTION_PRESETS: &[ActionPreset] = &[
    ActionPreset { name: "Smart OK (Context Space / Enter)", action_val: "action:smart_ok" },
    ActionPreset { name: "Smart OK Alternate (Inverse)", action_val: "action:smart_ok_alt" },
    ActionPreset { name: "Smart Back (Context Esc / Alt+Left)", action_val: "action:smart_back" },
    ActionPreset { name: "Toggle Next Layer", action_val: "action:toggle_mode" },
    ActionPreset { name: "Toggle TV Mode (GNOME Extension)", action_val: "action:toggle_tv_mode" },
    ActionPreset { name: "Toggle GNOME Overview", action_val: "action:toggle_overview" },
    ActionPreset { name: "Play / Pause Toggle", action_val: "action:play_pause" },
    ActionPreset { name: "System Volume Up", action_val: "key:KEY_VOLUMEUP" },
    ActionPreset { name: "System Volume Down", action_val: "key:KEY_VOLUMEDOWN" },
    ActionPreset { name: "Toggle Monitors On / Off", action_val: "action:screen_off" },
    ActionPreset { name: "Suspend / Sleep PC", action_val: "action:suspend" },
    ActionPreset { name: "Lock Screen", action_val: "action:lock_screen" },
    ActionPreset { name: "GNOME Quick Settings Menu", action_val: "action:quick_settings" },
    ActionPreset { name: "Open GNOME Settings / Control Center", action_val: "action:control_center" },
    ActionPreset { name: "Close Active Window (Alt+F4)", action_val: "action:close_window" },
    ActionPreset { name: "Mouse Left Click", action_val: "action:mouse_left_click" },
    ActionPreset { name: "Mouse Right Click", action_val: "action:mouse_right_click" },
    ActionPreset { name: "Mouse Middle Click", action_val: "action:mouse_middle_click" },
    ActionPreset { name: "Toggle Mouse Drag Lock", action_val: "action:mouse_drag" },
    ActionPreset { name: "Scroll Up (Wheel)", action_val: "action:scroll_up" },
    ActionPreset { name: "Scroll Down (Wheel)", action_val: "action:scroll_down" },
    ActionPreset { name: "Move Pointer Up (Accelerated)", action_val: "mouse:move_up" },
    ActionPreset { name: "Move Pointer Down (Accelerated)", action_val: "mouse:move_down" },
    ActionPreset { name: "Move Pointer Left (Accelerated)", action_val: "mouse:move_left" },
    ActionPreset { name: "Move Pointer Right (Accelerated)", action_val: "mouse:move_right" },
    ActionPreset { name: "Next Media Track", action_val: "key:KEY_NEXTSONG" },
    ActionPreset { name: "Previous Media Track", action_val: "key:KEY_PREVIOUSSONG" },
    ActionPreset { name: "Escape Key", action_val: "key:KEY_ESC" },
    ActionPreset { name: "Enter Key", action_val: "key:KEY_ENTER" },
    ActionPreset { name: "Spacebar", action_val: "key:KEY_SPACE" },
    ActionPreset { name: "Tab Key (Forward)", action_val: "key:KEY_TAB" },
    ActionPreset { name: "Shift + Tab (Reverse)", action_val: "keys:KEY_LEFTSHIFT+KEY_TAB" },
    ActionPreset { name: "Super Key (GNOME Overview)", action_val: "key:KEY_LEFTMETA" },
    ActionPreset { name: "Delete Previous Word (Ctrl+Backspace)", action_val: "keys:KEY_LEFTCTRL+KEY_BACKSPACE" },
    ActionPreset { name: "Toggle Fullscreen (F11)", action_val: "key:KEY_F11" },
];

pub fn get_available_modes(cfg: &AppConfig) -> Vec<String> {
    let mut modes: Vec<String> = cfg.mode.keys().cloned().collect();
    if modes.is_empty() {
        modes = vec!["media".to_string(), "mouse".to_string()];
    } else {
        modes.sort_by(|a, b| match (a.as_str(), b.as_str()) {
            ("media", "mouse") => std::cmp::Ordering::Less,
            ("mouse", "media") => std::cmp::Ordering::Greater,
            ("media", _) => std::cmp::Ordering::Less,
            (_, "media") => std::cmp::Ordering::Greater,
            ("mouse", _) => std::cmp::Ordering::Less,
            (_, "mouse") => std::cmp::Ordering::Greater,
            _ => a.cmp(b),
        });
    }
    modes
}

pub fn get_mode_title(mode_key: &str) -> String {
    match mode_key {
        "media" => "Layer 1 (Media)".to_string(),
        "mouse" => "Layer 2 (Mouse)".to_string(),
        "layer1" => "Layer 1".to_string(),
        "layer2" => "Layer 2".to_string(),
        "layer3" => "Layer 3".to_string(),
        "layer4" => "Layer 4".to_string(),
        _ => {
            let words: Vec<String> = mode_key
                .split(|c| c == '_' || c == '-')
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().chain(c).collect(),
                    }
                })
                .collect();
            words.join(" ")
        }
    }
}

pub fn get_mode_icon(cfg: &AppConfig, mode_key: &str) -> String {
    if let Some(mode_table) = cfg.mode.get(mode_key).and_then(|v| v.as_table()) {
        if let Some(icon) = mode_table.get("icon").and_then(|v| v.as_str()) {
            let trimmed = icon.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    let lower = mode_key.to_lowercase();
    if lower == "media"
        || lower.contains("media")
        || lower.contains("audio")
        || lower.contains("music")
    {
        "applications-multimedia-symbolic".to_string()
    } else if lower == "mouse"
        || lower.contains("mouse")
        || lower.contains("pointer")
        || lower.contains("cursor")
    {
        "input-mouse-symbolic".to_string()
    } else if lower.contains("game") || lower.contains("gaming") {
        "input-gaming-symbolic".to_string()
    } else if lower.contains("tv") || lower.contains("video") || lower.contains("display") {
        "video-display-symbolic".to_string()
    } else {
        "preferences-desktop-remote-desktop-symbolic".to_string()
    }
}

pub fn get_button_actions(
    cfg: &AppConfig,
    mode_name: &str,
    key_code: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(mode_table) = cfg.mode.get(mode_name).and_then(|v| v.as_table()) {
        let alias = match key_code {
            "KEY_SCREENLOCK" => Some("KEY_COFFEE"),
            "KEY_KBDILLUMUP" => Some("KEY_CAMERA_ACCESS_DISABLE"),
            "KEY_ASSISTANT" => Some("KEY_VOICECOMMAND"),
            _ => None,
        };
        let val = mode_table
            .get(key_code)
            .or_else(|| alias.and_then(|a| mode_table.get(a)));
        if let Some(val) = val {
            if let Some(s) = val.as_str() {
                return (Some(s.to_string()), None, None);
            } else if let Some(tab) = val.as_table() {
                let tap = tab
                    .get("tap")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let lp = tab
                    .get("long_press")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let dt = tab
                    .get("double_tap")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                return (tap, lp, dt);
            }
        }
    }
    (None, None, None)
}

pub fn format_action_label(action_str: &str) -> String {
    if action_str == "action:toggle_mode" {
        return "Toggle Next Layer".to_string();
    }
    if let Some(target) = action_str.strip_prefix("action:switch_mode:") {
        return format!("Switch to {}", get_mode_title(target));
    }
    if action_str == "action:screen_off" || action_str == "action:toggle_screen" {
        return "Toggle Monitors On / Off".to_string();
    }
    if action_str == "action:control_center"
        || action_str == "action:gnome_control_center"
        || action_str == "action:settings"
    {
        return "Open GNOME Settings / Control Center".to_string();
    }
    if let Some(preset) = ACTION_PRESETS.iter().find(|p| p.action_val == action_str) {
        return preset.name.to_string();
    }
    if let Some(cmd) = action_str.strip_prefix("exec:") {
        return format!("Run: {}", cmd);
    }
    if let Some(k) = action_str.strip_prefix("key:") {
        return format!("Key: {}", k);
    }
    if let Some(k) = action_str.strip_prefix("keys:") {
        return format!("Keys: {}", k);
    }
    if let Some(m) = action_str.strip_prefix("mouse:") {
        return format!("Mouse: {}", m);
    }
    if let Some(a) = action_str.strip_prefix("action:") {
        return format!("Action: {}", a);
    }
    action_str.to_string()
}

pub fn set_button_actions(
    cfg: &mut AppConfig,
    mode_name: &str,
    key_code: &str,
    tap: Option<String>,
    long_press: Option<String>,
    double_tap: Option<String>,
) {
    let mode_val = cfg
        .mode
        .entry(mode_name.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if let Some(mode_table) = mode_val.as_table_mut() {
        let has_complex = long_press.is_some() || double_tap.is_some();
        if !has_complex {
            if let Some(t) = tap {
                mode_table.insert(key_code.to_string(), toml::Value::String(t.clone()));
                if key_code == "KEY_SCREENLOCK" {
                    mode_table.insert("KEY_COFFEE".to_string(), toml::Value::String(t.clone()));
                } else if key_code == "KEY_KBDILLUMUP" {
                    mode_table.insert(
                        "KEY_CAMERA_ACCESS_DISABLE".to_string(),
                        toml::Value::String(t),
                    );
                }
            } else {
                mode_table.remove(key_code);
                if key_code == "KEY_SCREENLOCK" {
                    mode_table.remove("KEY_COFFEE");
                } else if key_code == "KEY_KBDILLUMUP" {
                    mode_table.remove("KEY_CAMERA_ACCESS_DISABLE");
                }
            }
        } else {
            let mut tab = toml::Table::new();
            if let Some(t) = tap {
                tab.insert("tap".to_string(), toml::Value::String(t));
            }
            if let Some(lp) = long_press {
                tab.insert("long_press".to_string(), toml::Value::String(lp));
            }
            if let Some(dt) = double_tap {
                tab.insert("double_tap".to_string(), toml::Value::String(dt));
            }
            if tab.is_empty() {
                mode_table.remove(key_code);
                if key_code == "KEY_SCREENLOCK" {
                    mode_table.remove("KEY_COFFEE");
                } else if key_code == "KEY_KBDILLUMUP" {
                    mode_table.remove("KEY_CAMERA_ACCESS_DISABLE");
                }
            } else {
                mode_table.insert(key_code.to_string(), toml::Value::Table(tab.clone()));
                if key_code == "KEY_SCREENLOCK" {
                    mode_table.insert("KEY_COFFEE".to_string(), toml::Value::Table(tab.clone()));
                } else if key_code == "KEY_KBDILLUMUP" {
                    mode_table.insert(
                        "KEY_CAMERA_ACCESS_DISABLE".to_string(),
                        toml::Value::Table(tab),
                    );
                }
            }
        }
    }
}

pub fn parse_app_list(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

pub fn format_app_list(apps: &[String]) -> String {
    apps.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> AppConfig {
        AppConfig {
            device: DeviceConfig {
                enabled: true,
                name_pattern: "Chromecast Remote".into(),
                grab_device: true,
                reconnect_poll_interval: 1.0,
            },
            general: GeneralConfig {
                initial_mode: "media".into(),
                long_press_threshold_sec: 0.5,
                notifications: true,
                sound_feedback: false,
                hide_on_close: true,
                osd_feedback: true,
                media_apps: default_media_apps(),
                browser_apps: default_browser_apps(),
            },
            mouse: MouseConfig {
                base_speed: 10.0,
                max_speed: 100.0,
                acceleration: 1.5,
                poll_rate_ms: 10,
                scroll_step: 1,
            },
            voice: VoiceConfig {
                enabled: true,
                model: "base".into(),
                min_duration_sec: 0.5,
                auto_spacing: true,
                device: "cpu".into(),
                compute_type: "float32".into(),
            },
            mode: toml::Table::new(),
        }
    }

    #[test]
    fn test_format_action_label() {
        assert_eq!(format_action_label("action:toggle_mode"), "Toggle Next Layer");
        assert_eq!(
            format_action_label("action:switch_mode:mouse"),
            "Switch to Layer 2 (Mouse)"
        );
        assert_eq!(format_action_label("action:play_pause"), "Play / Pause Toggle");
        assert_eq!(format_action_label("exec:firefox"), "Run: firefox");
        assert_eq!(format_action_label("key:KEY_ENTER"), "Enter Key");
        assert_eq!(
            format_action_label("mouse:move_up"),
            "Move Pointer Up (Accelerated)"
        );
        assert_eq!(
            format_action_label("action:control_center"),
            "Open GNOME Settings / Control Center"
        );
        assert_eq!(
            format_action_label("action:gnome_control_center"),
            "Open GNOME Settings / Control Center"
        );
    }

    #[test]
    fn test_layers_available_and_titles() {
        let mut cfg = sample_config();

        // When mode table is empty, defaults to media and mouse
        assert_eq!(get_available_modes(&cfg), vec!["media", "mouse"]);
        assert_eq!(get_mode_title("media"), "Layer 1 (Media)");
        assert_eq!(get_mode_title("mouse"), "Layer 2 (Mouse)");

        // Insert custom layers
        cfg.mode
            .insert("gaming".into(), toml::Value::Table(toml::Table::new()));
        cfg.mode
            .insert("media".into(), toml::Value::Table(toml::Table::new()));
        cfg.mode
            .insert("mouse".into(), toml::Value::Table(toml::Table::new()));

        let modes = get_available_modes(&cfg);
        assert_eq!(modes, vec!["media", "mouse", "gaming"]);
        assert_eq!(get_mode_title("gaming"), "Gaming");
        assert_eq!(get_mode_title("layer3"), "Layer 3");
    }

    #[test]
    fn test_button_actions_get_and_set() {
        let mut cfg = sample_config();

        // Test single tap
        set_button_actions(
            &mut cfg,
            "media",
            "KEY_SELECT",
            Some("action:play_pause".into()),
            None,
            None,
        );

        let (tap, lp, dt) = get_button_actions(&cfg, "media", "KEY_SELECT");
        assert_eq!(tap, Some("action:play_pause".into()));
        assert_eq!(lp, None);
        assert_eq!(dt, None);

        // Test multi-action (tap + long_press)
        set_button_actions(
            &mut cfg,
            "media",
            "KEY_SELECT",
            Some("action:play_pause".into()),
            Some("action:toggle_mode".into()),
            None,
        );

        let (tap, lp, dt) = get_button_actions(&cfg, "media", "KEY_SELECT");
        assert_eq!(tap, Some("action:play_pause".into()));
        assert_eq!(lp, Some("action:toggle_mode".into()));
        assert_eq!(dt, None);
    }

    #[test]
    fn test_config_serialization() {
        let toml_str = r#"
[device]
enabled = true
name_pattern = "Chromecast Remote"
grab_device = true
reconnect_poll_interval = 1.0

[general]
initial_mode = "media"
long_press_threshold_sec = 0.5
notifications = true
sound_feedback = false

[mouse]
base_speed = 10.0
max_speed = 100.0
acceleration = 1.5
poll_rate_ms = 10
scroll_step = 1

[voice]
enabled = true
model = "base"
paste_method = "clipboard"
min_duration_sec = 0.5
auto_spacing = true
device = "cpu"
compute_type = "float32"

[mode.media]
KEY_SELECT = "action:play_pause"
"#;

        let cfg: AppConfig = toml::from_str(toml_str).expect("Failed to deserialize test config");
        assert!(cfg.device.enabled);
        assert_eq!(cfg.general.initial_mode, "media");
        assert!(cfg.general.hide_on_close);
        assert!(cfg.general.osd_feedback);
        assert!(!cfg.general.media_apps.is_empty());
        assert!(!cfg.general.browser_apps.is_empty());
        let (tap, _, _) = get_button_actions(&cfg, "media", "KEY_SELECT");
        assert_eq!(tap, Some("action:play_pause".into()));
    }

    #[test]
    fn test_layer_duplication_and_rename() {
        let mut cfg = sample_config();

        // Add initial media actions
        set_button_actions(
            &mut cfg,
            "media",
            "KEY_SELECT",
            Some("action:play_pause".into()),
            None,
            None,
        );

        // Test duplication naming logic
        let cur = "media";
        let mut new_key = format!("{}_copy", cur);
        let mut counter = 2;
        while cfg.mode.contains_key(&new_key) {
            new_key = format!("{}_copy{}", cur, counter);
            counter += 1;
        }
        let table = cfg
            .mode
            .get(cur)
            .cloned()
            .unwrap_or_else(|| toml::Value::Table(toml::Table::new()));
        cfg.mode.insert(new_key.clone(), table);

        assert_eq!(new_key, "media_copy");
        assert!(cfg.mode.contains_key("media_copy"));

        // Second duplication gives media_copy2
        let mut second_key = format!("{}_copy", cur);
        let mut counter2 = 2;
        while cfg.mode.contains_key(&second_key) {
            second_key = format!("{}_copy{}", cur, counter2);
            counter2 += 1;
        }
        let table2 = cfg
            .mode
            .get(cur)
            .cloned()
            .unwrap_or_else(|| toml::Value::Table(toml::Table::new()));
        cfg.mode.insert(second_key.clone(), table2);
        assert_eq!(second_key, "media_copy2");
        assert!(cfg.mode.contains_key("media_copy2"));

        // Test rename logic
        let rename_source = "media_copy2";
        let rename_target = "gaming";
        if let Some(val) = cfg.mode.remove(rename_source) {
            cfg.mode.insert(rename_target.into(), val);
        }
        assert!(!cfg.mode.contains_key("media_copy2"));
        assert!(cfg.mode.contains_key("gaming"));
        assert_eq!(get_mode_title("gaming"), "Gaming");
    }

    #[test]
    fn test_get_mode_icon() {
        let mut cfg = sample_config();

        // Defaults by name
        assert_eq!(
            get_mode_icon(&cfg, "media"),
            "applications-multimedia-symbolic"
        );
        assert_eq!(get_mode_icon(&cfg, "mouse"), "input-mouse-symbolic");
        assert_eq!(get_mode_icon(&cfg, "gaming"), "input-gaming-symbolic");
        assert_eq!(
            get_mode_icon(&cfg, "custom_layer"),
            "preferences-desktop-remote-desktop-symbolic"
        );

        // Custom icon in table
        let mut custom_table = toml::Table::new();
        custom_table.insert(
            "icon".to_string(),
            toml::Value::String("emblem-music-symbolic".to_string()),
        );
        cfg.mode
            .insert("custom_layer".to_string(), toml::Value::Table(custom_table));
        assert_eq!(get_mode_icon(&cfg, "custom_layer"), "emblem-music-symbolic");
    }

    #[test]
    fn test_app_list_roundtrip() {
        let parsed = parse_app_list("firefox, org.gnome.Showtime , , mpv ");
        assert_eq!(parsed, vec!["firefox", "org.gnome.Showtime", "mpv"]);
        assert_eq!(format_app_list(&parsed), "firefox, org.gnome.Showtime, mpv");
    }
}
